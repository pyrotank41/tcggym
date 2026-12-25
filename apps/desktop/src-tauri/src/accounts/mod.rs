//! The account IPC result is a pseudonym with access and sharing flags, plus the signed-in player's own
//! Discord username and email for their Profile page (read from the sign-in answer, never sent to other
//! players). Serialize session operations so a rotated refresh token is never redeemed twice by this app.
mod browser;
pub(crate) mod play_shortcuts;

use crate::Res;
use keyring::Entry;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tcggym_accounts::{Error, Project, Status};
use tokio::sync::{Mutex, oneshot};

const PROJECT: Option<&str> = option_env!("TCGGYM_SUPABASE_PROJECT_REF");
const KEY: Option<&str> = option_env!("TCGGYM_SUPABASE_PUBLISHABLE_KEY");
const CONFIG: &str = "Accounts are not configured in this build. Offline play is available.";
const STORAGE: &str = "Cannot access the system credential store. Unlock it and try again.";
const NETWORK: &str = "Cannot reach TCGgym accounts. Try again or play offline.";
pub(crate) const REQUIRED: &str = "Sign in and confirm the agreement in Settings first.";
const EMAIL_PAUSED: &str = "Email sign-in was paused before you finished. Use Discord to sign in.";
const DISCORD_PAUSED: &str =
    "Discord sign-in was paused before you finished. Use an email code to sign in.";
const ALL_PAUSED: &str = "Sign-in was paused before you finished. Offline play still works.";
/// How long a settings answer is reused. A failed check is retried sooner.
const METHODS_FRESH: Duration = Duration::from_secs(600);
const METHODS_RETRY: Duration = Duration::from_secs(60);
/// The sign-in screen waits for this check, so keep it short.
const METHODS_TIMEOUT: Duration = Duration::from_secs(4);

/// Which new sign-ins the project accepts. Existing sessions are not affected:
/// refreshing a session does not depend on these switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Methods {
    pub email: bool,
    pub discord: bool,
}

impl Default for Methods {
    fn default() -> Self {
        Self {
            email: true,
            discord: true,
        }
    }
}

impl Methods {
    /// Reads `GET /auth/v1/settings`. Only an explicit `false` turns a method
    /// off, so an unreachable or malformed answer never locks anyone out.
    fn from_settings(reply: Option<&Value>) -> Self {
        let external = reply.and_then(|v| v.get("external"));
        let on =
            |name: &str| external.and_then(|e| e.get(name)).and_then(Value::as_bool) != Some(false);
        Self {
            email: on("email"),
            discord: on("discord"),
        }
    }

    /// A friendly reason when a sign-in failed because its method was just
    /// switched off.
    fn paused(self, email_flow: bool) -> Option<&'static str> {
        match (self.email, self.discord) {
            (false, false) => Some(ALL_PAUSED),
            (false, true) if email_flow => Some(EMAIL_PAUSED),
            (true, false) if !email_flow => Some(DISCORD_PAUSED),
            _ => None,
        }
    }
}

async fn fetch_methods() -> Option<Value> {
    let project = Project::new(PROJECT?, KEY?).ok()?;
    let reply = project
        .auth_settings()
        .timeout(METHODS_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !reply.status().is_success() {
        return None;
    }
    reply.json().await.ok()
}

#[derive(Default)]
pub struct Accounts {
    session: Mutex<Option<Session>>,
    cancel: Mutex<Option<oneshot::Sender<()>>>,
    methods: Mutex<Option<(Instant, Duration, Methods)>>,
}

impl Accounts {
    /// Cached per app session for a few minutes. `refresh` asks again, used
    /// after a sign-in fails in case its method was just switched off.
    async fn methods(&self, refresh: bool) -> Methods {
        let mut cache = self.methods.lock().await;
        if let Some((at, ttl, methods)) = *cache
            && !refresh
            && at.elapsed() < ttl
        {
            return methods;
        }
        let reply = fetch_methods().await;
        let ttl = if reply.is_some() {
            METHODS_FRESH
        } else {
            METHODS_RETRY
        };
        let methods = Methods::from_settings(reply.as_ref());
        *cache = Some((Instant::now(), ttl, methods));
        methods
    }

    /// Replaces a raw failure with a friendly one if the method was just
    /// switched off.
    async fn explain(&self, error: String, email_flow: bool) -> String {
        match self.methods(true).await.paused(email_flow) {
            Some(paused) => paused.into(),
            None => error,
        }
    }

    /// Never return the bearer token or a download URL through IPC.
    pub(crate) async fn card_access(&self) -> Res<reqwest::RequestBuilder> {
        let client = Client::new()?;
        let mut session = self.session.lock().await;
        client.restore(&mut session).await?;
        let token = session.as_ref().ok_or(REQUIRED)?;
        let project = PROJECT.ok_or(CONFIG)?;
        let http = crate::art::client_builder().https_only(true)
            .redirect(reqwest::redirect::Policy::none()).build().map_err(|_| NETWORK)?;
        Ok(http.post(format!("https://{project}.supabase.co/functions/v1/onepiece-cards"))
            .header("apikey", KEY.ok_or(CONFIG)?)
            .bearer_auth(&token.access))
    }

    pub(crate) async fn with_replay_owner<T>(&self, owner: &str, action: impl FnOnce() -> Res<T>) -> Res<T> {
        let session = self.session.lock().await;
        if session.as_ref().and_then(|s| s.owner.as_deref()) != Some(owner) {
            return Err("The account changed. Open the replay again.".into());
        }
        action()
    }

    pub(crate) async fn room_access(&self) -> Res<Option<String>> {
        Ok(self.room_session().await?.map(|(access, _)| access))
    }

    pub(crate) async fn room_owner(&self) -> Option<String> {
        self.session.lock().await.as_ref().and_then(|session| session.owner.clone())
    }

    pub(crate) async fn room_session(&self) -> Res<Option<(String, Option<String>)>> {
        #[cfg(debug_assertions)]
        if PROJECT.is_none()
            && KEY.is_none()
            && std::env::var("TCGGYM_LOOPBACK_TEST").as_deref() == Ok("1")
        {
            return Ok(None);
        }
        let client = Client::new()?;
        let mut session = self.session.lock().await;
        client.restore(&mut session).await?;
        let token = session.as_ref().ok_or(REQUIRED)?;
        Ok(Some((token.access.clone(), token.owner.clone())))
    }
}

struct Session {
    owner: Option<String>,
    access: String,
    refresh_at: SystemTime,
    profile: Profile,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    /// The Supabase user that comes with every token answer (sign-in and refresh).
    #[serde(default)]
    user: Option<Value>,
}

/// Longest username and email shown on Profile.
const NAME_CHARS: usize = 64;
const EMAIL_CHARS: usize = 254;

/// The player's own Discord username and email, read-only. The username is the name the app shows
/// (Discord keeps it unique); the changeable Discord display name is not used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Profile {
    username: Option<String>,
    email: Option<String>,
}

impl Profile {
    /// Reads a Supabase user. Its Discord `name` is the username with the old discriminator
    /// ("alex#0"; "#0" means none, a real one like "#1234" stays because it is part of the unique name).
    /// `full_name` and `custom_claims.global_name` are the display name and are not read. Anything odd
    /// is left out.
    fn from_user(user: Option<&Value>) -> Self {
        let clean = |value: Option<&Value>, limit: usize| {
            let text = value?.as_str()?.trim();
            (!text.is_empty() && text.chars().count() <= limit && !text.chars().any(char::is_control)).then(|| text.to_owned())
        };
        let meta = user.and_then(|u| u.get("user_metadata"));
        let discord = user
            .and_then(|u| u.pointer("/app_metadata/providers"))
            .and_then(Value::as_array)
            .is_some_and(|all| all.iter().any(|p| p == "discord"))
            || user.and_then(|u| u.pointer("/app_metadata/provider")).is_some_and(|p| p == "discord");
        let username = discord
            .then(|| ["/name", "/preferred_username", "/user_name"].into_iter().find_map(|path| clean(meta.and_then(|m| m.pointer(path)), NAME_CHARS)))
            .flatten()
            .map(|name| match name.strip_suffix("#0") {
                Some(bare) if !bare.is_empty() => bare.to_owned(),
                _ => name,
            });
        let email = clean(user.and_then(|u| u.get("email")), EMAIL_CHARS).filter(|e| e.contains('@'));
        Self { username, email }
    }
}

/// The `account` answer: the account status and, for the signed-in player only, their Discord
/// username and email.
#[derive(Serialize)]
pub struct Reply {
    #[serde(flatten)]
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<String>,
}

/// Signed out (no status) means no reply, so never a name or an email.
fn reply(status: Option<Status>, session: &Option<Session>) -> Option<Reply> {
    let status = status?;
    let profile = session.as_ref().map(|s| s.profile.clone()).unwrap_or_default();
    Some(Reply {
        status,
        username: profile.username,
        email: profile.email,
    })
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Status,
    Email {
        email: String,
    },
    Verify {
        email: String,
        code: String,
    },
    Discord,
    Cancel,
    Accept {
        terms: String,
        privacy: String,
        confirmed: bool,
    },
    CommunityStats {
        enabled: bool,
    },
    CardNotice {
        notice: String,
        confirmed: bool,
    },
    SignOut,
}

struct Client {
    project: Project,
    entry: Arc<Entry>,
}

impl Client {
    fn new() -> Res<Self> {
        if !cfg!(any(target_os = "macos", target_os = "windows")) {
            return Err("Accounts require macOS or Windows.".into());
        }
        let id = PROJECT.ok_or(CONFIG)?;
        let project = Project::new(id, KEY.ok_or(CONFIG)?).map_err(|_| CONFIG)?;
        let entry = Entry::new("org.tcggym.desktop.refresh", id).map_err(|_| STORAGE)?;
        Ok(Self {
            project,
            entry: Arc::new(entry),
        })
    }

    async fn credential<T: Send + 'static>(
        &self,
        op: impl FnOnce(&Entry) -> keyring::Result<T> + Send + 'static,
    ) -> Res<Option<T>> {
        let entry = self.entry.clone();
        match tokio::task::spawn_blocking(move || op(&entry))
            .await
            .map_err(|_| STORAGE)?
        {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(STORAGE.into()),
        }
    }

    async fn clear(&self, session: &mut Option<Session>) -> Res<()> {
        *session = None;
        self.credential(Entry::delete_credential).await?;
        Ok(())
    }

    async fn exchange(
        &self,
        session: &mut Option<Session>,
        endpoint: &str,
        body: Value,
    ) -> Res<()> {
        let response = self
            .project
            .auth_post(endpoint)
            .json(&body)
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if !response.status().is_success() {
            if response.status().is_server_error() {
                return Err(NETWORK.into());
            }
            if endpoint == "token?grant_type=refresh_token"
                && matches!(response.status().as_u16(), 400 | 401)
            {
                self.clear(session).await?;
                return Ok(());
            }
            return Err("Sign-in failed. Try again with a new code or browser window.".into());
        }
        let tokens: Tokens = response.json().await.map_err(|_| NETWORK)?;
        self.store(session, tokens).await
    }

    async fn store(&self, session: &mut Option<Session>, tokens: Tokens) -> Res<()> {
        if tokens.access_token.is_empty()
            || tokens.refresh_token.is_empty()
            || tokens.expires_in <= 60
        {
            return Err(NETWORK.into());
        }
        let profile = Profile::from_user(tokens.user.as_ref());
        let refresh = tokens.refresh_token;
        self.credential(move |e| e.set_password(&refresh))
            .await?
            .ok_or(STORAGE)?;
        *session = Some(Session {
            owner: tokens.user.as_ref().and_then(|user| user.get("id")?.as_str()).map(str::to_owned),
            access: tokens.access_token,
            refresh_at: SystemTime::now() + Duration::from_secs(tokens.expires_in.min(3600) - 60),
            profile,
        });
        Ok(())
    }

    async fn restore(&self, session: &mut Option<Session>) -> Res<()> {
        if session
            .as_ref()
            .is_some_and(|s| s.refresh_at > SystemTime::now())
        {
            return Ok(());
        }
        // Keep the owner on a transient failure. The expired bearer still
        // cannot be used: every caller must complete restore first.
        if let Some(refresh) = self.credential(Entry::get_password).await? {
            self.exchange(
                session,
                "token?grant_type=refresh_token",
                json!({"refresh_token":refresh}),
            )
            .await?;
        } else {
            *session = None;
        }
        Ok(())
    }

    async fn sign_out(&self, session: &mut Option<Session>) -> Res<()> {
        // Local deletion must still work when refresh or server revocation fails.
        let restored = self.restore(session).await;
        let old = session.take();
        self.clear(session).await?;
        let revoked = match old {
            Some(s) => self
                .project
                .auth_post("logout?scope=local")
                .bearer_auth(s.access)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success()),
            None => restored.is_ok(),
        };
        if !revoked {
            return Err("Signed out on this device. Could not confirm server sign-out.".into());
        }
        Ok(())
    }

    async fn status(&self, session: &mut Option<Session>) -> Res<Option<Status>> {
        self.restore(session).await?;
        let Some(s) = session else { return Ok(None) };
        match self.project.status(&s.access).await {
            Ok(status) => Ok(Some(status)),
            Err(Error::Unauthorized) => {
                self.clear(session).await?;
                Ok(None)
            }
            Err(_) => Err(NETWORK.into()),
        }
    }
}

#[tauri::command]
pub async fn picture_notice() -> Option<String> {
    Client::new().ok()?.project.picture_notice().await
}

impl Accounts {
    /// Offline builds do not require accounts.
    /// A partial configuration or a disabled UI must never bypass the gate.
    pub async fn require_one_piece(&self) -> Res<()> {
        if PROJECT.is_none() && KEY.is_none() {
            return Ok(());
        }
        let mut session = self.session.lock().await;
        let status = Client::new()?.status(&mut session).await?.ok_or(REQUIRED)?;
        if status.card_notice_version.as_deref() == Some("card-notice-2") && !status.card_notice {
            return Err("Confirm the current picture notice first.".into());
        }
        if !status.one_piece {
            return Err(if status.accepted {
                "One Piece cards aren't available for this account."
            } else {
                REQUIRED
            }
            .into());
        }
        Ok(())
    }

    async fn run(&self, action: Action) -> Res<Option<Reply>> {
        if matches!(action, Action::Cancel) {
            if let Some(stop) = self.cancel.lock().await.take() {
                let _ = stop.send(());
            }
            return Ok(None);
        }
        let client = Client::new()?;
        let mut session = self.session.lock().await;
        match action {
            Action::Status => {}
            Action::SignOut => {
                client.sign_out(&mut session).await?;
                return Ok(None);
            }
            Action::Email { email } => {
                let response = client
                    .project
                    .auth_post("otp")
                    .json(&json!({"email":email.trim(),"create_user":true}))
                    .send()
                    .await
                    .map_err(|_| NETWORK)?;
                if !response.status().is_success() {
                    let error = "Could not send a code. Check the address and try again later.";
                    return Err(self.explain(error.into(), true).await);
                }
                return Ok(None);
            }
            Action::Verify { email, code } => {
                if let Err(error) = client
                    .exchange(
                        &mut session,
                        "verify",
                        json!({"email":email.trim(),"type":"email","token":code.trim()}),
                    )
                    .await
                {
                    return Err(self.explain(error, true).await);
                }
            }
            Action::Discord => {
                let (stop, cancelled) = oneshot::channel();
                *self.cancel.lock().await = Some(stop);
                let issuer = client.project.issuer();
                let result = tokio::select! {
                    result = browser::discord(&issuer) => result,
                    _ = cancelled => return Ok(None),
                };
                self.cancel.lock().await.take();
                let exchanged = match result {
                    Ok((code, verifier)) => {
                        client
                            .exchange(
                                &mut session,
                                "token?grant_type=pkce",
                                json!({"auth_code":code,"code_verifier":verifier}),
                            )
                            .await
                    }
                    Err(error) => Err(error),
                };
                if let Err(error) = exchanged {
                    return Err(self.explain(error, false).await);
                }
            }
            Action::Accept {
                terms,
                privacy,
                confirmed,
            } => {
                client.restore(&mut session).await?;
                let s = session.as_ref().ok_or(REQUIRED)?;
                client
                    .project
                    .rpc(
                        "accept_agreement",
                        &s.access,
                        json!({"terms":terms,"privacy":privacy,"confirmed":confirmed}),
                    )
                    .await
                    .map_err(
                        |_| "Could not record the agreement. Check for updates and try again.",
                    )?;
            }
            Action::CommunityStats { enabled } => {
                client.restore(&mut session).await?;
                let s = session.as_ref().ok_or(REQUIRED)?;
                client
                    .project
                    .rpc(
                        "set_community_stats",
                        &s.access,
                        json!({"enabled": enabled}),
                    )
                    .await
                    .map_err(
                        |_| "Could not save community sharing. Refresh your account and try again.",
                    )?;
            }
            Action::CardNotice { notice, confirmed } => {
                client.restore(&mut session).await?;
                let s = session.as_ref().ok_or(REQUIRED)?;
                client
                    .project
                    .rpc(
                        "accept_card_notice",
                        &s.access,
                        json!({"notice": notice, "confirmed": confirmed}),
                    )
                    .await
                    .map_err(
                        |_| "Could not record the card notice. Check for updates and try again.",
                    )?;
            }
            Action::Cancel => return Ok(None),
        }
        let status = client.status(&mut session).await?;
        Ok(reply(status, &session))
    }
}

/// The caller can page their own history, never select the viewer or supply a URL.
#[tauri::command]
pub async fn head_to_head(
    state: tauri::State<'_, Accounts>,
    pack: String,
    opponent: Option<String>,
    before: Option<String>,
) -> Res<Value> {
    let access = state.room_access().await?.ok_or(REQUIRED)?;
    let project = Project::new(PROJECT.ok_or(CONFIG)?, KEY.ok_or(CONFIG)?).map_err(|_| CONFIG)?;
    project
        .rpc(
            "head_to_head",
            &access,
            json!({"game_pack":pack,"opponent_key":opponent,"before_key":before}),
        )
        .await
        .map_err(|_| NETWORK)?
        .json()
        .await
        .map_err(|_| NETWORK.into())
}

#[tauri::command]
pub async fn account(state: tauri::State<'_, Accounts>, action: Action) -> Res<Option<Reply>> {
    state.run(action).await
}

/// Which sign-in methods to show. Never fails: an unreachable check shows both.
#[tauri::command]
pub async fn account_methods(state: tauri::State<'_, Accounts>) -> Res<Methods> {
    Ok(state.methods(false).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyring::mock::MockCredential;

    fn methods(reply: &str) -> Methods {
        Methods::from_settings(serde_json::from_str::<Value>(reply).ok().as_ref())
    }

    #[test]
    fn reads_sign_in_methods_from_auth_settings() {
        let both = Methods {
            email: true,
            discord: true,
        };
        // Shape of a real answer, trimmed.
        let on = r#"{"external":{"anonymous_users":false,"discord":true,"email":true,"phone":false},"disable_signup":false,"mailer_autoconfirm":false}"#;
        assert_eq!(methods(on), both);
        assert_eq!(
            methods(r#"{"external":{"discord":true,"email":false}}"#),
            Methods {
                email: false,
                discord: true
            }
        );
        assert_eq!(
            methods(r#"{"external":{"discord":false,"email":true}}"#),
            Methods {
                email: true,
                discord: false
            }
        );
        assert_eq!(
            methods(r#"{"external":{"discord":false,"email":false}}"#),
            Methods {
                email: false,
                discord: false
            }
        );
        // Endpoint down: no answer at all.
        assert_eq!(Methods::from_settings(None), both);
        // Malformed answers never hide a method.
        for bad in [
            "not json",
            "null",
            "[]",
            r#""external""#,
            r#"{}"#,
            r#"{"external":null}"#,
            r#"{"external":"email"}"#,
            r#"{"external":{"email":"false","discord":0}}"#,
            r#"{"external":{}}"#,
        ] {
            assert_eq!(methods(bad), both, "{bad}");
        }
    }

    #[test]
    fn explains_a_method_switched_off_mid_sign_in() {
        let m = |email, discord| Methods { email, discord };
        assert_eq!(m(false, true).paused(true), Some(EMAIL_PAUSED));
        assert_eq!(m(false, true).paused(false), None);
        assert_eq!(m(true, false).paused(false), Some(DISCORD_PAUSED));
        assert_eq!(m(true, false).paused(true), None);
        assert_eq!(m(false, false).paused(true), Some(ALL_PAUSED));
        assert_eq!(m(false, false).paused(false), Some(ALL_PAUSED));
        assert_eq!(m(true, true).paused(true), None);
    }

    #[tokio::test]
    async fn caches_the_answer_and_falls_back_to_both() {
        let accounts = Accounts::default();
        if PROJECT.is_some() {
            return; // Only unconfigured test builds are known to have no answer.
        }
        assert_eq!(accounts.methods(false).await, Methods::default());
        let fixed = Methods {
            email: false,
            discord: true,
        };
        *accounts.methods.lock().await = Some((Instant::now(), METHODS_FRESH, fixed));
        assert_eq!(accounts.methods(false).await, fixed);
        *accounts.methods.lock().await =
            Some((Instant::now() - METHODS_FRESH, METHODS_FRESH, fixed));
        assert_eq!(accounts.methods(false).await, Methods::default());
    }

    #[tokio::test]
    async fn persists_only_refresh_and_replaces_it_on_rotation() {
        let entry = Entry::new_with_credential(Box::<MockCredential>::default());
        let client = Client {
            entry: Arc::new(entry),
            project: Project::new("test", "sb_publishable_test").unwrap(),
        };
        let mut session = None;
        client.restore(&mut session).await.unwrap();
        assert!(session.is_none());
        for suffix in ["first", "rotated"] {
            let tokens = Tokens {
                access_token: format!("short-{suffix}"),
                refresh_token: format!("long-{suffix}"),
                expires_in: 900,
                user: None,
            };
            client.store(&mut session, tokens).await.unwrap();
            client.restore(&mut session).await.unwrap();
            assert_eq!(session.as_ref().unwrap().access, format!("short-{suffix}"));
            assert_eq!(
                client.entry.get_password().unwrap(),
                format!("long-{suffix}")
            );
        }
        client.clear(&mut session).await.unwrap();
        assert!(session.is_none());
        assert!(matches!(
            client.entry.get_password(),
            Err(keyring::Error::NoEntry)
        ));
        client.sign_out(&mut session).await.unwrap();
    }

    #[tokio::test]
    async fn temporary_refresh_failure_preserves_the_signed_in_owner() {
        let mock = MockCredential::default();
        mock.set_error(keyring::Error::Invalid("mock".into(), "temporary".into()));
        let client = Client {
            entry: Arc::new(Entry::new_with_credential(Box::new(mock))),
            project: Project::new("test", "sb_publishable_test").unwrap(),
        };
        let mut expired = session(Profile::default());
        expired.as_mut().unwrap().owner = Some("current".into());
        assert!(client.restore(&mut expired).await.is_err());
        assert_eq!(expired.unwrap().owner.as_deref(), Some("current"));
    }

    #[tokio::test]
    async fn no_session_if_store_fails() {
        let mock = MockCredential::default();
        mock.set_error(keyring::Error::Invalid(
            "mock".into(),
            "private detail".into(),
        ));
        let client = Client {
            entry: Arc::new(Entry::new_with_credential(Box::new(mock))),
            project: Project::new("test", "sb_publishable_test").unwrap(),
        };
        let mut session = None;
        let result = client
            .store(
                &mut session,
                Tokens {
                    access_token: "short".into(),
                    refresh_token: "long".into(),
                    expires_in: 900,
                    user: None,
                },
            )
            .await;
        assert_eq!(result.unwrap_err(), STORAGE);
        assert!(session.is_none());
    }

    #[tokio::test]
    async fn stale_replay_owner_cannot_publish_a_download() {
        let accounts = Accounts::default();
        *accounts.session.lock().await = Some(Session {
            owner: Some("current".into()),
            access: "test".into(),
            refresh_at: SystemTime::now(),
            profile: Profile::default(),
        });
        assert!(accounts.with_replay_owner("previous", || -> Res<()> {
            panic!("stale replay must not be installed");
        }).await.is_err());
        assert_eq!(accounts.with_replay_owner("current", || Ok(42)).await.unwrap(), 42);
        *accounts.session.lock().await = None;
        assert!(accounts.with_replay_owner("current", || Ok(42)).await.is_err());
    }

    fn status() -> Status {
        serde_json::from_value(json!({"public_id": "a".repeat(64), "accepted": true, "invited": false,
            "online": true, "one_piece": true, "community_stats": false})).unwrap()
    }

    fn session(profile: Profile) -> Option<Session> {
        Some(Session { owner: None, access: "short".into(), refresh_at: SystemTime::now(), profile })
    }

    #[test]
    fn reads_the_discord_username_and_email_from_the_signed_in_user() {
        // Shape of a Supabase user after Discord sign-in, trimmed.
        let discord = json!({"email": "alex@example.com", "app_metadata": {"provider": "discord", "providers": ["discord"]},
            "user_metadata": {"custom_claims": {"global_name": "Alex!"}, "full_name": "Alex!", "name": "alex_tcg#0", "provider_id": "1"}});
        assert_eq!(Profile::from_user(Some(&discord)), Profile { username: Some("alex_tcg".into()), email: Some("alex@example.com".into()) });
        // A pre-2023 Discord name keeps its discriminator: that is what makes it unique.
        let legacy = json!({"email": "", "app_metadata": {"providers": ["email", "discord"]}, "user_metadata": {"name": "karan#1234"}});
        assert_eq!(Profile::from_user(Some(&legacy)), Profile { username: Some("karan#1234".into()), email: None });
        // The display name alone is never used as the username.
        let display_only = json!({"app_metadata": {"provider": "discord"}, "user_metadata": {"full_name": "Robin", "custom_claims": {"global_name": "Robin"}}});
        assert_eq!(Profile::from_user(Some(&display_only)).username, None);
        // An email-code account has an email and no username, even if its metadata has a name.
        let email = json!({"email": "player@example.com", "app_metadata": {"provider": "email"}, "user_metadata": {"name": "chosen"}});
        assert_eq!(Profile::from_user(Some(&email)), Profile { username: None, email: Some("player@example.com".into()) });
        for odd in [json!(null), json!("x"), json!({"email": 7, "app_metadata": {"provider": "discord"}, "user_metadata": "x"}),
            json!({"email": "no-at-sign", "app_metadata": {"provider": "discord"}, "user_metadata": {"name": "a\u{7}b"}}),
            json!({"app_metadata": {"provider": "discord"}, "user_metadata": {"name": "x".repeat(65)}}),
            json!({"app_metadata": {"provider": "discord"}, "user_metadata": {"name": "#0"}})] {
            let profile = Profile::from_user(Some(&odd));
            assert!(profile.email.is_none(), "{odd}");
            assert!(profile.username.as_deref().is_none_or(|n| n == "#0"), "{odd}");
        }
        assert_eq!(Profile::from_user(None), Profile::default());
    }

    #[test]
    fn the_reply_has_a_name_and_email_only_when_signed_in() {
        let me = Profile { username: Some("alex_tcg".into()), email: Some("alex@example.com".into()) };
        // Signed out: no reply at all, so no email.
        assert!(reply(None, &session(me.clone())).is_none());
        assert!(reply(None, &None).is_none());
        let signed_in = serde_json::to_value(reply(Some(status()), &session(me)).unwrap()).unwrap();
        assert_eq!(signed_in["username"], "alex_tcg");
        assert_eq!(signed_in["email"], "alex@example.com");
        assert_eq!(signed_in["public_id"], "a".repeat(64));
        assert_eq!(signed_in["online"], true);
        let unnamed = serde_json::to_value(reply(Some(status()), &session(Profile::default())).unwrap()).unwrap();
        assert!(unnamed.get("username").is_none() && unnamed.get("email").is_none());
        let lost = serde_json::to_value(reply(Some(status()), &None).unwrap()).unwrap();
        assert!(lost.get("email").is_none());
    }

    #[tokio::test]
    async fn a_token_answer_keeps_the_profile_in_memory_only() {
        let entry = Entry::new_with_credential(Box::<MockCredential>::default());
        let client = Client {
            entry: Arc::new(entry),
            project: Project::new("test", "sb_publishable_test").unwrap(),
        };
        let mut session = None;
        let tokens: Tokens = serde_json::from_value(json!({"access_token": "short", "refresh_token": "long", "expires_in": 900,
            "token_type": "bearer", "user": {"email": "alex@example.com", "app_metadata": {"provider": "discord"}, "user_metadata": {"name": "alex_tcg#0"}}})).unwrap();
        client.store(&mut session, tokens).await.unwrap();
        assert_eq!(session.as_ref().unwrap().profile.email.as_deref(), Some("alex@example.com"));
        assert_eq!(session.as_ref().unwrap().profile.username.as_deref(), Some("alex_tcg"));
        // Only the refresh token is written to the credential store.
        assert_eq!(client.entry.get_password().unwrap(), "long");
        // A token answer without a user (older servers) still signs in, with no name.
        let bare: Tokens = serde_json::from_value(json!({"access_token": "a", "refresh_token": "b", "expires_in": 900})).unwrap();
        client.store(&mut session, bare).await.unwrap();
        assert_eq!(session.as_ref().unwrap().profile, Profile::default());
    }
}
