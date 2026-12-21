//! Desktop files use the same native dialog grants as local replay exports.
use crate::{DesktopApp, Res, dto::ReplaySource, online};
use serde_json::{Value, json};
use std::io::Write;
use tcggym_app::files;
use tcggym_server::download;

// The app allocates positive local IDs starting at one. The viewer opens
// one portable file at a time, independently of any live room.
pub const FILE_ID: u32 = 0;

fn room_download(bytes: &[u8], seat: usize) -> Res<download::Replay> {
    let replay = download::Replay::open(bytes)?;
    if replay.details.seat != seat {
        return Err("This recording belongs to a different seat.".into());
    }
    Ok(replay)
}

pub fn finished_download_cards(bytes: &[u8], seat: usize) -> Res<Value> {
    let replay = room_download(bytes, seat)?;
    Ok(json!(replay.frame(replay.steps(), seat)?.final_zones))
}

impl DesktopApp {
    pub fn save_download(&mut self, dest: &str, bytes: &[u8]) -> Res<()> {
        let (path, replace) = self.access.export_dest(dest)?;
        if path.extension().is_none_or(|ext| ext != "json") {
            return Err("A replay file name must end in .json.".into());
        }
        let failure = "Could not save the replay. Choose another location.";
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(failure)?).map_err(|_| failure)?;
        tmp.write_all(bytes).map_err(|_| failure)?;
        if replace {
            tmp.persist(&path).map_err(|_| failure)?;
        } else {
            tmp.persist_noclobber(&path).map_err(|_| failure)?;
        }
        self.access.export_done(&path);
        Ok(())
    }

    pub fn open_any_replay(&mut self, source: &ReplaySource) -> Res<Value> {
        if let ReplaySource::Path { path } = source {
            let path = self.access.replay_file(path)?;
            let bytes = files::read_capped(&path, download::MAX_BYTES as u64)?;
            if bytes.starts_with(br#"{"kind":"tcggym-online""#) {
                return self.open_download(&bytes);
            }
        }
        Ok(json!(self.open(source)?))
    }

    /// Stats opens the same validated bytes in memory as a chosen replay file.
    pub fn open_download(&mut self, bytes: &[u8]) -> Res<Value> {
        let replay = download::Replay::open(bytes)?;
        self.install_download(replay)
    }

    pub fn open_room_download(&mut self, bytes: &[u8], seat: usize) -> Res<Value> {
        self.install_download(room_download(bytes, seat)?)
    }

    fn install_download(&mut self, replay: download::Replay) -> Res<Value> {
        let d = &replay.details;
        let id = replay.pack_id();
        let last = replay.frame(replay.steps(), d.seat)?;
        let result = &d.result;
        let reason = match result["reason"].as_str() {
            Some("time ran out") => {
                json!({"kind":"timeout","cutoff":result["cutoff"],"comparison":result["comparison"]})
            }
            Some("conceded") => json!({"kind":"conceded"}),
            Some("abandoned") => json!({"kind":"abandoned"}),
            _ => json!(
                last.observation
                    .view
                    .result
                    .as_ref()
                    .ok_or(download::INVALID_FILE)?
                    .reason
            ),
        };
        // Histories stay native. Send only the selected seat's
        // prefix when the viewer requests a particular frame.
        let mut board = d.board.clone();
        if let Some(fields) = board.as_object_mut() {
            fields.remove("match_logs");
            fields.remove("messages");
        }
        let info = json!({
            "replay_id":FILE_ID,"pack_id":id,"decks":[],"players":2,
            "onlineSeat":d.seat,"fullRoom":replay.both_sides(),"total_steps":replay.steps(),
            "downloaded": {"manifest":d.manifest,"timer":d.timer,"finished_at":d.finished_at,"board":board},
            "outcome":{"winner":result["winner"],"reason":reason,"turn":last.observation.view.turn,"decks":[]}
        });
        self.downloaded = Some(replay);
        Ok(info)
    }

    pub fn downloaded_frame(&self, step: usize, seat: usize) -> Res<Value> {
        let replay = self
            .downloaded
            .as_ref()
            .ok_or("Open the replay file again.")?;
        let pos = replay.frame(step, seat)?;
        let (log, messages) = online::timeline(
            replay.match_log(seat)?.as_deref(),
            &pos.reveals,
            &replay.messages()?,
            step as u64,
        );
        Ok(online::with_reveal(
            pos,
            json!({
                "replay_id":FILE_ID,"step":step,"total_steps":replay.steps(),
                "observation":pos.observation,"log":log,"messages":messages
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::StartRequest;
    use std::{fs, path::Path};

    fn open(app: &mut DesktopApp, path: &Path) -> Res<Value> {
        app.access.grant_replay_file(path)?;
        app.app.grant_replay_file(path)?;
        app.open_any_replay(&ReplaySource::Path {
            path: path.display().to_string(),
        })
    }

    #[test]
    fn offline_exports_still_open_and_different_versions_must_reproduce_the_result() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = DesktopApp::new(dir.path().join("offline"));
        let install = |app: &mut DesktopApp| {
            let files = tcggym_server::host::one_piece_test_files().unwrap();
            app.app.load_pack_files(&files, false).unwrap();
            app.hub.install(files).unwrap();
        };
        install(&mut shell);
        let id = shell
            .app
            .start_game(&StartRequest {
                pack_id: "onepiece-ruleset".into(),
                decks: vec!["test-red".into(), "test-green".into()],
                human_seat: 0,
                seed: None,
            })
            .unwrap()
            .game_id;
        shell.app.concede(id).unwrap();
        let saved = shell.app.export_replay(id, None).unwrap();
        let path = Path::new(&saved);
        let mut clean = DesktopApp::new(dir.path().join("clean"));
        install(&mut clean);
        let info = open(&mut clean, path).unwrap();
        assert!(info["downloaded"].is_null() && info["notice"].is_null());
        assert_ne!(info["replay_id"], FILE_ID);
        let mut data: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        data["ruleset_version"] = json!("older");
        data["pack_hash"] = json!("previous");
        fs::write(path, data.to_string()).unwrap();
        let mut clean = DesktopApp::new(dir.path().join("other"));
        install(&mut clean);
        assert!(
            open(&mut clean, path).unwrap()["notice"]
                .as_str()
                .unwrap()
                .contains("different game version")
        );
        data["final_hash"] = json!("damaged");
        fs::write(path, data.to_string()).unwrap();
        assert!(open(&mut clean, path).is_err());
    }

    #[test]
    #[ignore = "run scripts/test-room-postgres.sh --desktop"]
    fn downloaded_files_open_offline() {
        let source = std::path::PathBuf::from(std::env::var_os("TCGGYM_TEST_DOWNLOADS").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        for kind in ["personal", "both"] {
            let filename = format!("{kind}.replay.json");
            let bytes = fs::read(source.join(&filename)).unwrap();
            let expected = download::Replay::open(&bytes).unwrap();
            let dest = tmp.path().join(filename);
            let path = dest.to_str().unwrap();
            let mut app = DesktopApp::new(tmp.path().join("saving"));
            assert!(app.save_download(path, &bytes).is_err());
            app.access.grant_export_dest(&dest, false).unwrap();
            app.save_download(path, &bytes).unwrap();
            assert!(app.save_download(path, &bytes).is_err());
            drop(app);
            let mut app = DesktopApp::new(tmp.path().join("fresh"));
            let info = open(&mut app, &dest).unwrap();
            assert_eq!(app.open_download(&bytes).unwrap(), info);
            assert!(app.open_room_download(&bytes, 1 - expected.details.seat).is_err());
            assert_eq!(app.open_room_download(&bytes, expected.details.seat).unwrap(), info);
            let ordered = finished_download_cards(&bytes, expected.details.seat).unwrap();
            assert_eq!(ordered, json!(expected.frame(expected.steps(), expected.details.seat).unwrap().final_zones));
            assert_eq!(info["onlineSeat"], expected.details.seat);
            assert!(info["downloaded"]["board"].get("match_logs").is_none());
            assert_eq!(info["fullRoom"], kind == "both");
            assert_eq!(info["total_steps"], expected.steps());
            assert_eq!(info["outcome"]["winner"], expected.details.result["winner"]);
            for seat in 0..2 {
                if kind == "personal" && seat == 0 {
                    assert!(app.downloaded_frame(0, seat).is_err());
                    continue;
                }
                for step in 0..=expected.steps() {
                    let frame = app.downloaded_frame(step, seat).unwrap();
                    let original = expected.frame(step, seat).unwrap();
                    assert_eq!(frame["observation"], json!(original.observation));
                    assert_eq!(frame["post_game_reveal"], json!(original.post_game_reveal));
                    let mut lines = expected.match_log(seat).unwrap().unwrap();
                    lines.retain(|line| line.revision <= step as u64);
                    assert_eq!(frame["log"], json!(lines));
                    if kind == "both" {
                        let messages = frame["messages"].as_array().unwrap();
                        assert_eq!(messages.len(), if step < 4 { 1 } else { 2 });
                        assert_eq!(messages[0]["message"]["id"], 11);
                    }
                }
            }
            let mut damaged = bytes;
            let index = damaged
                .windows(16)
                .position(|s| s == b"onepiece-ruleset")
                .unwrap();
            damaged[index] = b'X';
            fs::write(&dest, damaged).unwrap();
            assert_eq!(open(&mut app, &dest).unwrap_err(), download::INVALID_FILE);
        }
    }
}
