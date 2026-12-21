//! Universal links only. Keep one pending list in memory until the main window subscribes.
use std::sync::Mutex;
use tauri::ipc::Channel;

#[derive(Default)]
pub(crate) struct Inbox(Mutex<Delivery>);

#[derive(Default)]
struct Delivery {
    pending: Option<String>,
    listener: Option<Channel<String>>,
}

impl Delivery {
    fn subscribe(&mut self, listener: Channel<String>) {
        self.listener = Some(listener);
        if let Some(list) = self.pending.take() {
            self.push(list);
        }
    }

    fn push(&mut self, list: String) {
        if let Some(listener) = &self.listener {
            if listener.send(list.clone()).is_ok() {
                return;
            }
            self.listener = None;
        }
        self.pending = Some(list);
    }
}

#[tauri::command]
pub(crate) fn watch_deck_links(inbox: tauri::State<'_, Inbox>, listener: Channel<String>) {
    inbox.0.lock().unwrap().subscribe(listener);
}

#[cfg(any(target_os = "macos", test))]
fn parse(url: &url::Url) -> Option<String> {
    let hash = url
        .as_str()
        .strip_prefix("https://tcggym.org/download/#import-onepiece-v1=")?;
    if hash.len() > 1796 {
        return None;
    }
    let (total, entries) = hash.split_once(':')?;
    let mut sum = 0u32;
    let mut seen = std::collections::HashSet::new();
    for entry in entries.split(',') {
        let (quantity, id) = entry.split_once('x')?;
        let n: u32 = quantity.parse().ok()?;
        if !(1..=100).contains(&n) || n.to_string() != quantity || !seen.insert(id) {
            return None;
        }
        let (prefix, number) = id.split_once('-')?;
        let letters = prefix.trim_end_matches(|c: char| c.is_ascii_digit());
        if letters.is_empty()
            || !letters.bytes().all(|c| c.is_ascii_uppercase())
            || number.is_empty()
            || !number.bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        sum += n;
        if sum > 100 {
            return None;
        }
    }
    (sum.to_string() == total).then(|| entries.replace(',', "\n"))
}

#[cfg(target_os = "macos")]
impl Inbox {
    pub(crate) fn open(&self, urls: &[url::Url]) {
        if let Some(list) = urls.iter().find_map(parse) {
            self.0.lock().unwrap().push(list);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_route_and_bounded_list_only() {
        let base = "https://tcggym.org/download/";
        let read = |link: &str| parse(&url::Url::parse(link).unwrap());
        assert_eq!(
            read(&format!(
                "{base}#import-onepiece-v1=5:1xOP09-042,4xOP09-046"
            ))
            .as_deref(),
            Some("1xOP09-042\n4xOP09-046")
        );
        assert!(read("https://tcggym.org/import/onepiece/#v1=1:1xAA-1").is_none());
        for suffix in [
            "",
            "#v1=1:1xAA-1",
            "#import-other-v1=1:1xAA-1",
            "?to=other#import-onepiece-v1=1:1xAA-1",
            "#import-onepiece-v1=2:1xAA-1",
            "#import-onepiece-v1=2:1xAA-1,1xAA-1",
            "#import-onepiece-v1=101:101xAA-1",
            "#import-onepiece-v1=1:1xAA-1%0A",
            "#import-onepiece-v1=1:1xAA-1/../",
            "#import-onepiece-v1=1:1xAA-1,",
            "#import-onepiece-v2=1:1xAA-1",
        ] {
            assert!(read(&format!("{base}{suffix}")).is_none());
        }
        for origin in [
            "https://tcggym.org.example",
            "http://tcggym.org",
            "https://tcggym.org@other.test",
            "https://tcggym.org:8080",
        ] {
            assert!(read(&format!("{origin}/download/#import-onepiece-v1=1:1xAA-1")).is_none());
        }
    }

    #[test]
    fn cold_and_warm_links_deliver_once() {
        let mut state = Delivery::default();
        state.push("first".into());
        let (tx, rx) = std::sync::mpsc::channel();
        state.subscribe(Channel::new(move |body| {
            tx.send(body).unwrap();
            Ok(())
        }));
        state.push("second".into());
        assert_eq!(rx.try_iter().count(), 2);
        assert!(state.pending.is_none());
    }
}
