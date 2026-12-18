use super::{Error, Project};
use jsonwebtoken::{
    Algorithm, DecodingKey, Validation, decode, decode_header,
    jwk::{AlgorithmParameters, EllipticCurve, JwkSet, KeyAlgorithm, PublicKeyUse},
};
use serde::Deserialize;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use uuid::Uuid;

pub enum Feature {
    Online,
    OnePiece,
}

#[derive(Deserialize)]
struct Claims {
    sub: Uuid,
    session_id: Uuid,
    role: String,
    is_anonymous: bool,
}

/// Share one per process. Only fetch keys from the configured issuer. A new kid
/// must wait for cache expiry so random kids cannot trigger unbounded fetches.
pub struct Verifier {
    project: Project,
    keys: Mutex<Option<(Instant, JwkSet)>>,
}

impl Verifier {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            keys: Mutex::new(None),
        }
    }

    /// Verify a bearer token and check the live database gate before admission.
    /// Only the play pseudonym leaves this boundary.
    pub async fn authorize(&self, token: &str, feature: Feature) -> Result<String, Error> {
        let kid = key_id(token)?;
        let issuer = self.project.issuer();
        {
            let mut cache = self.keys.lock().await;
            if cache
                .as_ref()
                .is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(300))
            {
                let set = self
                    .project
                    .http
                    .get(format!("{issuer}/.well-known/jwks.json"))
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                    .map_err(|_| Error::Unavailable)?
                    .json()
                    .await
                    .map_err(|_| Error::Unavailable)?;
                *cache = Some((Instant::now(), set));
            }
            let (_, keys) = cache.as_ref().ok_or(Error::Unavailable)?;
            verify(token, &issuer, &kid, keys)?;
        }
        let account = self.project.status(token).await?;
        if !account.online || (matches!(feature, Feature::OnePiece) && !account.one_piece) {
            return Err(Error::Forbidden);
        }
        Ok(account.public_id)
    }
}

fn key_id(token: &str) -> Result<String, Error> {
    if token.len() > 16384 {
        return Err(Error::Unauthorized);
    }
    let header = decode_header(token).map_err(|_| Error::Unauthorized)?;
    if header.alg != Algorithm::ES256 {
        return Err(Error::Unauthorized);
    }
    header
        .kid
        .filter(|kid| !kid.is_empty())
        .ok_or(Error::Unauthorized)
}

fn verify(token: &str, issuer: &str, kid: &str, keys: &JwkSet) -> Result<(), Error> {
    let key = keys.find(kid).ok_or(Error::Unauthorized)?;
    if key.common.key_algorithm != Some(KeyAlgorithm::ES256)
        || !matches!(
            key.common.public_key_use,
            None | Some(PublicKeyUse::Signature)
        )
        || !matches!(&key.algorithm, AlgorithmParameters::EllipticCurve(ec) if ec.curve == EllipticCurve::P256)
    {
        return Err(Error::Unauthorized);
    }
    let mut rules = Validation::new(Algorithm::ES256);
    rules.set_required_spec_claims(&["iss", "aud", "sub", "exp"]);
    rules.set_issuer(&[issuer]);
    rules.set_audience(&["authenticated"]);
    rules.leeway = 0;
    rules.validate_nbf = true;
    let key = DecodingKey::from_jwk(key).map_err(|_| Error::Unauthorized)?;
    let claims = decode::<Claims>(token, &key, &rules)
        .map_err(|_| Error::Unauthorized)?
        .claims;
    if claims.role != "authenticated"
        || claims.is_anonymous
        || claims.sub.is_nil()
        || claims.session_id.is_nil()
    {
        return Err(Error::Unauthorized);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
    use p256::{
        SecretKey,
        elliptic_curve::{rand_core::OsRng, sec1::ToEncodedPoint},
        pkcs8::EncodePrivateKey,
    };
    use serde_json::json;

    fn fixture(issuer: &str) -> (SecretKey, JwkSet, serde_json::Value, Header) {
        let key = SecretKey::random(&mut OsRng);
        let point = key.public_key().to_encoded_point(false);
        let set = serde_json::from_value(json!({"keys":[{
            "kid":"test", "use":"sig", "alg":"ES256", "kty":"EC","crv":"P-256",
            "x":B64.encode(point.x().unwrap()),"y":B64.encode(point.y().unwrap())
        }]}))
        .unwrap();
        let now = get_current_timestamp();
        let claims = json!({"iss":issuer, "aud":"authenticated", "exp":now+900,
            "role":"authenticated", "is_anonymous":false,
            "sub":"00000000-0000-4000-8000-000000000001",
            "session_id":"00000000-0000-4000-8000-000000000002"});
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some("test".into());
        (key, set, claims, header)
    }

    #[test]
    fn mock_jwks_and_signed_claims() {
        let now = get_current_timestamp();
        let (key, set, claims, mut header) = fixture("test-issuer");
        let check = |claims: &serde_json::Value, key: &SecretKey, header: &Header| {
            let token = encode(
                header,
                claims,
                &EncodingKey::from_ec_der(key.to_pkcs8_der().unwrap().as_bytes()),
            )
            .unwrap();
            verify(&token, "test-issuer", &key_id(&token)?, &set)
        };
        assert_eq!(check(&claims, &key, &header), Ok(()));
        for (name, value) in [
            ("iss", json!("another")),
            ("aud", json!("anon")),
            ("exp", json!(now - 1)),
            ("nbf", json!(now + 60)),
            ("sub", json!("not-uuid")),
            ("session_id", json!(null)),
            ("is_anonymous", json!(true)),
            ("role", json!("service_role")),
        ] {
            let mut bad = claims.clone();
            bad[name] = value;
            assert_eq!(
                check(&bad, &key, &header),
                Err(Error::Unauthorized),
                "{name}"
            );
        }
        assert!(check(&claims, &SecretKey::random(&mut OsRng), &header).is_err());
        header.kid = Some("unknown".into());
        assert!(check(&claims, &key, &header).is_err());
        header.kid = None;
        assert!(check(&claims, &key, &header).is_err());
        assert!(
            key_id(
                &encode(
                    &Header::default(),
                    &claims,
                    &EncodingKey::from_secret(b"test")
                )
                .unwrap()
            )
            .is_err()
        );
    }
    #[tokio::test]
    async fn caches_keys_but_rechecks_blocks_and_entitlements() {
        use tokio::{
            io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
            net::TcpListener,
        };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let project = Project {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            publishable: "test".into(),
            http: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap(),
        };
        let (key, set, claims, header) = fixture(&project.issuer());
        let token = encode(
            &header,
            &claims,
            &EncodingKey::from_ec_der(key.to_pkcs8_der().unwrap().as_bytes()),
        )
        .unwrap();
        let verifier = Verifier::new(project);
        let server = tokio::spawn(async move {
            // Open online play: an uninvited account in good standing plays,
            // the card download still needs its own grant, a block refuses.
            let online = json!({"public_id":"play-id","accepted":true,"invited":false,"blocked":false,"online":true,"one_piece":false,"community_stats":false});
            let revoked = json!({"public_id":"play-id","accepted":true,"invited":false,"blocked":true,"online":false,"one_piece":false,"community_stats":true});
            for (index, body) in [json!(set), online.clone(), online, revoked]
                .into_iter()
                .enumerate()
            {
                let (socket, _) = listener.accept().await.unwrap();
                let mut stream = BufReader::new(socket);
                let mut first = String::new();
                stream.read_line(&mut first).await.unwrap();
                let route = if index == 0 {
                    "GET /auth/v1/.well-known/jwks.json "
                } else {
                    "POST /rest/v1/rpc/account_status "
                };
                assert!(first.starts_with(route));
                let mut bearer = false;
                loop {
                    let mut header = String::new();
                    assert_ne!(stream.read_line(&mut header).await.unwrap(), 0);
                    if header == "\r\n" {
                        break;
                    }
                    bearer |= header
                        .to_ascii_lowercase()
                        .starts_with("authorization: bearer ");
                }
                assert_eq!(bearer, index != 0);
                let body = body.to_string();
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        assert_eq!(
            verifier.authorize(&token, Feature::Online).await,
            Ok("play-id".into())
        );
        assert_eq!(
            verifier.authorize(&token, Feature::OnePiece).await,
            Err(Error::Forbidden)
        );
        assert_eq!(
            verifier.authorize(&token, Feature::Online).await,
            Err(Error::Forbidden)
        );
        server.await.unwrap();
    }
}
