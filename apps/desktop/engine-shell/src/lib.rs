//! Browser bridge for the shared game modes and the existing app commands.
pub mod hub;
use serde::Deserialize;
use serde_json::{Value, json};
use tcggym_app::{App, dto};
use tcggym_engine::state::Choice;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Engine {
    app: App,
    hub: hub::Hub,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Args {
    source: Option<dto::PackSource>,
    pack_id: Option<String>,
    request: Option<Value>,
    game_id: Option<u32>,
    choice: Option<Choice>,
    replay_id: Option<u32>,
    step: Option<usize>,
    seat: Option<usize>,
    text: Option<String>,
    files: Option<Vec<(String, String)>>,
    deck: Option<hub::DeckInput>,
    format: Option<String>,
    fresh_seed: Option<String>,
    match_id: Option<String>,
}

fn need<T>(value: Option<T>, name: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("Missing argument `{name}`."))
}

fn wire<T: serde::Serialize>(result: Result<T, String>) -> Result<Value, String> {
    serde_json::to_value(result?).map_err(|e| e.to_string())
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            app: App::new("/nonexistent-tcggym-wasm"),
            hub: hub::Hub::default(),
        }
    }

    pub fn call(&mut self, command: &str, args_json: &str) -> Result<String, String> {
        let args: Args = parse(args_json)?;
        let value = self.dispatch(command, args)?;
        serde_json::to_string(&value).map_err(|e| e.to_string())
    }
}

impl Engine {
    fn dispatch(&mut self, command: &str, args: Args) -> Result<Value, String> {
        let id = || need(args.game_id, "gameId");
        let pack = || {
            args.pack_id
                .as_deref()
                .ok_or_else(|| "Missing packId.".to_string())
        };
        let seed = || {
            need(
                args.fresh_seed.as_ref().and_then(|s| s.parse::<u64>().ok()),
                "freshSeed",
            )
        };
        let text = || {
            args.text
                .as_deref()
                .ok_or_else(|| "Missing text.".to_string())
        };
        let r_id = || need(args.replay_id, "replayId");
        let is_hub = args.game_id.is_some_and(|id| id >= hub::HUB_ID);
        let is_hub_replay = args.replay_id.is_some_and(|id| id >= hub::HUB_ID);
        match command {
            "load_pack" | "load_pack_files" => {
                let bundled = command == "load_pack";
                let files = if bundled {
                    hub::public_files(&need(args.source, "source")?)
                        .ok_or("This pack lives on disk.")?
                } else {
                    need(args.files, "files")?
                };
                let info = self.app.load_pack_files(&files, bundled)?;
                let enriched = hub::decorate(info, &files);
                self.hub.install(files)?;
                Ok(enriched)
            }
            "pack_info" => Ok(self.hub.decorate(self.app.pack_info(pack()?)?)),
            "hub_rules" => self.hub.rules(pack()?),
            "validate_deck" => wire(self.hub.validate(
                pack()?,
                need(args.deck, "deck")?,
                args.format.as_deref(),
            )),
            "start_hub" => {
                let random = seed()?;
                let request = serde_json::from_value(need(args.request, "request")?)
                    .map_err(|e| e.to_string())?;
                self.hub.start(request, || random)
            }
            "rematch_hub" => {
                let random = seed()?;
                self.hub
                    .rematch(id()?, need(args.match_id, "matchId")?, || random)
            }
            "reveal_seat" => self.hub.reveal(id()?),
            "start_game" => {
                let request = serde_json::from_value(need(args.request, "request")?)
                    .map_err(|e| e.to_string())?;
                wire(self.app.start_game(&request))
            }
            "game_snapshot" if is_hub => self.hub.snapshot(id()?),
            "game_snapshot" => wire(self.app.game_snapshot(id()?)),
            "choose" if is_hub => self.hub.choose(id()?, need(args.choice, "choice")?),
            "choose" => wire(self.app.choose(id()?, need(args.choice, "choice")?)),
            "program_move" if is_hub => self.hub.program(id()?),
            "program_move" => wire(self.app.program_move(id()?)),
            "concede" if is_hub => self.hub.concede(id()?),
            "concede" => wire(self.app.concede(id()?)),
            "close_game" => {
                if is_hub {
                    self.hub.close(id()?);
                } else {
                    self.app.close_game(id()?);
                }
                Ok(Value::Null)
            }
            "save_game_json" if is_hub => {
                let (blob, info) = self.hub.save(id()?)?;
                Ok(
                    json!({ "blob": serde_json::to_string(&blob).map_err(|e| e.to_string())?, "info": info }),
                )
            }
            "save_game_json" => {
                let (blob, info) = self.app.save_game_json(id()?)?;
                Ok(json!({ "blob": blob, "info": info }))
            }
            "load_hub" => self.hub.restore(parse(text()?)?),
            "load_game_json" => wire(self.app.load_game_json(text()?)),
            "replay_json" if is_hub => {
                let (blob, listing) = self.hub.archive(id()?)?;
                Ok(
                    json!({ "blob": serde_json::to_string(&blob).map_err(|e| e.to_string())?, "listing": listing }),
                )
            }
            "replay_json" => {
                let (blob, listing) = self.app.replay_json(id()?)?;
                Ok(json!({ "blob": blob, "listing": listing }))
            }
            "open_hub_replay" => wire(self.hub.open_archive(&mut self.app, parse(text()?)?)),
            "open_replay_json" => wire(self.app.open_replay_json(text()?)),
            "replay_frame" => {
                let (id, step, seat) =
                    (r_id()?, need(args.step, "step")?, need(args.seat, "seat")?);
                if is_hub_replay {
                    wire(self.hub.frame(&self.app, id, step, seat))
                } else {
                    wire(self.app.replay_frame(id, step, seat))
                }
            }
            "close_replay" => {
                if is_hub_replay {
                    self.hub.close_replay(&mut self.app, r_id()?);
                } else {
                    self.app.close_replay(r_id()?);
                }
                Ok(Value::Null)
            }
            _ => Err(format!("Unknown browser command `{command}`.")),
        }
    }
}
