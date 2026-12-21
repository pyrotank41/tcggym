// Closing the client disconnects the seat. Only the explicit session action leaves it.
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[derive(Default)]
pub(crate) struct Guard {
    active: AtomicBool,
    asking: AtomicBool,
    approved: AtomicBool,
}

impl Guard {
    fn should_ask(&self, prevent: &dyn Fn()) -> bool {
        if !self.active.load(SeqCst) || self.approved.load(SeqCst) {
            return false;
        }
        prevent();
        !self.asking.swap(true, SeqCst)
    }
}

#[tauri::command]
pub(crate) fn set_session_active(guard: tauri::State<'_, Guard>, active: bool) {
    guard.active.store(active, SeqCst);
}

// The default macOS Quit menu item calls terminate: directly, skipping
// Tauri's preventable ExitRequested event. Route Cmd+Q through that event.
#[cfg(target_os = "macos")]
pub(crate) fn install_quit(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{MenuItem, MenuItemKind};
    let Some(menu) = app.menu() else {
        return Ok(());
    };
    let items = menu.items()?;
    let Some(MenuItemKind::Submenu(application)) = items.first() else {
        return Ok(());
    };
    for (index, item) in application.items()?.iter().enumerate() {
        let MenuItemKind::Predefined(predefined) = item else {
            continue;
        };
        let title = predefined.text()?;
        if title == "Quit" || title.starts_with("Quit ") {
            let quit = MenuItem::with_id(app, "session-quit", title, true, Some("Cmd+Q"))?;
            application.remove_at(index)?;
            application.insert(&quit, index)?;
            app.on_menu_event(|handle, event| {
                if event.id() == "session-quit" {
                    handle.exit(0);
                }
            });
            break;
        }
    }
    Ok(())
}

pub(crate) fn handle(app: &AppHandle, event: &RunEvent) {
    let prevent: &dyn Fn() = match event {
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } if label == "main" => &|| api.prevent_close(),
        RunEvent::ExitRequested { api, .. } => &|| api.prevent_exit(),
        _ => return,
    };
    let guard = app.state::<Guard>();
    if !guard.should_ask(prevent) {
        return;
    }
    let handle = app.clone();
    let dialog = app.dialog().message("Quitting disconnects you but leaves your session open. The match clock may keep running. To leave the session, return to the lobby and choose Leave session.")
        .title("Quit during an online session?")
        .buttons(MessageDialogButtons::OkCancelCustom("Quit TCGgym".into(), "Stay".into()));
    #[cfg(target_os = "macos")]
    let dialog = match app.get_webview_window("main") {
        Some(window) => dialog.parent(&window),
        None => dialog,
    };
    dialog.show(move |quit| {
        let guard = handle.state::<Guard>();
        if quit {
            guard.approved.store(true, SeqCst);
            handle.exit(0);
        } else {
            guard.asking.store(false, SeqCst);
        }
    });
}

#[test]
fn only_one_prompt_for_close_and_exit_until_answered() {
    use std::cell::Cell;
    let blocked = Cell::new(0);
    let prevent = || blocked.set(blocked.get() + 1);
    let guard = Guard::default();
    assert!(!guard.should_ask(&prevent));
    assert_eq!(blocked.get(), 0);
    guard.active.store(true, SeqCst);
    assert!(guard.should_ask(&prevent));
    assert!(!guard.should_ask(&prevent));
    assert_eq!(blocked.get(), 2);
    guard.asking.store(false, SeqCst);
    assert!(guard.should_ask(&prevent));
    guard.approved.store(true, SeqCst);
    assert!(!guard.should_ask(&prevent));
    assert_eq!(blocked.get(), 3);
}
