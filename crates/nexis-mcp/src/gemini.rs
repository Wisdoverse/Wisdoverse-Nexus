use async_trait::async_trait;
use nexis_ai::{AIProvider, GenerateRequest, GenerateResponse, ProviderError, ProviderStream};

/// Gemini provider exposed by the MCP integration.
#[derive(Debug, Clone)]
pub struct GeminiProvider(nexis_ai::mcp::GeminiProvider);

impl GeminiProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self(nexis_ai::mcp::GeminiProvider::new(api_key))
    }

    pub fn with_base_url(self, base_url: impl Into<String>) -> Self {
        Self(self.0.with_base_url(base_url))
    }
}

#[async_trait]
impl AIProvider for GeminiProvider {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    async fn generate(&self, req: GenerateRequest) -> Result<GenerateResponse, ProviderError> {
        self.0.generate(req).await
    }

    async fn generate_stream(&self, req: GenerateRequest) -> Result<ProviderStream, ProviderError> {
        self.0.generate_stream(req).await
    }
}
