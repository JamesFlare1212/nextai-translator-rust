use super::{
    Backend, Recovery, Settings, Url, gemini_config, model_spec, ollama_config, openai_config,
    rig_http::Transport,
};
use rig::model::ModelInfo;
use std::collections::HashSet;

const INVALID: &str = "服务返回的模型列表格式无效。";

fn specialized(kind: Option<&str>) -> bool {
    matches!(
        kind.map(str::to_ascii_lowercase).as_deref(),
        Some(
            "embedding"
                | "image"
                | "video"
                | "audio"
                | "speech"
                | "transcription"
                | "realtime"
                | "rerank"
                | "moderation"
        )
    )
}

fn translation_candidate(model: &ModelInfo, backend: Backend) -> bool {
    let id = model.id.trim();
    !id.is_empty()
        && !model.id.chars().any(char::is_control)
        && !id
            .rsplit('/')
            .next()
            .unwrap_or(id)
            .to_ascii_lowercase()
            .starts_with("gpt-image-")
        && !specialized(model.r#type.as_deref())
        && model_spec(backend, id).is_none_or(|spec| {
            !specialized(spec.details.kind.as_deref())
                && spec.input.text
                && spec
                    .details
                    .output
                    .as_ref()
                    .is_none_or(|output| output.text)
        })
}

pub(super) async fn list(
    settings: &Settings,
    url: &Url,
    recovery: &mut Recovery,
) -> Result<Vec<String>, String> {
    let http = Transport::new(url.clone(), settings)?;
    let base = Some(super::endpoints::sdk_base(url));
    let fetch = async {
        let result = match settings.provider {
            Backend::Ollama => {
                ollama_config(&settings.api_key, base)
                    .connect(http)
                    .list_models()
                    .await
            }
            Backend::Gemini => {
                gemini_config(&settings.api_key, base)
                    .connect(http)
                    .list_models()
                    .await
            }
            _ => {
                openai_config(settings.provider, &settings.api_key, base)
                    .connect(http)
                    .list_models()
                    .await
            }
        };
        result.map_err(|err| super::errors::user_message(err, recovery, INVALID))
    };
    let models = tokio::time::timeout(std::time::Duration::from_secs(20), fetch)
        .await
        .map_err(|_| "模型列表请求超时。")??;
    let mut seen = HashSet::new();
    Ok(models
        .into_iter()
        .filter(|model| translation_candidate(model, settings.provider))
        .map(|m| m.id.trim().to_owned())
        .filter(|id| seen.insert(id.clone()))
        .collect())
}
