//! One departure per account. The marker replaces the existing restore value in
//! the same credential slot, so a crash cannot turn a leave back into a restore.
use super::*;
use serde::Serialize;
use tcggym_server::{NO_ROOM, SEAT_REPLACED};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) enum Departure {
    Lobby,
    Game { revision: u64 },
    Between,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    leaving: Departure,
    credential: String,
}

pub(super) fn gone(error: &str) -> bool {
    matches!(error, NO_ROOM | SEAT_REPLACED)
}

impl Departure {
    async fn deliver(self, seat: &Seat, access: Option<&str>) -> Res<()> {
        match self {
            Self::Lobby => {
                let status = seat.status().await?;
                // Never turn an old lobby confirmation into a concession.
                if status.started {
                    return Ok(());
                }
                // Targeted invitations use a different withdrawal request.
                seat.cancel_invite().await?;
                if status.program_id.is_some() || status.programs.iter().any(Option::is_some) {
                    return Ok(());
                }
                match seat.leave_lobby().await {
                    // A program-code lobby has no withdrawal command.
                    Err(e) if e == "Room full or position changed. Read the position again." => {
                        Ok(())
                    }
                    result => result,
                }
            }
            Self::Game { revision } => {
                // The opponent may have moved, or the last reply may have been lost.
                let Some(board) = seat.read().await? else {
                    return Ok(());
                };
                if board.revision < revision {
                    return Err(tcggym_server::TROUBLE.into());
                }
                if !board.finished() {
                    seat.abandon(board.revision).await?;
                    return Ok(());
                }
                if seat.status().await?.session_id.is_none() {
                    return Ok(());
                }
                Self::between(seat, access).await
            }
            Self::Between => Self::between(seat, access).await,
        }
    }

    async fn between(seat: &Seat, access: Option<&str>) -> Res<()> {
        let view = seat.session_read(endpoint()).await?;
        if view.ending.is_some() || view.next.is_some() {
            return Ok(());
        }
        seat.session_act(endpoint(), SessionAction::Leave, access)
            .await
    }
}

pub(super) async fn queue(rooms: &Rooms, id: u64, leaving: Departure) -> Res<Value> {
    let mut registry = rooms.0.lock().await;
    let Some((current, entry)) = &registry.live else {
        return Ok(Value::Null);
    };
    if *current != id {
        return Ok(Value::Null);
    }
    let seat = registry.active.get(&id).ok_or("Room closed.")?.0.clone();
    if let Some(saved) = entry {
        let entry = saved.entry.clone();
        if credential(entry.clone(), keyring::Entry::get_password)
            .await?
            .as_ref()
            != Some(&saved.value)
        {
            return Err(STORE.into());
        }
        let marker = serde_json::to_string(&Pending {
            leaving,
            credential: saved.value.clone(),
        })
        .map_err(|_| STORE)?;
        credential(entry, move |e| e.set_password(&marker))
            .await?
            .ok_or(STORE)?;
    } else {
        // Development loopback seats have no account or relaunch credential.
        tokio::spawn(async move {
            loop {
                match tokio::time::timeout(Duration::from_secs(2), leaving.deliver(&seat, None))
                    .await
                {
                    Ok(Ok(())) => break,
                    Ok(Err(e)) if gone(&e) => break,
                    _ => tokio::time::sleep(Duration::from_secs(2)).await,
                }
            }
        });
    }
    registry.live = None;
    registry.active.remove(&id);
    Ok(Value::Null)
}

// Caller holds the admission lock. A delayed retry can never erase a newer seat.
pub(super) async fn drain(
    entry: Arc<keyring::Entry>,
    access: Option<&str>,
    decode: impl FnOnce(&str) -> Res<Arc<Seat>>,
) -> Res<Option<String>> {
    let Some(saved) = credential(entry.clone(), keyring::Entry::get_password).await? else {
        return Ok(None);
    };
    let Ok(pending) = serde_json::from_str::<Pending>(&saved) else {
        return Ok(Some(saved));
    };
    let seat = decode(&pending.credential)?;
    match tokio::time::timeout(
        Duration::from_secs(2),
        pending.leaving.deliver(&seat, access),
    )
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(e)) if gone(&e) => {}
        _ => return Err(tcggym_server::TROUBLE.into()),
    }
    forget_if_current(entry, &saved).await?;
    Ok(None)
}

pub(super) async fn forget_if_current(entry: Arc<keyring::Entry>, saved: &str) -> Res<()> {
    if credential(entry.clone(), keyring::Entry::get_password)
        .await?
        .as_deref()
        == Some(saved)
    {
        credential(entry, keyring::Entry::delete_credential).await?;
    }
    Ok(())
}
