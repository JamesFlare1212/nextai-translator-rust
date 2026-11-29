pub(super) use super::StreamUpdate as Output;
use super::{
    EMPTY, FILTERED, INCOMPLETE, MALFORMED, Recovery, Settings, TRUNCATED, check_cancel,
    completion::CompletionWire, errors::user_message, rig_http::Transport, websocket,
};
use futures_util::StreamExt;
use reqwest::Url;
use rig::{
    Model,
    completion::{CompletionRequest, CompletionResponse, FinishReason},
    streaming::{CompletionStream, Item, StreamEvent},
};
use tokio::sync::watch;

async fn consume(
    mut stream: CompletionStream,
    recovery: &mut Recovery,
    cancel: &watch::Receiver<bool>,
    mut emit: impl FnMut(Output<'_>) -> Result<(), String>,
) -> Result<(), String> {
    while let Some(item) = stream.next().await {
        check_cancel(cancel)?;
        if let Item::Event(StreamEvent::Text { text, .. }) =
            item.map_err(|e| user_message(e, recovery, MALFORMED))?
        {
            emit(Output::Append(&text))?;
        }
    }
    let reply = stream
        .finish()
        .await
        .map_err(|e| user_message(e, recovery, MALFORMED))?;
    finish_reply(reply, emit)
}

pub(super) fn finish_reply(
    reply: CompletionResponse,
    mut emit: impl FnMut(Output<'_>) -> Result<(), String>,
) -> Result<(), String> {
    match reply.finish_reason() {
        Some(FinishReason::Stop) if reply.error.is_none() => {
            let text = reply.text();
            if text.is_empty() {
                return Err(EMPTY.into());
            }
            emit(Output::Replace(&text))
        }
        Some(FinishReason::Length) => Err(TRUNCATED.into()),
        Some(FinishReason::ContentFilter) => Err(FILTERED.into()),
        Some(_) => Err("模型在译文完成前停止输出。".into()),
        None => Err(INCOMPLETE.into()),
    }
}

pub(super) async fn translate(
    settings: &Settings,
    url: Url,
    prompt: String,
    text: &str,
    cancel: &watch::Receiver<bool>,
    emit: impl FnMut(Output<'_>) -> Result<(), String>,
    recovery: &mut Recovery,
) -> Result<(), String> {
    check_cancel(cancel)?;
    let wire = CompletionWire::new(
        settings.provider,
        &settings.model,
        settings.api_mode,
        &settings.api_key,
        Some(&url),
    );
    let request = super::reasoning::apply(
        settings,
        wire.target(),
        CompletionRequest::new(text).preamble(prompt),
    );
    let stream = match wire {
        CompletionWire::WebSocket(w) => {
            return websocket::translate(w, request, cancel, emit, recovery).await;
        }
        CompletionWire::Ollama(w) => Model::new(w, Transport::new(url, settings)?).stream(request),
        CompletionWire::Gemini(w) => Model::new(w, Transport::new(url, settings)?).stream(request),
        CompletionWire::Chat(w) => Model::new(w, Transport::new(url, settings)?).stream(request),
        CompletionWire::Responses(w) => {
            Model::new(w, Transport::new(url, settings)?).stream(request)
        }
    }
    .map_err(|e| user_message(e, recovery, MALFORMED))?;
    consume(stream, recovery, cancel, emit).await
}
