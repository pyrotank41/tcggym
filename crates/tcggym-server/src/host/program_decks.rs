//! A publication replaces one exact menu. Readers never see a partial edit.
use super::*;
use serde_json::json as value;
use std::collections::HashSet;

fn validate(files: &[(String, String)], manifest: &Manifest, decks: &[ProgramDeck]) -> Result<()> {
    if decks.len() > 32 {
        return Err(INVALID);
    }
    if decks.is_empty() {
        return Ok(());
    }
    let mut ids = HashSet::new();
    let mut overlay = files.to_vec();
    for (index, entry) in decks.iter().enumerate() {
        let Deck::List { cards } = &entry.deck else {
            return Err(INVALID);
        };
        if !(1..=48).contains(&entry.id.len())
            || !entry.id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || !ids.insert(&entry.id)
            || cards.is_empty()
            || cards.iter().any(|(_, count)| *count == 0)
            // Keep space in a normal invitation for the person's own deck and setup.
            || serde_json::to_vec(&entry.deck).map_err(|_| INVALID)?.len() > 1536
        {
            return Err(INVALID);
        }
        // Never use an app-provided ID as a filename or public recipe ID.
        overlay.push(record::recipe_file(
            &format!("room-recommendation-{index}"),
            &manifest.format,
            cards,
        ));
    }
    // Check all recipes in one load with the same pinned files as admission.
    Game::load(&overlay).map_err(|_| INVALID)?;
    Ok(())
}

impl Server {
    pub(super) async fn program_decks(
        &self,
        program: &str,
        manifest: &Manifest,
    ) -> Result<Vec<u8>> {
        if !self.sessions {
            return Err(Status::BAD_REQUEST);
        }
        self.catalog(manifest).ok_or(INVALID)?;
        let store = self.store.as_ref().ok_or(FULL)?;
        let sql = store.records.sql(
            "select d.decks from game.programs p left join game.program_decks d
               on d.program_id=p.id and d.publisher=p.account_id and d.manifest=$2 where p.id=$1",
        );
        let row = store
            .db
            .query_opt(&sql, &[&program, &value!(manifest)])
            .await
            .map_err(|_| FULL)?
            .ok_or(Status::NOT_FOUND)?;
        let decks: Option<serde_json::Value> = row.get(0);
        json(&decks.unwrap_or_else(|| value!([])))
    }

    pub(super) async fn publish_decks(
        &self,
        owner: &str,
        program: &str,
        manifest: Manifest,
        decks: Vec<ProgramDeck>,
    ) -> Result<Vec<u8>> {
        if !self.sessions {
            return Err(Status::BAD_REQUEST);
        }
        let store = self.store.as_ref().ok_or(FULL)?;
        let files = self.catalog(&manifest).ok_or(INVALID)?.files.clone();
        // The referee is single-threaded. Never block play or queue pack loads.
        let permit = self
            .deck_publisher
            .clone()
            .try_acquire_owned()
            .map_err(|_| Status::TOO_MANY_REQUESTS)?;
        let (_permit, manifest, decks) = tokio::task::spawn_blocking(move || {
            validate(&files, &manifest, &decks)?;
            Ok::<_, Status>((permit, value!(manifest), value!(decks)))
        })
        .await
        .map_err(|_| FULL)??;
        let sql = store.records.sql(
            "insert into game.program_decks(program_id,publisher,manifest,decks)
             select id,account_id,$3,$4 from game.programs where id=$1 and account_id=$2
             on conflict(program_id,manifest) do update set publisher=excluded.publisher,decks=excluded.decks"
        );
        if store
            .db
            .execute(&sql, &[&program, &owner, &manifest, &decks])
            .await
            .map_err(|_| FULL)?
            != 1
        {
            return Err(Status::FORBIDDEN);
        }
        json(&())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(in crate::host) fn example(game: &Game) -> ProgramDeck {
        let mut counts = std::collections::BTreeMap::new();
        let deck = game
            .decks
            .iter()
            .find(|d| d.format.as_deref() == room_format(game))
            .unwrap();
        for &i in &deck.cards {
            *counts.entry(game.cards[i].id.clone()).or_insert(0) += 1;
        }
        ProgramDeck {
            id: "sample".into(),
            name: "Sample".into(),
            deck: Deck::List {
                cards: counts.into_iter().collect(),
            },
        }
    }

    #[test]
    fn recommendations_are_plain_text_and_closed_to_extra_fields() {
        let mut entry = value!({"id":"a","name":"  A\u{202e}\nB  ","deck":{"cards":[["a",1]]}});
        let decoded: ProgramDeck = serde_json::from_value(entry.clone()).unwrap();
        assert_eq!(decoded.name, "AB");
        for name in [" ", "\u{2068}", &"a".repeat(81)] {
            entry["name"] = value!(name);
            assert!(serde_json::from_value::<ProgramDeck>(entry.clone()).is_err());
        }
        entry["name"] = value!("Safe");
        entry["link"] = value!("extra");
        assert!(serde_json::from_value::<ProgramDeck>(entry).is_err());
    }

    #[test]
    fn validate_full_menu_once_against_pinned_files() {
        let server = Server::public_packs().unwrap();
        let cat = server
            .catalogs
            .iter()
            .find(|c| !c.game.decks.is_empty())
            .unwrap();
        let m = Manifest::new(&cat.game);
        let entry = example(&cat.game);
        let mut entries: Vec<_> = (0..32)
            .map(|i| ProgramDeck {
                id: format!("menu-{i}"),
                ..entry.clone()
            })
            .collect();
        let check = |decks: &[ProgramDeck]| validate(&cat.files, &m, decks);
        check(&[]).unwrap();
        check(&entries).unwrap();
        let bulk = serde_json::to_vec(&Request::SetProgramDecks {
            manifest: m.clone(),
            decks: entries.clone(),
        })
        .unwrap();
        assert!(bulk.len() <= PROGRAM_DECK_LIMIT);
        entries.push(entry.clone());
        assert_eq!(check(&entries), Err(INVALID));
        entries.pop();
        entries[5].id = entries[0].id.clone();
        assert_eq!(check(&entries), Err(INVALID));
        entries[5].id = "two words".into();
        assert_eq!(check(&entries), Err(INVALID));
        entries[5] = entry;
        entries[5].deck = Deck::Registered(cat.game.decks[0].id.clone());
        assert_eq!(check(&entries), Err(INVALID));
        entries[5].deck = Deck::List {
            cards: vec![("missing".into(), 1)],
        };
        assert_eq!(check(&entries), Err(INVALID));
    }

    #[tokio::test]
    async fn larger_requests_are_only_for_app_publication() {
        let mut server = Server::public_packs().unwrap().with_sessions(true);
        server.gate = Gate::Fixture(vec!["visitor".into()]);
        let manifest = Manifest::new(&server.catalogs[0].game);
        let (address, task) = super::super::tests::listen(&server, 0).await;
        let (client, endpoint) = connection(&address).unwrap();
        let post = |req: Request, size| {
            let mut bytes = serde_json::to_vec(&req).unwrap();
            bytes.resize(size, b' ');
            client
                .post(&endpoint)
                .bearer_auth("fixture-0")
                .header("Content-Type", "application/json")
                .body(bytes)
                .send()
        };
        let publication = || Request::SetProgramDecks {
            manifest: manifest.clone(),
            decks: vec![],
        };
        assert_eq!(
            post(Request::Programs, REQUEST_LIMIT + 1)
                .await
                .unwrap()
                .status(),
            Status::PAYLOAD_TOO_LARGE
        );
        assert_eq!(
            post(publication(), PROGRAM_DECK_LIMIT)
                .await
                .unwrap()
                .status(),
            Status::FORBIDDEN
        );
        assert_eq!(
            post(publication(), PROGRAM_DECK_LIMIT + 1)
                .await
                .unwrap()
                .status(),
            Status::PAYLOAD_TOO_LARGE
        );
        task.abort();
    }

    #[tokio::test]
    async fn publication_requires_the_registered_account() {
        let server = Server::public_packs().unwrap().with_sessions(true);
        let manifest = Manifest::new(&server.catalogs[0].game);
        let write = || Request::SetProgramDecks {
            manifest: manifest.clone(),
            decks: vec![],
        };
        assert_eq!(
            server.handle(write(), None).await,
            Err(Status::UNAUTHORIZED)
        );
        assert_eq!(
            server.handle(write(), Some("visitor".into())).await,
            Err(Status::FORBIDDEN)
        );
        let spoof = value!({"action":"set_program_decks","program":"another","manifest":manifest,"decks":[]});
        assert!(serde_json::from_value::<Request>(spoof).is_err());
    }
}

#[cfg(test)]
pub(super) use tests::example;
