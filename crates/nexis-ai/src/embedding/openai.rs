//! OpenAI Embedding Provider
//!
//! Implements the EmbeddingProvider trait for OpenAI's Embeddings API

use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::env;
use std::time::Duration;

use crate::embedding::{
    BatchEmbeddingRequest, BatchEmbeddingResponse, EmbeddingProvider, EmbeddingRequest,
    EmbeddingResponse, EmbeddingUsage, DEFAULT_EMBEDDING_DIMENSION,
};
use crate::ProviderError;

const OPENAI_API_BASE: &str = "https://api.openai.com/v1";
const DEFAULT_MODEL: &str = "text-embedding-3-small";

#[derive(Debug)]
pub struct OpenAIEmbeddingProvider {
    client: Client,
    api_key: String,
    base_url: String,
    default_model: String,
    default_dimension: Option<usize>,
    max_retries: u32,
    retry_base_delay: Duration,
}

impl OpenAIEmbeddingProvider {
    pub fn from_env() -> Self {
        let api_key =
            env::var("OPENAI_API_KEY").expect("OPENAI_API_KEY environment variable must be set");

        let base_url = env::var("OPENAI_API_BASE").unwrap_or_else(|_| OPENAI_API_BASE.to_string());

        let default_model =
            env::var("OPENAI_EMBEDDING_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());

        Self::with_default_model(api_key, base_url, default_model, None)
    }

    pub fn new(
        api_key: impl Into<String>,
        base_url: impl Into<String>,
        default_model: impl Into<String>,
        dimension: usize,
    ) -> Self {
        Self::with_default_model(
            api_key.into(),
            base_url.into(),
            default_model.into(),
            Some(dimension),
        )
    }

    fn with_default_model(
        api_key: String,
        base_url: String,
        default_model: String,
        default_dimension: Option<usize>,
    ) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            client,
            api_key,
            base_url,
            default_model,
            default_dimension,
            max_retries: 3,
            retry_base_delay: Duration::from_millis(200),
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

    fn expected_dimension(&self, model: &str) -> Option<usize> {
        if model == self.default_model {
            self.default_dimension.or_else(|| native_dimension(model))
        } else {
            native_dimension(model)
        }
    }

    async fn request(
        &self,
        input: EmbeddingInput,
        model: Option<String>,
    ) -> Result<BatchEmbeddingResponse, ProviderError> {
        let model = model.unwrap_or_else(|| self.default_model.clone());
        let count = match &input {
            EmbeddingInput::Single(_) => 1,
            EmbeddingInput::Batch(texts) => texts.len(),
        };
        let expected = self.expected_dimension(&model);
        if count == 0 {
            return Ok(BatchEmbeddingResponse {
                embeddings: Vec::new(),
                model,
                dimension: expected.unwrap_or(DEFAULT_EMBEDDING_DIMENSION),
                usage: None,
            });
        }
        let dimensions = expected.filter(|&width| {
            matches!(
                model.as_str(),
                "text-embedding-3-small" | "text-embedding-3-large"
            ) && Some(width) != native_dimension(&model)
        });
        let body = EmbeddingRequestBody {
            input,
            model,
            dimensions,
        };

        let mut retries = 0;
        loop {
            match self.post(&body).await {
                Ok(response) => return decode(response, count, expected),
                Err(error) if !is_retriable(&error) => return Err(error),
                Err(error) if retries == self.max_retries => {
                    return Err(ProviderError::RetryExhausted {
                        attempts: retries.saturating_add(1),
                        last_error: error.to_string(),
                    });
                }
                Err(_) => {
                    tokio::time::sleep(backoff(self.retry_base_delay, retries)).await;
                    retries += 1;
                }
            }
        }
    }

    async fn post(
        &self,
        body: &EmbeddingRequestBody,
    ) -> Result<EmbeddingResponseBody, ProviderError> {
        let response = self
            .client
            .post(self.endpoint("/embeddings"))
            .bearer_auth(&self.api_key)
            .json(body)
            .send()
            .await
            .map_err(|error| ProviderError::Transport(error.to_string()))?;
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
        response
            .json()
            .await
            .map_err(|error| ProviderError::Decode(error.to_string()))
    }
}

fn native_dimension(model: &str) -> Option<usize> {
    match model {
        "text-embedding-3-small" | "text-embedding-ada-002" => Some(1536),
        "text-embedding-3-large" => Some(3072),
        _ => None,
    }
}

#[derive(Debug, Serialize)]
struct EmbeddingRequestBody {
    input: EmbeddingInput,
    model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    dimensions: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum EmbeddingInput {
    Single(String),
    Batch(Vec<String>),
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct EmbeddingResponseBody {
    object: String,
    data: Vec<EmbeddingData>,
    model: String,
    usage: OpenAIUsage,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct EmbeddingData {
    object: String,
    index: u32,
    embedding: Vec<f32>,
}

#[derive(Debug, Deserialize)]
struct OpenAIUsage {
    prompt_tokens: u32,
    total_tokens: u32,
}

fn is_retriable(err: &ProviderError) -> bool {
    match err {
        ProviderError::Transport(_) => true,
        ProviderError::HttpStatus { status, .. } => *status >= 500 || *status == 429,
        _ => false,
    }
}

fn backoff(base: Duration, attempt: u32) -> Duration {
    base.saturating_mul(1_u32.checked_shl(attempt).unwrap_or(u32::MAX))
}

fn decode(
    response: EmbeddingResponseBody,
    count: usize,
    expected: Option<usize>,
) -> Result<BatchEmbeddingResponse, ProviderError> {
    if response.data.len() != count || count == 0 {
        return Err(ProviderError::Decode(format!(
            "Expected {count} embeddings, received {}",
            response.data.len()
        )));
    }
    let dimension = response.data[0].embedding.len();
    if dimension == 0 || expected.is_some_and(|width| width != dimension) {
        return Err(ProviderError::Decode(format!(
            "Invalid embedding dimension {dimension}"
        )));
    }
    let mut embeddings = vec![Vec::new(); count];
    for item in response.data {
        let slot = usize::try_from(item.index)
            .ok()
            .and_then(|index| embeddings.get_mut(index))
            .ok_or_else(|| {
                ProviderError::Decode(format!("Invalid embedding index {}", item.index))
            })?;
        if !slot.is_empty() || item.embedding.len() != dimension {
            return Err(ProviderError::Decode(format!(
                "Duplicate index or invalid embedding dimension at index {}",
                item.index
            )));
        }
        *slot = item.embedding;
    }

    Ok(BatchEmbeddingResponse {
        embeddings,
        model: response.model,
        dimension,
        usage: Some(EmbeddingUsage::new(
            response.usage.prompt_tokens,
            response.usage.total_tokens,
        )),
    })
}

#[async_trait]
impl EmbeddingProvider for OpenAIEmbeddingProvider {
    fn name(&self) -> &'static str {
        "openai-embedding"
    }

    fn dimension(&self) -> usize {
        self.expected_dimension(&self.default_model)
            .unwrap_or(DEFAULT_EMBEDDING_DIMENSION)
    }

    async fn embed(&self, req: EmbeddingRequest) -> Result<EmbeddingResponse, ProviderError> {
        let mut response = self
            .request(EmbeddingInput::Single(req.text), req.model)
            .await?;
        let embedding = response
            .embeddings
            .pop()
            .expect("single embedding was validated");
        Ok(EmbeddingResponse {
            embedding,
            model: response.model,
            dimension: response.dimension,
            usage: response.usage,
        })
    }

    async fn embed_batch(
        &self,
        req: BatchEmbeddingRequest,
    ) -> Result<BatchEmbeddingResponse, ProviderError> {
        self.request(EmbeddingInput::Batch(req.texts), req.model)
            .await
    }
}

#[cfg(test)]
mod tests {
    use httpmock::prelude::*;
    use proptest::prelude::*;
    use serde_json::{json, Value};

    use super::*;

    fn response(model: &str, data: Value) -> Value {
        json!({
            "object": "list",
            "model": model,
            "data": data,
            "usage": {"prompt_tokens": 5, "total_tokens": 6}
        })
    }

    fn item(index: usize, embedding: Vec<f32>) -> Value {
        json!({"object": "embedding", "index": index, "embedding": embedding})
    }

    #[tokio::test]
    async fn single_requests_follow_the_selected_model_width() {
        let server = MockServer::start_async().await;
        for (default, configured, model, sent, actual) in [
            (DEFAULT_MODEL, Some(1536), None, None, 1536),
            (DEFAULT_MODEL, Some(10), None, Some(10), 10),
            (DEFAULT_MODEL, Some(10), Some(DEFAULT_MODEL), Some(10), 10),
            (
                DEFAULT_MODEL,
                Some(10),
                Some("text-embedding-3-large"),
                None,
                3072,
            ),
            (
                DEFAULT_MODEL,
                Some(10),
                Some("text-embedding-ada-002"),
                None,
                1536,
            ),
            ("text-embedding-ada-002", Some(10), None, None, 10),
            ("custom", Some(10), None, None, 10),
            ("custom", None, None, None, 10),
            (DEFAULT_MODEL, Some(1536), Some("custom"), None, 10),
        ] {
            let selected = model.unwrap_or(default);
            let mut request = json!({"model": selected, "input": "hello world"});
            if let Some(width) = sent {
                request["dimensions"] = json!(width);
            }
            let mock = server
                .mock_async(|when, then| {
                    when.method(POST)
                        .path("/embeddings")
                        .header("Authorization", "Bearer test-key")
                        .json_body(request);
                    then.status(200)
                        .json_body(response(selected, json!([item(0, vec![0.1; actual])])));
                })
                .await;
            let provider = OpenAIEmbeddingProvider::with_default_model(
                "test-key".to_string(),
                server.base_url(),
                default.to_string(),
                configured,
            );
            let mut req = EmbeddingRequest::new("hello world");
            if let Some(model) = model {
                req = req.with_model(model);
            }
            let result = provider.embed(req).await.unwrap();
            mock.assert_async().await;
            mock.delete_async().await;
            assert_eq!(provider.name(), "openai-embedding");
            assert_eq!(result.model, selected);
            assert_eq!(result.dimension, actual);
            assert_eq!(result.embedding, vec![0.1; actual]);
            let usage = result.usage.unwrap();
            assert_eq!((usage.prompt_tokens, usage.total_tokens), (5, 6));
        }
    }

    #[tokio::test]
    async fn batch_orders_results_and_sends_the_requested_width() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST).path("/embeddings").json_body(json!({
                    "input": ["a", "b", "c"], "model": DEFAULT_MODEL, "dimensions": 2
                }));
                then.status(200).json_body(response(
                    "returned-model",
                    json!([
                        item(1, vec![0.2; 2]),
                        item(0, vec![0.1; 2]),
                        item(2, vec![0.3; 2])
                    ]),
                ));
            })
            .await;
        let provider =
            OpenAIEmbeddingProvider::new("test-key", server.base_url(), DEFAULT_MODEL, 2);
        let req = BatchEmbeddingRequest::new(vec!["a".into(), "b".into(), "c".into()]);
        let result = provider.embed_batch(req).await.unwrap();
        mock.assert_async().await;
        assert_eq!(provider.dimension(), 2);
        assert_eq!(
            result.embeddings,
            vec![vec![0.1; 2], vec![0.2; 2], vec![0.3; 2]]
        );
        assert_eq!(result.model, "returned-model");
        assert_eq!(result.dimension, 2);
        let usage = result.usage.unwrap();
        assert_eq!((usage.prompt_tokens, usage.total_tokens), (5, 6));
    }

    #[tokio::test]
    async fn empty_batch_uses_selected_model_without_posting() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST);
                then.status(500);
            })
            .await;
        let provider =
            OpenAIEmbeddingProvider::new("test-key", server.base_url(), DEFAULT_MODEL, 2);
        let empty = BatchEmbeddingRequest::new(Vec::new()).with_model("text-embedding-3-large");
        let result = provider.embed_batch(empty).await.unwrap();
        assert_eq!(result.model, "text-embedding-3-large");
        assert_eq!(result.dimension, 3072);
        assert!(result.embeddings.is_empty());
        assert!(result.usage.is_none());
        mock.assert_calls_async(0).await;
    }

    #[tokio::test]
    async fn malformed_vectors_are_decode_errors_and_never_retried() {
        let server = MockServer::start_async().await;
        let good = |index| item(index, vec![1.0; 2]);
        let cases = [
            (1, json!([])),
            (1, json!([good(1)])),
            (1, json!([good(0), good(1)])),
            (1, json!([item(0, vec![1.0; 10])])),
            (2, json!([good(0)])),
            (2, json!([good(0), good(0)])),
            (2, json!([good(0), good(2)])),
            (2, json!([good(0), item(1, vec![])])),
            (2, json!([good(0), item(1, vec![1.0])])),
            (2, json!([good(0), {"object":"embedding", "index":1}])),
        ];
        for (count, data) in cases {
            let mock = server
                .mock_async(|when, then| {
                    when.method(POST).path("/embeddings");
                    then.status(200).json_body(response(DEFAULT_MODEL, data));
                })
                .await;
            let provider = OpenAIEmbeddingProvider::new("key", server.base_url(), DEFAULT_MODEL, 2)
                .with_retry_policy(3, Duration::ZERO);
            let result = if count == 1 {
                provider.embed(EmbeddingRequest::new("a")).await.map(|_| ())
            } else {
                provider
                    .embed_batch(BatchEmbeddingRequest::new(vec!["a".into(), "b".into()]))
                    .await
                    .map(|_| ())
            };
            assert!(
                matches!(result, Err(ProviderError::Decode(_))),
                "{result:?}"
            );
            mock.assert_async().await;
            mock.delete_async().await;
        }
    }

    #[tokio::test]
    async fn only_retryable_http_statuses_exhaust_the_retry_budget() {
        let server = MockServer::start_async().await;
        for status in [401, 429, 503] {
            let mock = server
                .mock_async(|when, then| {
                    when.method(POST).path("/embeddings");
                    then.status(status).body("synthetic response");
                })
                .await;
            let provider = OpenAIEmbeddingProvider::new("key", server.base_url(), DEFAULT_MODEL, 2)
                .with_retry_policy(2, Duration::ZERO);
            let error = provider
                .embed(EmbeddingRequest::new("a"))
                .await
                .unwrap_err();
            if status == 401 {
                assert_eq!(
                    error,
                    ProviderError::HttpStatus {
                        status,
                        body: "synthetic response".into()
                    }
                );
                mock.assert_calls_async(1).await;
            } else {
                assert!(matches!(error, ProviderError::RetryExhausted {
                    attempts: 3, last_error
                } if last_error.contains(&status.to_string()) && last_error.contains("synthetic response")));
                mock.assert_calls_async(3).await;
            }
            mock.delete_async().await;
        }
    }

    #[test]
    fn backoff_saturates_the_multiplier_for_large_attempts() {
        let base = Duration::from_millis(1);
        assert_eq!(backoff(base, 5), base * 32);
        assert_eq!(backoff(base, u32::MAX), base * u32::MAX);
    }

    proptest! {
        #[test]
        fn decode_orders_large_batches(stride in 0..2048u32, shift in 0..4096u32) {
            const COUNT: u32 = 4096;
            // Each odd stride permutes the indices modulo this power of two.
            let data = (0..COUNT).map(|position| {
                let index = (position * (2 * stride + 1) + shift) % COUNT;
                EmbeddingData {
                    object: "embedding".into(), index, embedding: vec![index as f32, -1.0],
                }
            }).collect();
            let body = EmbeddingResponseBody {
                object: "list".into(), data, model: DEFAULT_MODEL.into(),
                usage: OpenAIUsage { prompt_tokens: 5, total_tokens: 6 },
            };
            let decoded = decode(body, COUNT as usize, None).unwrap();
            prop_assert_eq!(decoded.dimension, 2);
            prop_assert_eq!(decoded.embeddings.len(), COUNT as usize);
            for (index, vector) in (0..COUNT).zip(decoded.embeddings) {
                prop_assert_eq!(vector.as_slice(), &[index as f32, -1.0]);
            }
        }

        #[test]
        fn decode_matches_index_lookup(
            count in 1..8usize,
            generated in prop::collection::vec((0..10u32, 0..5usize, any::<u8>()), 0..12),
            valid_width in 1..5usize,
            make_valid in any::<bool>(),
            expected in prop::option::of(1..5usize),
        ) {
            let entries = if make_valid {
                (0..count as u32).rev().map(|index| (index, valid_width, index as u8)).collect()
            } else {
                generated
            };
            let data = entries.into_iter().map(|(index, width, scalar)| EmbeddingData {
                object: "embedding".into(), index, embedding: vec![f32::from(scalar); width],
            }).collect::<Vec<_>>();
            // Determine validity by counting and finding each requested index in the original entries.
            let reference = (0..count).map(|index| {
                let mut matches = data.iter().filter(|item| item.index as usize == index);
                let found = matches.next()?;
                if matches.next().is_some() { return None; }
                Some(found.embedding.clone())
            }).collect::<Option<Vec<_>>>().filter(|vectors| {
                let width = vectors[0].len();
                data.len() == count && width != 0 && expected.is_none_or(|size| width == size)
                    && vectors.iter().all(|vector| vector.len() == width)
            });
            let body = EmbeddingResponseBody {
                object: "list".into(), data, model: DEFAULT_MODEL.into(),
                usage: OpenAIUsage { prompt_tokens: 5, total_tokens: 6 },
            };
            let actual = decode(body, count, expected).map(|result| {
                assert!(result.embeddings.iter().all(|vector| vector.len() == result.dimension));
                result.embeddings
            });
            prop_assert_eq!(actual.ok(), reference);
        }
    }
}
