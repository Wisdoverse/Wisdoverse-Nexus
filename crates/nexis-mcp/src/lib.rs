use std::time::Duration;

use nexis_ai::{providers::spawn_stream as stream_request, ProviderError};
use serde::{de::DeserializeOwned, Deserialize};

mod anthropic;
mod gemini;
mod openai;
mod registry;

pub use anthropic::AnthropicProvider;
pub use gemini::GeminiProvider;
pub use openai::OpenAIProvider;
pub use registry::{create_provider, create_provider_from_env, ProviderKind};

// Serde includes these type names in Anthropic stream errors.
#[derive(Debug, Deserialize)]
struct AnthropicErrorEnvelope {
    error: AnthropicErrorDetail,
}

#[derive(Debug, Deserialize)]
struct AnthropicErrorDetail {
    message: String,
}

async fn send_json<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> Result<T, ProviderError> {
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
        let body = serde_json::from_str::<AnthropicErrorEnvelope>(&body)
            .map_or_else(|_| body, |err| err.error.message);
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            body,
        });
    }

    response
        .json()
        .await
        .map_err(|err| ProviderError::Decode(err.to_string()))
}

fn build_stream_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .expect("reqwest stream client should build")
}
