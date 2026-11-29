#![expect(clippy::result_large_err, reason = "Rig fixes the HTTP error type")]

use super::{
    Backend, INCOMPLETE, INVALID_UTF8, MALFORMED, Recovery, Settings, Url,
    errors::{failure, rejected},
};
use futures_util::TryStreamExt;
use reqwest::header;
use rig::http_client::{
    self, BoxedStream, Bytes, Error, HttpClientExt, LazyBody, MultipartForm, Request,
    StreamingResponse,
};
use rig_reqwest::ReqwestClient;

fn http_error(error: Error) -> Error {
    if let Some(status) = error.non_success_status() {
        let retry = matches!(status.as_u16(), 502..=504)
            && !error
                .non_success_headers()
                .is_some_and(|h| h.contains_key(header::RETRY_AFTER));
        let hint = match status.as_u16() {
            300..=399 => "不跟随重定向，请填写服务的最终地址。",
            401 | 403 => "请检查 API 密钥和模型访问权限。",
            404 => "请检查 API 地址和模型名称。",
            502..=504 => "服务网关暂时不可用，请稍后重试。",
            429 => "请求过于频繁或额度不足，请检查配额后重试。",
            _ => "翻译服务拒绝了此次请求。",
        };
        return failure(
            format!("HTTP {}. {hint}", status.as_u16()),
            if retry {
                Recovery::Interrupted
            } else {
                Recovery::None
            },
        );
    }
    if let Error::Transient(cause) = error
        && let Some(e) = cause.downcast_ref::<reqwest::Error>()
    {
        if e.is_connect() {
            return failure(
                "无法连接翻译服务，请检查地址和网络。",
                Recovery::Interrupted,
            );
        }
        if e.is_timeout() {
            return rejected("翻译服务响应超时。");
        }
    }
    rejected("翻译请求失败，请检查网络和服务地址。")
}

#[derive(Clone)]
pub(super) struct Transport {
    http: ReqwestClient,
    base: Url,
    provider: Backend,
    authenticated: bool,
}

impl Transport {
    pub(super) fn new(url: Url, settings: &Settings) -> Result<Self, String> {
        Ok(Self {
            http: ReqwestClient::from(super::client(&url)?),
            base: url,
            provider: settings.provider,
            authenticated: !settings.api_key.trim().is_empty(),
        })
    }

    fn prepare(&self, mut req: Request<Bytes>) -> http_client::Result<Request<Bytes>> {
        *req.uri_mut() = super::endpoints::destination(&self.base, req.uri())
            .map_err(rejected)?
            .as_str()
            .parse()
            .map_err(|_| rejected(MALFORMED))?;
        if !self.authenticated {
            req.headers_mut().remove(header::AUTHORIZATION);
            req.headers_mut().remove("x-goog-api-key");
        }
        Ok(req)
    }
}

fn checked_utf8(mut body: BoxedStream) -> BoxedStream {
    Box::pin(async_stream::try_stream! {
        let mut tail = utf8::Incomplete::empty();
        while let Some(chunk) = body.try_next().await? {
            let rest = if tail.is_empty() { &chunk[..] } else {
                match tail.try_complete(&chunk) {
                    Some((Ok(_), rest)) => rest,
                    Some((Err(_), _)) => Err(rejected(INVALID_UTF8))?,
                    None => { yield chunk; continue; }
                }
            };
            match utf8::decode(rest) {
                Ok(_) => (),
                Err(utf8::DecodeError::Incomplete { incomplete_suffix, .. }) => tail = incomplete_suffix,
                Err(utf8::DecodeError::Invalid { valid_prefix, .. }) => {
                    let valid = chunk.len() - rest.len() + valid_prefix.len();
                    if valid > 0 { yield chunk.slice(..valid); }
                    Err(rejected(INVALID_UTF8))?;
                }
            }
            yield chunk;
        }
        if !tail.is_empty() { Err(rejected(INVALID_UTF8))?; }
    })
}

impl HttpClientExt for Transport {
    fn send(
        &self,
        req: Request<Bytes>,
    ) -> impl Future<Output = http_client::Result<http::Response<LazyBody>>> + Send + 'static {
        let transport = self.clone();
        async move {
            let response = transport
                .http
                .send(transport.prepare(req)?)
                .await
                .map_err(http_error)?;
            Ok(response
                .map(|body| Box::pin(async move { body.await.map_err(http_error) }) as LazyBody))
        }
    }

    fn send_multipart(
        &self,
        _: Request<MultipartForm>,
    ) -> impl Future<Output = http_client::Result<http::Response<LazyBody>>> + Send + 'static {
        std::future::ready(Err(rejected(MALFORMED)))
    }

    async fn send_streaming(&self, req: Request<Bytes>) -> http_client::Result<StreamingResponse> {
        let response = self
            .http
            .send_streaming(self.prepare(req)?)
            .await
            .map_err(http_error)?;
        Ok(response.map(|body| {
            let body: BoxedStream = Box::pin(body.map_err(|e| {
                if e.is_transient() {
                    failure(INCOMPLETE, Recovery::Interrupted)
                } else {
                    rejected(INCOMPLETE)
                }
            }));
            if self.provider == Backend::Ollama {
                body
            } else {
                checked_utf8(body)
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_preserves_sdk_route_and_query_inside_configured_proxy() {
        let base =
            Url::parse("https://expected.test/api%20proxy/v1?label=a%20b%2Bc&limit=20&label=a%2Fb")
                .unwrap();
        let http = Transport::new(base, &Settings::default()).unwrap();
        let request = |uri: &str| Request::get(uri).body(Bytes::new()).unwrap();
        let sent = http
            .prepare(request(
                "https://expected.test/api%20proxy/v1/new/route?limit=5&pageToken=ab%2Bc",
            ))
            .unwrap();
        assert_eq!(
            sent.uri().to_string(),
            "https://expected.test/api%20proxy/v1/new/route?label=a%20b%2Bc&label=a%2Fb&limit=5&pageToken=ab%2Bc"
        );
        for bad in [
            "https://other.test/api%20proxy/v1/models",
            "https://expected.test/api%20proxy/v11/models",
            "https://expected.test/api%20proxy/v1/../models",
            "https://user@expected.test/api%20proxy/v1/models",
            "https://expected.test/api%20proxy/v1/models?key=secret",
            "http://expected.test/api%20proxy/v1/models",
        ] {
            assert!(http.prepare(request(bad)).is_err());
        }
    }
}
