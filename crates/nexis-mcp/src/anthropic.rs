use std::time::Duration;

use async_trait::async_trait;
use nexis_ai::{AIProvider, GenerateRequest, GenerateResponse, ProviderError, ProviderStream};
use serde::{Deserialize, Serialize};

use crate::AnthropicErrorEnvelope;

const ANTHROPIC_MESSAGES_PATH: &str = "/v1/messages";
const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
const DEFAULT_ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MODEL: &str = "claude-3-5-haiku-latest";
const DEFAULT_MAX_TOKENS: u32 = 1024;

#[derive(Debug, Clone)]
pub struct AnthropicProvider {
    client: reqwest::Client,
    stream_client: reqwest::Client,
    api_key: String,
    base_url: String,
    api_version: String,
}

impl AnthropicProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .expect("reqwest client should build"),
            stream_client: crate::build_stream_client(),
            api_key: api_key.into(),
            base_url: DEFAULT_ANTHROPIC_BASE_URL.to_string(),
            api_version: DEFAULT_ANTHROPIC_VERSION.to_string(),
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    fn endpoint(&self) -> String {
        format!(
            "{}{}",
            self.base_url.trim_end_matches('/'),
            ANTHROPIC_MESSAGES_PATH
        )
    }

    fn payload(&self, req: GenerateRequest, stream: bool) -> AnthropicMessageRequest {
        AnthropicMessageRequest {
            model: req.model.unwrap_or_else(|| DEFAULT_MODEL.to_string()),
            max_tokens: req.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
            temperature: req.temperature,
            stream,
            messages: vec![AnthropicInputMessage {
                role: "user".to_string(),
                content: vec![AnthropicInputBlock {
                    kind: "text".to_string(),
                    text: req.prompt,
                }],
            }],
        }
    }
}

#[async_trait]
impl AIProvider for AnthropicProvider {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    async fn generate(&self, req: GenerateRequest) -> Result<GenerateResponse, ProviderError> {
        let payload = self.payload(req, false);
        let request = self
            .client
            .post(self.endpoint())
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", &self.api_version)
            .json(&payload);
        let body: AnthropicMessageResponse = crate::send_json(request).await?;

        let content = body
            .content
            .iter()
            .filter_map(|block| block.text.as_deref())
            .collect::<Vec<_>>()
            .join("");

        Ok(GenerateResponse {
            content,
            model: Some(body.model),
            finish_reason: body.stop_reason,
        })
    }

    async fn generate_stream(&self, req: GenerateRequest) -> Result<ProviderStream, ProviderError> {
        let payload = self.payload(req, true);
        let request = self
            .stream_client
            .post(self.endpoint())
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", &self.api_version)
            .json(&payload);

        crate::stream_request(request, parse_stream_event)
    }
}

fn parse_stream_event(event: &str, data: &str) -> Result<(Option<String>, bool), ProviderError> {
    match event {
        "message_stop" => Ok((None, true)),
        "error" => {
            let error = serde_json::from_str::<AnthropicErrorEnvelope>(data)
                .map_err(|error| ProviderError::Decode(error.to_string()))?;
            Err(ProviderError::Message(error.error.message))
        }
        "content_block_delta" => {
            let delta = serde_json::from_str::<AnthropicStreamDelta>(data)
                .map_err(|error| ProviderError::Decode(error.to_string()))?;
            Ok((delta.delta.text, false))
        }
        _ => Ok((None, false)),
    }
}

#[derive(Debug, Serialize)]
struct AnthropicMessageRequest {
    model: String,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    stream: bool,
    messages: Vec<AnthropicInputMessage>,
}

#[derive(Debug, Serialize)]
struct AnthropicInputMessage {
    role: String,
    content: Vec<AnthropicInputBlock>,
}

#[derive(Debug, Serialize)]
struct AnthropicInputBlock {
    #[serde(rename = "type")]
    kind: String,
    text: String,
}

#[derive(Debug, Deserialize)]
struct AnthropicMessageResponse {
    model: String,
    content: Vec<AnthropicContentBlock>,
    stop_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AnthropicContentBlock {
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AnthropicStreamDelta {
    delta: AnthropicDeltaText,
}

#[derive(Debug, Deserialize)]
struct AnthropicDeltaText {
    text: Option<String>,
}
