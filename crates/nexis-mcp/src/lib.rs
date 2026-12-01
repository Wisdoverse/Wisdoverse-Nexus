use std::{sync::LazyLock, time::Duration};

use futures::StreamExt;
use nexis_ai::{ProviderError, ProviderStream, StreamChunk};
use reqwest_eventsource::{retry::Never, Event, RequestBuilderExt};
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

fn stream_client() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .expect("reqwest stream client should build")
    });
    &CLIENT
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
