//! Shared Supabase endpoint and account gate. The default server feature also
//! provides a verifier for room admission. Nothing here needs a service key.
#[cfg(feature = "server")]
mod server;
#[cfg(feature = "server")]
pub use server::{Feature, Verifier};

use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Configuration,
    Unauthorized,
    Forbidden,
    Unavailable,
}

#[derive(Deserialize, Serialize)]
pub struct Status {
    pub public_id: String,
    pub accepted: bool,
    /// Invitations no longer gate online play or the One Piece card download.
    /// They still gate program allowlists.
    pub invited: bool,
    /// Blocked by the operator or banned in Supabase Auth. Older databases
    /// omit it.
    #[serde(default)]
    pub blocked: bool,
    /// Accepted the current agreement and not blocked.
    pub online: bool,
    /// The One Piece card download. Same rule as `online`.
    pub one_piece: bool,
    /// Accepted the current One Piece card notice. A download link also needs
    /// this. Older databases omit it.
    #[serde(default)]
    pub card_notice: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_notice_version: Option<String>,
    pub community_stats: bool,
}

pub struct Project {
    http: Client,
    origin: String,
    publishable: String,
}

impl Project {
    pub fn new(project_ref: &str, publishable: &str) -> Result<Self, Error> {
        if project_ref.is_empty()
            || !project_ref
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            || !publishable.starts_with("sb_publishable_")
        {
            return Err(Error::Configuration);
        }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| Error::Configuration)?;
        Ok(Self {
            http,
            origin: format!("https://{project_ref}.supabase.co"),
            publishable: publishable.into(),
        })
    }

    pub fn issuer(&self) -> String {
        format!("{}/auth/v1", self.origin)
    }

    /// Public auth settings: which sign-in providers are on. Needs only the
    /// publishable key.
    pub fn auth_settings(&self) -> RequestBuilder {
        self.http
            .get(format!("{}/settings", self.issuer()))
            .header("apikey", &self.publishable)
    }

    pub fn auth_post(&self, endpoint: &str) -> RequestBuilder {
        self.http
            .post(format!("{}/{endpoint}", self.issuer()))
            .header("apikey", &self.publishable)
    }

    pub async fn rpc(
        &self,
        function: &str,
        access: &str,
        body: serde_json::Value,
    ) -> Result<reqwest::Response, Error> {
        let reply = self
            .http
            .post(format!("{}/rest/v1/rpc/{function}", self.origin))
            .header("apikey", &self.publishable)
            .bearer_auth(access)
            .json(&body)
            .send()
            .await
            .map_err(|_| Error::Unavailable)?;
        match reply.status() {
            StatusCode::UNAUTHORIZED => Err(Error::Unauthorized),
            s if s.is_success() => Ok(reply),
            _ => Err(Error::Unavailable),
        }
    }

    /// Version only, for signed-out players adding pictures from a local source.
    pub async fn picture_notice(&self) -> Option<String> {
        self.http.post(format!("{}/rest/v1/rpc/card_notice_version", self.origin))
            .header("apikey", &self.publishable).json(&serde_json::json!({}))
            .send().await.ok()?.error_for_status().ok()?.json().await.ok()
    }

    pub async fn status(&self, access: &str) -> Result<Status, Error> {
        self.rpc("account_status", access, serde_json::json!({}))
            .await?
            .json::<Option<Status>>()
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Unauthorized)
    }
}
