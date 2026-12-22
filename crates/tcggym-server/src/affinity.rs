//! Best-effort native routing. Keep a small number of hints apart by
//! endpoint, including main and beta, without ever retaining seat keys.
use super::{Admission, OWNER_HEADER, Request};
use reqwest::{RequestBuilder, header::HeaderMap};
use std::{collections::VecDeque, sync::Mutex};

static HINTS: Mutex<VecDeque<(String, String, String)>> = Mutex::new(VecDeque::new());

pub(super) fn prefer(post: RequestBuilder, url: &str, code: &str) -> RequestBuilder {
    if let Ok(hints) = HINTS.lock()
        && let Some((_, _, machine)) = hints.iter().find(|(u, c, _)| u == url && c == code)
    {
        return post.header("fly-prefer-instance-id", machine);
    }
    post
}

pub(super) fn forget(url: &str, code: &str) {
    if let Ok(mut hints) = HINTS.lock() {
        hints.retain(|(u, c, _)| u != url || c != code);
    }
}

pub(super) fn remember(headers: &HeaderMap, url: &str, code: &str) {
    let Some(machine) = headers
        .get(OWNER_HEADER)
        .and_then(|h| h.to_str().ok())
        .filter(|id| id.len() == 14 && id.bytes().all(|b| b.is_ascii_hexdigit()))
    else {
        return;
    };
    if let Ok(mut hints) = HINTS.lock() {
        if let Some(entry) = hints.iter_mut().find(|(u, c, _)| u == url && c == code) {
            if entry.2 != machine {
                entry.2 = machine.into();
            }
            return;
        }
        if hints.len() >= 256 {
            hints.pop_front();
        }
        hints.push_back((url.into(), code.into(), machine.into()));
    }
}

pub(super) fn seat(request: &Request) -> Option<&str> {
    match request {
        Request::StayLobby { key }
        | Request::LeaveLobby { key }
        | Request::EditSession { key, .. }
        | Request::RewindAct { key, .. }
        | Request::ShowMessage { key, .. }
        | Request::CancelInvite { key }
        | Request::Status { key }
        | Request::Configure { key, .. }
        | Request::Ready { key, .. }
        | Request::Read { key }
        | Request::Receipt { key, .. }
        | Request::Replace { key }
        | Request::Play { key, .. } => Some(&key.code),
        _ => None,
    }
}

pub(super) fn received(headers: &HeaderMap, url: &str, request: &Request, bytes: &[u8]) {
    if let Some(code) = seat(request)
        && (!headers.contains_key(OWNER_HEADER)
            || matches!(
                request,
                Request::LeaveLobby { .. }
                    | Request::CancelInvite { .. }
                    | Request::EditSession { .. }
            ))
    {
        forget(url, code);
        if !matches!(request, Request::EditSession { .. }) {
            return;
        }
    }
    if matches!(
        request,
        Request::Enter { .. }
            | Request::SessionEnter { .. }
            | Request::Rematch { .. }
            | Request::EditSession { .. }
    ) {
        if let Ok(admission) = serde_json::from_slice::<Admission>(bytes)
            && admission.check().is_ok()
        {
            remember(headers, url, &admission.key.code);
        }
    } else if let Some(code) = seat(request) {
        remember(headers, url, code);
    }
}

#[test]
fn hint_is_optional_validated_and_scoped_to_the_endpoint() {
    let (client, _) = super::connection("127.0.0.1:12344").unwrap();
    let url = "http://127.0.0.1:12344";
    let hint = |u: &str| {
        prefer(client.post(u), u, "room")
            .build()
            .unwrap()
            .headers()
            .get("fly-prefer-instance-id")
            .cloned()
    };
    let mut h = HeaderMap::new();
    for bad in ["123", "0000000000000z", "00000000000001;other"] {
        h.insert(OWNER_HEADER, bad.parse().unwrap());
        remember(&h, url, "room");
        assert_eq!(hint(url), None);
    }
    h.insert(OWNER_HEADER, "0123456789abcd".parse().unwrap());
    remember(&h, url, "room");
    assert_eq!(hint(url).unwrap(), "0123456789abcd");
    assert_eq!(hint("http://127.0.0.1:12345"), None);
    let key = super::Key {
        code: "room".into(),
        token: String::new(),
    };
    for request in [
        Request::Rematch { key: key.clone() },
        Request::Frame {
            key: key.clone(),
            revision: 0,
        },
        Request::PostGameRecord {
            key: Some(key.clone()),
            code: key.code.clone(),
        },
        Request::History { before: None },
        Request::SessionRead {
            key: key.clone(),
            known: None,
        },
        Request::Programs,
    ] {
        assert_eq!(seat(&request), None);
    }
    received(
        &HeaderMap::new(),
        url,
        &Request::Status { key: key.clone() },
        b"",
    );
    assert_eq!(hint(url), None);
    remember(&h, url, "room");
    received(&h, url, &Request::LeaveLobby { key }, b"");
    assert_eq!(hint(url), None);
}
