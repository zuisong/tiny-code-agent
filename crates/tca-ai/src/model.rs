use crate::types::Model;

/// Model catalog — mirrors `packages/ai/src/models.ts`
/// Initial catalog only includes OpenAI models; provider hard-coded.
#[derive(Debug, Clone)]
pub struct ModelCatalog {
    models: Vec<Model>,
}

impl ModelCatalog {
    pub fn openai_default() -> Self {
        Self {
            models: vec![
                Model {
                    id: "gpt-4o".into(),
                    name: "GPT-4o".into(),
                    api: "openai".into(),
                    provider: "openai".into(),
                    base_url: "https://api.openai.com/v1".into(),
                    reasoning: false,
                    context_window: 128000,
                    max_tokens: 16384,
                },
                Model {
                    id: "gpt-4o-mini".into(),
                    name: "GPT-4o Mini".into(),
                    api: "openai".into(),
                    provider: "openai".into(),
                    base_url: "https://api.openai.com/v1".into(),
                    reasoning: false,
                    context_window: 128000,
                    max_tokens: 16384,
                },
                Model {
                    id: "o1".into(),
                    name: "o1".into(),
                    api: "openai".into(),
                    provider: "openai".into(),
                    base_url: "https://api.openai.com/v1".into(),
                    reasoning: true,
                    context_window: 200000,
                    max_tokens: 100000,
                },
            ],
        }
    }

    pub fn find(&self, id: &str) -> Option<Model> {
        self.models.iter().find(|m| m.id == id).cloned()
    }

    pub fn all(&self) -> &[Model] {
        &self.models
    }
}

impl Default for ModelCatalog {
    fn default() -> Self {
        Self::openai_default()
    }
}

/// Helper to resolve base_url fallback
pub fn resolve_base_url(model: &Model) -> String {
    if model.base_url.is_empty() {
        "https://api.openai.com/v1".to_string()
    } else {
        model.base_url.clone()
    }
}

// Re-export for discoverability
pub mod model_catalog {
    pub use super::{ModelCatalog, resolve_base_url};
}
