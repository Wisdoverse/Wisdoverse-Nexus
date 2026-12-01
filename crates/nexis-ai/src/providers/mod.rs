//! AI Provider implementations
//!
//! This module contains concrete implementations of the AIProvider trait
//! for various AI services (OpenAI, Anthropic, Gemini, etc.)

pub mod anthropic;
pub mod openai;
mod sse;

pub(crate) use sse::build_stream_client;

pub use anthropic::AnthropicProvider;
pub use openai::OpenAIProvider;
