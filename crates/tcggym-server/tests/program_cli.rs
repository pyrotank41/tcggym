#![cfg(feature = "host")]

use std::process::{Command, Stdio};
use std::time::Duration;
use tcggym_engine::Rng;
use tcggym_server::{Deck, host::LocalRoom};
use tokio::time::{sleep, timeout};

/// Exercise the exact command in SEAT_API.md across a process boundary.
#[tokio::test]
async fn example_joins_local_seat_and_plays() {
    let files = tcggym_app::ONEPIECE_FILES
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let (room, person) = LocalRoom::open(files, Deck::Registered("test-red".into()))
        .await
        .unwrap();
    let code = person.status().await.unwrap().invite.unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_tcggym-server"))
        .args([
            "program",
            &code,
            "onepiece-ruleset",
            "test-green",
            room.address(),
        ])
        .env_remove("TCGGYM_PROGRAM_ACCESS")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let finished = timeout(Duration::from_secs(60), async {
        let mut rng = Rng::new(1);
        let mut own_revision = 0;
        loop {
            sleep(Duration::from_millis(50)).await;
            if child.try_wait().unwrap().is_some() {
                break;
            }
            let status = person.status().await.unwrap();
            if !status.started {
                if status.ready[1] && !status.ready[0] {
                    person.ready(status.generation).await.unwrap();
                }
                continue;
            }
            let pos = person.read().await.unwrap().unwrap();
            if pos.finished() || pos.observation.view.legal_choices.is_empty() {
                continue;
            }
            // A new revision since our last action means the guest moved.
            if pos.revision > own_revision {
                person.concede(pos.revision).await.unwrap();
            } else {
                own_revision = person.program_step(&pos, &mut rng).await.unwrap().revision;
            }
        }
    })
    .await;
    if finished.is_err() {
        let _ = child.kill();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("Connection ID {}", person.code())
    );
    let record = person.post_game_record(None).await.unwrap();
    assert!(record.commands.iter().any(|c| c.seat == 1));
}
