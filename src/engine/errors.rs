use super::{INCOMPLETE, PROVIDER_ERROR, Recovery};
use rig::{error::ProviderError, http_client::Error};
use std::{error::Error as StdError, fmt};

#[derive(Debug)]
struct SafeMessage(String);

impl fmt::Display for SafeMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl StdError for SafeMessage {}

pub(super) fn failure(message: impl Into<String>, recovery: Recovery) -> Error {
    let message = SafeMessage(message.into());
    match recovery {
        Recovery::None => Error::permanent(message),
        Recovery::Interrupted => Error::transient(message),
    }
}

pub(super) fn rejected(message: impl Into<String>) -> Error {
    failure(message, Recovery::None)
}

pub(super) fn user_message(
    error: ProviderError,
    recovery: &mut Recovery,
    fallback: &str,
) -> String {
    if let ProviderError::Http(http) = &error
        && let Some(message) = http.source().and_then(|e| e.downcast_ref::<SafeMessage>())
    {
        if http.is_transient() {
            *recovery = Recovery::Interrupted;
        }
        return message.0.clone();
    }
    match error {
        ProviderError::Truncated => INCOMPLETE,
        ProviderError::Stalled(_) => "译文流长时间没有响应。",
        ProviderError::UnsupportedOption(_) => "当前模型不支持所选的请求选项。",
        ProviderError::Request(_) => "无法构建翻译请求，请检查模型和协议。",
        ProviderError::ProviderResponse(_)
        | ProviderError::InvalidAuthentication(_)
        | ProviderError::Provider(_) => PROVIDER_ERROR,
        _ => fallback,
    }
    .into()
}
