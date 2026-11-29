use super::*;
use mockito::{Matcher, Server};
use serde_json::{Value, json};

fn settings(server: &Server, provider: Backend) -> Settings {
    Settings {
        provider,
        endpoint: format!("{}/proxy", server.url()),
        model: "test-model".into(),
        api_key: "test-key".into(),
        ..Default::default()
    }
}

fn run(settings: &Settings) -> Result<String, String> {
    let mut text = String::new();
    translate_once(
        settings,
        "English",
        "Chinese",
        "hello world",
        &watch::channel(false).1,
        |update| match update {
            StreamUpdate::Append(s) => text.push_str(s),
            StreamUpdate::Replace(s) => text = s.to_owned(),
            StreamUpdate::Retrying => panic!("single request retried"),
        },
    )?;
    Ok(text)
}

#[test]
fn routed_chat_providers_preserve_model_id_and_api_base() {
    for (backend, model) in [
        (Backend::OpenRouter, "openai/gpt-6-luna"),
        (Backend::DeepSeek, "deepseek-chat"),
    ] {
        let mut server = Server::new();
        let mut settings = settings(&server, backend);
        settings.model = model.into();
        settings.endpoint += "/chat/completions?version=1";
        let catalog = server
            .mock("GET", "/proxy/models?version=1")
            .match_header("authorization", "Bearer test-key")
            .with_body(json!({"data":[{"id":model}]}).to_string())
            .create();
        assert_eq!(list_models(&settings).unwrap(), [model]);
        catalog.assert();
        let chat = server.mock("POST", "/proxy/chat/completions?version=1").match_header("authorization", "Bearer test-key")
            .match_body(Matcher::PartialJson(json!({"model":model,"stream":true})))
            .with_header("content-type", "text/event-stream")
            .with_body(format!("data: {}\n\ndata: [DONE]\n\n", json!({"id":"cmpl-1","object":"chat.completion.chunk","model":model,"created":1,"choices":[{"index":0,"delta":{"content":"译文"},"finish_reason":"stop"}]})))
            .create();
        assert_eq!(run(&settings).unwrap(), "译文");
        chat.assert();
    }
}

#[test]
fn ollama_uses_native_tags_and_ndjson_chat_without_openai_fallback() {
    let mut server = Server::new();
    let settings = settings(&server, Backend::Ollama);
    let tags = server
        .mock("GET", "/proxy/api/tags")
        .match_header("authorization", "Bearer test-key")
        .with_body(r#"{"models":[{"name":"mistral:latest","model":"mistral:latest"}]}"#)
        .create();
    assert_eq!(list_models(&settings).unwrap(), ["mistral:latest"]);
    tags.assert();
    let chat = server.mock("POST", "/proxy/api/chat")
        .match_header("authorization", "Bearer test-key")
        .match_request(|request| {
            let body: Value = serde_json::from_slice(request.body().unwrap()).unwrap();
            body["stream"] == true && body["model"] == "test-model"
                && body["messages"][0]["role"] == "system" && body["messages"][1]["content"] == "hello world"
        })
        .with_header("content-type", "application/x-ndjson")
        .with_body(concat!(r#"{"model":"test-model","message":{"role":"assistant","thinking":"hidden","content":"你好"},"done":false}"#, "\n",
                           r#"{"model":"test-model","message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}"#, "\n"))
        .create();
    assert_eq!(run(&settings).unwrap(), "你好");
    chat.assert();
}

#[test]
fn native_streams_require_a_successful_terminal_and_never_fall_back_to_chat_completions() {
    for (backend, path, mime, body) in [
        (
            Backend::Ollama,
            "/proxy/api/chat",
            "application/x-ndjson",
            "{\"model\":\"test-model\",\"message\":{\"role\":\"assistant\",\"content\":\"partial\"},\"done\":false}\n",
        ),
        (
            Backend::Gemini,
            "/proxy/v1beta/models/test-model:streamGenerateContent?alt=sse",
            "text/event-stream",
            "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"partial\"}]},\"finishReason\":\"MAX_TOKENS\"}]}\n\n",
        ),
    ] {
        let mut server = Server::new();
        let settings = settings(&server, backend);
        let native = server
            .mock("POST", path)
            .with_header("content-type", mime)
            .with_body(body)
            .expect(1)
            .create();
        let fallback = server
            .mock("POST", Matcher::Regex(".*chat/completions.*".into()))
            .expect(0)
            .create();
        let mut text = String::new();
        let result = translate_with_recovery(
            &settings,
            "English",
            "Chinese",
            "hello world",
            &watch::channel(false).1,
            |event| match event {
                StreamUpdate::Append(delta) => text.push_str(delta),
                _ => panic!("unexpected retry"),
            },
        );
        assert!(result.is_err());
        assert_eq!(text, "partial");
        native.assert();
        fallback.assert();
    }
}

#[test]
fn native_decoders_reject_malformed_data_before_a_valid_terminal() {
    for (backend, path, mime, body) in [
        (
            Backend::Ollama,
            "/proxy/api/chat",
            "application/x-ndjson",
            "not-json\n{\"message\":{\"content\":\"unexpected\"},\"done\":true,\"done_reason\":\"stop\"}\n",
        ),
        (
            Backend::Gemini,
            "/proxy/v1beta/models/test-model:streamGenerateContent?alt=sse",
            "text/event-stream",
            "data: not-json\n\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"unexpected\"}]},\"finishReason\":\"STOP\"}]}\n\n",
        ),
    ] {
        let mut server = Server::new();
        let mock = server
            .mock("POST", path)
            .with_header("content-type", mime)
            .with_body(body)
            .create();
        let result = translate_once(
            &settings(&server, backend),
            "English",
            "Chinese",
            "hello world",
            &watch::channel(false).1,
            |_| panic!("text emitted after corrupt frame"),
        );
        assert_eq!(result.unwrap_err(), MALFORMED);
        mock.assert();
    }
}

#[test]
fn native_streams_accept_sdk_sized_frames_above_one_mib() {
    let large = "x".repeat(1024 * 1024 + 1);
    for (backend, path, mime, body) in [
        (
            Backend::Ollama,
            "/proxy/api/chat",
            "application/x-ndjson",
            format!(
                "{}\n",
                json!({"model":"test-model", "message":{"role":"assistant", "content":large}, "done":true, "done_reason":"stop"})
            ),
        ),
        (
            Backend::Gemini,
            "/proxy/v1beta/models/test-model:streamGenerateContent?alt=sse",
            "text/event-stream",
            format!(
                "data: {}\n\n",
                json!({"candidates":[{"content":{"role":"model", "parts":[{"text":large}]}, "finishReason":"STOP"}]})
            ),
        ),
    ] {
        let mut server = Server::new();
        let mock = server
            .mock("POST", path)
            .with_header("content-type", mime)
            .with_body(body)
            .create();
        assert!(run(&settings(&server, backend)).unwrap() == large);
        mock.assert();
    }
}

#[test]
fn gemini_uses_native_models_and_generate_content_with_header_auth() {
    let mut server = Server::new();
    let mut settings = settings(&server, Backend::Gemini);
    settings.endpoint += "/v1beta";
    let models = server.mock("GET", "/proxy/v1beta/models")
        .match_query("pageSize=1000")
        .match_header("x-goog-api-key", "test-key").match_header("authorization", Matcher::Missing)
        .with_body(json!({"models":[{"name":"models/test-model", "supportedGenerationMethods":["generateContent"]},{"name":"models/gemini-embedding-001", "supportedGenerationMethods":["embedContent"]}],"nextPageToken":"next-page"}).to_string()).create();
    let second = server
        .mock("GET", "/proxy/v1beta/models")
        .match_query(Matcher::UrlEncoded("pageToken".into(), "next-page".into()))
        .match_header("x-goog-api-key", "test-key")
        .with_body(r#"{"models":[{"name":"models/another-model"}]}"#)
        .create();
    assert_eq!(
        list_models(&settings).unwrap(),
        ["test-model", "another-model"]
    );
    models.assert();
    second.assert();
    let chat = server.mock("POST", "/proxy/v1beta/models/test-model:streamGenerateContent?alt=sse")
        .match_header("x-goog-api-key", "test-key").match_header("authorization", Matcher::Missing)
        .match_request(|request| {
            let body: Value = serde_json::from_slice(request.body().unwrap()).unwrap();
            body["contents"][0]["parts"][0]["text"] == "hello world" && body.get("messages").is_none()
        })
        .with_header("content-type", "text/event-stream")
        .with_body(format!("data: {}\n\n", json!({"candidates":[{"index":0,"content":{"role":"model","parts":[{"thought":true,"text":"hidden"},{"text":"你好"}]},"finishReason":"STOP"}]})))
        .create();
    assert_eq!(run(&settings).unwrap(), "你好");
    chat.assert();
}
