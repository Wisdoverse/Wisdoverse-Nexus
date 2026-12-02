use std::time::Duration;

use futures::StreamExt;
use httpmock::{Method::POST, MockServer};
use nexis_ai::{AIProvider, GenerateRequest, ProviderError, StreamChunk};
use nexis_mcp::{AnthropicProvider, GeminiProvider, OpenAIProvider};

type ProviderFactory = fn(String) -> Box<dyn AIProvider>;

fn request() -> GenerateRequest {
    GenerateRequest {
        prompt: "Say hello".into(),
        model: None,
        max_tokens: None,
        temperature: None,
        metadata: None,
    }
}

async fn chunks(
    make_provider: impl FnOnce(String) -> Box<dyn AIProvider>,
    body: &str,
) -> Vec<Result<StreamChunk, ProviderError>> {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200)
                .header("content-type", "text/event-stream")
                .body(body);
        })
        .await;
    let provider = make_provider(server.base_url());
    let stream = provider.generate_stream(request()).await.unwrap();
    let result = tokio::time::timeout(Duration::from_secs(5), stream.collect())
        .await
        .expect("stream reaches its terminal state");
    mock.assert_async().await;
    result
}

fn openai(base: String) -> Box<dyn AIProvider> {
    Box::new(OpenAIProvider::new("test-key").with_base_url(base))
}

fn anthropic(base: String) -> Box<dyn AIProvider> {
    Box::new(AnthropicProvider::new("test-key").with_base_url(base))
}

fn gemini(base: String) -> Box<dyn AIProvider> {
    Box::new(GeminiProvider::new("test-key").with_base_url(base))
}

#[tokio::test]
async fn first_error_terminates_without_a_done_chunk() {
    let results = [
        chunks(openai, "data: invalid-json\n\ndata: [DONE]\n\n").await,
        chunks(
            anthropic,
            "event: error\ndata: {\"error\":{\"message\":\"overloaded\"}}\n\nevent: message_stop\ndata: {}\n\n",
        )
        .await,
        chunks(gemini, "data: {\"error\":{\"message\":\"overloaded\"}}\n\n").await,
        chunks(
            gemini,
            concat!(
                "data: {\"error\":{}}\n\n",
                "data: {\"candidates\":[{\"content\":{\"parts\":[]},\"finishReason\":\"STOP\"}]}\n\n"
            ),
        )
        .await,
    ];
    let [openai, anthropic, gemini, malformed_gemini] = results.each_ref().map(Vec::as_slice);
    assert!(
        matches!(openai, [Err(ProviderError::Decode(_))])
            && matches!(anthropic, [Err(ProviderError::Message(message))] if message == "overloaded")
            && matches!(gemini, [Err(ProviderError::Message(message))] if message == "overloaded")
            && matches!(malformed_gemini, [Err(ProviderError::Decode(_))]),
        "{results:?}",
    );
}

#[tokio::test]
async fn openai_honors_done_and_provider_error_frames() {
    assert_eq!(
        chunks(
            openai,
            "data: {\"choices\":[{\"delta\":{\"content\":\"last\"},\"finish_reason\":\"stop\"}]}\n\ndata: invalid-json\n\n",
        )
        .await,
        vec![
            Ok(StreamChunk::Delta { text: "last".into() }),
            Ok(StreamChunk::Done),
        ]
    );
    assert_eq!(
        chunks(openai, "data: [DONE]\n\ndata: invalid-json\n\n").await,
        vec![Ok(StreamChunk::Done)]
    );
    assert_eq!(
        chunks(
            openai,
            "data: {\"error\":{\"message\":\"overloaded\"}}\n\ndata: [DONE]\n\n",
        )
        .await,
        vec![Err(ProviderError::Message("overloaded".into()))]
    );
}

#[tokio::test]
async fn eof_without_protocol_completion_is_an_error() {
    let results = [
        chunks(openai, "").await,
        chunks(anthropic, "").await,
        chunks(gemini, "").await,
    ];
    assert!(
        results
            .iter()
            .all(|result| matches!(result.as_slice(), [Err(ProviderError::Transport(_))])),
        "{results:?}",
    );
}

#[tokio::test]
async fn gemini_keeps_all_parts_before_finish_even_in_one_frame() {
    let body = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"},{\"text\":\"lo\"}]},\"finishReason\":\"STOP\"}]}\n\n",
        "data: invalid-json\n\n",
    );
    let expected = vec![
        Ok(StreamChunk::Delta { text: "Hel".into() }),
        Ok(StreamChunk::Delta { text: "lo".into() }),
        Ok(StreamChunk::Done),
    ];
    assert_eq!(chunks(gemini, body).await, expected);
    assert_eq!(
        chunks(
            |base| Box::new(nexis_ai::mcp::GeminiProvider::new("test-key").with_base_url(base)),
            body,
        )
        .await,
        expected
    );
}

#[test]
fn gemini_public_types_allow_distinct_trait_impls() {
    trait ConsumerExtension {
        const ENTRY_POINT: &'static str;
    }

    impl ConsumerExtension for GeminiProvider {
        const ENTRY_POINT: &'static str = "mcp";
    }

    impl ConsumerExtension for nexis_ai::mcp::GeminiProvider {
        const ENTRY_POINT: &'static str = "ai";
    }

    assert_eq!(GeminiProvider::ENTRY_POINT, "mcp");
    assert_eq!(nexis_ai::mcp::GeminiProvider::ENTRY_POINT, "ai");
}

#[tokio::test]
async fn gemini_textless_completion_preserves_generated_prefixes() {
    use std::fmt::Write;

    let providers: [(_, ProviderFactory); 2] = [
        ("nexis-mcp", gemini),
        ("nexis-ai", |base| {
            Box::new(nexis_ai::mcp::GeminiProvider::new("test-key").with_base_url(base))
        }),
    ];
    let terminals = [
        r#"{"finishReason":"STOP"}"#,
        r#"{"content":{},"finishReason":"STOP"}"#,
        r#"{"content":{"parts":[]},"finishReason":"STOP"}"#,
    ];
    let tail = r#"data: {"candidates":[{"content":{"parts":[{"text":"after completion"}]}}]}"#;
    let texts = ["first", "你好🙂", "\"quoted\""];
    for len in 0..=texts.len() {
        let texts = &texts[..len];
        let mut prefix = String::new();
        for frame in texts.chunks(2) {
            let parts: Vec<_> = frame
                .iter()
                .map(|text| serde_json::json!({"text": text}))
                .collect();
            let event = serde_json::json!({"candidates": [{"content": {"parts": parts}}]});
            writeln!(prefix, "data: {event}\n").unwrap();
        }
        let expected: Vec<_> = texts
            .iter()
            .map(|text| {
                Ok(StreamChunk::Delta {
                    text: (*text).into(),
                })
            })
            .chain(std::iter::once(Ok(StreamChunk::Done)))
            .collect();
        for terminal in terminals {
            let body = format!("{prefix}data: {{\"candidates\":[{terminal}]}}\n\n{tail}\n\n");
            for (provider, make_provider) in providers {
                assert_eq!(
                    chunks(make_provider, &body).await,
                    expected,
                    "{provider}: prefix={texts:?}, terminal={terminal}",
                );
            }
        }
    }
}

#[tokio::test]
async fn dropping_a_stream_closes_the_pending_response() {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    let providers: [(_, ProviderFactory); 3] = [
        (
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n",
            openai,
        ),
        (
            "event: content_block_delta\ndata: {\"delta\":{\"text\":\"Hi\"}}\n\n",
            anthropic,
        ),
        (
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi\"}]}}]}\n\n",
            gemini,
        ),
    ];
    for (event, make_provider) in providers {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(socket);
            let mut length = 0;
            let mut line = String::new();
            loop {
                line.clear();
                assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            socket.read_exact(&mut vec![0; length]).await.unwrap();
            socket
                .get_mut()
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{event}"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            let mut byte = [0];
            assert_eq!(socket.read(&mut byte).await.unwrap(), 0);
        });

        let provider = make_provider(base);
        let mut stream = provider.generate_stream(request()).await.unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), stream.next())
                .await
                .unwrap(),
            Some(Ok(StreamChunk::Delta { text: "Hi".into() }))
        );
        drop(stream);
        tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("client stops reading an open SSE response after stream drop")
            .unwrap();
    }
}

#[tokio::test]
async fn streaming_posts_do_not_follow_redirects() {
    let providers: [ProviderFactory; 5] = [
        openai,
        anthropic,
        gemini,
        |base| {
            Box::new(nexis_ai::OpenAIProvider::new(
                "test-key",
                base,
                "gpt-4o-mini",
            ))
        },
        |base| {
            Box::new(nexis_ai::AnthropicProvider::new(
                "test-key",
                base,
                "claude-sonnet-4-5",
            ))
        },
    ];
    let target = MockServer::start_async().await;
    let redirected = target
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).header("content-type", "text/event-stream");
        })
        .await;
    for status in [307, 308] {
        let origin = MockServer::start_async().await;
        let redirect = origin
            .mock_async(|when, then| {
                when.method(POST);
                then.status(status).header("location", target.url("/next"));
            })
            .await;
        for make_provider in providers {
            let provider = make_provider(origin.base_url());
            let stream = provider.generate_stream(request()).await.unwrap();
            let result: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
                .await
                .unwrap();
            assert!(matches!(
                result.as_slice(),
                [Err(ProviderError::Transport(message))]
                    if message.contains(&status.to_string()) && !message.contains("test-key")
            ));
        }
        redirect.assert_calls_async(providers.len()).await;
    }
    redirected.assert_calls_async(0).await;
}

#[tokio::test]
async fn gemini_transport_errors_omit_the_key_in_the_request_url() {
    let invalid_endpoint = gemini("http://localhost.invalid".into())
        .generate_stream(request())
        .await;
    assert!(matches!(
        invalid_endpoint,
        Err(ProviderError::Transport(message))
            if message.contains("must use https://") && !message.contains("test-key")
    ));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let _socket = listener.accept().await.unwrap();
    });

    let mut stream = gemini(base).generate_stream(request()).await.unwrap();
    let result = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .unwrap();
    assert!(matches!(
        result,
        Some(Err(ProviderError::Transport(message))) if !message.contains("test-key")
    ));
    assert!(stream.next().await.is_none());
    server.await.unwrap();
}

#[test]
fn streaming_does_not_reuse_connections_from_a_paused_runtime() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(POST);
        then.status(200)
            .header("content-type", "text/event-stream")
            .body("data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n");
    });
    let runtime = || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    };
    let first = runtime();
    let second = runtime();
    let generate = || async {
        let provider = gemini(server.base_url());
        let stream = provider.generate_stream(request()).await.unwrap();
        tokio::time::timeout(Duration::from_secs(2), stream.collect::<Vec<_>>())
            .await
            .expect("stream completes on the runtime driving this request")
    };
    first.block_on(async {
        assert_eq!(generate().await, vec![Ok(StreamChunk::Done)]);
        tokio::time::sleep(Duration::from_millis(25)).await;
    });
    assert_eq!(second.block_on(generate()), vec![Ok(StreamChunk::Done)]);
    mock.assert_calls(2);
}
