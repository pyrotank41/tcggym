//! Web pages the app opens in the system browser, and the Apps list.
//!
//! The page names a full address. It opens only if it is one of the fixed pages below, a page on
//! tcggym.org, or a link in the Apps list this app last loaded from tcggym.org. Everything else is
//! refused, so a page script cannot open other sites, local files or other programs. The interface
//! keeps the fixed pages in `src/lib/links.ts`.
//!
//! The Apps list is `https://tcggym.org/apps.json`, reviewed and published with the website, so
//! listings change without a release and the makers' own words stay out of this source:
//!
//! ```json
//! {"version": 1, "apps": [{"id": "example", "name": "Example", "maker": "Example Inc.",
//!   "program": "sample-4", "link_domains": ["example.com"], "terms_url": "https://example.com/terms/",
//!   "homepage": "https://example.com/", "games": ["onepiece"], "description": "In the maker's words.",
//!   "action": {"label": "Join the waitlist", "link": "https://example.com/"}}]}
//! ```
//!
//! Optional `terms_url` and `homepage` open only on listed HTTPS domains. Optional `action`
//! requires both `label` and an HTTPS `link`. Earlier clients ignore unknown fields.
//! `games` holds game IDs (`onepiece`, `gin-rummy`) or `any`. An entry that breaks a rule is left out.
use crate::Res;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, sync::Mutex};
use url::Url;

pub const ALLOWED: &[&str] = &[
    "https://github.com/pyrotank41/tcggym/blob/main/docs/SEAT_API.md",
    "https://github.com/pyrotank41/tcggym/blob/main/docs/PROGRAM_EXAMPLE.md",
    concat!(
        "https://github.com/pyrotank41/tcggym/blob/v",
        env!("CARGO_PKG_VERSION"),
        "/docs/CARD_PICTURES.md"
    ),
    "https://tcggym.org/",
];
/// Every page on the website may open.
const SITE: &str = "tcggym.org";
pub const DIRECTORY: &str = "https://tcggym.org/apps.json";
const MAX_DIRECTORY_BYTES: usize = 64 * 1024;
const MAX_APPS: usize = 50;

const REFUSED: &str = "This link can't be opened from TCGgym.";
const UNAVAILABLE: &str = "Couldn't load the apps list. Check your connection and try again.";

/// Links in the Apps list last loaded. Only the native side fills it.
static LISTED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

// A program cannot add a domain or widen another program's scope.
static PROGRAM_DOMAINS: Mutex<BTreeMap<String, Vec<String>>> = Mutex::new(BTreeMap::new());

fn valid_domain(domain: &str) -> bool {
    domain.len() <= 253 && domain.contains('.') && domain.split('.').all(|part| {
        !part.is_empty() && part.len() <= 63 && !part.starts_with('-') && !part.ends_with('-')
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) && matches!(url::Host::parse(domain), Ok(url::Host::Domain(_)))
}

fn program_page(link: &str, domains: &[String]) -> Res<Url> {
    let url = Url::parse(link).map_err(|_| REFUSED)?;
    let host = url.domain().ok_or(REFUSED)?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some()
        || url.port().is_some() || link.chars().any(char::is_control)
        || !domains.iter().any(|d| host == d || host.ends_with(&format!(".{d}")))
    {
        return Err(REFUSED.into());
    }
    Ok(url)
}

#[tauri::command]
pub async fn open_program_link(program: String, url: String) -> Res<()> {
    let url = {
        let entries = PROGRAM_DOMAINS.lock().map_err(|_| REFUSED)?;
        program_page(&url, entries.get(&program).ok_or(REFUSED)?)?
    };
    tokio::task::spawn_blocking(move || open::that(url.as_str()))
        .await.map_err(|_| "Could not open the link.")?
        .map_err(|_| "Could not open the link.".into())
}

/// A plain https address in normal form, with a dotted host and no user, password or port.
fn https(link: &str) -> Option<Url> {
    let url = Url::parse(link).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some_and(|h| h.contains('.'))
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.as_str() == link)
        .then_some(url)
}

/// The address to open, if the app may open it.
pub fn allowed(link: &str) -> Res<Url> {
    let url = https(link).ok_or(REFUSED)?;
    let listed = || LISTED.lock().is_ok_and(|set| set.contains(link));
    let draft = url.host_str() == Some("github.com")
        && url.path() == "/pyrotank41/tcggym/issues/new"
        && url.fragment().is_none()
        && link.len() <= 2048
        && url.query_pairs().map(|(key, _)| key).eq(["template", "title", "body"])
        && url.query_pairs().next().is_some_and(|(_, value)| value == "bug.yml");
    if draft || crate::game_updates::pinned_release_page(link) || ALLOWED.contains(&link) || url.host_str() == Some(SITE) || listed() {
        Ok(url)
    } else {
        Err(REFUSED.into())
    }
}

#[tauri::command]
pub async fn open_link(url: String) -> Res<()> {
    let url = allowed(&url)?;
    tokio::task::spawn_blocking(move || open::that(url.as_str()))
        .await
        .map_err(|_| "Could not open the link.")?
        .map_err(|_| "Could not open the link.".into())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppAction {
    pub label: String,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppListing {
    pub id: String,
    pub name: String,
    pub maker: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub link_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    pub games: Vec<String>,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<AppAction>,
}

fn text_ok(text: &str, limit: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= limit && !text.chars().any(char::is_control)
}

pub(crate) fn tag_ok(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 40 && tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl AppListing {
    fn valid(&self) -> bool {
        tag_ok(&self.id)
            && self.terms_url.as_deref().is_none_or(|link| https(link).is_some())
            && self.link_domains.iter().all(|d| valid_domain(d))
            && self.min_app_version.as_deref().is_none_or(|v| v.len() <= 64 && semver::Version::parse(v).is_ok())
            && self.program.as_deref().is_none_or(|id| {
                id.len() <= 48 && id.starts_with(|c: char| c.is_ascii_lowercase())
                    && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
            })
            && text_ok(&self.name, 60)
            && text_ok(&self.maker, 60)
            && text_ok(&self.description, 400)
            && !self.games.is_empty()
            && self.games.len() <= 10
            && self.games.iter().all(|g| tag_ok(g))
            && self.action.as_ref().is_none_or(|a| text_ok(&a.label, 40) && https(&a.link).is_some())
    }
}

/// Reads the Apps list. A wrong version or shape is an error; a single bad entry is left out.
pub fn parse_directory(body: &[u8]) -> Res<Vec<AppListing>> {
    #[derive(Deserialize)]
    struct Directory {
        version: u32,
        apps: Vec<serde_json::Value>,
    }
    if body.len() > MAX_DIRECTORY_BYTES {
        return Err(UNAVAILABLE.into());
    }
    let directory: Directory = serde_json::from_slice(body).map_err(|_| UNAVAILABLE)?;
    if directory.version != 1 {
        return Err(UNAVAILABLE.into());
    }
    let mut ids = BTreeSet::new();
    Ok(directory
        .apps
        .into_iter()
        .filter_map(|mut entry| {
            // An invalid optional homepage never hides an otherwise valid listing.
            let homepage = entry.as_object_mut()?.remove("homepage");
            let icon = entry.as_object_mut()?.remove("icon_url");
            let mut app = serde_json::from_value::<AppListing>(entry).ok()?;
            app.link_domains.iter_mut().for_each(|domain| domain.make_ascii_lowercase());
            if let Some(serde_json::Value::String(link)) = homepage {
                if link.get(..8).is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://")) {
                    app.homepage = program_page(&link, &app.link_domains).ok().map(String::from);
                }
            }
            if let Some(serde_json::Value::String(link)) = icon {
                app.icon_url = https(&link).filter(|url| url.host_str() == Some(SITE)).map(String::from);
            }
            Some(app)
        })
        .filter(|app| app.valid() && ids.insert(app.id.clone()))
        .take(MAX_APPS)
        .collect())
}

/// Remembers the list's links, so `open_link` opens them.
fn remember(apps: &[AppListing]) {
    if let Ok(mut entries) = PROGRAM_DOMAINS.lock() {
        entries.clear();
        for app in apps {
            if let Some(id) = &app.program {
                entries.entry(id.clone()).or_default().extend(app.link_domains.iter().cloned());
            }
        }
    }
    if let Ok(mut set) = LISTED.lock() {
        set.clear();
        // Apps without a seat registration use the ordinary exact-link opener.
        set.extend(apps.iter().filter(|app| app.program.is_none()).filter_map(|app| app.homepage.clone()));
        set.extend(apps.iter().filter_map(|a| a.action.as_ref()).map(|a| a.link.clone()));
    }
}

/// The Apps list from tcggym.org. Offline or on any failure the page shows only what comes with the app.
#[tauri::command]
pub async fn apps_directory() -> Res<Vec<AppListing>> {
    let client = crate::art::client_builder().https_only(true).build().map_err(|_| UNAVAILABLE)?;
    let response = client.get(DIRECTORY).send().await.map_err(|_| UNAVAILABLE)?;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > MAX_DIRECTORY_BYTES as u64)
    {
        return Err(UNAVAILABLE.into());
    }
    let body = response.bytes().await.map_err(|_| UNAVAILABLE)?;
    let apps = parse_directory(&body)?;
    remember(&apps);
    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opens_only_the_listed_https_pages_and_the_website() {
        for link in ALLOWED.iter().copied().chain(["https://tcggym.org/download/", "https://tcggym.org/apps/x?y=1"]) {
            assert_eq!(allowed(link).unwrap().as_str(), link);
        }
        for link in [
            "",
            "https://example.com/",
            "http://tcggym.org/",
            "https://tcggym.org",
            "https://tcggym.org:8443/",
            "https://user@tcggym.org/",
            "https://tcggym.org.example.com/",
            "https://evil-tcggym.org/",
            "HTTPS://TCGGYM.ORG/",
            " https://tcggym.org/",
            "https://tcggym.org/ ",
            "https://tcggym.org/a/../b",
            "https://github.com/pyrotank41/tcggym/blob/main/docs/SEAT_API.md/../../../../evil",
            "https://github.com/someone-else/tcggym/blob/main/docs/SEAT_API.md",
            "https://github.com/pyrotank41/tcggym/blob/main/docs/CARD_PICTURES.md",
            "https://github.com/pyrotank41/tcggym/blob/v0.0.0/docs/CARD_PICTURES.md",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "tcggym://open",
            "/Applications/Calculator.app",
        ] {
            assert!(allowed(link).is_err(), "{link}");
        }
    }

    #[test]
    fn only_the_public_issue_draft_is_allowed() {
        let draft = "https://github.com/pyrotank41/tcggym/issues/new?template=bug.yml&title=Problem&body=Steps";
        assert!(allowed(draft).is_ok());
        for wrong in [draft.replace("pyrotank41", "other"), draft.replace("bug.yml", "other.yml"),
                     draft.replace("github.com", "github.com.example.com"), format!("{draft}&labels=x")] {
            assert!(allowed(&wrong).is_err());
        }
    }

    #[test]
    fn every_fixed_page_is_https_with_a_host() {
        for link in ALLOWED {
            assert!(https(link).is_some(), "{link}");
        }
        assert!(https(DIRECTORY).is_some_and(|u| u.host_str() == Some(SITE)));
    }

    fn app(id: &str, link: &str) -> serde_json::Value {
        json!({"id": id, "name": "Example", "maker": "Example Inc.", "games": ["onepiece"],
            "description": "In the maker's words.", "action": {"label": "Join the waitlist", "link": link}})
    }

    #[test]
    fn the_apps_list_keeps_good_entries_and_its_links_open() {
        let body = json!({"version": 1, "apps": [
            app("example", "https://example.com/waitlist/"),
            app("example", "https://example.com/duplicate/"),
            app("Bad ID", "https://example.com/"),
            app("plain-link", "http://example.com/"),
            app("odd-link", "https://example.com:9000/"),
            {"id": "no-action", "name": "Quiet", "maker": "Me", "games": ["any"], "description": "No action.",
                "link_domains": ["example.org"], "homepage": "https://example.org/about"},
            {"id": "no-games", "name": "X", "maker": "Me", "games": [], "description": "x"},
            {"id": "long", "name": "x".repeat(61), "maker": "Me", "games": ["any"], "description": "x"},
            {"id": "control", "name": "a\u{7}b", "maker": "Me", "games": ["any"], "description": "x"},
            "not an object",
        ]});
        let apps = parse_directory(body.to_string().as_bytes()).unwrap();
        assert_eq!(apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["example", "no-action"]);
        assert!(allowed("https://example.com/waitlist/").is_err(), "not before the list is loaded");
        remember(&apps);
        assert!(allowed("https://example.com/waitlist/").is_ok());
        assert!(allowed("https://example.com/duplicate/").is_err());
        assert!(allowed("https://example.com/").is_err());
        assert!(allowed("https://example.org/about").is_ok());
        assert!(allowed("https://example.org/elsewhere").is_err());
        // A newer list replaces the old links.
        remember(&[]);
        assert!(allowed("https://example.org/about").is_err());
        assert!(allowed("https://example.com/waitlist/").is_err());
    }

    #[test]
    fn program_links_require_a_listed_host_or_its_subdomain() {
        let domains = ["example.com".to_string()];
        assert!(valid_domain("example.com"));
        for invalid in ["*", "*.example.com", "example.com/else", "127.0.0.1", "example..com"] {
            assert!(!valid_domain(invalid));
        }
        assert!(program_page("https://example.com/", &domains).is_ok());
        assert!(program_page("https://join.example.com/plans", &domains).is_ok());
        for link in ["http://example.com/", "https://example.com.evil.org/", "https://otherexample.com/",
            "https://evil.org@example.com/", "https://example.com:444/", "file:///tmp/page"] {
            assert!(program_page(link, &domains).is_err());
        }
    }

    #[test]
    fn optional_program_ids_follow_the_room_registry() {
        let mut entry = app("partner", "https://example.com/");
        let parse = |entry: &serde_json::Value| {
            parse_directory(json!({"version": 1, "apps": [entry]}).to_string().as_bytes()).unwrap()
        };
        assert_eq!(parse(&entry)[0].program, None);
        assert_eq!(parse(&entry)[0].min_app_version, None);
        entry["min_app_version"] = json!("next");
        assert!(parse(&entry).is_empty());
        entry["min_app_version"] = json!("0.4.0-beta.2");
        assert_eq!(parse(&entry)[0].min_app_version.as_deref(), Some("0.4.0-beta.2"));
        entry["program"] = json!("program-9");
        entry["link_domains"] = json!(["example.com"]);
        assert_eq!(parse(&entry)[0].link_domains, ["example.com"]);
        assert_eq!(parse(&entry)[0].program.as_deref(), Some("program-9"));
        for bad in [json!(""), json!("9-test"), json!("bad id"), json!("a".repeat(49)), json!(42)] {
            entry["program"] = bad;
            assert!(parse(&entry).is_empty());
        }
    }

    #[test]
    fn only_the_listings_own_domains_can_supply_a_homepage() {
        let mut entry = app("partner", "https://example.com/join/");
        let parse = |entry: &serde_json::Value| {
            parse_directory(json!({"version": 1, "apps": [entry]}).to_string().as_bytes()).unwrap()
        };
        entry["program"] = json!("program-9");
        entry["homepage"] = json!("https://example.com/");
        assert_eq!(parse(&entry)[0].homepage, None);
        entry["link_domains"] = json!(["Example.COM"]);
        assert_eq!(parse(&entry)[0].homepage.as_deref(), Some("https://example.com/"));
        entry["homepage"] = json!("https://play.example.com");
        assert_eq!(parse(&entry)[0].homepage.as_deref(), Some("https://play.example.com/"));
        for bad in [json!("http://example.com/"), json!("https://example.com.evil.org/"),
            json!("https://otherexample.com/"), json!("https://user@example.com/"),
            json!("https://example.com:8080/"), json!("/about"), json!(42)] {
            entry["homepage"] = bad;
            assert_eq!(parse(&entry)[0].homepage, None);
        }
        entry.as_object_mut().unwrap().remove("homepage");
        assert_eq!(parse(&entry)[0].homepage, None);
    }

    #[test]
    fn terms_are_optional_https_pages_and_actions_require_link() {
        let mut entry = app("partner", "https://example.com/join/");
        let parse = |entry: &serde_json::Value| {
            parse_directory(json!({"version": 1, "apps": [entry]}).to_string().as_bytes()).unwrap()
        };
        assert!(parse(&entry)[0].terms_url.is_none());
        entry["terms_url"] = json!("https://example.com/terms/");
        assert_eq!(parse(&entry)[0].terms_url.as_deref(), Some("https://example.com/terms/"));
        entry["action"] = json!({"label": "Join", "url": "https://example.com/join/"});
        assert!(parse(&entry).is_empty());
        entry.as_object_mut().unwrap().remove("action");
        assert_eq!(parse(&entry).len(), 1);
        for bad in [json!("http://example.com/"), json!("https://user@example.com/"), json!(42)] {
            entry["terms_url"] = bad;
            assert!(parse(&entry).is_empty());
        }
    }

    #[test]
    fn listing_icons_are_optional_and_hosted_on_the_website() {
        let mut entry = app("partner", "https://example.com/");
        let parse = |entry: &serde_json::Value| {
            parse_directory(json!({"version": 1, "apps": [entry]}).to_string().as_bytes()).unwrap()
        };
        let icon = "https://tcggym.org/community/icon.png";
        entry["icon_url"] = json!(icon);
        assert_eq!(parse(&entry)[0].icon_url.as_deref(), Some(icon));
        for bad in [json!("https://other.example/icon.png"), json!("http://tcggym.org/icon.png"),
            json!("https://tcggym.org.example.org/icon.png"), json!("https://user@tcggym.org/icon.png"),
            json!("https://tcggym.org:444/icon.png"), json!(42)] {
            entry["icon_url"] = bad;
            assert_eq!(parse(&entry)[0].icon_url, None);
        }
    }

    #[test]
    fn a_wrong_apps_list_is_an_error() {
        for body in ["", "[]", "{}", r#"{"version": 2, "apps": []}"#, r#"{"version": 1, "apps": {}}"#] {
            assert!(parse_directory(body.as_bytes()).is_err(), "{body}");
        }
        let big = json!({"version": 1, "apps": [], "pad": "x".repeat(MAX_DIRECTORY_BYTES)});
        assert!(parse_directory(big.to_string().as_bytes()).is_err());
        let many = json!({"version": 1, "apps": (0..80).map(|i| app(&format!("app-{i}"), "https://example.com/")).collect::<Vec<_>>()});
        assert_eq!(parse_directory(many.to_string().as_bytes()).unwrap().len(), MAX_APPS);
    }
}
