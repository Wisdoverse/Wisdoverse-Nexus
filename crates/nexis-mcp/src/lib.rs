use std::time::Duration;

use futures::StreamExt;
use nexis_ai::{ProviderError, ProviderStream, StreamChunk};
use reqwest_eventsource::{retry::Never, Event, RequestBuilderExt};
use serde::{de::DeserializeOwned, Deserialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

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

type FrameParser = fn(&str, &str) -> Result<(Option<String>, bool), ProviderError>;

fn stream_request(
    request: reqwest::RequestBuilder,
    parse: FrameParser,
) -> Result<ProviderStream, ProviderError> {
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
                Some(Err(err)) => break Err(ProviderError::Transport(err.to_string())),
                None => {
                    break Err(ProviderError::Transport(
                        "SSE ended before completion".into(),
                    ));
                }
            };

            let (text, finished) = match parse(&message.event, &message.data) {
                Ok(chunk) => chunk,
                Err(error) => break Err(error),
            };
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                if tx.send(Ok(StreamChunk::Delta { text })).await.is_err() {
                    return;
                }
            }
            if finished {
                break Ok(StreamChunk::Done);
            }
        };
        drop(event_source);
        let _ = tx.send(terminal).await;
    });

    Ok(Box::pin(ReceiverStream::new(rx)))
}
