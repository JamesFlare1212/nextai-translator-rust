use super::{
    INCOMPLETE, MALFORMED, Recovery, check_cancel,
    errors::user_message,
    translation::{Output, finish_reply},
};
use rig::{
    completion::CompletionRequest,
    driver::Model,
    error::ProviderError,
    http_client,
    providers::openai::responses_api::{
        streaming::{ResponsesEvent, classify_responses_payload},
        wire::Responses,
    },
    wasm_compat::WasmBoxedFuture,
    wire::WireEvent,
    ws_client::{
        BoxedWebSocketConnection, CloseFrame, ConnectOptions, Frame, WebSocketClientExt,
        WebSocketConnection,
    },
};
use rig_tungstenite::TungsteniteClient;
use std::time::Duration;
use tokio::{
    sync::{mpsc, watch},
    time::timeout,
};

const SEND_TIMEOUT: Duration = Duration::from_secs(15);

fn session_error(error: ProviderError, recovery: &mut Recovery) -> String {
    if let Some(status) = error.provider_response_status() {
        return format!(
            "WebSocket 握手失败（HTTP {}），请检查服务是否支持 Responses WebSocket 及密钥权限。",
            status.as_u16()
        );
    }
    if let ProviderError::Http(http) = &error
        && http.is_transient()
    {
        *recovery = Recovery::Interrupted;
        return INCOMPLETE.into();
    }
    if matches!(error, ProviderError::Stalled(_)) {
        *recovery = Recovery::Interrupted;
    }
    user_message(error, recovery, MALFORMED)
}

#[derive(Clone)]
struct ProgressClient(mpsc::Sender<String>);

impl WebSocketClientExt for ProgressClient {
    async fn connect(
        &self,
        request: http_client::Request<http_client::NoBody>,
        options: ConnectOptions,
    ) -> http_client::Result<BoxedWebSocketConnection> {
        let socket = TungsteniteClient::new().connect(request, options).await?;
        Ok(Box::new(ProgressConnection {
            socket,
            progress: self.0.clone(),
        }))
    }
}

struct ProgressConnection {
    socket: BoxedWebSocketConnection,
    progress: mpsc::Sender<String>,
}

fn visible_delta(frame: &Frame) -> Option<String> {
    let payload = match frame {
        Frame::Text(text) => text,
        Frame::Binary(bytes) => std::str::from_utf8(bytes).ok()?,
        _ => return None,
    };
    match classify_responses_payload(payload) {
        WireEvent::Known(ResponsesEvent::Frame { kind, frame, .. })
            if matches!(
                kind.as_str(),
                "response.output_text.delta" | "response.refusal.delta"
            ) =>
        {
            frame
                .get("delta")?
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        }
        _ => None,
    }
}

impl WebSocketConnection for ProgressConnection {
    fn send(&mut self, frame: Frame) -> WasmBoxedFuture<'_, http_client::Result<()>> {
        Box::pin(async move {
            timeout(SEND_TIMEOUT, self.socket.send(frame))
                .await
                .map_err(http_client::Error::transient)?
        })
    }

    fn recv(&mut self) -> WasmBoxedFuture<'_, http_client::Result<Option<Frame>>> {
        Box::pin(async move {
            let frame = self.socket.recv().await?;
            if let Some(delta) = frame.as_ref().and_then(visible_delta) {
                let _ = self.progress.send(delta).await;
            }
            Ok(frame)
        })
    }

    fn close(&mut self, frame: Option<CloseFrame>) -> WasmBoxedFuture<'_, http_client::Result<()>> {
        self.socket.close(frame)
    }
}

pub(super) async fn translate(
    wire: Responses,
    body: CompletionRequest,
    cancel: &watch::Receiver<bool>,
    mut emit: impl FnMut(Output<'_>) -> Result<(), String>,
    recovery: &mut Recovery,
) -> Result<(), String> {
    check_cancel(cancel)?;
    let (progress, mut deltas) = mpsc::channel(1);
    let mut session = Model::new(wire, ())
        .responses_websocket()
        .connect_timeout(SEND_TIMEOUT)
        .event_timeout(Duration::from_secs(120))
        .connect_with(&ProgressClient(progress))
        .await
        .map_err(|e| session_error(e, recovery))?;
    let complete = async move {
        let reply = session.completion(body).await;
        let _ = timeout(SEND_TIMEOUT, session.close()).await;
        Ok(reply)
    };
    let display = async {
        while let Some(delta) = deltas.recv().await {
            check_cancel(cancel)?;
            emit(Output::Append(&delta))?;
        }
        Ok::<_, String>(())
    };
    let (reply, ()) = tokio::try_join!(complete, display)?;
    check_cancel(cancel)?;
    finish_reply(reply.map_err(|e| session_error(e, recovery))?, emit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ApiMode, CANCELLED, Settings, translate_with_recovery};
    use rig_tungstenite::tokio_tungstenite::tungstenite::{
        Error, Message, accept, accept_hdr,
        handshake::server::{Request, Response},
    };
    use serde_json::json;
    use std::{net::TcpListener, sync::mpsc, thread};

    #[test]
    fn ws_progress_precedes_done_and_handshake_keeps_validated_query() {
        assert_ws_progress(
            "response.output_text.delta",
            json!({"type":"output_text","text":"final"}),
        );
        assert_ws_progress(
            "response.refusal.delta",
            json!({"type":"refusal","refusal":"final"}),
        );
    }

    #[test]
    fn ws_does_not_forward_credentials_on_a_redirect() {
        let from = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = TcpListener::bind("127.0.0.1:0").unwrap();
        let location = format!("ws://{}/elsewhere", to.local_addr().unwrap());
        let settings = Settings {
            endpoint: format!("http://{}", from.local_addr().unwrap()),
            api_mode: ApiMode::ResponsesWs,
            api_key: "private-test-key".into(),
            ..Default::default()
        };
        let server = thread::spawn(move || {
            #[expect(
                clippy::result_large_err,
                reason = "tungstenite fixes the callback error type"
            )]
            let handshake = accept_hdr(from.accept().unwrap().0, |r: &Request, _: Response| {
                assert_eq!(r.headers()["authorization"], "Bearer private-test-key");
                Err(http::Response::builder()
                    .status(307)
                    .header("Location", location)
                    .body(Some("private-test-key".into()))
                    .unwrap())
            });
            assert!(handshake.is_err());
        });
        let result = translate_with_recovery(
            &settings,
            "English",
            "German",
            "A sentence.",
            &watch::channel(false).1,
            |_| panic!("unexpected progress or replay"),
        );
        server.join().unwrap();
        let message = result.unwrap_err();
        assert!(message.contains("307"));
        assert!(!message.contains("private-test-key"));
        to.set_nonblocking(true).unwrap();
        assert_eq!(
            to.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn ws_cancel_drops_the_in_flight_turn_without_waiting_for_done() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let settings = Settings {
            endpoint: format!("http://{}", listener.local_addr().unwrap()),
            api_mode: ApiMode::ResponsesWs,
            ..Default::default()
        };
        let (stop, cancel) = watch::channel(false);
        let server = thread::spawn(move || {
            let socket = listener.accept().unwrap().0;
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut ws = accept(socket).unwrap();
            ws.read().unwrap();
            ws.send(Message::text(
                r#"{"type":"response.output_text.delta","delta":"partial"}"#,
            ))
            .unwrap();
            if let Err(Error::Io(e)) = ws.read() {
                assert!(!matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ));
            }
        });
        let mut text = String::new();
        let result = translate_with_recovery(
            &settings,
            "English",
            "German",
            "A sentence.",
            &cancel,
            |event| {
                let Output::Append(delta) = event else {
                    panic!("unexpected update after cancellation")
                };
                text.push_str(delta);
                stop.send(true).unwrap();
            },
        );
        server.join().unwrap();
        assert_eq!(result.unwrap_err(), CANCELLED);
        assert_eq!(text, "partial");
    }

    fn assert_ws_progress(kind: &'static str, part: serde_json::Value) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let settings = Settings {
            endpoint: format!(
                "http://{}/gateway/v2/responses?region=eu%2Fwest&x=2",
                listener.local_addr().unwrap()
            ),
            api_mode: ApiMode::ResponsesWs,
            ..Default::default()
        };
        let (ack, seen) = mpsc::channel();
        let server = thread::spawn(move || {
            #[expect(
                clippy::result_large_err,
                reason = "tungstenite fixes the callback error type"
            )]
            let mut ws = accept_hdr(
                listener.accept().unwrap().0,
                |r: &Request, response: Response| {
                    assert_eq!(r.uri(), "/gateway/v2/responses?region=eu%2Fwest&x=2");
                    Ok(response)
                },
            )
            .unwrap();
            ws.read().unwrap();
            let delta = json!({"type":kind, "delta":"a�", "output_index":0});
            ws.send(Message::binary(delta.to_string().into_bytes()))
                .unwrap();
            seen.recv_timeout(Duration::from_secs(5)).unwrap();
            let done = json!({"type":"response.done", "response": {"status":"completed", "output":[
                {"type":"message", "content":[part]}
            ]}});
            ws.send(Message::text(done.to_string())).unwrap();
        });
        let mut text = String::new();
        translate_with_recovery(
            &settings,
            "English",
            "German",
            "A sentence.",
            &watch::channel(false).1,
            |event| match event {
                Output::Append(delta) => {
                    assert_eq!(delta, "a�");
                    text.push_str(delta);
                    ack.send(()).unwrap();
                }
                Output::Replace(snapshot) => text = snapshot.into(),
                Output::Retrying => panic!("unexpected replay"),
            },
        )
        .unwrap();
        server.join().unwrap();
        assert_eq!(text, "final");
    }
}
