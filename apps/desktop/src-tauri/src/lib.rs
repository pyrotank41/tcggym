//! Thin Tauri commands over `tcggym-app`. There is no game logic here: every command locks the
//! one `App`, calls it and returns its answer. The interface only ever receives the data types
//! of `tcggym_app::dto` (public pack data, the human seat's observation, log lines); the raw
//! state, history and saves stay inside `tcggym-app`.

mod accounts;
mod deck_links;
mod session_exit;
mod art;
mod art_package;
mod online;
mod replay_file;
mod card_text;
mod card_data;
mod card_pictures;
#[path = "../../engine-shell/src/hub.rs"]
mod hub;
mod hub_disk;
mod links;
mod game_updates;
use hub_disk::DesktopApp;
use tcggym_app::dto;
mod updater;
mod live_ui;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Manager, State};
use tcggym_app::dto::*;
use tcggym_app::App;
use tcggym_engine::state::Choice;

pub struct AppState(pub Mutex<DesktopApp>);

type Res<T> = Result<T, String>;

fn with<T>(s: &AppState, f: impl FnOnce(&mut App) -> Res<T>) -> Res<T> {
    let mut g = s.0.lock().map_err(|_| "the app state is unavailable (an earlier command crashed)".to_string())?;
    f(&mut g.app)
}

fn with_shell<T>(s: &AppState, f: impl FnOnce(&mut DesktopApp) -> Res<T>) -> Res<T> {
    let mut g = s.0.lock().map_err(|_| "the app state is unavailable (an earlier command crashed)".to_string())?;
    f(&mut g)
}

// Plain functions (testable without a window), then one thin `#[tauri::command]` wrapper each.

pub fn do_load_pack(s: &AppState, source: PackSource) -> Res<PackInfo> {
    with(s, |a| a.load_pack(&source))
}
pub fn do_list_private_packs(s: &AppState) -> Res<Vec<PrivatePackListing>> {
    with(s, |a| Ok(a.list_private_packs()))
}
pub fn do_pack_info(s: &AppState, pack_id: String) -> Res<PackInfo> {
    with(s, |a| a.pack_info(&pack_id))
}
pub fn do_start_game(s: &AppState, request: StartRequest) -> Res<GameSnapshot> {
    with(s, |a| a.start_game(&request))
}
pub fn do_game_snapshot(s: &AppState, game_id: u32) -> Res<GameSnapshot> {
    with(s, |a| a.game_snapshot(game_id))
}
pub fn do_choose(s: &AppState, game_id: u32, choice: Choice) -> Res<GameSnapshot> {
    with(s, |a| a.choose(game_id, choice))
}
pub fn do_program_move(s: &AppState, game_id: u32) -> Res<GameSnapshot> {
    with(s, |a| a.program_move(game_id))
}
pub fn do_concede(s: &AppState, game_id: u32) -> Res<GameSnapshot> {
    with(s, |a| a.concede(game_id))
}
pub fn do_close_game(s: &AppState, game_id: u32) -> Res<()> {
    with(s, |a| {
        a.close_game(game_id);
        Ok(())
    })
}
pub fn do_save_game(s: &AppState, game_id: u32) -> Res<SaveInfo> {
    with(s, |a| a.save_game(game_id))
}
pub fn do_list_saves(s: &AppState) -> Res<Vec<SaveInfo>> {
    with(s, |a| a.list_saves())
}
pub fn do_delete_save(s: &AppState, save_id: String) -> Res<()> {
    with(s, |a| a.delete_save(&save_id))
}
pub fn do_load_game(s: &AppState, save_id: String) -> Res<GameSnapshot> {
    with_shell(s, |shell| {
        let pack = shell.app.saved_pack_id(&save_id)?;
        if shell.app.pack_info(&pack).is_err() {
            shell.ensure_pack(&pack)?;
        }
        shell.app.load_game(&save_id)
    })
}
pub fn do_export_replay(s: &AppState, game_id: u32, dest: Option<String>) -> Res<String> {
    with(s, |a| a.export_replay(game_id, dest.as_deref()))
}
pub fn do_list_replays(s: &AppState) -> Res<Vec<ReplayListing>> {
    with(s, |a| a.list_replays())
}
pub fn do_open_replay(s: &AppState, source: ReplaySource) -> Res<ReplayInfo> {
    with(s, |a| a.open_replay(&source))
}
pub fn do_replay_frame(s: &AppState, replay_id: u32, step: usize, seat: usize) -> Res<ReplayFrame> {
    with(s, |a| a.replay_frame(replay_id, step, seat))
}
pub fn do_close_replay(s: &AppState, replay_id: u32) -> Res<()> {
    with(s, |a| {
        a.close_replay(replay_id);
        Ok(())
    })
}
pub fn do_card_art(s: &AppState, pack_id: String, folder: String, card_id: String) -> Res<Option<String>> {
    with_shell(s, |shell| {
        if let Some(game) = shell.app.picture_game(&pack_id, &card_id) {
            if let Some(order) = art_package::sources::read(&shell.data, game)? {
                if let Some(source) = order.first() {
                    if source.id == "hosted" {
                        if pack_id == game_updates::ID {
                            if let Some(images) = &mut shell.card_images {
                                if let Some(url) = images.picture(&card_id)? { return Ok(Some(url)); }
                            }
                        }
                    } else if let Some(dir) = source.directory(&shell.data, game) {
                        if let Some(url) = App::picture_in(&[dir], &card_id)? { return Ok(Some(url)); }
                    }
                }
                return Ok(None);
            }
        }
        let local = shell.app.card_art(&pack_id, &folder, &card_id);
        if pack_id == game_updates::ID && !matches!(&local, Ok(Some(_))) {
            if let Some(images) = &mut shell.card_images {
                if let Some(url) = images.picture(&card_id)? { return Ok(Some(url)); }
            }
        }
        local
    })
}

/// Download the card images of a pack, after the player confirmed in the interface. Progress goes to `on_progress`.
/// `again` replaces files that already exist (the player asked for "Download again"). Only one run at a time.
#[tauri::command]
async fn art_download_start(
    accounts: State<'_, accounts::Accounts>,
    s: State<'_, AppState>,
    run: State<'_, art::ArtState>,
    pack_id: String,
    folder: String,
    again: bool,
    on_progress: tauri::ipc::Channel<art::Progress>,
) -> Res<art::Outcome> {
    let info = with(&s, |a| a.pack_info(&pack_id))?;
    if info.game == "onepiece" {
        accounts.require_one_piece().await?;
    }
    let mut plan = with(&s, |a| a.art_plan(&pack_id, &folder))?;
    let (root, source, stage, replace) = with_shell(&s, |shell| {
        art_package::sources::game_target(&shell.data, &info.game, &info.art_source.as_ref().ok_or("No picture source.")?.title)
    })?;
    plan.folder = stage.path().to_owned();
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut cur = run.0.lock().map_err(|_| "the download state is unavailable".to_string())?;
        if cur.is_some() {
            return Err("a card art download is already running".into());
        }
        *cur = Some(flag.clone());
    }
    let client = art::build_client();
    let out = match client {
        Ok(c) => Ok(art::run(c, art::Job::from_plan(&plan, again), flag, art::PAUSE, move |p| {
            let _ = on_progress.send(p);
        })
        .await),
        Err(e) => Err(e),
    };
    if let Ok(mut cur) = run.0.lock() {
        *cur = None;
    }
    let mut result = out?;
    if result.downloaded > 0 && !result.cancelled {
        if replace.is_some() && result.failed > 0 {
            return Err("Could not update every picture. The previous copy is still in use.".into());
        }
        result.folder = root.join(&source.id).display().to_string();
        art_package::sources::publish(&root, source, stage, replace, false)?;
    }
    result.default_folder = false;
    Ok(result)
}
#[tauri::command]
fn art_download_cancel(run: State<'_, art::ArtState>) {
    if let Ok(cur) = run.0.lock() {
        if let Some(f) = cur.as_ref() {
            f.store(true, Ordering::Relaxed);
        }
    }
}
#[tauri::command]
async fn art_status(s: State<'_, AppState>, pack_id: String, folder: String) -> Res<ArtStatus> {
    art_package::status(s, pack_id, folder).await
}

// ----- file dialogs: owned by Rust -----
//
// The interface never names a path itself. It asks one of these commands to open a native
// dialog; the player's pick is recorded as a grant inside `App` (see `tcggym-app`'s access
// module) and only then can later commands use that path. The picked path is returned so the
// interface can show it and send it back.

type Picked = Option<std::path::PathBuf>;

async fn dialog<F>(app: tauri::AppHandle, f: F) -> Res<Picked>
where
    F: FnOnce(tauri_plugin_dialog::FileDialogBuilder<tauri::Wry>) -> Option<tauri_plugin_dialog::FilePath> + Send + 'static,
{
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || f(app.dialog().file())).await.map_err(|e| format!("the file dialog failed: {e}"))?;
    picked.map(|p| p.into_path().map_err(|e| format!("that location cannot be used: {e}"))).transpose()
}

#[tauri::command]
async fn pick_folder(app: tauri::AppHandle, s: State<'_, AppState>, title: String, purpose: String) -> Res<Option<String>> {
    let Some(path) = dialog(app, move |d| d.set_title(title).blocking_pick_folder()).await? else { return Ok(None) };
    with(&s, |a| match purpose.as_str() {
        "pack" => a.grant_pack_folder(&path),
        "art" => a.grant_art_folder(&path),
        other => Err(format!("unknown folder purpose `{other}`")),
    })?;
    Ok(Some(path.display().to_string()))
}
#[tauri::command]
async fn pick_replay_file(app: tauri::AppHandle, s: State<'_, AppState>) -> Res<Option<String>> {
    let Some(path) = dialog(app, |d| d.set_title("Open a replay").add_filter("Replay", &["json"]).blocking_pick_file()).await? else { return Ok(None) };
    with_shell(&s, |shell| { shell.app.grant_replay_file(&path)?; shell.access.grant_replay_file(&path) })?;
    Ok(Some(path.display().to_string()))
}
#[tauri::command]
async fn pick_replay_save_path(app: tauri::AppHandle, s: State<'_, AppState>, default_name: String) -> Res<Option<String>> {
    let Some(path) = dialog(app, move |d| d.set_title("Save the replay").set_file_name(default_name).add_filter("Replay", &["json"]).blocking_save_file()).await? else { return Ok(None) };
    // The save dialog asks the player to confirm replacing a file, so an existing file here was confirmed.
    let existed = path.exists();
    with_shell(&s, |shell| { shell.app.grant_export_dest(&path, existed)?; shell.access.grant_export_dest(&path, existed) })?;
    Ok(Some(path.display().to_string()))
}

pub fn do_install(s: &AppState, source: PackSource) -> Res<serde_json::Value> {
    with_shell(s, |shell| shell.install(&source))
}
#[tauri::command]
fn load_pack(s: State<AppState>, source: PackSource) -> Res<serde_json::Value> {
    do_install(&s, source)
}

#[tauri::command]
fn hub_rules(s: State<AppState>, pack_id: String) -> Res<serde_json::Value> {
    with_shell(&s, |shell| shell.hub.rules(&pack_id))
}

#[tauri::command]
fn validate_deck(s: State<AppState>, pack_id: String, deck: hub::DeckInput, format: Option<String>) -> Res<()> {
    with_shell(&s, |shell| shell.hub.validate(&pack_id, deck, format.as_deref()))
}

#[tauri::command]
fn start_hub(s: State<AppState>, request: hub::Request) -> Res<serde_json::Value> {
    with_shell(&s, |shell| {
        if request.pack_id == game_updates::ID {
            shell.activate_pending()?;
        }
        shell.hub.start(request, tcggym_app::fresh_seed)
    })
}

#[tauri::command]
fn reveal_seat(s: State<AppState>, game_id: u32) -> Res<serde_json::Value> {
    with_shell(&s, |shell| shell.hub.reveal(game_id))
}

#[tauri::command]
fn rematch_hub(s: State<AppState>, game_id: u32, match_id: String) -> Res<serde_json::Value> {
    with_shell(&s, |shell| {
        shell.activate_pending()?;
        shell.hub.rematch(game_id, match_id, tcggym_app::fresh_seed)
    })
}

#[tauri::command]
fn load_hub(s: State<AppState>, save_id: String) -> Res<serde_json::Value> {
    with_shell(&s, |shell| shell.load(&save_id))
}
#[tauri::command]
fn list_private_packs(s: State<AppState>) -> Res<Vec<PrivatePackListing>> {
    do_list_private_packs(&s)
}
#[tauri::command]
fn pack_info(s: State<AppState>, pack_id: String, pack_version: Option<String>, handover_id: Option<u32>) -> Res<serde_json::Value> {
    with_shell(&s, |shell| {
        if let Some(info) = shell.hub.recorded_info(&pack_id, pack_version.as_deref(), handover_id) {
            return Ok(info);
        }
        let info = shell.app.pack_info(&pack_id)?;
        Ok(shell.hub.decorate(card_text::for_display(&shell.data, info)))
    })
}
#[tauri::command]
fn start_game(s: State<AppState>, request: StartRequest) -> Res<GameSnapshot> {
    do_start_game(&s, request)
}
#[tauri::command]
fn game_snapshot(s: State<AppState>, game_id: u32) -> Res<serde_json::Value> {
    if game_id >= hub::HUB_ID { with_shell(&s, |shell| shell.reviewable(shell.hub.snapshot(game_id)?)) }
    else { wire(do_game_snapshot(&s, game_id)) }
}

fn wire<T: serde::Serialize>(result: Res<T>) -> Res<serde_json::Value> {
    serde_json::to_value(result?).map_err(|e| e.to_string())
}
#[tauri::command]
fn choose(s: State<AppState>, game_id: u32, choice: Choice) -> Res<serde_json::Value> {
    if game_id < hub::HUB_ID { return wire(do_choose(&s, game_id, choice)); }
    with_shell(&s, |shell| {
        let snapshot = shell.hub.choose(game_id, choice)?;
        shell.finished(snapshot)
    })
}
#[tauri::command]
fn program_move(s: State<AppState>, game_id: u32) -> Res<serde_json::Value> {
    if game_id < hub::HUB_ID { return wire(do_program_move(&s, game_id)); }
    with_shell(&s, |shell| {
        let snapshot = shell.hub.program(game_id)?;
        shell.finished(snapshot)
    })
}
#[tauri::command]
fn concede(s: State<AppState>, game_id: u32) -> Res<serde_json::Value> {
    if game_id < hub::HUB_ID { return wire(do_concede(&s, game_id)); }
    with_shell(&s, |shell| {
        let snapshot = shell.hub.concede(game_id)?;
        shell.finished(snapshot)
    })
}
#[tauri::command]
fn finish_local_round(s: State<AppState>, game_id: u32, previous: bool) -> Res<serde_json::Value> {
    with_shell(&s, |shell| {
        let (archive, zones) = shell.hub.finish_round(game_id, previous)?;
        shell.check_no_save(&archive)?;
        wire(Ok(zones))
    })
}
#[tauri::command]
fn close_game(s: State<AppState>, game_id: u32) -> Res<()> {
    if game_id < hub::HUB_ID { do_close_game(&s, game_id) } else { with_shell(&s, |shell| { shell.hub.close(game_id); Ok(()) }) }
}
#[tauri::command]
fn checkpoint(s: State<AppState>, game_id: u32, key: String) -> Res<SaveInfo> {
    with_shell(&s, |shell| {
        let dir = shell.data.join("saves");
        shell.hub.checkpoint(game_id, key, |saved| {
            hub_disk::write_internal(&dir.join(format!("{}.json", saved.info()?.id)), saved)
        })
    })
}
#[tauri::command]
fn rewind(s: State<AppState>, game_id: u32, key: String) -> Res<serde_json::Value> {
    with_shell(&s, |shell| {
        let dir = shell.data.join("saves");
        shell.hub.rewind(game_id, &key, |saved| {
            hub_disk::write_internal(&dir.join(format!("{}.json", saved.info()?.id)), saved)
        })
    })
}
#[tauri::command]
fn save_recovery(s: State<AppState>, game_id: u32) -> Res<SaveInfo> {
    with_shell(&s, |shell| shell.persist_match(game_id, true))
}
#[tauri::command]
fn save_game(s: State<AppState>, game_id: u32) -> Res<SaveInfo> {
    if game_id < hub::HUB_ID { do_save_game(&s, game_id) } else { with_shell(&s, |shell| shell.save(game_id)) }
}
pub fn do_all_saves(s: &AppState) -> Res<Vec<SaveInfo>> {
    with_shell(s, |shell| {
        let mut all = shell.app.list_saves()?;
        all.extend(shell.scans());
        all.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.id.cmp(&a.id)));
        Ok(all)
    })
}
#[tauri::command]
fn list_saves(s: State<AppState>) -> Res<Vec<SaveInfo>> {
    do_all_saves(&s)
}
#[tauri::command]
fn delete_save(s: State<AppState>, save_id: String) -> Res<()> {
    if save_id.starts_with("hub-") || save_id.starts_with("auto-hub-") { with_shell(&s, |shell| shell.delete_save(&save_id)) } else { do_delete_save(&s, save_id) }
}
#[tauri::command]
fn load_game(s: State<AppState>, save_id: String) -> Res<GameSnapshot> {
    do_load_game(&s, save_id)
}
#[tauri::command]
fn export_replay(s: State<AppState>, game_id: u32, dest: Option<String>) -> Res<String> {
    if game_id < hub::HUB_ID { do_export_replay(&s, game_id, dest) } else { with_shell(&s, |shell| shell.export(game_id, dest.as_deref())) }
}
pub fn do_all_replays(s: &AppState) -> Res<Vec<ReplayListing>> {
    with_shell(s, |shell| {
        let mut all = shell.app.list_replays()?;
        all.extend(shell.archives());
        all.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.id.cmp(&a.id)));
        Ok(all)
    })
}
#[tauri::command]
fn list_replays(s: State<AppState>) -> Res<Vec<ReplayListing>> {
    do_all_replays(&s)
}
#[tauri::command]
fn open_replay(s: State<AppState>, source: ReplaySource) -> Res<serde_json::Value> {
    with_shell(&s, |shell| shell.open_any_replay(&source))
}
#[tauri::command]
fn replay_frame(s: State<AppState>, replay_id: u32, step: usize, seat: usize) -> Res<serde_json::Value> {
    if replay_id == replay_file::FILE_ID {
        return with_shell(&s, |shell| shell.downloaded_frame(step, seat));
    }
    let frame = if replay_id < hub::HUB_ID { do_replay_frame(&s, replay_id, step, seat) } else { with_shell(&s, |shell| shell.hub.frame(&shell.app, replay_id, step, seat)) }?;
    Ok(serde_json::json!(frame))
}
#[tauri::command]
fn close_replay(s: State<AppState>, replay_id: u32) -> Res<()> {
    if replay_id == replay_file::FILE_ID { return with_shell(&s, |shell| { shell.downloaded = None; Ok(()) }); }
    if replay_id < hub::HUB_ID { do_close_replay(&s, replay_id) } else { with_shell(&s, |shell| { shell.hub.close_replay(&mut shell.app, replay_id); Ok(()) }) }
}
#[tauri::command]
fn card_art(s: State<AppState>, pack_id: String, folder: String, card_id: String) -> Res<Option<String>> {
    do_card_art(&s, pack_id, folder, card_id)
}

pub fn run() {
    let mut context = tauri::generate_context!();
    let updates = updater::UpdateState::default();
    context.assets = Box::new(live_ui::Interface {
        embedded: context.assets,
        active: updates.active.clone(),
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(deck_links::Inbox::default())
        .manage(session_exit::Guard::default())
        .manage(updates)
        .manage(accounts::Accounts::default())
        .manage(card_pictures::Transfers::default())
        .manage(online::Rooms::default())
        .manage(art::ArtState(Mutex::new(None)))
        .setup(|app| {
            #[cfg(target_os = "macos")]
            session_exit::install_quit(app.handle())?;
            let dir = app.path().app_data_dir().map_err(|e| format!("no app data folder: {e}"))?;
            // A fresh install may have no downloaded games or saves yet.
            std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create app data folder: {e}"))?;
            app.manage(AppState(Mutex::new(DesktopApp::new(dir))));
            Ok(())
        })
        // A page that loads again has lost its games. Release them, so it can recover from the save.
        .on_page_load(|webview, page| {
            if page.event() == tauri::webview::PageLoadEvent::Started {
                if let Some(state) = webview.try_state::<AppState>() {
                    let _ = with_shell(&state, |shell| {
                        shell.close_games();
                        Ok(())
                    });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            deck_links::watch_deck_links,
            session_exit::set_session_active,
            accounts::account,
            accounts::account_methods,
            accounts::picture_notice,
            accounts::head_to_head,
            accounts::play_shortcuts::play_shortcuts,
            links::open_link,
            links::open_program_link,
            links::apps_directory,
            card_pictures::onepiece_pictures,
            card_data::card_data,
            online::online_room,
            pick_folder,
            pick_replay_file,
            pick_replay_save_path,
            load_pack,
            game_updates::game_install_status,
            game_updates::install_game,
            game_updates::remove_game,
            game_updates::check_game_updates,
            game_updates::rules_channel,
            game_updates::beta_description,
            game_updates::release_pages,
            game_updates::report_preview_card,
            list_private_packs,
            pack_info,
            start_game,
            hub_rules,
            validate_deck,
            start_hub,
            reveal_seat,
            rematch_hub,
            load_hub,
            game_snapshot,
            choose,
            program_move,
            concede,
            close_game,
            finish_local_round,
            checkpoint,
            rewind,
            save_game,
            save_recovery,
            list_saves,
            delete_save,
            load_game,
            export_replay,
            list_replays,
            open_replay,
            replay_frame,
            close_replay,
            card_art,
            art_package::library_status,
            art_package::sources::picture_sources,
            art_package::card_package,
            art_download_start,
            art_download_cancel,
            art_status,
            updater::app_version,
            updater::update_check,
            updater::update_download,
            updater::update_apply,
            updater::update_confirm,
            updater::update_restart
        ])
        .build(context)
        .expect("error while building the tcggym desktop app")
        .run(|_app, _event| {
            session_exit::handle(_app, &_event);
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                _app.state::<deck_links::Inbox>().open(&urls);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> AppState {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/desktop-test-scratch").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        AppState(Mutex::new(DesktopApp::new(d)))
    }

    /// The JSON the TypeScript client sends must parse into the engine's own types.
    #[test]
    fn the_wire_format_is_the_engines_own() {
        let c: Choice = serde_json::from_str(r#"{"type":"attack","action":1,"attacker":4,"target":{"kind":"player","seat":1}}"#).unwrap();
        assert!(matches!(c, Choice::Attack { .. }));
        let c: Choice = serde_json::from_str(r#"{"type":"pass"}"#).unwrap();
        assert_eq!(c, Choice::Pass);
        let s: PackSource = serde_json::from_str(r#"{"kind":"folder","path":"/x"}"#).unwrap();
        assert_eq!(s, PackSource::Folder { path: "/x".into() });
        let r: ReplaySource = serde_json::from_str(r#"{"kind":"saved","id":"replay-1"}"#).unwrap();
        assert_eq!(r, ReplaySource::Saved { id: "replay-1".into() });
        let q: StartRequest = serde_json::from_str(r#"{"pack_id":"onepiece-ruleset","decks":["test-red","test-green"],"human_seat":0,"seed":null}"#).unwrap();
        assert_eq!(q.decks.len(), 2);
    }

    #[test]
    fn reopening_a_save_loads_its_own_game_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = || AppState(std::sync::Mutex::new(DesktopApp::new(dir.path().to_owned())));
        let s = fresh();
        let pack = do_load_pack(&s, PackSource::GinRummy).unwrap();
        let request = StartRequest { pack_id: pack.pack_id.clone(), decks: vec!["standard".into(); 2], human_seat: 0, seed: None };
        let snap = do_start_game(&s, request).unwrap();
        let save = do_save_game(&s, snap.game_id).unwrap();
        drop(s);
        let s = fresh();
        assert_eq!(do_load_game(&s, save.id).unwrap().pack_id, pack.pack_id);
        assert!(with(&s, |a| a.pack_info(game_updates::ID)).is_err());
    }

    #[test]
    fn commands_play_a_whole_game_and_hide_the_seed_until_the_end() {
        let s = state("whole");
        let pack = do_load_pack(&s, PackSource::Onepiece).unwrap();
        let request = StartRequest { pack_id: pack.pack_id.clone(), decks: vec!["test-red".into(), "test-green".into()], human_seat: 0, seed: None };
        let mut snap = do_start_game(&s, request).unwrap();
        let id = snap.game_id;
        let mut n = 0u32;
        while snap.status != Status::Over {
            let json = serde_json::to_value(&snap).unwrap();
            assert!(json.get("outcome").unwrap().is_null());
            // No field named seed, history, save or rng is ever sent while playing.
            for banned in ["\"seed\"", "\"history\"", "\"rng\"", "\"hash\":"] {
                assert!(!serde_json::to_string(&snap).unwrap().contains(banned), "{banned}");
            }
            snap = match snap.status {
                Status::WaitingForOpponent => do_program_move(&s, id).unwrap(),
                _ => {
                    n += 1;
                    let l = &snap.observation.view.legal_choices;
                    do_choose(&s, id, l[(n as usize * 7) % l.len()]).unwrap()
                }
            };
        }
        assert!(snap.outcome.unwrap().seed.parse::<u64>().is_ok());
        let path = do_export_replay(&s, id, None).unwrap();
        assert!(std::path::Path::new(&path).is_file());
        assert_eq!(do_list_replays(&s).unwrap().len(), 1);
        do_close_game(&s, id).unwrap();
        assert!(do_game_snapshot(&s, id).is_err());
    }

    /// What the interface can send: raw paths. None of them works without a grant from a dialog.
    #[test]
    fn raw_paths_from_the_interface_are_refused() {
        let s = state("raw-paths");
        do_load_pack(&s, PackSource::Onepiece).unwrap();
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/examples/pebble-duel").display().to_string();
        assert!(do_load_pack(&s, PackSource::Folder { path: fixture.clone() }).unwrap_err().contains("not chosen"));
        assert!(do_open_replay(&s, ReplaySource::Path { path: "/etc/hosts".into() }).unwrap_err().contains("not chosen"));
        assert!(do_card_art(&s, "onepiece-ruleset".into(), "/tmp".into(), "TC-R01".into()).is_err(), "unselected art folders stay private");
        let request = StartRequest { pack_id: "onepiece-ruleset".into(), decks: vec!["test-red".into(), "test-green".into()], human_seat: 0, seed: None };
        let id = do_start_game(&s, request).unwrap().game_id;
        do_concede(&s, id).unwrap();
        let dest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/desktop-test-scratch/raw-paths/out.json").display().to_string();
        assert!(do_export_replay(&s, id, Some(dest.clone())).unwrap_err().contains("not chosen"));
        assert!(!std::path::Path::new(&dest).exists());
    }

    /// What the interface asks for on first launch, in order: private packs, then every bundled game
    /// for the home screen tiles (`Home.tsx`), saved games, replays and the card list status. 0.2.1
    /// aborted here on every Mac because installing bundled Gin Rummy hit `unreachable!()`.
    fn first_launch(s: &AppState) {
        let private = do_list_private_packs(s).unwrap();
        let mut sources = vec![PackSource::GinRummy];
        sources.extend(private.into_iter().map(|p| PackSource::Private { name: p.name }));
        for source in sources {
            let bundled = matches!(source, PackSource::Onepiece | PackSource::GinRummy);
            let result = do_install(s, source.clone());
            assert!(!bundled || result.is_ok(), "{source:?}: {result:?}");
        }
        do_all_saves(s).unwrap();
        do_all_replays(s).unwrap();
        with_shell(s, |shell| Ok(card_data::status(shell))).unwrap();
    }

    #[test]
    fn first_and_second_launch_with_an_empty_data_folder_load_every_bundled_game() {
        let dir = std::env::temp_dir().join(format!("tcggym-first-launch-{:016x}", tcggym_app::fresh_seed()));
        assert!(!dir.exists());
        let s = AppState(Mutex::new(DesktopApp::new(dir.clone())));
        first_launch(&s);
        let tiles: Vec<String> = [PackSource::GinRummy]
            .into_iter()
            .map(|source| do_install(&s, source).unwrap()["pack_id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(tiles, ["gin-rummy"]);
        assert!(!dir.join("bundled-games").exists());
        drop(s);
        // Second start on the folder the first one left behind.
        first_launch(&AppState(Mutex::new(DesktopApp::new(dir.clone()))));
        // An older profile layout: bundled game copies and a private pack folder already present.
        std::fs::create_dir_all(dir.join("bundled-games/gin-rummy")).unwrap();
        std::fs::create_dir_all(dir.join("private-packs/empty-pack")).unwrap();
        first_launch(&AppState(Mutex::new(DesktopApp::new(dir.clone()))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn errors_come_back_as_plain_text() {
        let s = state("errors");
        assert!(do_choose(&s, 1, Choice::Pass).unwrap_err().contains("no game"));
        assert!(do_pack_info(&s, "nope".into()).unwrap_err().contains("not loaded"));
    }
}
