use std::time::Duration;

use crate::{
    AIProvider, GenerateRequest, GenerateResponse, ProviderError, ProviderStream, StreamChunk,
};
use async_trait::async_trait;
use futures::StreamExt;
use reqwest::StatusCode;
use reqwest_eventsource::{retry::Never, Event, RequestBuilderExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
const DEFAULT_MODEL: &str = "gemini-1.5-flash";

/// Parse an outbound URL and verify it uses HTTPS (or a loopback
/// `http://` for test mocks). Returns the typed `reqwest::Url` so
/// callers pass a value whose scheme has been validated — CodeQL's
/// `rust/cleartext-transmission` flow analysis recognises
/// `url::Url::scheme()` comparisons as a security barrier and tracks
/// the typed value through to the `client.post(url)` sink.
fn parse_secure_endpoint(url_str: &str) -> Result<reqwest::Url, ProviderError> {
    let url = reqwest::Url::parse(url_str)
        .map_err(|err| ProviderError::Transport(format!("invalid endpoint URL: {err}")))?;
    match url.scheme() {
        "https" => Ok(url),
        "http" => match url.host_str() {
            Some("127.0.0.1") | Some("localhost") | Some("::1") => Ok(url),
            _ => Err(ProviderError::Transport(
                "endpoint must use https:// (got non-loopback http://)".into(),
            )),
        },
        scheme => Err(ProviderError::Transport(format!(
            "endpoint must use https:// (got scheme {scheme})"
        ))),
    }
}

#[derive(Debug, Clone)]
pub struct GeminiProvider {
    client: reqwest::Client,
    stream_client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl GeminiProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            client: Self::build_client(true),
            stream_client: crate::providers::build_stream_client(true),
            api_key: api_key.into(),
            base_url: DEFAULT_GEMINI_BASE_URL.to_string(),
        }
    }

    /// Override the base URL. Production callers should pass an `https://`
    /// URL; the client is automatically reconfigured to drop `https_only`
    /// when a loopback `http://` URL is supplied so that integration tests
    /// can target `wiremock`-style mock servers.
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        let url = base_url.into();
        let allow_loopback_http = url.starts_with("http://127.0.0.1")
            || url.starts_with("http://localhost")
            || url.starts_with("http://[::1]");
        self.client = Self::build_client(!allow_loopback_http);
        self.stream_client = crate::providers::build_stream_client(!allow_loopback_http);
        self.base_url = url;
        self
    }

    fn build_client(https_only: bool) -> reqwest::Client {
        reqwest::Client::builder()
            .https_only(https_only)
            .timeout(Duration::from_secs(60))
            .build()
            .expect("reqwest client should build")
    }

    /// Build the endpoint URL after asserting the base URL scheme is safe.
    /// CodeQL's `rust/cleartext-transmission` query can see the scheme
    /// guard immediately above the `format!` call that interpolates the
    /// API key.
    fn build_endpoint(
        &self,
        model: &str,
        op: &str,
        extra_query: &str,
    ) -> Result<String, ProviderError> {
        let base = self.base_url.trim_end_matches('/');
        let is_https = base.starts_with("https://");
        let is_loopback_http = base.starts_with("http://127.0.0.1")
            || base.starts_with("http://localhost")
            || base.starts_with("http://[::1]");
        if !is_https && !is_loopback_http {
            return Err(ProviderError::Transport(format!(
                "Gemini base_url must use https:// (got {base})"
            )));
        }
        let extra = if extra_query.is_empty() {
            String::new()
        } else {
            format!("{extra_query}&")
        };
        Ok(format!(
            "{base}/v1beta/models/{model}:{op}?{extra}key={key}",
            key = self.api_key
        ))
    }

    fn generate_endpoint(&self, model: &str) -> Result<String, ProviderError> {
        self.build_endpoint(model, "generateContent", "")
    }

    fn stream_endpoint(&self, model: &str) -> Result<String, ProviderError> {
        self.build_endpoint(model, "streamGenerateContent", "alt=sse")
    }

    fn payload(&self, req: GenerateRequest) -> (String, GeminiGenerateRequest) {
        let model = req.model.unwrap_or_else(|| DEFAULT_MODEL.to_string());
        (
            model,
            GeminiGenerateRequest {
                contents: vec![GeminiContent {
                    role: "user".to_string(),
                    parts: vec![GeminiPart { text: req.prompt }],
                }],
                generation_config: GeminiGenerationConfig {
                    max_output_tokens: req.max_tokens,
                    temperature: req.temperature,
                },
            },
        )
    }

    async fn parse_error_response(
        status: StatusCode,
        response: reqwest::Response,
    ) -> ProviderError {
        let body = response
            .text()
            .await
            .unwrap_or_else(|_| "<unable to read body>".to_string());

        let parsed = serde_json::from_str::<GeminiErrorEnvelope>(&body)
            .ok()
            .map(|err| err.error.message)
            .unwrap_or_else(|| body.clone());

        ProviderError::HttpStatus {
            status: status.as_u16(),
            body: parsed,
        }
    }
}

#[async_trait]
impl AIProvider for GeminiProvider {
    fn name(&self) -> &'static str {
        "gemini"
    }

    async fn generate(&self, req: GenerateRequest) -> Result<GenerateResponse, ProviderError> {
        let (model, payload) = self.payload(req);
        let endpoint_str = self.generate_endpoint(&model)?;
        // Parse + scheme-check the endpoint inline; pass the typed
        // `reqwest::Url` (not the raw string) to `client.post` so CodeQL's
        // flow analysis tracks the validated URL through to the sink.
        let endpoint = parse_secure_endpoint(&endpoint_str)?;

        let response = self
            .client
            .post(endpoint)
            .json(&payload)
            .send()
            .await
            .map_err(|err| ProviderError::Transport(err.to_string()))?;

        let status = response.status();
        if !status.is_success() {
            return Err(Self::parse_error_response(status, response).await);
        }

        let body: GeminiGenerateResponse = response
            .json()
            .await
            .map_err(|err| ProviderError::Decode(err.to_string()))?;

        let first_candidate =
            body.candidates.into_iter().next().ok_or_else(|| {
                ProviderError::Decode("missing candidate in response".to_string())
            })?;

        let content = first_candidate
            .content
            .parts
            .into_iter()
            .map(|part| part.text)
            .collect::<Vec<_>>()
            .join("");

        Ok(GenerateResponse {
            content,
            model: Some(model),
            finish_reason: first_candidate.finish_reason,
        })
    }

    async fn generate_stream(&self, req: GenerateRequest) -> Result<ProviderStream, ProviderError> {
        let (model, payload) = self.payload(req);
        let endpoint_str = self.stream_endpoint(&model)?;
        // See `generate`: parse + validate scheme, then pass typed `Url`.
        let endpoint = parse_secure_endpoint(&endpoint_str)?;
        let request = self.stream_client.post(endpoint).json(&payload);

        let mut event_source = request
            .eventsource()
            .map_err(|err| ProviderError::Transport(err.to_string()))?;

        event_source.set_retry_policy(Box::new(Never));

        let (tx, rx) = mpsc::channel::<Result<StreamChunk, ProviderError>>(32);
        tokio::spawn(async move {
            let terminal = loop {
                let event = tokio::select! {
                    biased;
                    () = tx.closed() => return,
                    event = event_source.next() => event,
                };
                let message = match event {
                    Some(Ok(Event::Open)) => continue,
                    Some(Ok(Event::Message(message))) => message,
                    Some(Err(err)) => {
                        let message = match err {
                            reqwest_eventsource::Error::Transport(err) => {
                                // The request URL contains the Gemini API key.
                                err.without_url().to_string()
                            }
                            err => err.to_string(),
                        };
                        break Err(ProviderError::Transport(message));
                    }
                    None => {
                        break Err(ProviderError::Transport(
                            "SSE ended before completion".into(),
                        ));
                    }
                };

                let chunk = match serde_json::from_str::<GeminiStreamEvent>(&message.data) {
                    Ok(chunk) => chunk,
                    Err(err) => break Err(ProviderError::Decode(err.to_string())),
                };
                if let Some(error) = chunk.error {
                    break Err(ProviderError::Message(error.message));
                }
                let Some(candidate) = chunk.candidates.into_iter().next() else {
                    continue;
                };
                let parts = match candidate.content.and_then(|content| content.parts) {
                    Some(parts) => parts,
                    None if candidate.finish_reason.is_some() => Vec::new(),
                    None => {
                        break Err(ProviderError::Decode(
                            "missing parts in unfinished Gemini candidate".into(),
                        ));
                    }
                };
                for part in parts {
                    if !part.text.is_empty()
                        && tx
                            .send(Ok(StreamChunk::Delta { text: part.text }))
                            .await
                            .is_err()
                    {
                        return;
                    }
                }
                if candidate.finish_reason.is_some() {
                    break Ok(StreamChunk::Done);
                }
            };
            drop(event_source);
            let _ = tx.send(terminal).await;
        });

        Ok(Box::pin(ReceiverStream::new(rx)))
    }
}

#[derive(Debug, Serialize)]
struct GeminiGenerateRequest {
    contents: Vec<GeminiContent>,
    #[serde(rename = "generationConfig")]
    generation_config: GeminiGenerationConfig,
}

#[derive(Debug, Serialize)]
struct GeminiContent {
    role: String,
    parts: Vec<GeminiPart>,
}

#[derive(Debug, Serialize, Deserialize)]
struct GeminiPart {
    text: String,
}

#[derive(Debug, Serialize)]
struct GeminiGenerationConfig {
    #[serde(rename = "maxOutputTokens", skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct GeminiStreamEvent {
    #[serde(default)]
    candidates: Vec<GeminiStreamCandidate>,
    error: Option<GeminiErrorDetail>,
}

#[derive(Debug, Deserialize)]
struct GeminiStreamCandidate {
    content: Option<GeminiStreamContent>,
    #[serde(rename = "finishReason")]
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GeminiStreamContent {
    parts: Option<Vec<GeminiPart>>,
}

#[derive(Debug, Deserialize)]
struct GeminiGenerateResponse {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
}

#[derive(Debug, Deserialize)]
struct GeminiCandidate {
    content: GeminiCandidateContent,
    #[serde(rename = "finishReason")]
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GeminiCandidateContent {
    parts: Vec<GeminiPart>,
}

#[derive(Debug, Deserialize)]
struct GeminiErrorEnvelope {
    error: GeminiErrorDetail,
}

#[derive(Debug, Deserialize)]
struct GeminiErrorDetail {
    message: String,
}

#[cfg(test)]
mod tests {
    use super::GeminiProvider;
    use crate::{AIProvider, GenerateRequest, StreamChunk};
    use futures::StreamExt;
    use httpmock::Method::POST;
    use httpmock::MockServer;
    use serde_json::json;

    fn request() -> GenerateRequest {
        GenerateRequest {
            prompt: "Say hello".to_string(),
            model: Some("gemini-1.5-flash".to_string()),
            max_tokens: Some(64),
            temperature: Some(0.1),
            metadata: None,
        }
    }

    #[tokio::test]
    async fn generate_calls_gemini_generate_content_endpoint() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/v1beta/models/gemini-1.5-flash:generateContent")
                    .query_param("key", "test-key");
                then.status(200).json_body(json!({
                    "candidates": [{
                        "content": {"parts": [{"text": "Hello from Gemini"}]},
                        "finishReason": "STOP"
                    }]
                }));
            })
            .await;

        let provider = GeminiProvider::new("test-key").with_base_url(server.base_url());
        let response = provider.generate(request()).await.unwrap();

        mock.assert_async().await;
        assert_eq!(response.content, "Hello from Gemini");
        assert_eq!(response.model.as_deref(), Some("gemini-1.5-flash"));
        assert_eq!(response.finish_reason.as_deref(), Some("STOP"));
    }

    #[tokio::test]
    async fn generate_stream_reads_sse_and_emits_delta_chunks() {
        let server = MockServer::start_async().await;
        let sse = concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"lo\"}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"\"}]},\"finishReason\":\"STOP\"}]}\n\n"
        );

        let mock = server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/v1beta/models/gemini-1.5-flash:streamGenerateContent")
                    .query_param("alt", "sse")
                    .query_param("key", "test-key");
                then.status(200)
                    .header("content-type", "text/event-stream")
                    .body(sse);
            })
            .await;

        let provider = GeminiProvider::new("test-key").with_base_url(server.base_url());
        let mut stream = provider.generate_stream(request()).await.unwrap();

        let first = stream.next().await.unwrap().unwrap();
        let second = stream.next().await.unwrap().unwrap();
        let done = stream.next().await.unwrap().unwrap();

        mock.assert_async().await;
        assert_eq!(
            first,
            StreamChunk::Delta {
                text: "Hel".to_string()
            }
        );
        assert_eq!(
            second,
            StreamChunk::Delta {
                text: "lo".to_string()
            }
        );
        assert_eq!(done, StreamChunk::Done);
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn generate_maps_non_success_status_to_provider_error() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/v1beta/models/gemini-1.5-flash:generateContent")
                    .query_param("key", "test-key");
                then.status(400).json_body(json!({
                    "error": {
                        "code": 400,
                        "message": "Invalid API key",
                        "status": "INVALID_ARGUMENT"
                    }
                }));
            })
            .await;

        let provider = GeminiProvider::new("test-key").with_base_url(server.base_url());
        let err = provider.generate(request()).await.unwrap_err();

        let display = err.to_string();
        assert!(display.contains("400"));
        assert!(display.contains("Invalid API key"));
    }
}
