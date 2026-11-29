use super::{Backend, Settings, Url, loopback};
use rig::providers::{
    gemini::GeminiConfig,
    ollama::OllamaConfig,
    openai::{
        OpenAIConfig,
        wire::{Auth, DEEPSEEK, Dialect, OPENAI, OPENROUTER},
    },
};

fn credential_parameter(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['-', '_'], "");
    matches!(name.as_str(), "sig" | "token")
        || [
            "key",
            "secret",
            "auth",
            "password",
            "signature",
            "accesstoken",
            "refreshtoken",
            "sessiontoken",
            "bearertoken",
        ]
        .iter()
        .any(|part| name.contains(part))
}

fn retained_query(url: &Url, keep: impl Fn(&str, &str) -> bool) -> Vec<&str> {
    url.query()
        .unwrap_or_default()
        .split('&')
        .filter(|s| !s.is_empty())
        .zip(url.query_pairs())
        .filter(|(_, (name, value))| keep(name, value))
        .map(|(raw, _)| raw)
        .collect()
}

fn legacy_base(path: &str, backend: Backend) -> &str {
    let path = path.trim_end_matches('/');
    let suffixes: &[&str] = match backend {
        Backend::Ollama => &["/api/chat", "/api/tags", "/v1/chat/completions"],
        Backend::Gemini => {
            if let Some((base, model)) = path.rsplit_once("/v1beta/models/")
                && !model.contains('/')
                && (model.ends_with(":streamGenerateContent")
                    || model.ends_with(":generateContent"))
            {
                return base;
            }
            &[
                "/v1beta/openai/chat/completions",
                "/v1beta/models",
                "/v1beta",
            ]
        }
        Backend::Custom | Backend::OpenAI | Backend::OpenRouter if path.is_empty() => return "/v1",
        _ => &["/chat/completions", "/responses", "/models"],
    };
    suffixes
        .iter()
        .find_map(|s| path.strip_suffix(s))
        .unwrap_or(path)
}

pub(super) fn api_base(settings: &Settings) -> Result<Url, String> {
    if !settings
        .api_key
        .trim()
        .bytes()
        .all(|b| b.is_ascii_graphic())
    {
        return Err("API 密钥含有空格或无效字符。".into());
    }
    let mut url = Url::parse(settings.endpoint.trim()).map_err(|_| "请输入有效的 API 地址。")?;
    if url.host_str().is_none() {
        return Err("API 地址缺少主机名。".into());
    }
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err("API 地址不能包含用户名、密码或片段标识。".into());
    }
    if url
        .query_pairs()
        .any(|(name, _)| credential_parameter(&name) || name.to_ascii_lowercase().contains("token"))
    {
        return Err("请在 API 密钥栏填写凭据，不要放在地址中。".into());
    }
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback(&url)) {
        return Err("远程服务必须使用 HTTPS；只有本机地址可使用 HTTP。".into());
    }
    let base = legacy_base(url.path(), settings.provider).to_owned();
    if settings.provider == Backend::Gemini
        && url
            .path()
            .trim_end_matches('/')
            .ends_with(":streamGenerateContent")
        && base != url.path().trim_end_matches('/')
    {
        let query = retained_query(&url, |name, value| name != "alt" || value != "sse").join("&");
        url.set_query((!query.is_empty()).then_some(&query));
    }
    url.set_path(&base);
    Ok(url)
}

pub(super) fn destination(base: &Url, uri: &http::Uri) -> Result<Url, String> {
    let invalid = "请求地址与所选服务不匹配。";
    let mut url = Url::parse(&uri.to_string()).map_err(|_| invalid)?;
    if url.origin() != base.origin()
        || !url
            .path()
            .strip_prefix(base.path().trim_end_matches('/'))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url
            .query_pairs()
            .any(|(name, _)| credential_parameter(&name))
    {
        return Err(invalid.into());
    }
    if let Some(configured) = base.query() {
        if let Some(generated) = url.query() {
            let mut parts = retained_query(base, |name, _| {
                !url.query_pairs().any(|(sdk, _)| name == sdk)
            });
            parts.push(generated);
            let query = parts.join("&");
            url.set_query(Some(&query));
        } else {
            url.set_query(Some(configured));
        }
    }
    Ok(url)
}

pub(super) fn sdk_base(url: &Url) -> &str {
    let raw = url.as_str();
    raw.split_once('?')
        .map_or(raw, |(base, _)| base)
        .trim_end_matches('/')
}

pub(super) fn openai_dialect(backend: Backend) -> &'static Dialect {
    match backend {
        Backend::OpenRouter => &OPENROUTER,
        Backend::DeepSeek => &DEEPSEEK,
        _ => &OPENAI,
    }
}

pub(super) fn openai_config(backend: Backend, key: &str, base: Option<&str>) -> OpenAIConfig {
    let dialect = openai_dialect(backend);
    OpenAIConfig::with_key(dialect, key.trim())
        .with_auth(Auth::OptionalBearer)
        .with_base_url(base.unwrap_or(dialect.base_url))
}

pub(super) fn ollama_config(key: &str, base: Option<&str>) -> OllamaConfig {
    let config = OllamaConfig::new().with_api_key(key.trim());
    match base {
        Some(url) => config.with_base_url(url),
        None => config,
    }
}

pub(super) fn gemini_config(key: &str, base: Option<&str>) -> GeminiConfig {
    let config = GeminiConfig::new(key.trim());
    match base {
        Some(url) => config.with_base_url(url),
        None => config,
    }
}
