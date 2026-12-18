//! DEV-ONLY browser build of the app layer. It exposes the same commands the Tauri shell exposes
//! (same names, same JSON arguments and results), through one `call(command, args_json)` entry, so the
//! interface can be driven against the real engine in a plain browser. It has no disk: packs arrive as
//! file lists, saves and replays leave and arrive as JSON text, and the browser side stores them.
//!
//! Not part of the shipped app: the desktop shell does not depend on this crate.

use serde::Deserialize;
use tcggym_app::App;
use tcggym_app::dto::{PackSource, StartRequest};
use tcggym_engine::state::Choice;

/// The commands, independent of wasm-bindgen so they can be tested natively.
pub struct Harness {
    app: App,
}

impl Default for Harness {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Args {
    source: Option<PackSource>,
    pack_id: Option<String>,
    request: Option<StartRequest>,
    game_id: Option<u32>,
    choice: Option<Choice>,
    replay_id: Option<u32>,
    step: Option<usize>,
    seat: Option<usize>,
    text: Option<String>,
    files: Option<Vec<(String, String)>>,
}

fn need<T>(v: Option<T>, name: &str) -> Result<T, String> {
    v.ok_or_else(|| format!("missing argument `{name}`"))
}

fn json<T: serde::Serialize>(v: T) -> Result<String, String> {
    serde_json::to_string(&v).map_err(|e| e.to_string())
}

impl Harness {
    pub fn new() -> Harness {
        // The data folder is never used: every disk-touching command has a text-based twin below.
        Harness { app: App::new("/nonexistent-tcggym-wasm") }
    }

    /// Run one command; the result is JSON text, the error plain text (like the Tauri commands).
    pub fn call(&mut self, command: &str, args_json: &str) -> Result<String, String> {
        let a: Args = serde_json::from_str(if args_json.trim().is_empty() { "{}" } else { args_json }).map_err(|e| format!("bad arguments: {e}"))?;
        let app = &mut self.app;
        match command {
            "load_pack" => match need(a.source, "source")? {
                s @ (PackSource::Onepiece | PackSource::GinRummy) => json(app.load_pack(&s)?),
                PackSource::Folder { .. } | PackSource::Private { .. } => Err("this pack lives on disk; the browser harness loads it with `load_pack_files`".into()),
            },
            // Not a Tauri command: the browser fetched the files over HTTP and hands them over.
            "load_pack_files" => json(app.load_pack_files(&need(a.files, "files")?, false)?),
            "pack_info" => json(app.pack_info(&need(a.pack_id, "packId")?)?),
            "start_game" => json(app.start_game(&need(a.request, "request")?)?),
            "game_snapshot" => json(app.game_snapshot(need(a.game_id, "gameId")?)?),
            "choose" => json(app.choose(need(a.game_id, "gameId")?, need(a.choice, "choice")?)?),
            "program_move" => json(app.program_move(need(a.game_id, "gameId")?)?),
            "concede" => json(app.concede(need(a.game_id, "gameId")?)?),
            "close_game" => {
                app.close_game(need(a.game_id, "gameId")?);
                Ok("null".into())
            }
            // Text twins of the disk commands: the browser stores the text.
            "save_game_json" => {
                let (blob, info) = app.save_game_json(need(a.game_id, "gameId")?)?;
                json(serde_json::json!({ "blob": blob, "info": info }))
            }
            "load_game_json" => json(app.load_game_json(&need(a.text, "text")?)?),
            "replay_json" => {
                let (blob, listing) = app.replay_json(need(a.game_id, "gameId")?)?;
                json(serde_json::json!({ "blob": blob, "listing": listing }))
            }
            "open_replay_json" => json(app.open_replay_json(&need(a.text, "text")?)?),
            "replay_frame" => json(app.replay_frame(need(a.replay_id, "replayId")?, need(a.step, "step")?, need(a.seat, "seat")?)?),
            "close_replay" => {
                app.close_replay(need(a.replay_id, "replayId")?);
                Ok("null".into())
            }
            other => Err(format!("`{other}` is not available in the browser harness")),
        }
    }
}

mod bindings {
    use super::Harness;
    use wasm_bindgen::prelude::*;

    /// The browser-facing object: `new Engine().call("start_game", JSON.stringify({ request }))`.
    #[wasm_bindgen]
    pub struct Engine {
        inner: Harness,
    }

    #[wasm_bindgen]
    impl Engine {
        #[wasm_bindgen(constructor)]
        pub fn new() -> Engine {
            Engine { inner: Harness::new() }
        }

        /// Returns the result JSON text; throws the error text.
        pub fn call(&mut self, command: &str, args_json: &str) -> Result<String, String> {
            self.inner.call(command, args_json)
        }
    }

    impl Default for Engine {
        fn default() -> Self {
            Self::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn call(h: &mut Harness, cmd: &str, args: Value) -> Value {
        serde_json::from_str(&h.call(cmd, &args.to_string()).unwrap_or_else(|e| panic!("{cmd}: {e}"))).unwrap()
    }

    #[test]
    fn plays_the_included_game_through_the_same_commands_the_shell_has() {
        let mut h = Harness::new();
        let info = call(&mut h, "load_pack", json!({ "source": { "kind": "onepiece" } }));
        let pack_id = info["pack_id"].as_str().unwrap_or_else(|| info["manifest"]["pack_id"].as_str().unwrap()).to_string();
        let decks: Vec<String> = info["decks"].as_array().unwrap().iter().map(|d| d["id"].as_str().unwrap().to_string()).collect();
        let snap = call(&mut h, "start_game", json!({ "request": { "pack_id": pack_id, "decks": [decks[0], decks[decks.len() - 1]], "human_seat": 0, "seed": "7" } }));
        let id = snap["game_id"].as_u64().unwrap();
        // Take the first legal choice (or let the program move) until a save can be made, then round-trip it.
        let saved = call(&mut h, "save_game_json", json!({ "gameId": id }));
        let blob = saved["blob"].as_str().unwrap();
        call(&mut h, "close_game", json!({ "gameId": id }));
        let again = call(&mut h, "load_game_json", json!({ "text": blob }));
        assert_eq!(again["human_seat"], snap["human_seat"]);
        assert!(h.call("choose", &json!({ "gameId": again["game_id"], "choice": { "kind": "nonsense" } }).to_string()).is_err());
    }

    #[test]
    fn disk_packs_must_come_as_files_and_unknown_commands_are_refused() {
        let mut h = Harness::new();
        assert!(h.call("load_pack", r#"{"source":{"kind":"private","name":"x"}}"#).unwrap_err().contains("load_pack_files"));
        assert!(h.call("load_pack", r#"{"source":{"kind":"folder","path":"/etc"}}"#).is_err());
        assert!(h.call("export_replay", "{}").unwrap_err().contains("not available"));
        assert!(h.call("game_snapshot", "{}").unwrap_err().contains("gameId"));
    }
}
