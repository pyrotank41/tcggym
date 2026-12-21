//! Opt-in friend sessions. The v2 admission, position and manifest remain strict.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SessionSetup {
    pub manifest: Manifest,
    pub timer: Timer,
    #[serde(default)]
    pub rewind: bool,
    #[serde(default = "default_rewind_limit")]
    pub rewind_limit: Option<u8>,
    pub post_game_reveal: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionOffer {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub share_record: bool,
    #[serde(default)]
    pub reply: Option<InviteStatus>,
    pub id: String,
    pub from: usize,
    pub beta: bool,
    pub setup: SessionSetup,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionGame {
    pub code: String,
    pub beta: bool,
    pub winner: Option<usize>,
    pub reason: String,
    pub setup: SessionSetup,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionView {
    pub program_id: Option<String>,
    pub id: String,
    pub names: [Option<String>; 2],
    pub score: [i32; 2],
    pub game_count: i32,
    pub content_version: i32,
    pub games: Vec<SessionGame>,
    pub messages: Vec<Annotation>,
    pub setup: SessionSetup,
    pub beta: bool,
    pub offer: Option<SessionOffer>,
    pub offer_ms: i64,
    pub idle_ms: i64,
    pub break_ms: i64,
    pub present: bool,
    pub next: Option<String>,
    pub ending: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionAction {
    Offer {
        setup: SessionSetup,
        deck: Deck,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program_deck: Option<Deck>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        share_record: bool,
    },
    Cancel {
        offer: String,
    },
    Accept {
        offer: String,
        deck: Deck,
    },
    Message {
        id: u32,
        #[serde(deserialize_with = "message_text")]
        text: String,
    },
    Stay,
    Leave,
}

/// Published by the registered account for one exact referee manifest.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProgramDeck {
    pub id: String,
    #[serde(deserialize_with = "program_deck_name")]
    pub name: String,
    pub deck: Deck,
}

fn program_deck_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(plain_text::<D::Error>(String::deserialize(d)?, 80)?
        .trim()
        .to_owned())
}

impl Seat {
    pub async fn program_decks(
        address: &str,
        access: &str,
        program: &str,
        manifest: Manifest,
    ) -> Result<Vec<ProgramDeck>, String> {
        let (client, endpoint) = connection(address)?;
        with_access(
            &client,
            &endpoint,
            Request::ProgramDecks {
                program: program.into(),
                manifest,
            },
            Some(access),
        )
        .await
    }

    pub async fn set_program_decks(
        address: &str,
        access: &str,
        manifest: Manifest,
        decks: Vec<ProgramDeck>,
    ) -> Result<(), String> {
        let (client, endpoint) = connection(address)?;
        with_access(
            &client,
            &endpoint,
            Request::SetProgramDecks { manifest, decks },
            Some(access),
        )
        .await
    }

    /// An old referee rejects this unknown read-only action before admission.
    pub async fn session_catalog(
        address: &str,
        pack: &str,
        access: Option<&str>,
    ) -> Result<Vec<Manifest>, String> {
        let (client, endpoint) = connection(address)?;
        with_access(
            &client,
            &endpoint,
            Request::SessionCatalog { pack: pack.into() },
            access,
        )
        .await
    }

    pub async fn enter_session(
        address: &str,
        game: &Game,
        deck: Deck,
        code: Option<String>,
        name: Option<String>,
        access: Option<&str>,
    ) -> Result<Self, String> {
        Self::enter_session_with(
            address,
            game,
            deck,
            code,
            name,
            access,
            false,
            Some(0),
            None,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn enter_session_with(
        address: &str,
        game: &Game,
        deck: Deck,
        code: Option<String>,
        name: Option<String>,
        access: Option<&str>,
        rewind: bool,
        rewind_limit: Option<u8>,
        timer: Option<Timer>,
        requested_program: Option<String>,
        program_deck: Option<Deck>,
    ) -> Result<Self, String> {
        let targeted = requested_program.is_some();
        let (client, endpoint) = connection(address)?;
        let manifest = Manifest::new(game);
        let admission: Admission = with_access(
            &client,
            &endpoint,
            Request::SessionEnter {
                requested_program,
                program_deck,
                rewind,
                rewind_limit,
                timer,
                manifest: manifest.clone(),
                deck,
                code,
                name,
            },
            access,
        )
        .await?;
        admission.check()?;
        Ok(Self {
            client,
            endpoint,
            admission,
            manifest,
            targeted,
            next: AtomicU64::new(1),
            #[cfg(feature = "host")]
            events: Default::default(),
        })
    }

    pub async fn edit_session(
        &self,
        address: &str,
        generation: u64,
        setup: SessionSetup,
        deck: Deck,
        access: Option<&str>,
    ) -> Result<Self, String> {
        let (client, endpoint) = connection(address)?;
        let manifest = setup.manifest.clone();
        let admission: Admission = with_access(
            &client,
            &endpoint,
            Request::EditSession {
                key: self.admission.key.clone(),
                generation,
                setup,
                deck,
            },
            access,
        )
        .await?;
        admission.check()?;
        if self.number() != 0 || admission.seat != 0 {
            return Err(BAD.into());
        }
        Ok(Self {
            client,
            endpoint,
            admission,
            manifest,
            targeted: false,
            next: AtomicU64::new(1),
            #[cfg(feature = "host")]
            events: Default::default(),
        })
    }

    pub async fn session_read(&self, address: &str) -> Result<SessionView, String> {
        self.session_changes(address, None).await
    }

    /// If the version is unchanged, reuse the cached games and messages.
    pub async fn session_changes(
        &self,
        address: &str,
        known: Option<i32>,
    ) -> Result<SessionView, String> {
        let (_, endpoint) = connection(address)?;
        call(
            &self.client,
            &endpoint,
            Request::SessionRead {
                known,
                key: self.admission.key.clone(),
            },
        )
        .await
    }

    pub async fn session_act(
        &self,
        address: &str,
        action: SessionAction,
        access: Option<&str>,
    ) -> Result<(), String> {
        let (client, endpoint) = connection(address)?;
        with_access(
            &client,
            &endpoint,
            Request::SessionAct {
                key: self.admission.key.clone(),
                change: action,
            },
            access,
        )
        .await
    }

    /// Both players independently recover their own fresh admission. A dropped
    /// reply can be retried with the same proof, never with the invitation.
    pub async fn session_next(
        &self,
        address: &str,
        next: &str,
        manifest: Manifest,
        access: Option<&str>,
    ) -> Result<Self, String> {
        let (client, endpoint) = connection(address)?;
        let admission: Admission = with_access(
            &client,
            &endpoint,
            Request::SessionClaim {
                key: self.admission.key.clone(),
                next: next.into(),
                manifest: manifest.clone(),
            },
            access,
        )
        .await?;
        admission.check()?;
        if admission.seat != self.number() || admission.key.code != next || next == self.code() {
            return Err(BAD.into());
        }
        Ok(Self {
            client,
            endpoint,
            admission,
            manifest,
            targeted: false,
            next: AtomicU64::new(1),
            #[cfg(feature = "host")]
            events: Default::default(),
        })
    }

    pub async fn stay_lobby(&self) -> Result<RoomStatus, String> {
        call(
            &self.client,
            &self.endpoint,
            Request::StayLobby {
                key: self.admission.key.clone(),
            },
        )
        .await
    }

    pub async fn leave_lobby(&self) -> Result<(), String> {
        call(
            &self.client,
            &self.endpoint,
            Request::LeaveLobby {
                key: self.admission.key.clone(),
            },
        )
        .await
    }
}
