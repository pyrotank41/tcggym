//! Shared session directory, separate game writers. An offer never holds a
//! game slot. The target writer checks both decks and consumes the offer in
//! the same transaction as the first committed position.
use super::*;
use serde_json::{Value, json as value};

pub(super) type Presence = Arc<Mutex<HashMap<String, [Option<Instant>; 2]>>>;

pub(super) fn write_error(e: Box<dyn std::error::Error + Send + Sync>) -> Status {
    if e.downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Status::NOT_FOUND;
    }
    match e
        .downcast_ref::<tokio_postgres::Error>()
        .and_then(|e| e.code())
        .map(|c| c.code())
    {
        Some("P0429") => Status::TOO_MANY_REQUESTS,
        Some("40001" | "40P01") => Status::TOO_EARLY,
        Some("P0423") => Status::LOCKED,
        Some("P0409") => Status::CONFLICT,
        _ => Status::INTERNAL_SERVER_ERROR,
    }
}

pub(super) fn validate_name(name: Option<&str>) -> Result<()> {
    if name.is_some_and(|s| {
        !(1..=24).contains(&s.len())
            || !s
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    }) {
        return Err(INVALID);
    }
    Ok(())
}

fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| Status::INTERNAL_SERVER_ERROR)
}

// Each player must prove possession of the old key AND the matching account
// to retrieve the next admission. Never store a recoverable seat key.
fn transfer(key: &Key, offer: &str) -> String {
    digest(format!("session-v1/{}/{}/{}", key.code, key.token, offer))
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// A short conversation between games belongs to the two seats, outside
// any replay. Limit both burst size and retained text, even on reconnect.
fn append_message(
    messages: &mut Vec<Annotation>,
    seat: usize,
    name: Option<String>,
    id: u32,
    text: &str,
    now: u64,
) -> Result<bool> {
    let mut refill = 0u64;
    for sent in messages.iter().filter(|m| m.seat == seat) {
        if sent.message.id == id {
            return if sent.message.text == text {
                Ok(false)
            } else {
                Err(Status::CONFLICT)
            };
        }
        refill = refill.max(sent.timestamp_ms).saturating_add(5000);
    }
    if refill.saturating_sub(now) > 5000 {
        return Err(Status::TOO_MANY_REQUESTS);
    }
    if messages.len() >= 40 {
        messages.remove(0);
    }
    messages.push(Annotation {
        seat,
        program_id: None,
        revision: 0,
        turn: 0,
        after: 0,
        timestamp_ms: now,
        message: RoomMessage {
            id,
            text: text.into(),
            name,
            action: None,
        },
    });
    Ok(true)
}

const READ: &str = "
select id,match_id,program_id,player0,player1,name0,name1,score0,score1,phase,setup,beta,ending,game_count,content_version,
 case when content_version=$2 then '[]'::jsonb else games end as games,
 case when content_version=$2 then '[]'::jsonb else messages end as messages,
 case when offer_until>now() then offer end as offer,
 case when previous_id=$1 then previous_proofs else proofs end as keys,
 proofs,transfer,
 coalesce((extract(epoch from offer_until-now())*1000)::bigint,0) as offer_ms,
 coalesce((extract(epoch from idle_until-now())*1000)::bigint,0) as idle_ms,
 coalesce((extract(epoch from hard_until-now())*1000)::bigint,0) as break_ms
from session_hub.sessions where match_id=$1 or previous_id=$1";

const OFFER:&str = "
with accepted as (
 update session_hub.sessions set offer=$3,offer_until=least(idle_until,now()+case when program_id is null then interval '90 seconds' else interval '10 minutes' end)
 where id=$1 and match_id=$2 and phase='between' and idle_until>now()
   and (offer is null or offer_until<=now()) and proofs=$5
 returning id,offer_until
)
insert into game.proposals(session_id,offer_id,deck,expires_at,program_deck)
 select id,$3->>'id',$4,offer_until,$6 from accepted
 on conflict(session_id) do update set offer_id=excluded.offer_id,deck=excluded.deck,program_deck=excluded.program_deck,expires_at=excluded.expires_at";

impl Server {
    // Both first games and future games use the registered program's inbox.
    // A program only receives its own optional list, never the human's.
    pub(super) async fn program_offers(
        &self,
        program: &str,
        account: &str,
    ) -> Result<Vec<ProgramInvite>> {
        let store = self.store.as_ref().ok_or(FULL)?;
        let sql = store.records.sql(
            "select s.id,s.player0,s.offer,p.program_deck
          from game.proposals p join session_hub.sessions s on s.id=p.session_id
          where s.program_id=$1 and s.player1=$2 and s.phase='between'
          and s.offer->>'id'=p.offer_id and s.offer_until>now()
          and coalesce(s.offer#>>'{reply,state}','')<>'declined' order by p.expires_at limit 25",
        );
        let rows = store
            .db
            .query(&sql, &[&program, &account])
            .await
            .map_err(|_| FULL)?;
        rows.into_iter()
            .map(|r| {
                let offer: SessionOffer = decode(r.get("offer"))?;
                let deck: Option<Value> = r.get("program_deck");
                Ok(ProgramInvite {
                    session_id: Some(r.get("id")),
                    program_deck: deck.map(decode).transpose()?,
                    timer: Some(offer.setup.timer),
                    rewind: offer.setup.rewind,
                    rewind_limit: offer.setup.rewind_limit,
                    invite_status: offer.reply,
                    code: offer.id,
                    public_id: r
                        .get::<_, Option<String>>("player0")
                        .ok_or(Status::FORBIDDEN)?,
                    manifest: offer.setup.manifest,
                })
            })
            .collect()
    }

    pub(super) async fn program_reply(
        &self,
        program: &str,
        account: &str,
        code: &str,
        status: InviteStatus,
    ) -> Result<Vec<u8>> {
        let store = self.store.as_ref().ok_or(FULL)?;
        let sql=store.records.sql("update session_hub.sessions s set
            offer=offer||jsonb_build_object('reply',$4::jsonb,'reply_at',now())
          from game.proposals p where s.id=p.session_id and s.program_id=$1 and s.player1=$2
            and s.phase='between' and s.offer_until>now() and s.offer->>'id'=$3 and p.offer_id=$3
            and (s.offer->'reply'=$4 or (coalesce(s.offer#>>'{reply,state}','')<>'declined'
            and (s.offer->>'reply_at' is null or (s.offer->>'reply_at')::timestamptz<=now()-interval '1 second')))");
        let changed = store
            .db
            .execute(&sql, &[&program, &account, &code, &value!(status)])
            .await
            .map_err(|_| FULL)?;
        if changed != 1 {
            return Err(Status::CONFLICT);
        }
        json(&())
    }

    // A later program invitation has no physical room until accepted.
    // Check the registered recipient for previews as well as for entry.
    pub(super) async fn pending_program_offer(
        &self,
        invite: &str,
        program: &str,
        account: &str,
    ) -> Result<(String, SessionOffer)> {
        let store = self.store.as_ref().ok_or(FULL)?;
        let sql = store.records.sql(
            "select s.match_id,s.offer from game.proposals p join session_hub.sessions s on s.id=p.session_id
             where p.offer_id=$1 and s.program_id=$2 and s.player1=$3 and s.phase='between'
               and s.offer->>'id'=$1 and s.offer_until>now()
               and coalesce(s.offer#>>'{reply,state}','')<>'declined'"
        );
        let row = store
            .db
            .query_opt(&sql, &[&invite, &program, &account])
            .await
            .map_err(|_| FULL)?
            .ok_or(Status::NOT_FOUND)?;
        Ok((row.get("match_id"), decode(row.get("offer"))?))
    }

    pub(super) async fn accept_program(
        &self,
        invite: String,
        member: Member,
        manifest: Manifest,
        rewind: bool,
        limit: Option<u8>,
    ) -> Result<Vec<u8>> {
        let program = member.program_id.ok_or(Status::FORBIDDEN)?;
        let account = member.owner.ok_or(Status::UNAUTHORIZED)?;
        let (current, offer) = self
            .pending_program_offer(&invite, &program, &account)
            .await?;
        if offer.setup.manifest != manifest
            || offer.setup.rewind != rewind
            || offer.setup.rewind_limit != limit
        {
            return Err(Status::CONFLICT);
        }
        // The registered worker may change from one game to the next. It can
        // accept only its own pending offer and receives a new game key.
        let request = Request::SessionAct {
            key: Key {
                code: current,
                token: token()?,
            },
            change: SessionAction::Accept {
                offer: invite,
                deck: member.deck,
            },
        };
        self.session_request(
            request,
            Some(account),
            Some((program, member.program.ok_or(Status::FORBIDDEN)?)),
            &mut rollout::Delivery::default(),
        )
        .await
    }

    pub(super) async fn edit_session(
        &self,
        key: Key,
        owner: String,
        generation: u64,
        setup: SessionSetup,
        deck: Deck,
    ) -> Result<Vec<u8>> {
        if !self.allows_rewind(&setup)
            || matches!(setup.timer,Timer::Custom{minutes} if !(1..=180).contains(&minutes))
        {
            return Err(INVALID);
        }
        let store = self.store.as_ref().ok_or(FULL)?;
        let row=store.db.query_opt("select id,player0,name0,beta,setup,proofs from session_hub.sessions
            where match_id=$1 and phase='waiting' and player1 is null and program_id is null and generation=$2",
            &[&key.code,&(generation as i64)]).await.map_err(|_|FULL)?.ok_or(Status::CONFLICT)?;
        let before: SessionSetup = decode(row.get("setup"))?;
        let keys: Value = row.get("proofs");
        if keys[0] != value!(digest(&key.token))
            || row.get::<_, Option<String>>("player0") != Some(owner.clone())
            || setup.manifest.pack_id() != before.manifest.pack_id()
            || setup.post_game_reveal != before.post_game_reveal
        {
            return Err(Status::FORBIDDEN);
        }
        let cat = self.catalog(&setup.manifest).ok_or(INVALID)?;
        let moved = row.get::<_, bool>("beta") != (store.records == Records::Beta);
        let mut rooms = self.rooms.lock().await;
        let now = self.now();
        let id = if moved {
            let count = rooms
                .values()
                .filter(|r| !r.ended() && !r.expired(now))
                .count();
            if self.vacancies(count) == 0 || self.release.as_ref().is_some_and(|r| r.helper) {
                return Err(FULL);
            }
            code()?
        } else {
            key.code.clone()
        };
        let prior = rooms.get(&id);
        if moved && prior.is_some() {
            return Err(FULL);
        }
        let _guard = if moved {
            None
        } else {
            let old = prior
                .filter(|r| {
                    r.state.is_none()
                        && !r.expired(now)
                        && r.meta.generation == generation
                        && r.meta.members[1].is_none()
                })
                .ok_or(Status::CONFLICT)?;
            Some(
                old.turn
                    .clone()
                    .try_lock_owned()
                    .map_err(|_| Status::CONFLICT)?,
            )
        };
        let mut updated = Room::new(
            cat.game.clone(),
            setup.manifest,
            Some(id.clone()),
            None,
            setup.post_game_reveal,
            now,
        )?
        .with_rewind(setup.rewind, setup.rewind_limit);
        if let Some(old) = prior {
            updated.turn = old.turn.clone();
        }
        updated.meta.session_id = Some(row.get("id"));
        updated.meta.names[0] = row.get("name0");
        updated.meta.generation = generation;
        updated.meta.clock = Clock::new(setup.timer, now);
        updated.meta.edited_from = moved.then_some(key.code);
        updated.join(
            0,
            Member {
                owner: Some(owner),
                program: None,
                program_id: None,
                digest: digest(&key.token),
                deck,
            },
            now,
        )?;
        self.persist(&id, prior, &updated, now).await?;
        rooms.insert(id.clone(), updated);
        json(&Admission {
            seat: 0,
            key: Key {
                code: id,
                token: key.token,
            },
        })
    }

    pub fn with_sessions(mut self, enabled: bool) -> Self {
        self.sessions = enabled;
        self
    }

    fn contact(&self, code: &str, seat: usize) -> Result<bool> {
        let mut seen = self.presence.lock().map_err(|_| FULL)?;
        seen.retain(|_, times| times.iter().flatten().any(|t| t.elapsed().as_secs() < 15));
        let pair = seen.entry(code.into()).or_default();
        pair[seat] = Some(Instant::now());
        Ok(pair[1 - seat].is_some_and(|at| at.elapsed().as_secs() < 15))
    }

    pub(super) async fn expire_sessions(&self) -> Result<()> {
        let Some(store) = self.store.as_ref().filter(|_| self.sessions) else {
            return Ok(());
        };
        store
            .db
            .batch_execute(&store.records.sql(
                "
          update session_hub.sessions set closed_at=now(),ending='idle'
            where closed_at is null and phase='between' and idle_until<=now();
          delete from game.proposals where expires_at<=now()
        ",
            ))
            .await
            .map_err(|_| FULL)
    }

    pub(super) async fn session_request(
        &self,
        request: Request,
        owner: Option<String>,
        program: Option<(String, Program)>,
        delivery: &mut rollout::Delivery,
    ) -> Result<Vec<u8>> {
        if !self.sessions {
            return Err(Status::BAD_REQUEST);
        }
        let store = self.store.as_ref().ok_or(FULL)?;
        let key = match &request {
            Request::SessionCatalog { pack } => {
                if owner.is_none() {
                    return Err(Status::UNAUTHORIZED);
                }
                return json(
                    &self
                        .catalogs
                        .iter()
                        .filter(|c| c.game.manifest.pack_id == *pack)
                        .map(|c| Manifest::new(&c.game))
                        .collect::<Vec<_>>(),
                );
            }
            Request::SessionRead { key, .. }
            | Request::SessionAct { key, .. }
            | Request::SessionClaim { key, .. } => key,
            _ => return Err(INVALID),
        };
        let known = match &request {
            Request::SessionRead { known, .. } => *known,
            _ => None,
        };
        let row = store
            .db
            .query_opt(READ, &[&key.code, &known])
            .await
            .map_err(|_| FULL)?
            .ok_or(Status::NOT_FOUND)?;
        let keys: Value = row.get("keys");
        let program_id: Option<String> = row.get("program_id");
        let seat = if let Some((id, _)) = &program {
            if program_id.as_ref() != Some(id)
                || !matches!(
                    request,
                    Request::SessionAct {
                        change: SessionAction::Accept { .. },
                        ..
                    }
                )
            {
                return Err(Status::FORBIDDEN);
            }
            1
        } else {
            keys.as_array()
                .and_then(|a| a.iter().position(|v| *v == value!(digest(&key.token))))
                .ok_or(Status::FORBIDDEN)?
        };
        let players: [Option<String>; 2] = [row.get("player0"), row.get("player1")];
        let id: String = row.get("id");
        let current: String = row.get("match_id");
        let phase: &str = row.get("phase");
        let beta: bool = row.get("beta");
        let names = [row.get("name0"), row.get("name1")];
        let setup: SessionSetup = decode(row.get("setup"))?;
        let raw: Option<Value> = row.get("offer");
        let offer: Option<SessionOffer> = raw.clone().map(decode).transpose()?;
        let idle_ms: i64 = row.get("idle_ms");
        let expired = phase == "between" && idle_ms <= 0;
        let present = delivery.reserved.is_some() || program_id.is_some() || self.contact(&key.code, seat)?;
        if matches!(request, Request::SessionRead { .. }) {
            if phase == "waiting" && self.release.is_some() && key.code == current
                && let Some(room) = self.rooms.lock().await.get_mut(&current)
                && room.meta.pending[seat].is_some()
            {
                let _turn = room.turn.clone().try_lock_owned().map_err(|_| Status::CONFLICT)?;
                self.confirm(&current, room, room.seat(key)?).await?;
            }
            if expired {
                self.expire_sessions().await?;
            }
            return json(&SessionView {
                program_id,
                id,
                names,
                score: [row.get("score0"), row.get("score1")],
                game_count: row.get("game_count"),
                content_version: row.get("content_version"),
                messages: if expired {
                    Vec::new()
                } else {
                    decode(row.get("messages"))?
                },
                games: decode(row.get("games"))?,
                setup,
                beta,
                offer: if expired { None } else { offer },
                offer_ms: row.get("offer_ms"),
                idle_ms,
                break_ms: row.get("break_ms"),
                present,
                next: (key.code != current && phase != "closed" && !expired).then_some(current),
                ending: if expired {
                    Some("idle".into())
                } else {
                    row.get("ending")
                },
            });
        }
        if owner.is_none() || players[seat] != owner {
            return Err(Status::FORBIDDEN);
        }
        let on_beta = store.records == Records::Beta;
        if let Request::SessionClaim { next, manifest, .. } = &request {
            if *next != current
                || key.code == current
                || beta != on_beta
                || setup.manifest != *manifest
                || phase == "closed"
                || expired
            {
                return Err(Status::CONFLICT);
            }
            let token = transfer(key, row.get("transfer"));
            let proofs: Value = row.get("proofs");
            if proofs[seat] != value!(digest(&token)) {
                return Err(Status::FORBIDDEN);
            }
            return json(&Admission {
                seat,
                key: Key {
                    code: current,
                    token,
                },
            });
        }
        if key.code != current || phase != "between" || expired {
            return Err(Status::CONFLICT);
        }
        let Request::SessionAct { change, .. } = &request else {
            return Err(INVALID);
        };
        let changed = match change {
            SessionAction::Message {
                id: message_id,
                text,
            } => {
                if program_id.is_some() {
                    return Err(Status::FORBIDDEN);
                }
                let version: i32 = row.get("content_version");
                let mut messages: Vec<Annotation> = decode(row.get("messages"))?;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| FULL)?
                    .as_millis() as u64;
                if !append_message(
                    &mut messages,
                    seat,
                    names[seat].clone(),
                    *message_id,
                    text,
                    now,
                )? {
                    return json(&());
                }
                store.db.execute("update session_hub.sessions set messages=$4,content_version=content_version+1
                     where id=$1 and match_id=$2 and phase='between' and idle_until>now() and proofs=$3 and content_version=$5",
                     &[&id,&current,&keys,&value!(messages),&version]).await
            }
            SessionAction::Stay => {
                if !present {
                    return Err(Status::CONFLICT);
                }
                store.db.execute("update session_hub.sessions set idle_until=least(hard_until,now()+interval '10 min')
                 where id=$1 and match_id=$2 and phase='between' and idle_until>now() and proofs=$3",
                 &[&id,&current,&keys]).await
            }
            SessionAction::Leave => {
                store
                    .db
                    .execute(
                        "update session_hub.sessions set ending='left',closed_at=now()
                where id=$1 and match_id=$2 and phase='between' and proofs=$3",
                        &[&id, &current, &keys],
                    )
                    .await
            }
            SessionAction::Cancel { offer } => {
                store
                    .db
                    .execute(
                        "update session_hub.sessions set offer=null,offer_until=null
                where id=$1 and match_id=$2 and phase='between' and offer->>'id'=$3 and proofs=$4",
                        &[&id, &current, offer, &keys],
                    )
                    .await
            }
            SessionAction::Offer {
                setup: choice,
                deck,
                program_deck,
                share_record,
            } => {
                if choice.manifest.pack_id() != setup.manifest.pack_id()
                    || choice.post_game_reveal != setup.post_game_reveal
                    || matches!(choice.timer,Timer::Custom{minutes} if !(1..=180).contains(&minutes))
                    || !self.allows_rewind(choice)
                {
                    return Err(INVALID);
                }
                let cat = self.catalog(&choice.manifest).ok_or(INVALID)?;
                let mut decks = [None, None];
                decks[seat] = Some(deck);
                if let Some(id) = &program_id {
                    if !*share_record
                        || seat != 0
                        || players[1].as_ref() != Some(&store.program_account(id).await?)
                    {
                        return Err(Status::FORBIDDEN);
                    }
                    decks[1] = program_deck.as_ref();
                } else if program_deck.is_some() || *share_record {
                    return Err(INVALID);
                }
                let requested = program_deck.as_ref().map(|d| value!(d));
                record::match_game(&cat.game, &choice.manifest, decks).map_err(|_| INVALID)?;
                let offer_id = code()?;
                let nonce = token()?;
                let mut data = value!(SessionOffer {
                    id: offer_id.clone(),
                    from: seat,
                    reply: None,
                    share_record: *share_record,
                    beta: on_beta,
                    setup: choice.clone()
                });
                data["proof"] = value!(digest(transfer(key, &nonce)));
                data["nonce"] = value!(nonce);
                store
                    .db
                    .execute(
                        &store.records.sql(OFFER),
                        &[&id, &current, &data, &value!(deck), &keys, &requested],
                    )
                    .await
            }
            SessionAction::Accept {
                offer: target,
                deck,
            } => {
                let offer = offer
                    .filter(|o| o.id == *target && o.from == 1 - seat && o.beta == on_beta)
                    .ok_or(Status::CONFLICT)?;
                if program_id.is_some() != program.is_some()
                    || offer.share_record != program_id.is_some()
                    || matches!(offer.reply, Some(InviteStatus::Declined { .. }))
                    || !present
                    || !self.allows_rewind(&offer.setup)
                {
                    return Err(Status::CONFLICT);
                }
                let cat = self.catalog(&offer.setup.manifest).ok_or(INVALID)?;
                let row = store
                    .db
                    .query_opt(
                        &store.records.sql(
                            "select deck, program_deck from game.proposals
                    where session_id=$1 and offer_id=$2 and expires_at>now()",
                        ),
                        &[&id, &target],
                    )
                    .await
                    .map_err(|_| FULL)?
                    .ok_or(Status::CONFLICT)?;
                let proposed: Deck = decode(row.get(0))?;
                let requested: Option<Value> = row.get(1);
                let requested: Option<Deck> = requested.map(decode).transpose()?;
                let mut rooms = self.rooms.lock().await;
                let now = self.now();
                // The front checked both players were present before
                // reserving a helper. The offer itself is consumed in SQL.
                let account = if program.is_some() {
                    players[0].as_deref()
                } else {
                    owner.as_deref()
                };
                self.place(&rooms, account, program.is_some(), None, false, delivery)
                    .await?;
                let next = delivery.reserved.clone().map_or_else(code, Ok)?;
                if rooms.contains_key(&next) {
                    return Err(FULL);
                }
                let mut room = Room::new(
                    cat.game.clone(),
                    offer.setup.manifest,
                    None,
                    program.as_ref().map(|_| 1),
                    offer.setup.post_game_reveal,
                    now,
                )?;
                room.meta.session_id = Some(id);
                room.meta.accepted_offer = Some(target.clone());
                room.meta.rewind = offer.setup.rewind;
                room.meta.rewind_limit = offer.setup.rewind_limit;
                room.meta.names = names;
                room.meta.program_deck = requested;
                room.meta.clock = Clock::new(offer.setup.timer, now);
                let mut raw = raw.ok_or(INVALID)?;
                let peer_proof: [u8; 32] = decode(raw["proof"].take())?;
                let nonce = raw["nonce"].as_str().ok_or(INVALID)?;
                for (i, who) in players.into_iter().enumerate() {
                    let account = who.ok_or(Status::FORBIDDEN)?;
                    room.join(
                        i,
                        Member {
                            owner: Some(account),
                            program: if i == 1 {
                                program.as_ref().map(|(_, p)| p.clone())
                            } else {
                                None
                            },
                            program_id: if i == 1 { program_id.clone() } else { None },
                            digest: if i == seat {
                                digest(transfer(key, nonce))
                            } else {
                                peer_proof
                            },
                            deck: if i == seat {
                                deck.clone()
                            } else {
                                proposed.clone()
                            },
                        },
                        now,
                    )?;
                }
                room.meta.chosen_program = program_id;
                room.meta.ready = [true; 2];
                room.deal(u64::from_le_bytes(random()?))?;
                self.persist(&next, None, &room, now).await?;
                rooms.insert(next.clone(), room);
                if program.is_some() {
                    return json(&Admission {
                        seat: 1,
                        key: Key {
                            code: next,
                            token: transfer(key, nonce),
                        },
                    });
                }
                return json(&());
            }
        };
        let changed = changed.map_err(|_| FULL)?;
        if changed != 1 {
            return Err(Status::CONFLICT);
        }
        json(&())
    }

    fn allows_rewind(&self, setup: &SessionSetup) -> bool {
        if !setup.rewind {
            return setup.rewind_limit == Some(0);
        }
        matches!(setup.rewind_limit, Some(2 | 5) | None)
            && self
                .matching_game(&setup.manifest)
                .is_some_and(|game| game.supports_rewind())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn between_game_messages_are_bounded_and_retries_do_not_duplicate() {
        let mut log = vec![];
        let mut send =
            |seat, id, text: &str, now| append_message(&mut log, seat, None, id, text, now);
        assert!(send(0, 1, "Hello", 1000).unwrap());
        assert!(!send(0, 1, "Hello", 1001).unwrap());
        assert_eq!(send(0, 1, "Changed", 1002), Err(Status::CONFLICT));
        assert!(send(0, 2, "Ready?", 1003).unwrap());
        assert_eq!(send(0, 3, "Next", 1004), Err(Status::TOO_MANY_REQUESTS));
        assert!(send(1, 1, "Yes", 1004).unwrap());
        for id in 3..50 {
            assert!(send(0, id, "Next", u64::from(id) * 5000).unwrap());
        }
        assert_eq!(log.len(), 40);
        assert_eq!(log[0].message.id, 10);
    }
}
