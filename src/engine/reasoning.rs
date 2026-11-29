use super::{ApiMode, Backend, Settings, completion::CompletionWire, endpoints::openai_dialect};
use rig::{
    catalog::{Catalog, ModelSpec, ReasoningChoice},
    completion::{CompletionRequest, Reasoning, ReplayTarget, options},
    providers::{gemini, ollama, registry::ProviderId},
};

pub(crate) fn model_spec(backend: Backend, model: &str) -> Option<&'static ModelSpec> {
    let model = model.trim();
    let vendor = match backend {
        Backend::Gemini => gemini::PROVIDER_NAME,
        Backend::Ollama => ollama::PROVIDER_NAME,
        _ => openai_dialect(backend).name,
    };
    let provider = ProviderId::catalog(vendor)?;
    let find = |id: &str| Catalog::builtin().get(provider, id).map(|row| row.spec);
    find(model).or_else(|| match backend {
        Backend::Gemini => find(model.strip_prefix("models/")?),
        Backend::Ollama => find(model.strip_suffix(":latest")?),
        Backend::Custom | Backend::OpenAI => {
            let (prefix, id) = model.split_once('/').unwrap_or_else(|| {
                (
                    if model.starts_with("deepseek-") {
                        "deepseek"
                    } else {
                        vendor
                    },
                    model,
                )
            });
            Catalog::builtin()
                .get(ProviderId::catalog(prefix)?, id)
                .map(|row| row.spec)
        }
        _ => None,
    })
}

fn checked_choices(target: &dyn ReplayTarget, spec: &ModelSpec) -> Vec<ReasoningChoice> {
    spec.reasoning
        .choices()
        .into_iter()
        .filter(|choice| {
            choice.reasoning.is_some_and(|r| {
                r != (Reasoning::Budget { tokens: 0 })
                    && options::check(target, &mut CompletionRequest::new("").reasoning(r)).is_ok()
            })
        })
        .collect()
}

pub(crate) fn reasoning_choices(
    backend: Backend,
    model: &str,
    mode: ApiMode,
) -> Vec<ReasoningChoice> {
    let Some(spec) = model_spec(backend, model) else {
        return Vec::new();
    };
    let wire = CompletionWire::new(backend, model, mode, "", None);
    let mut choices = checked_choices(wire.target(), spec);
    choices.retain(|c| c.reasoning != Some(Reasoning::Off));
    choices
}

pub(crate) fn selected_effort(
    backend: Backend,
    model: &str,
    choices: &[ReasoningChoice],
    saved: Option<Reasoning>,
) -> Option<usize> {
    let choices = choices
        .iter()
        .enumerate()
        .filter(|(_, c)| c.reasoning.is_some() && c.reasoning != Some(Reasoning::Off));
    choices
        .clone()
        .find(|(_, c)| c.reasoning == saved)
        .or_else(|| {
            let level = model_spec(backend, model)?.reasoning.default_effort()?;
            choices.clone().find(|(_, c)| c.name == level.as_str())
        })
        .or_else(|| choices.into_iter().next())
        .map(|(i, _)| i)
}

pub(super) fn apply(
    settings: &Settings,
    target: &dyn ReplayTarget,
    request: CompletionRequest,
) -> CompletionRequest {
    let Some(spec) = model_spec(settings.provider, &settings.model) else {
        return request;
    };
    let choices = checked_choices(target, spec);
    let mut supported = choices.iter().filter_map(|c| c.reasoning);
    let setting = if !settings.reasoning {
        supported.find(|r| *r == Reasoning::Off)
    } else {
        selected_effort(
            settings.provider,
            &settings.model,
            &choices,
            settings.effort,
        )
        .and_then(|i| choices[i].reasoning)
    };
    match setting {
        Some(r) => request.reasoning(r),
        None => request,
    }
}
