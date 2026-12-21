//! A desktop connection owns one ephemeral referee. The human is seated
//! before the listener starts. Only a program can redeem its invitation.
use super::*;

pub struct LocalRoom {
    task: tokio::task::JoinHandle<std::io::Result<()>>,
    address: String,
}

impl Drop for LocalRoom {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl LocalRoom {
    pub fn address(&self) -> &str {
        &self.address
    }

    pub async fn open(
        files: Vec<(String, String)>,
        deck: Deck,
    ) -> std::result::Result<(Self, Seat), String> {
        Self::open_with_rewind(files, deck, Some(0)).await
    }

    pub async fn open_with_rewind(
        files: Vec<(String, String)>,
        deck: Deck,
        limit: Option<u8>,
    ) -> std::result::Result<(Self, Seat), String> {
        let selected = Game::load(&files).map_err(|e| e.to_string())?;
        if !matches!(limit, Some(0 | 2 | 5) | None)
            || (limit != Some(0) && !selected.supports_rewind())
        {
            return Err(MISMATCH.into());
        }
        let mut server = Server::from_catalogs_where([files], beta_format(&selected))?;
        let catalog = server.catalog(&Manifest::new(&selected)).ok_or(MISMATCH)?;
        let game = catalog.game.clone();
        let files = catalog.files.clone();
        let manifest = Manifest::new(&game);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| OFFLINE)?;
        let address = listener.local_addr().map_err(|_| OFFLINE)?.to_string();
        let (client, endpoint) = connection(&address)?;
        let entropy = "Cannot generate a private room key.";
        let invite = code().map_err(|_| entropy)?;
        let key = Key {
            code: code().map_err(|_| entropy)?,
            token: token().map_err(|_| entropy)?,
        };
        let mut room = Room::new(
            game,
            files,
            manifest.clone(),
            Some(invite.clone()),
            Some(1),
            false,
            0,
        )
        .map_err(|_| entropy)?;
        room = room.with_rewind(limit != Some(0), limit);
        room.join(
            0,
            Member {
                program_id: None,
                owner: None,
                digest: digest(&key.token),
                deck,
                program: None,
            },
            0,
        )
        .map_err(|_| "Check your deck against the selected format.")?;
        server.rooms.lock().await.insert(key.code.clone(), room);
        server.gate = Gate::Local { invite };
        let seat = Seat {
            targeted: false,
            client,
            endpoint,
            manifest,
            admission: Admission { seat: 0, key },
            next: AtomicU64::new(1),
            #[cfg(feature = "host")]
            events: Default::default(),
        };
        let task = tokio::spawn(server.listen(listener));
        Ok((Self { task, address }, seat))
    }
}

impl Server {
    pub(super) async fn local_record(&self, code: &str, key: Option<&Key>) -> Result<Vec<u8>> {
        let key = key.filter(|k| k.code == code).ok_or(Status::FORBIDDEN)?;
        let rooms = self.rooms.lock().await;
        let room = rooms
            .get(code)
            .filter(|r| !r.expired(self.now()))
            .ok_or(Status::NOT_FOUND)?;
        let viewer = room.seat(key)?;
        if room.meta.program_seat == Some(viewer)
            && room.meta.chosen_program.as_deref() != Some(code)
        {
            return Err(Status::FORBIDDEN);
        }
        room.record_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn single_use_invite_and_explicit_per_match_record_release() {
        let files: Vec<_> = tcggym_app::ONEPIECE_FILES
            .iter()
            .map(|(name, text)| (name.to_string(), text.to_string()))
            .collect();
        let game = Game::load(&files).unwrap();
        for share in [false, true] {
            let (listener, person) =
                LocalRoom::open(files.clone(), Deck::Registered("test-red".into()))
                    .await
                    .unwrap();
            let addr = listener.address();
            assert!(addr.starts_with("127.0.0.1:"));
            let invite = person.status().await.unwrap().invite.unwrap();
            assert_ne!(invite, person.code());
            let join = |code: Option<String>, access| {
                Seat::enter_as(
                    addr,
                    &game,
                    "test-green".into(),
                    code,
                    Some(Program {
                        program_name: "random".into(),
                        level: "rookie".into(),
                    }),
                    access,
                )
            };
            assert!(join(None, None).await.is_err());
            assert!(join(Some(person.code().into()), None).await.is_err());
            assert!(
                Seat::enter(addr, &game, "test-green".into(), Some(invite.clone()))
                    .await
                    .is_err()
            );
            assert!(
                join(Some(invite.clone()), Some("unexpected"))
                    .await
                    .is_err()
            );
            let program = join(Some(invite.clone()), None).await.unwrap();
            assert!(join(Some(invite), None).await.is_err());
            let status = person.status().await.unwrap();
            assert!(status.invite.is_none());
            assert_eq!(status.program_id.as_deref(), Some(program.code()));
            let g = status.generation;
            assert!(
                program
                    .ready_with_program(g, program.code().into(), None)
                    .await
                    .is_err()
            );
            assert!(
                person
                    .ready_with_program(g, "random".into(), None)
                    .await
                    .is_err()
            );
            if share {
                person
                    .ready_with_program(g, program.code().into(), None)
                    .await
                    .unwrap();
            } else {
                person.ready(g).await.unwrap();
            }
            program.ready(g).await.unwrap();
            let pos = program.read().await.unwrap().unwrap();
            assert_eq!(pos.observation.view.viewer, 1);
            assert!(pos.observation.decks[0].is_none());
            assert_eq!(
                program.status().await.unwrap().own_deck,
                Deck::Registered("test-green".into())
            );
            assert!(person.post_game_record(None).await.is_err());
            assert!(program.post_game_record(None).await.is_err());
            let mover = if pos.observation.view.legal_choices.is_empty() {
                &person
            } else {
                &program
            };
            mover
                .program_step(&mover.read().await.unwrap().unwrap(), &mut Rng::new(1))
                .await
                .unwrap();
            person
                .concede(person.read().await.unwrap().unwrap().revision)
                .await
                .unwrap();
            assert!(
                program
                    .read()
                    .await
                    .unwrap()
                    .unwrap()
                    .post_game_reveal
                    .is_none()
            );
            let record = program.post_game_record(None).await;
            assert_eq!(record.is_ok(), share);
            let full = person.post_game_record(None).await.unwrap();
            assert_eq!(full.commands.len(), 2);
            if let Ok(record) = record {
                assert_eq!(json(&record).unwrap(), json(&full).unwrap());
                record.rebuild(&files).unwrap();
            }
            assert!(program.rematch(None).await.is_err());
            drop(listener);
            tokio::task::yield_now().await;
            assert!(program.status().await.is_err());
        }
    }
}
