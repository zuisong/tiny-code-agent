use anyhow::Result;

/// Credential store — mirrors `packages/ai/src/auth/*`
pub trait CredentialStore: Send + Sync {
    fn get_api_key(&self, provider: &str) -> Result<Option<String>>;
}

/// Env-based credential store — reads `OPENAI_API_KEY` etc.
pub struct EnvApiKey;

impl CredentialStore for EnvApiKey {
    fn get_api_key(&self, provider: &str) -> Result<Option<String>> {
        let var = match provider {
            "openai" => "OPENAI_API_KEY",
            _ => return Ok(None),
        };
        Ok(std::env::var(var).ok())
    }
}

/// Helper to get key for a model provider
pub fn get_api_key_for_provider(provider: &str) -> Option<String> {
    let store = EnvApiKey;
    store.get_api_key(provider).ok().flatten()
}
