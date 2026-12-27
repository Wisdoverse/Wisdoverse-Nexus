//! Runtime abstractions and HTTP providers for AI integrations.
//!
//! This crate provides:
//! - AI provider traits and implementations
//! - Tool calling system for AI agents
//! - Control plane client for task management
//! - Agent-to-Agent (A2A) protocol for AI collaboration
//! - Model Context Protocol (MCP) integration

pub use nexis_a2a as a2a;
pub mod agent;
pub mod embedding;
pub mod mcp;
pub mod providers;
pub mod registry;
pub mod tool;

pub use agent::{compose_agent_prompt, AgentConfig, AgentRegistry, AgentRegistryError};
pub use embedding::{
    BatchEmbeddingRequest, BatchEmbeddingResponse, EmbeddingProvider, EmbeddingRequest,
    EmbeddingResponse, EmbeddingUsage, MockEmbeddingProvider, OpenAIEmbeddingProvider,
};
pub use providers::{AnthropicProvider, OpenAIProvider};

// Re-export registry types
pub use registry::ProviderRegistry;

// Re-export tool types for convenience
pub use tool::{
    CodeExecuteTool, FileReadTool, Tool, ToolCall, ToolDefinition, ToolError, ToolRegistry,
    ToolResult, WebSearchTool,
};

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::{self, Stream};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use thiserror::Error;
use tokio::time::sleep;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenerateRequest {
    pub prompt: String,
    pub model: Option<String>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenerateResponse {
    pub content: String,
    pub model: Option<String>,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamChunk {
    Delta { text: String },
    Done,
}

pub type ProviderStream = Pin<Box<dyn Stream<Item = Result<StreamChunk, ProviderError>> + Send>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub tool_name: String,
    pub input: serde_json::Value,
    pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallResponse {
    pub output: serde_json::Value,
    pub is_error: bool,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TaskKind {
    Generate(GenerateRequest),
    ToolCall(ToolCallRequest),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct QueuedTask {
    id: String,
    attempts: u32,
    kind: TaskKind,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProviderError {
    #[error("mock provider has no queued response")]
    MockQueueEmpty,
    #[error("provider error: {0}")]
    Message(String),
    #[error("http transport error: {0}")]
    Transport(String),
    #[error("http status {status}: {body}")]
    HttpStatus { status: u16, body: String },
    #[error("response decode error: {0}")]
    Decode(String),
    #[error("retry exhausted after {attempts} attempts: {last_error}")]
    RetryExhausted { attempts: u32, last_error: String },
}

#[async_trait]
pub trait AIProvider: Send + Sync + std::fmt::Debug {
    fn name(&self) -> &'static str;

    async fn generate(&self, req: GenerateRequest) -> Result<GenerateResponse, ProviderError>;

    async fn generate_stream(&self, req: GenerateRequest) -> Result<ProviderStream, ProviderError>;
}

#[async_trait]
pub trait ToolProvider: Send + Sync {
    async fn call_tool(&self, req: ToolCallRequest) -> Result<ToolCallResponse, ProviderError>;
}

#[derive(Debug, Clone)]
pub struct HttpJsonProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    max_retries: u32,
    retry_base_delay: Duration,
    retry_rate_limit: bool,
}

impl HttpJsonProvider {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .expect("reqwest client should build"),
            base_url: base_url.into(),
            api_key: api_key.into(),
            max_retries: 3,
            retry_base_delay: Duration::from_millis(200),
            retry_rate_limit: false,
        }
    }

    pub fn with_retry_policy(mut self, max_retries: u32, retry_base_delay: Duration) -> Self {
        self.max_retries = max_retries;
        self.retry_base_delay = retry_base_delay;
        self
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    async fn post_json_with_retry<TReq, TRes>(
        &self,
        path: &str,
        payload: &TReq,
    ) -> Result<TRes, ProviderError>
    where
        TReq: Serialize + Sync,
        TRes: DeserializeOwned,
    {
        let mut retries = 0;
        let response = loop {
            let request = self
                .client
                .post(self.endpoint(path))
                .bearer_auth(&self.api_key)
                .json(payload);
            let error = match send_checked(request).await {
                Ok(response) => break response,
                Err(error) => error,
            };
            let retriable = is_retriable(&error)
                || (self.retry_rate_limit
                    && matches!(&error, ProviderError::HttpStatus { status: 429, .. }));
            if !retriable {
                return Err(error);
            }
            if retries == self.max_retries {
                return Err(ProviderError::RetryExhausted {
                    attempts: retries.saturating_add(1),
                    last_error: error.to_string(),
                });
            }
            sleep(backoff(self.retry_base_delay, retries)).await;
            retries += 1;
        };
        response
            .json()
            .await
            .map_err(|error| ProviderError::Decode(error.to_string()))
    }
}

async fn send_checked(
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, ProviderError> {
    let response = request
        .send()
        .await
        .map_err(|err| ProviderError::Transport(err.to_string()))?;

    let status = response.status();
    if !status.is_success() {
        let body = response
            .text()
            .await
            .unwrap_or_else(|_| "<unable to read body>".to_string());
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            body,
        });
    }

    Ok(response)
}

#[async_trait]
impl AIProvider for HttpJsonProvider {
    fn name(&self) -> &'static str {
        "http-json"
    }

    async fn generate(&self, req: GenerateRequest) -> Result<GenerateResponse, ProviderError> {
        self.post_json_with_retry("/v1/generate", &req).await
    }

    async fn generate_stream(&self, req: GenerateRequest) -> Result<ProviderStream, ProviderError> {
        match self
            .post_json_with_retry::<_, Vec<StreamChunk>>("/v1/generate_stream", &req)
            .await
        {
            Ok(chunks) => Ok(Box::pin(stream::iter(chunks.into_iter().map(Ok)))),
            Err(ProviderError::HttpStatus { status: 404, .. }) => {
                let generated = self.generate(req).await?;
                Ok(Box::pin(stream::iter(vec![
                    Ok(StreamChunk::Delta {
                        text: generated.content,
                    }),
                    Ok(StreamChunk::Done),
                ])))
            }
            Err(err) => Err(err),
        }
    }
}

#[async_trait]
impl ToolProvider for HttpJsonProvider {
    async fn call_tool(&self, req: ToolCallRequest) -> Result<ToolCallResponse, ProviderError> {
        self.post_json_with_retry("/v1/tools/call", &req).await
    }
}

#[derive(Debug)]
pub struct ControlPlaneClient {
    http: HttpJsonProvider,
    queue: Mutex<VecDeque<QueuedTask>>,
    max_task_attempts: u32,
    retry_delay: Duration,
}

impl ControlPlaneClient {
    pub fn new(http: HttpJsonProvider) -> Self {
        Self {
            http,
            queue: Mutex::new(VecDeque::new()),
            max_task_attempts: 3,
            retry_delay: Duration::from_millis(100),
        }
    }

    pub fn with_retry_policy(mut self, max_task_attempts: u32, retry_delay: Duration) -> Self {
        self.max_task_attempts = max_task_attempts.max(1);
        self.retry_delay = retry_delay;
        self
    }

    pub fn enqueue_generate(&self, task_id: impl Into<String>, req: GenerateRequest) {
        self.push_task(QueuedTask {
            id: task_id.into(),
            attempts: 0,
            kind: TaskKind::Generate(req),
        });
    }

    pub fn enqueue_tool_call(&self, task_id: impl Into<String>, req: ToolCallRequest) {
        self.push_task(QueuedTask {
            id: task_id.into(),
            attempts: 0,
            kind: TaskKind::ToolCall(req),
        });
    }

    pub fn queued_tasks(&self) -> usize {
        self.queue.lock().expect("task queue poisoned").len()
    }

    pub async fn drain_once(&self) -> Result<Option<serde_json::Value>, ProviderError> {
        let task = self.queue.lock().expect("task queue poisoned").pop_front();

        match task {
            None => Ok(None),
            Some(mut task) => match self.dispatch_task(&task).await {
                Ok(result) => Ok(Some(result)),
                Err(err) if is_retriable(&err) => {
                    task.attempts += 1;
                    if task.attempts < self.max_task_attempts {
                        self.push_task(task);
                        sleep(self.retry_delay).await;
                        Ok(None)
                    } else {
                        Err(ProviderError::RetryExhausted {
                            attempts: task.attempts,
                            last_error: err.to_string(),
                        })
                    }
                }
                Err(err) => Err(err),
            },
        }
    }

    fn push_task(&self, task: QueuedTask) {
        self.queue
            .lock()
            .expect("task queue poisoned")
            .push_back(task);
    }

    async fn dispatch_task(&self, task: &QueuedTask) -> Result<serde_json::Value, ProviderError> {
        #[derive(Debug, Deserialize)]
        struct ControlPlaneEnvelope {
            result: serde_json::Value,
        }

        let path = match task.kind {
            TaskKind::Generate(_) => "/v1/tasks/generate",
            TaskKind::ToolCall(_) => "/v1/tasks/tool-call",
        };

        let envelope: ControlPlaneEnvelope = self.http.post_json_with_retry(path, task).await?;
        Ok(envelope.result)
    }
}

#[derive(Debug, Default)]
pub struct MockProvider {
    generate_queue: Mutex<VecDeque<Result<GenerateResponse, ProviderError>>>,
    stream_queue: Mutex<VecDeque<Result<Vec<StreamChunk>, ProviderError>>>,
}

impl MockProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue_generate(&self, result: Result<GenerateResponse, ProviderError>) {
        self.generate_queue
            .lock()
            .expect("mock generate queue poisoned")
            .push_back(result);
    }

    pub fn enqueue_stream(&self, result: Result<Vec<StreamChunk>, ProviderError>) {
        self.stream_queue
            .lock()
            .expect("mock stream queue poisoned")
            .push_back(result);
    }
}

#[async_trait]
impl AIProvider for MockProvider {
    fn name(&self) -> &'static str {
        "mock"
    }

    async fn generate(&self, _req: GenerateRequest) -> Result<GenerateResponse, ProviderError> {
        self.generate_queue
            .lock()
            .expect("mock generate queue poisoned")
            .pop_front()
            .unwrap_or(Err(ProviderError::MockQueueEmpty))
    }

    async fn generate_stream(
        &self,
        _req: GenerateRequest,
    ) -> Result<ProviderStream, ProviderError> {
        let next = self
            .stream_queue
            .lock()
            .expect("mock stream queue poisoned")
            .pop_front()
            .unwrap_or(Err(ProviderError::MockQueueEmpty))?;

        Ok(Box::pin(stream::iter(next.into_iter().map(Ok))))
    }
}

fn backoff(base: Duration, attempt: u32) -> Duration {
    base.saturating_mul(1_u32.checked_shl(attempt).unwrap_or(u32::MAX))
}

fn is_retriable(err: &ProviderError) -> bool {
    match err {
        ProviderError::Transport(_) | ProviderError::RetryExhausted { .. } => true,
        ProviderError::HttpStatus { status, .. } => *status >= 500,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AIProvider, ControlPlaneClient, GenerateRequest, GenerateResponse, HttpJsonProvider,
        MockProvider, ProviderError, StreamChunk, ToolCallRequest,
    };
    use futures::StreamExt;
    use httpmock::Method::POST;
    use httpmock::MockServer;
    use serde_json::json;
    use std::time::Duration;

    #[test]
    fn legacy_a2a_paths_share_the_canonical_types() {
        use super::a2a::{agent, collaboration, communication, discovery, error, prelude};

        let id: nexis_a2a::AgentId = agent::AgentId::parse("org", "team", "name");
        let id: prelude::AgentId = id;
        let _: super::a2a::AgentId = id;
        let _: nexis_a2a::CollaborationMode = collaboration::CollaborationMode::default();
        let _: Option<nexis_a2a::Envelope> = None::<communication::Envelope>;
        let _: Option<nexis_a2a::DiscoveryResult> = None::<discovery::DiscoveryResult>;
        let _: error::A2AResult<()> = Ok::<(), nexis_a2a::A2AError>(());
        assert_eq!(super::a2a::PROTOCOL_VERSION, nexis_a2a::PROTOCOL_VERSION);
    }

    fn request() -> GenerateRequest {
        GenerateRequest {
            prompt: "hello".to_string(),
            model: Some("mock-1".to_string()),
            max_tokens: Some(64),
            temperature: Some(0.0),
            metadata: None,
        }
    }

    #[tokio::test]
    async fn mock_generate_returns_queued_response() {
        let provider = MockProvider::new();
        provider.enqueue_generate(Ok(GenerateResponse {
            content: "hello from mock".to_string(),
            model: Some("mock-1".to_string()),
            finish_reason: Some("stop".to_string()),
        }));

        let response = provider.generate(request()).await.unwrap();

        assert_eq!(response.content, "hello from mock");
        assert_eq!(response.model.as_deref(), Some("mock-1"));
        assert_eq!(response.finish_reason.as_deref(), Some("stop"));
    }

    #[tokio::test]
    async fn mock_generate_stream_emits_chunks_in_order() {
        let provider = MockProvider::new();
        provider.enqueue_stream(Ok(vec![
            StreamChunk::Delta {
                text: "hello".to_string(),
            },
            StreamChunk::Delta {
                text: " ".to_string(),
            },
            StreamChunk::Done,
        ]));

        let mut stream = provider.generate_stream(request()).await.unwrap();
        let first = stream.next().await.unwrap().unwrap();
        let second = stream.next().await.unwrap().unwrap();
        let third = stream.next().await.unwrap().unwrap();
        let end = stream.next().await;

        assert_eq!(
            first,
            StreamChunk::Delta {
                text: "hello".to_string()
            }
        );
        assert_eq!(
            second,
            StreamChunk::Delta {
                text: " ".to_string()
            }
        );
        assert_eq!(third, StreamChunk::Done);
        assert!(end.is_none());
    }

    #[tokio::test]
    async fn mock_reports_empty_queue_error() {
        let provider = MockProvider::new();

        let err = provider.generate(request()).await.unwrap_err();

        assert_eq!(err, ProviderError::MockQueueEmpty);
    }

    #[tokio::test]
    async fn generation_preserves_http_errors_and_streams_never_follow_redirects() {
        let server = MockServer::start();
        let openai = super::OpenAIProvider::new("test-key", server.base_url(), "gpt-4");
        let anthropic = super::AnthropicProvider::new("test-key", server.base_url(), "claude");
        for (provider, path, body) in [
            (
                &openai as &dyn AIProvider,
                "/chat/completions",
                r#"{"error": {"message": "Invalid API key", "type": "invalid_request_error"}}"#,
            ),
            (
                &anthropic,
                "/messages",
                r#"{"error": {"type": "authentication_error", "message": "Invalid API Key"}}"#,
            ),
        ] {
            for redirect in [false, true] {
                server.reset();
                let target = if redirect { "/result" } else { path };
                let error = server.mock(|when, then| {
                    when.method(POST).path(target);
                    then.status(401).body(body);
                });
                let first = redirect.then(|| {
                    server.mock(|when, then| {
                        when.method(POST).path(path);
                        then.status(307).header("Location", target);
                    })
                });
                assert_eq!(
                    provider.generate(request()).await.unwrap_err(),
                    ProviderError::HttpStatus {
                        status: 401,
                        body: body.to_owned()
                    }
                );
                error.assert();
                let mut stream = provider.generate_stream(request()).await.unwrap();
                assert!(matches!(
                    stream.next().await,
                    Some(Err(ProviderError::Transport(_)))
                ));
                assert!(stream.next().await.is_none());
                if let Some(first) = first {
                    first.assert_calls(2);
                    error.assert();
                } else {
                    error.assert_calls(2);
                }
            }
        }
    }

    #[tokio::test]
    async fn malformed_success_is_not_retried() {
        let server = MockServer::start();
        let response = server.mock(|when, then| {
            when.method(POST).path("/v1/generate");
            then.status(200).body("{");
        });
        let provider = HttpJsonProvider::new(server.base_url(), "test-key")
            .with_retry_policy(3, Duration::ZERO);
        assert!(matches!(
            provider.generate(request()).await,
            Err(ProviderError::Decode(_))
        ));
        response.assert();
    }

    #[tokio::test]
    async fn http_provider_calls_real_generate_endpoint() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST).path("/v1/generate");
                then.status(200).json_body(json!({
                    "content": "hello from control plane",
                    "model": "gpt-4o-mini",
                    "finish_reason": "stop"
                }));
            })
            .await;

        let provider = HttpJsonProvider::new(server.base_url(), "test-key");
        let response = provider.generate(request()).await.unwrap();

        mock.assert_async().await;
        assert_eq!(response.content, "hello from control plane");
    }

    #[tokio::test]
    async fn http_provider_retries_on_server_error() {
        use httpmock::prelude::HttpMockRequest;
        use std::sync::atomic::{AtomicU32, Ordering};

        // Use a static counter since httpmock's matches() only accepts fn pointers
        static CALL_COUNT: AtomicU32 = AtomicU32::new(0);
        CALL_COUNT.store(0, Ordering::SeqCst); // Reset for each test

        fn first_call_only(_req: &HttpMockRequest) -> bool {
            let count = CALL_COUNT.fetch_add(1, Ordering::SeqCst);
            count == 0 // Only match the first request
        }

        let server = MockServer::start_async().await;

        // First mock matches only the first request (returns 500)
        server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/v1/generate")
                    .is_true(first_call_only);
                then.status(500).body("upstream timeout");
            })
            .await;

        // Second mock matches subsequent requests (returns 200)
        let success = server
            .mock_async(|when, then| {
                when.method(POST).path("/v1/generate");
                then.status(200).json_body(json!({
                    "content": "retry success",
                    "model": "gpt-4o-mini",
                    "finish_reason": "stop"
                }));
            })
            .await;

        let provider = HttpJsonProvider::new(server.base_url(), "test-key")
            .with_retry_policy(1, Duration::from_millis(10));

        let response = provider.generate(request()).await.unwrap();
        assert_eq!(response.content, "retry success");
        success.assert_async().await;
    }

    #[tokio::test]
    async fn http_provider_honors_retry_budget() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let server = MockServer::start_async().await;
        for status in [400, 429, 503] {
            for retries in [0, 1, 33] {
                let retry_count = if status == 503 { retries } else { 0 };
                let calls = AtomicU32::new(0);
                let initial = server
                    .mock_async(|when, then| {
                        when.method(POST)
                            .path("/v1/generate")
                            .is_true(move |_| calls.fetch_add(1, Ordering::Relaxed) < retry_count);
                        then.status(status).body("initial response");
                    })
                    .await;
                let final_response = server
                    .mock_async(|when, then| {
                        when.method(POST).path("/v1/generate");
                        then.status(status).body("final response");
                    })
                    .await;

                let provider = HttpJsonProvider::new(server.base_url(), "test-key")
                    .with_retry_policy(retries, Duration::ZERO);
                let error = ProviderError::HttpStatus {
                    status,
                    body: "final response".to_string(),
                };
                let expected = if status == 503 {
                    ProviderError::RetryExhausted {
                        attempts: retries + 1,
                        last_error: error.to_string(),
                    }
                } else {
                    error
                };

                assert_eq!(provider.generate(request()).await.unwrap_err(), expected);
                initial.assert_calls_async(retry_count as usize).await;
                final_response.assert_async().await;
                initial.delete_async().await;
                final_response.delete_async().await;
            }
        }
    }

    #[test]
    fn backoff_saturates_for_large_attempts() {
        let base = Duration::from_millis(1);
        assert_eq!(super::backoff(base, 0), base);
        assert_eq!(super::backoff(base, 31), base * (1 << 31));
        assert_eq!(super::backoff(base, 32), base * u32::MAX);
        assert_eq!(super::backoff(base, u32::MAX), base * u32::MAX);
        assert_eq!(super::backoff(Duration::ZERO, u32::MAX), Duration::ZERO);
        assert_eq!(super::backoff(Duration::MAX, 1), Duration::MAX);
    }

    #[tokio::test]
    async fn task_queue_dispatches_tool_call_to_control_plane() {
        let server = MockServer::start_async().await;
        let dispatched = server
            .mock_async(|when, then| {
                when.method(POST).path("/v1/tasks/tool-call");
                then.status(200)
                    .json_body(json!({"result": {"status": "ok", "tool": "search"}}));
            })
            .await;

        let queue = ControlPlaneClient::new(HttpJsonProvider::new(server.base_url(), "test-key"));
        queue.enqueue_tool_call(
            "task_1",
            ToolCallRequest {
                tool_name: "search".to_string(),
                input: json!({"query": "nexis"}),
                metadata: None,
            },
        );

        let result = queue.drain_once().await.unwrap().unwrap();

        dispatched.assert_async().await;
        assert_eq!(result["status"], "ok");
        assert_eq!(queue.queued_tasks(), 0);
    }

    #[tokio::test]
    async fn task_queue_retries_generate_with_stable_payload() {
        let generated = json!({"content": "generated"});
        let exhausted = ProviderError::RetryExhausted {
            attempts: 2,
            last_error: "retry exhausted after 1 attempts: http status 503: still unavailable"
                .to_string(),
        };
        let bad_payload = ProviderError::HttpStatus {
            status: 400,
            body: "bad task payload".to_string(),
        };
        let transient = (500, "control plane unavailable", Ok(None));
        let success = (
            200,
            r#"{"result":{"content":"generated"}}"#,
            Ok(Some(generated)),
        );
        let failure = (503, "still unavailable", Err(exhausted));
        let invalid = (400, "bad task payload", Err(bad_payload));

        for (budget, steps) in [
            (2, vec![transient.clone(), success]),
            (2, vec![transient, failure]),
            (3, vec![invalid]),
        ] {
            let server = MockServer::start_async().await;
            let mut requests = Vec::new();
            for (attempts, (status, body, _)) in steps.iter().enumerate() {
                requests.push(
                    server
                        .mock_async(|when, then| {
                            when.method(POST)
                                .path("/v1/tasks/generate")
                                .json_body(json!({
                                    "id": "task_1",
                                    "attempts": attempts,
                                    "kind": {"generate": {
                                        "prompt": "hello", "model": "mock-1", "max_tokens": 64,
                                        "temperature": 0.0, "metadata": null
                                    }}
                                }));
                            then.status(*status).body(*body);
                        })
                        .await,
                );
            }
            let unexpected = server
                .mock_async(|_, then| {
                    then.status(404);
                })
                .await;

            let queue = ControlPlaneClient::new(
                HttpJsonProvider::new(server.base_url(), "test-key")
                    .with_retry_policy(0, Duration::ZERO),
            )
            .with_retry_policy(budget, Duration::ZERO);
            queue.enqueue_generate("task_1", request());

            for ((_, _, expected), request) in steps.into_iter().zip(&requests) {
                request.assert_calls_async(0).await;
                let pending = usize::from(expected == Ok(None));
                assert_eq!(queue.drain_once().await, expected);
                assert_eq!(queue.queued_tasks(), pending);
                request.assert_calls_async(1).await;
            }
            assert_eq!(queue.drain_once().await, Ok(None));
            for request in requests {
                request.assert_calls_async(1).await;
            }
            unexpected.assert_calls_async(0).await;
        }
    }
}
