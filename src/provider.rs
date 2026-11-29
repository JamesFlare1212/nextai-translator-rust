use rig::providers::openai::wire::{DEEPSEEK, OPENAI, OPENROUTER};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    OpenAI,
    OpenRouter,
    DeepSeek,
    Ollama,
    Gemini,
    #[default]
    Custom,
}

impl Backend {
    pub fn name(self) -> &'static str {
        PROVIDERS
            .iter()
            .find(|p| p.backend == self)
            .map_or(CUSTOM, |p| p.name)
    }

    pub fn native_only(self) -> bool {
        matches!(self, Self::Ollama | Self::Gemini)
    }
}

pub struct Provider {
    pub backend: Backend,
    pub name: &'static str,
    pub endpoint: &'static str,
    pub model: &'static str,
    old_endpoint: &'static str,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        backend: Backend::OpenAI,
        name: "OpenAI",
        endpoint: OPENAI.base_url,
        model: "gpt-4o-mini",
        old_endpoint: "https://api.openai.com/v1/chat/completions",
    },
    Provider {
        backend: Backend::OpenRouter,
        name: "OpenRouter",
        endpoint: OPENROUTER.base_url,
        model: "openai/gpt-6-luna",
        old_endpoint: "https://openrouter.ai/api/v1/chat/completions",
    },
    Provider {
        backend: Backend::Ollama,
        name: "Ollama（本地模型）",
        endpoint: "http://127.0.0.1:11434",
        model: "mistral",
        old_endpoint: "http://127.0.0.1:11434/v1/chat/completions",
    },
    Provider {
        backend: Backend::DeepSeek,
        name: "DeepSeek",
        endpoint: DEEPSEEK.base_url,
        model: "deepseek-chat",
        old_endpoint: "https://api.deepseek.com/chat/completions",
    },
    Provider {
        backend: Backend::Gemini,
        name: "Gemini",
        endpoint: "https://generativelanguage.googleapis.com/v1beta",
        model: "gemini-2.5-flash",
        old_endpoint: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
    },
];

pub const CUSTOM: &str = "自定义（OpenAI 兼容）";

pub fn migrate(profile: &str, endpoint: &mut String) -> Backend {
    let url = endpoint.trim().trim_end_matches('/');
    let preset = PROVIDERS.iter().find(|p| {
        (profile.is_empty() || p.name == profile) && (p.endpoint == url || p.old_endpoint == url)
    });
    if let Some(p) = preset {
        *endpoint = p.endpoint.into();
        p.backend
    } else {
        Backend::Custom
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Settings, validate};

    #[test]
    fn all_presets_have_valid_translation_endpoints() {
        for p in PROVIDERS {
            let s = Settings {
                provider: p.backend,
                endpoint: p.endpoint.into(),
                model: p.model.into(),
                ..Settings::default()
            };
            assert!(validate(&s).is_ok());
            assert_eq!(s.provider.name(), p.name);
            let mut legacy = p.old_endpoint.to_owned();
            assert_eq!(migrate(p.name, &mut legacy), p.backend);
            assert_eq!(legacy, p.endpoint);
        }
    }
}
