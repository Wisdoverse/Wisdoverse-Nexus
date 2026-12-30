use std::time::Duration;

use futures::StreamExt;
use httpmock::{Method::POST, MockServer, When};
use nexis_ai::{AIProvider, GenerateRequest, GenerateResponse, ProviderError, StreamChunk};
use nexis_mcp::{AnthropicProvider, GeminiProvider, OpenAIProvider};
use serde_json::{json, Value};

type ProviderFactory = fn(String) -> Box<dyn AIProvider>;

const GEMINI_PROVIDERS: [(&str, ProviderFactory); 2] = [
    ("nexis-mcp", gemini),
    ("nexis-ai", |base| {
        Box::new(nexis_ai::mcp::GeminiProvider::new("test-key").with_base_url(base))
    }),
];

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
            when.method(POST).header("accept", "text/event-stream");
            then.status(200)
                .header("content-type", "text/event-stream")
                .body(body);
        })
        .await;
    let provider = make_provider(server.base_url());
    let result = collect_chunks(provider.as_ref(), request()).await;
    mock.assert_async().await;
    result
}

async fn collect_chunks(
    provider: &dyn AIProvider,
    input: GenerateRequest,
) -> Vec<Result<StreamChunk, ProviderError>> {
    let stream = provider.generate_stream(input).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), stream.collect())
        .await
        .expect("stream reaches its terminal state")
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

fn ai_openai(base: String) -> Box<dyn AIProvider> {
    Box::new(nexis_ai::OpenAIProvider::new(
        "test-key",
        base,
        "gpt-4o-mini",
    ))
}

fn ai_anthropic(base: String) -> Box<dyn AIProvider> {
    Box::new(nexis_ai::AnthropicProvider::new(
        "test-key",
        base,
        "claude-sonnet-4-5",
    ))
}

struct CompletionCase {
    provider: ProviderFactory,
    path: &'static str,
    headers: &'static [(&'static str, &'static str)],
    request: Value,
    response: Value,
    finish_reason: &'static str,
    sse: &'static str,
}

impl CompletionCase {
    fn expect_request(&self, when: When, stream: bool) {
        let mut body = self.request.clone();
        body["stream"] = json!(stream);
        if stream {
            body["model"] = json!("synthetic-model");
            body["max_tokens"] = json!(32);
            body["temperature"] = json!(0.25);
        }
        let mut when = when.method(POST).path(self.path).json_body(body);
        for &(name, value) in self.headers {
            when = when.header(name, value);
        }
    }
}

fn completion_cases() -> [CompletionCase; 2] {
    [
        CompletionCase {
            provider: openai,
            path: "/v1/chat/completions",
            headers: &[("authorization", "Bearer test-key")],
            request: json!({
                "model": "gpt-4o-mini",
                "messages": [{"role": "user", "content": "Say hello"}]
            }),
            response: json!({
                "model": "provider-model",
                "choices": [
                    {"message": {"content": "Hello"}, "finish_reason": "stop"},
                    {"message": {"content": "ignored"}}
                ]
            }),
            finish_reason: "stop",
            sse: concat!(
                ": keep-alive\r\n\r\n",
                "id: fixture-1\r\nretry: 10000\r\n\r\n",
                "data: {\"choices\":[\r\n",
                "data: {\"delta\":{\"content\":\"Hel\"}}]}\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\r\n\r\n"
            ),
        },
        CompletionCase {
            provider: anthropic,
            path: "/v1/messages",
            headers: &[
                ("x-api-key", "test-key"),
                ("anthropic-version", "2023-06-01"),
            ],
            request: json!({
                "model": "claude-3-5-haiku-latest",
                "max_tokens": 1024,
                "messages": [
                    {"role": "user", "content": [{"type": "text", "text": "Say hello"}]}
                ]
            }),
            response: json!({
                "model": "provider-model", "stop_reason": "end_turn",
                "content": [{"text": "Hel"}, {}, {"text": "lo"}]
            }),
            finish_reason: "end_turn",
            sse: concat!(
                "event: content_block_delta\r\n",
                "data: {\"delta\":\r\n",
                "data: {\"text\":\"Hel\"}}\r\n\r\n",
                "event: content_block_delta\ndata: {\"delta\":{\"text\":\"lo\"}}\n\n",
                "event: message_stop\ndata: {}\n\n"
            ),
        },
    ]
}

#[tokio::test]
async fn completions_preserve_request_fields_and_ordered_stream_results() {
    for case in completion_cases() {
        let server = MockServer::start_async().await;
        let completion = server
            .mock_async(|when, then| {
                case.expect_request(when, false);
                then.status(200).json_body(case.response.clone());
            })
            .await;
        let stream = server
            .mock_async(|when, then| {
                case.expect_request(when.header("accept", "text/event-stream"), true);
                then.status(200)
                    .header("content-type", "text/event-stream; charset=utf-8")
                    .body(case.sse);
            })
            .await;
        let provider = (case.provider)(server.base_url());

        assert_eq!(
            provider.generate(request()).await.unwrap(),
            GenerateResponse {
                content: "Hello".into(),
                model: Some("provider-model".into()),
                finish_reason: Some(case.finish_reason.into()),
            },
            "{}",
            provider.name()
        );
        assert_eq!(
            collect_chunks(
                provider.as_ref(),
                GenerateRequest {
                    model: Some("synthetic-model".into()),
                    max_tokens: Some(32),
                    temperature: Some(0.25),
                    ..request()
                }
            )
            .await,
            [
                Ok(StreamChunk::Delta { text: "Hel".into() }),
                Ok(StreamChunk::Delta { text: "lo".into() }),
                Ok(StreamChunk::Done),
            ],
            "{}",
            provider.name()
        );
        completion.assert_async().await;
        stream.assert_async().await;
    }
}

#[tokio::test]
async fn completion_errors_preserve_status_and_body() {
    let failures = [
        (
            400,
            r#"{"type":"error","error":{"message":"invalid request"}}"#,
            "invalid request",
        ),
        (
            429,
            r#"{"error":{"message":"rate limited","type":"rate_limit_error"}}"#,
            "rate limited",
        ),
        (502, "upstream unavailable\n", "upstream unavailable\n"),
        (
            503,
            r#"{"error":{"message":42}}"#,
            r#"{"error":{"message":42}}"#,
        ),
    ];
    for case in completion_cases() {
        let server = MockServer::start_async().await;
        let provider = (case.provider)(server.base_url());
        for (status, body, expected) in failures {
            let mock = server
                .mock_async(|when, then| {
                    case.expect_request(when, false);
                    then.status(status).body(body);
                })
                .await;
            assert_eq!(
                provider.generate(request()).await,
                Err(ProviderError::HttpStatus {
                    status,
                    body: expected.into(),
                }),
                "{}",
                provider.name()
            );
            mock.assert_async().await;
            mock.delete_async().await;
        }
        let malformed = server
            .mock_async(|when, then| {
                case.expect_request(when, false);
                then.status(200).body("invalid JSON");
            })
            .await;
        assert!(matches!(
            provider.generate(request()).await,
            Err(ProviderError::Decode(_))
        ));
        malformed.assert_async().await;
        assert!(matches!(
            (case.provider)("invalid-url".into())
                .generate(request())
                .await,
            Err(ProviderError::Transport(_))
        ));
    }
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
async fn anthropic_preserves_malformed_error_diagnostics() {
    for (body, expected) in [
        ("null", "expected struct AnthropicErrorEnvelope"),
        (r#"{"error":null}"#, "expected struct AnthropicErrorDetail"),
        (
            "[]",
            "expected struct AnthropicErrorEnvelope with 1 element",
        ),
        (
            r#"{"error":[]}"#,
            "expected struct AnthropicErrorDetail with 1 element",
        ),
    ] {
        let sse = format!("event: error\ndata: {body}\n\nevent: message_stop\ndata: {{}}\n\n");
        let result = chunks(anthropic, &sse).await;
        assert!(
            matches!(
                result.as_slice(),
                [Err(ProviderError::Decode(message))] if message.contains(expected)
            ),
            "{result:?}"
        );
    }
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
async fn streams_preserve_text_until_the_first_terminal_event() {
    let cases = [
        (
            "OpenAI",
            [
                ("nexis-mcp", openai as ProviderFactory),
                ("nexis-ai", ai_openai),
            ],
            concat!(
                r#"data: {"id":"a","object":"chat.completion.chunk","created":0,"model":"test","#,
                r#""choices":[{"index":0,"delta":{"content":"$text"}}]}"#,
            ),
            "data: [DONE]",
        ),
        (
            "Anthropic",
            [
                ("nexis-mcp", anthropic as ProviderFactory),
                ("nexis-ai", ai_anthropic),
            ],
            concat!(
                "event: content_block_delta\n",
                r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"$text"}}"#,
            ),
            "event: message_stop\ndata: {\"type\":\"message_stop\"}",
        ),
        (
            "Gemini",
            GEMINI_PROVIDERS,
            r#"data: {"candidates":[{"content":{"parts":[{"text":"$text"}]}}]}"#,
            r#"data: {"candidates":[{"finishReason":"STOP"}]}"#,
        ),
    ];
    let error = "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"overloaded\"}}";
    let texts = ["é", "界", "🙂"];
    for (family, providers, delta, done) in cases {
        let frames = [delta, ": keep-alive", done, error];
        let histories = std::iter::once(Vec::new())
            .chain((0..4_usize.pow(3)).map(|n| vec![n / 16, n / 4 % 4, n % 4]));
        for history in histories {
            let body: String = history
                .iter()
                .zip(texts)
                .map(|(&event, text)| frames[event].replace("$text", text) + "\n\n")
                .collect();
            let terminal = match history.iter().find(|&&event| event >= 2) {
                Some(2) => Ok(StreamChunk::Done),
                Some(3) => Err(ProviderError::Message("overloaded".into())),
                None => Err(ProviderError::Transport("Stream ended".into())),
                _ => unreachable!(),
            };
            let expected: Vec<_> = history
                .iter()
                .zip(texts)
                .take_while(|(&event, _)| event < 2)
                .filter(|(&event, _)| event == 0)
                .map(|(_, text)| Ok(StreamChunk::Delta { text: text.into() }))
                .chain(std::iter::once(terminal))
                .collect();
            for (name, make) in providers {
                assert_eq!(
                    chunks(make, &body).await,
                    expected,
                    "{name} {family} {history:?}"
                );
            }
        }
    }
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
    for (name, make_provider) in GEMINI_PROVIDERS {
        assert_eq!(chunks(make_provider, body).await, expected, "{name}");
    }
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
async fn gemini_completions_preserve_model_and_candidates() {
    let multipart = json!([{"text": "Hel"}, {"text": "lo"}]);
    let candidates = json!([{"content": {"parts": multipart}, "finishReason": "STOP"}]);
    let cases = [
        (json!({"candidates": candidates}), Some("Hello")),
        (json!({}), None),
        (json!({"candidates": []}), None),
    ];
    let prompt = json!({"role": "user", "parts": [{"text": "Say hello"}]});
    let models = [
        (None, "gemini-1.5-flash"),
        (Some("test-model"), "test-model"),
    ];
    let missing = ProviderError::Decode("missing candidate in response".into());
    let server = MockServer::start_async().await;
    for (input_model, model) in models {
        for (body, content) in &cases {
            let mock = server
                .mock_async(|when, then| {
                    when.method(POST)
                        .path(format!("/v1beta/models/{model}:generateContent"))
                        .query_param("key", "test-key")
                        .json_body(json!({"contents": [prompt], "generationConfig": {}}));
                    then.status(200).json_body(body.clone());
                })
                .await;
            let expected = content
                .map(|content| GenerateResponse {
                    content: content.into(),
                    model: Some(model.into()),
                    finish_reason: Some("STOP".into()),
                })
                .ok_or_else(|| missing.clone());
            for (name, make_provider) in GEMINI_PROVIDERS {
                let mut input = request();
                input.model = input_model.map(str::to_owned);
                let result = make_provider(server.base_url()).generate(input).await;
                assert_eq!(result, expected, "{name}: model={model}, body={body}");
            }
            mock.assert_calls_async(GEMINI_PROVIDERS.len()).await;
            mock.delete_async().await;
        }
    }
}

#[tokio::test]
async fn gemini_textless_completion_preserves_generated_prefixes() {
    use std::fmt::Write;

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
            for (provider, make_provider) in GEMINI_PROVIDERS {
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
    let providers: [ProviderFactory; 5] = [openai, anthropic, gemini, ai_openai, ai_anthropic];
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
