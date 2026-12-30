use std::time::Duration;

use futures::{future, stream, Stream, StreamExt, TryStreamExt};
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::Deserialize;
use sseer::{event::Event, EventStream};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::{ProviderError, ProviderStream, StreamChunk};

#[derive(Debug, Deserialize)]
pub(super) struct StreamError {
    pub(super) message: String,
}

pub(crate) fn build_stream_client(https_only: bool) -> Client {
    Client::builder()
        .https_only(https_only)
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .expect("streaming HTTP client should build")
}

fn transport(error: reqwest::Error) -> ProviderError {
    ProviderError::Transport(error.without_url().to_string())
}

fn events(
    request: RequestBuilder,
) -> Result<stream::BoxStream<'static, Result<Event, ProviderError>>, ProviderError> {
    let (client, request) = request.header(ACCEPT, "text/event-stream").build_split();
    let request = request.map_err(transport)?;
    let source = stream::once(async move {
        let response = client.execute(request).await.map_err(transport)?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(ProviderError::Transport(format!(
                "Invalid status code: {status}"
            )));
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<mime::Mime>().ok());
        if !content_type
            .is_some_and(|ty| ty.type_() == mime::TEXT && ty.subtype() == mime::EVENT_STREAM)
        {
            return Err(ProviderError::Transport(
                "Expected text/event-stream".into(),
            ));
        }
        let body = response.bytes_stream().map_err(reqwest::Error::without_url);
        Ok(EventStream::new(body).map_err(|error| ProviderError::Transport(error.to_string())))
    });
    Ok(source
        .try_flatten()
        .chain(stream::once(async {
            Err(ProviderError::Transport("Stream ended".into()))
        }))
        .boxed())
}

pub(super) fn stream_request(
    request: RequestBuilder,
    parse: fn(&str) -> Result<Option<StreamChunk>, ProviderError>,
) -> Result<ProviderStream, ProviderError> {
    let chunks = events(request)?.filter_map(move |event| {
        future::ready(event.and_then(|message| parse(&message.data)).transpose())
    });
    Ok(until_terminal(chunks))
}

type FrameParser<I> = fn(&str, &str) -> Result<(I, bool), ProviderError>;

pub fn spawn_stream<I>(
    request: RequestBuilder,
    parse: FrameParser<I>,
) -> Result<ProviderStream, ProviderError>
where
    I: IntoIterator<Item = String> + Send + 'static,
    I::IntoIter: Send,
{
    let mut source = events(request)?;
    let (tx, rx) = mpsc::channel(32);
    tokio::spawn(async move {
        let terminal = loop {
            let event = tokio::select! {
                biased;
                () = tx.closed() => return,
                event = source.next() => event,
            };
            let Some(event) = event else { return };
            let (texts, finished) =
                match event.and_then(|message| parse(&message.event, &message.data)) {
                    Ok(chunk) => chunk,
                    Err(error) => break Err(error),
                };
            for text in texts.into_iter().filter(|text| !text.is_empty()) {
                if tx.send(Ok(StreamChunk::Delta { text })).await.is_err() {
                    return;
                }
            }
            if finished {
                break Ok(StreamChunk::Done);
            }
        };
        drop(source);
        let _ = tx.send(terminal).await;
    });
    Ok(Box::pin(ReceiverStream::new(rx)))
}

fn until_terminal(
    chunks: impl Stream<Item = Result<StreamChunk, ProviderError>> + Send + Unpin + 'static,
) -> ProviderStream {
    Box::pin(
        stream::unfold(Some(chunks), |source| async move {
            let mut chunks = source?;
            let next = chunks.next().await?;
            // Drop the response before the caller observes the terminal item.
            let source = if matches!(next, Ok(StreamChunk::Delta { .. })) {
                Some(chunks)
            } else {
                None
            };
            Some((next, source))
        })
        .fuse(),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures::executor::block_on;
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;
    use crate::providers::{anthropic, openai};

    fn data(anthropic: bool, text: &str) -> String {
        if anthropic {
            json!({
                "type": "content_block_delta",
                "delta": { "type": "text_delta", "text": text },
            })
        } else {
            json!({
                "id": "test", "object": "chat.completion.chunk", "created": 0, "model": "test",
                "choices": [{ "index": 0, "delta": { "content": text } }],
            })
        }
        .to_string()
    }

    #[test]
    fn releases_source_before_yielding_terminal_item() {
        let response = Arc::new(());
        let source = Arc::clone(&response);
        let chunks = stream::iter([Ok(StreamChunk::Done)]).map(move |item| {
            assert_eq!(Arc::strong_count(&source), 2);
            item
        });
        let mut output = until_terminal(chunks);

        assert_eq!(block_on(output.next()), Some(Ok(StreamChunk::Done)));
        assert_eq!(Arc::strong_count(&response), 1);
    }

    proptest! {
        #[test]
        fn first_terminal_item_preserves_the_delta_prefix_and_discards_the_tail(
            is_anthropic in any::<bool>(),
            prefix in prop::collection::vec("[a-zé中 ]{0,12}", 0..8),
            terminal in 0..4usize,
            tail in prop::collection::vec(0..3usize, 1..8),
        ) {
            let (parse, done, remote_error) = if is_anthropic {
                (
                    anthropic::parse_stream_chunk as fn(&str) -> _,
                    r#"{"type":"message_stop"}"#,
                    r#"{"type":"error","error":{"type":"overloaded_error","message":"overloaded"}}"#,
                )
            } else {
                (
                    openai::parse_stream_chunk as fn(&str) -> _,
                    "[DONE]",
                    r#"{"error":{"type":"server_error","message":"overloaded"}}"#,
                )
            };
            let mut chunks: Vec<_> = prefix.iter().map(|text| Ok(data(is_anthropic, text))).collect();
            let terminal_event = match terminal {
                0 => Ok(done.to_owned()),
                1 => Ok("{malformed".to_owned()),
                2 => Ok(remote_error.to_owned()),
                _ => Err(ProviderError::Transport("Stream ended".into())),
            };
            chunks.push(terminal_event);
            let debris = [done.to_owned(), remote_error.to_owned(), data(is_anthropic, "tail")];
            chunks.extend(tail.into_iter().map(|index| Ok(debris[index].clone())));

            let mut output = until_terminal(stream::iter(chunks.into_iter().filter_map(move |chunk| {
                chunk.and_then(|data| parse(&data)).transpose()
            })));
            let (actual, after_end) = block_on(async {
                let actual = output.by_ref().collect::<Vec<_>>().await;
                (actual, output.next().await)
            });
            let expected: Vec<_> = prefix.into_iter().filter(|text| !text.is_empty())
                .map(|text| Ok(StreamChunk::Delta { text })).collect();
            prop_assert_eq!(actual.len(), expected.len() + 1);
            prop_assert_eq!(&actual[..expected.len()], expected.as_slice());
            let matches_terminal = match (&actual[expected.len()], terminal) {
                (Ok(StreamChunk::Done), 0) | (Err(ProviderError::Decode(_)), 1) => true,
                (Err(ProviderError::Message(message)), 2) => message == "overloaded",
                (Err(ProviderError::Transport(message)), 3) => message == "Stream ended",
                _ => false,
            };
            prop_assert!(matches_terminal, "{:?}", actual.last());
            prop_assert_eq!(after_end, None);
        }
    }
}
