use super::{
    ApiMode, Backend, Url,
    endpoints::{gemini_config, ollama_config, openai_config, sdk_base},
};
use rig::{
    completion::ReplayTarget,
    providers::{
        gemini::completion::GenerateContent,
        ollama,
        openai::{responses_api::wire::Responses, wire::Chat},
    },
};

pub(super) enum CompletionWire {
    Ollama(ollama::Chat),
    Gemini(GenerateContent),
    Chat(Chat),
    Responses(Responses),
    WebSocket(Responses),
}

impl CompletionWire {
    pub(super) fn new(
        backend: Backend,
        model: &str,
        mode: ApiMode,
        key: &str,
        endpoint: Option<&Url>,
    ) -> Self {
        let model = model.trim();
        let base = endpoint.map(sdk_base);
        match backend {
            Backend::Ollama => Self::Ollama(ollama::Chat::new(ollama_config(key, base), model)),
            Backend::Gemini => Self::Gemini(GenerateContent::new(
                gemini_config(key, base),
                model.strip_prefix("models/").unwrap_or(model),
            )),
            _ => {
                let base = if mode == ApiMode::ResponsesWs {
                    endpoint.map(Url::as_str)
                } else {
                    base
                };
                let config = openai_config(backend, key, base);
                match mode {
                    ApiMode::ChatCompletions => Self::Chat(config.chat(model)),
                    ApiMode::Responses => Self::Responses(Responses::new(config, model)),
                    ApiMode::ResponsesWs => Self::WebSocket(Responses::new(config, model)),
                }
            }
        }
    }

    pub(super) fn target(&self) -> &dyn ReplayTarget {
        match self {
            Self::Ollama(w) => w,
            Self::Gemini(w) => w,
            Self::Chat(w) => w,
            Self::Responses(w) | Self::WebSocket(w) => w,
        }
    }
}
