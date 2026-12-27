use std::time::Duration;

use async_trait::async_trait;
use nexis_ai::{AIProvider, GenerateRequest, GenerateResponse, ProviderError, ProviderStream};
use serde::{Deserialize, Serialize};

use crate::AnthropicErrorEnvelope as ErrorEnvelope;

const OPENAI_CHAT_COMPLETIONS_PATH: &str = "/v1/chat/completions";
const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com";
const DEFAULT_MODEL: &str = "gpt-4o-mini";

#[derive(Debug, Clone)]
pub struct OpenAIProvider {
    client: reqwest::Client,
    stream_client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl OpenAIProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .expect("reqwest client should build"),
            stream_client: crate::build_stream_client(),
            api_key: api_key.into(),
            base_url: DEFAULT_OPENAI_BASE_URL.to_string(),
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
            OPENAI_CHAT_COMPLETIONS_PATH
        )
    }

    fn payload(&self, req: GenerateRequest, stream: bool) -> OpenAIChatCompletionRequest {
        OpenAIChatCompletionRequest {
            model: req.model.unwrap_or_else(|| DEFAULT_MODEL.to_string()),
            messages: vec![OpenAIChatMessage {
                role: "user".to_string(),
                content: req.prompt,
            }],
            max_tokens: req.max_tokens,
            temperature: req.temperature,
            stream,
        }
    }
}

#[async_trait]
impl AIProvider for OpenAIProvider {
    fn name(&self) -> &'static str {
        "openai"
    }

    async fn generate(&self, req: GenerateRequest) -> Result<GenerateResponse, ProviderError> {
        let payload = self.payload(req, false);
        let request = self
            .client
            .post(self.endpoint())
            .bearer_auth(&self.api_key)
            .json(&payload);
        let body: OpenAIChatCompletionResponse = crate::send_json(request).await?;

        let first_choice = body
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| ProviderError::Decode("missing choice in response".to_string()))?;
        let content = first_choice.message.content.unwrap_or_default();

        Ok(GenerateResponse {
            content,
            model: Some(body.model),
            finish_reason: first_choice.finish_reason,
        })
    }

    async fn generate_stream(&self, req: GenerateRequest) -> Result<ProviderStream, ProviderError> {
        let payload = self.payload(req, true);
        let request = self
            .stream_client
            .post(self.endpoint())
            .bearer_auth(&self.api_key)
            .json(&payload);

        crate::stream_request(request, parse_stream_event)
    }
}

fn parse_stream_event(_event: &str, data: &str) -> Result<(Option<String>, bool), ProviderError> {
    if data == "[DONE]" {
        return Ok((None, true));
    }
    let event = serde_json::from_str::<OpenAIStreamEvent>(data)
        .map_err(|error| ProviderError::Decode(error.to_string()))?;
    match event {
        OpenAIStreamEvent::Chunk(chunk) => {
            let choice = chunk.choices.into_iter().next();
            Ok(choice.map_or((None, false), |choice| {
                (choice.delta.content, choice.finish_reason.is_some())
            }))
        }
        OpenAIStreamEvent::Error(error) => Err(ProviderError::Message(error.error.message)),
    }
}

#[derive(Debug, Serialize)]
struct OpenAIChatCompletionRequest {
    model: String,
    messages: Vec<OpenAIChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    stream: bool,
}

#[derive(Debug, Serialize)]
struct OpenAIChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct OpenAIChatCompletionResponse {
    model: String,
    choices: Vec<OpenAIChoice>,
}

#[derive(Debug, Deserialize)]
struct OpenAIChoice {
    message: OpenAIResponseMessage,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAIResponseMessage {
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum OpenAIStreamEvent {
    Error(ErrorEnvelope),
    Chunk(OpenAIChatCompletionChunk),
}

#[derive(Debug, Deserialize)]
struct OpenAIChatCompletionChunk {
    choices: Vec<OpenAIChunkChoice>,
}

#[derive(Debug, Deserialize)]
struct OpenAIChunkChoice {
    delta: OpenAIChunkDelta,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAIChunkDelta {
    content: Option<String>,
}
