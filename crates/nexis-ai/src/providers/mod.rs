//! AI Provider implementations
//!
//! This module contains concrete implementations of the AIProvider trait
//! for various AI services (OpenAI, Anthropic, Gemini, etc.)

pub mod anthropic;
pub mod openai;
mod sse;

pub(crate) use sse::build_stream_client;
#[doc(hidden)]
pub use sse::spawn_stream;

pub use anthropic::AnthropicProvider;
pub use openai::OpenAIProvider;

#[cfg(test)]
async fn assert_hello_stream(provider: &impl crate::AIProvider) {
    use crate::{GenerateRequest, StreamChunk};
    use futures::TryStreamExt;

    let req = GenerateRequest {
        prompt: "Hi".to_string(),
        model: None,
        max_tokens: None,
        temperature: None,
        metadata: None,
    };
    let stream = provider.generate_stream(req).await.unwrap();
    let chunks = stream.try_collect::<Vec<_>>().await.unwrap();

    assert_eq!(
        chunks,
        [
            StreamChunk::Delta {
                text: "Hello".to_string()
            },
            StreamChunk::Delta {
                text: "!".to_string()
            },
            StreamChunk::Done,
        ]
    );
}
