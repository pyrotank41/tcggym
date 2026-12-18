//! Supabase handles state between Discord and its callback. The desktop's
//! independent state travels in redirect_to, bound to this loopback listener.
use crate::Res;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::Url;

const FAILED: &str = "Could not open the sign-in page.";
const CANCELLED: &str = "Discord sign-in did not finish. Try again.";

fn nonce() -> Res<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| FAILED)?;
    Ok(B64.encode(bytes))
}

fn authorize(issuer: &str, redirect: &str, verifier: &str) -> Res<Url> {
    let mut url = Url::parse(&format!("{issuer}/authorize")).map_err(|_| FAILED)?;
    url.query_pairs_mut()
        .append_pair("provider", "discord")
        .append_pair("redirect_to", redirect)
        .append_pair("code_challenge_method", "s256")
        .append_pair("code_challenge", &B64.encode(Sha256::digest(verifier)));
    Ok(url)
}

pub async fn discord(issuer: &str) -> Res<(String, String)> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| FAILED)?;
    let addr = listener.local_addr().map_err(|_| FAILED)?;
    if addr.port() < 10000 {
        return Err(FAILED.into());
    }
    let host = addr.to_string();
    let path = format!("/tcggym/{}", nonce()?);
    let verifier = nonce()?;
    let url = authorize(issuer, &format!("http://{host}{path}"), &verifier)?;
    tokio::task::spawn_blocking(move || open::that(url.as_str()))
        .await
        .map_err(|_| FAILED)?
        .map_err(|_| FAILED)?;
    let code = timeout(Duration::from_secs(180), listen(listener, &host, &path))
        .await
        .map_err(|_| CANCELLED)??;
    Ok((code, verifier))
}

async fn listen(listener: TcpListener, host: &str, path: &str) -> Res<String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|_| CANCELLED)?;
        // Ignore unrelated local requests (including browser preconnects).
        if let Ok(Some(result)) =
            timeout(Duration::from_secs(2), receive(&mut stream, host, path)).await
        {
            return result;
        }
    }
}

async fn receive(stream: &mut TcpStream, host: &str, path: &str) -> Option<Res<String>> {
    let mut buf = [0; 8192];
    let mut n = 0;
    let result = loop {
        let count = stream.read(&mut buf[n..]).await.ok()?;
        if count == 0 {
            return None;
        }
        n += count;
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut req = httparse::Request::new(&mut headers);
        if req.parse(&buf[..n]).ok()?.is_complete() {
            break callback(&req, host, path);
        }
    };
    let status = if result.is_some() {
        "200 OK"
    } else {
        "400 Bad Request"
    };
    let reply = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: text/plain\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\n\r\nReturn to TCGgym to check sign-in. You can close this tab."
    );
    let _ = stream.write_all(reply.as_bytes()).await;
    result
}

fn callback(req: &httparse::Request<'_, '_>, host: &str, path: &str) -> Option<Res<String>> {
    let mut hosts = req
        .headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("host"));
    if req.method != Some("GET") || hosts.next()?.value != host.as_bytes() || hosts.next().is_some()
    {
        return None;
    }
    let (target, query) = req.path?.split_once('?')?;
    if target != path {
        return None;
    }
    let mut code = None;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "code" if code.is_none() && !value.is_empty() => code = Some(value.into_owned()),
            "code" | "error" | "error_description" => return Some(Err(CANCELLED.into())),
            _ => {}
        }
    }
    code.map(Ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rfc7636_challenge_never_sends_verifier() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let url = authorize(
            "https://example.invalid/auth/v1",
            "http://127.0.0.1:50000/tcggym/state",
            verifier,
        )
        .unwrap();
        assert!(
            url.as_str()
                .contains("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        );
        assert!(!url.as_str().contains(verifier));
        assert_eq!(nonce().unwrap().len(), 43);
        assert_ne!(nonce().unwrap(), nonce().unwrap());
    }

    #[tokio::test]
    async fn loopback_ignores_wrong_state_and_host() {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let host = addr.to_string();
        let task = tokio::spawn(async move { listen(socket, &host, "/tcggym/right").await });
        for (host, path, status) in [
            ("evil.invalid".into(), "right", "400"),
            (addr.to_string(), "wrong", "400"),
            (addr.to_string(), "right", "200"),
        ] {
            let mut stream = TcpStream::connect(addr).await.unwrap();
            stream
                .write_all(
                    format!("GET /tcggym/{path}?code=example HTTP/1.1\r\nHost: {host}\r\n\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).await.unwrap();
            assert!(reply.starts_with(&format!("HTTP/1.1 {status}")));
            assert!(!reply.contains("example"));
        }
        assert_eq!(task.await.unwrap().unwrap(), "example");
    }
}
