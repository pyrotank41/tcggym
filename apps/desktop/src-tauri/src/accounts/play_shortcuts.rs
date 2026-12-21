//! Account-scoped shortcuts to reviewed directory listings.
use super::{Accounts, Client, NETWORK, REQUIRED};
use crate::Res;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Edit {
    listing: String,
    added: bool,
}

#[tauri::command]
pub async fn play_shortcuts(
    state: tauri::State<'_, Accounts>,
    owner: String,
    edit: Option<Edit>,
) -> Res<Vec<String>> {
    if edit
        .as_ref()
        .is_some_and(|e| e.listing == "built-in" || !crate::links::tag_ok(&e.listing))
    {
        return Err("Invalid listing ID.".into());
    }
    let client = Client::new()?;
    let mut session = state.session.lock().await;
    client.restore(&mut session).await?;
    let token = session.as_ref().ok_or(REQUIRED)?;
    client
        .project
        .rpc(
            "sync_play_shortcuts",
            &token.access,
            json!({
                "expected_owner": owner,
                "listing": edit.as_ref().map(|e| &e.listing),
                "added": edit.map(|e| e.added),
            }),
        )
        .await
        .map_err(|_| NETWORK)?
        .json()
        .await
        .map_err(|_| NETWORK.into())
}
