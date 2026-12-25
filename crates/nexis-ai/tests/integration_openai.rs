use futures::StreamExt;
use nexis_ai::{AIProvider, GenerateRequest, OpenAIProvider, StreamChunk};

#[tokio::test]
#[ignore = "requires an approved OPENAI_API_KEY and calls the OpenAI API"]
async fn openai_generate_real_api() {
    let provider = OpenAIProvider::from_env();
    let model = provider.default_model.clone();
    let request = GenerateRequest {
        prompt: "Say 'Hello, Wisdoverse Nexus!' and nothing else.".into(),
        model: Some(model.clone()),
        max_tokens: Some(50),
        temperature: Some(0.0),
        metadata: None,
    };

    let response = provider.generate(request).await.unwrap();

    assert!(response.content.contains("Hello"));
    let reported = response.model.as_deref().expect("response model");
    assert!(
        reported == model
            || reported
                .strip_prefix(model.as_str())
                .is_some_and(|suffix| suffix.starts_with('-')),
        "expected the configured model or one of its snapshots, got {reported}"
    );
}

#[tokio::test]
#[ignore = "requires an approved OPENAI_API_KEY and calls the OpenAI API"]
async fn openai_stream_real_api() {
    let provider = OpenAIProvider::from_env();
    let request = GenerateRequest {
        prompt: "Count from 1 to 5, one number per line.".into(),
        model: Some(provider.default_model.clone()),
        max_tokens: Some(50),
        temperature: Some(0.0),
        metadata: None,
    };

    let mut stream = provider.generate_stream(request).await.unwrap();
    let mut text = String::new();
    while let StreamChunk::Delta { text: delta } = stream
        .next()
        .await
        .expect("stream must end with Done")
        .unwrap()
    {
        text.push_str(&delta);
    }
    assert!(text.contains('1'));
    assert!(text.contains('5'));
}
