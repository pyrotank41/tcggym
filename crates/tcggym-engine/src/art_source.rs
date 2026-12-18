//! The optional art source of a pack (`ruleset/art_source.json`): where the player's own copy of the card
//! images may be fetched from, when the player asks for it in the app. Plain data only: a title, a web address
//! template, a file type, a notice and a size cap. It is display/download data: the rules never read it and it
//! is not part of the pack hash (changing it cannot break a save or a replay). The public project ships no real
//! art source; a pack the player or a pack author adds may carry one. The app only ever downloads after the
//! player confirms, from `https` addresses built from this template and a checked card id.

use crate::error::PackError;
use crate::pack::parse_file;
use serde::{Deserialize, Serialize};

pub const ART_SOURCE_FILE: &str = "ruleset/art_source.json";
pub const ART_SOURCE_VERSION: u32 = 1;
/// Largest file read (it is tiny; anything bigger is a mistake or an attack).
pub const MAX_ART_SOURCE_BYTES: usize = 16 * 1024;
pub const MAX_TITLE: usize = 60;
pub const MAX_NOTICE: usize = 400;
pub const MAX_TEMPLATE: usize = 512;
pub const DEFAULT_MAX_IMAGE_BYTES: u64 = 3 * 1024 * 1024;
/// Hard cap on one image, whatever the file says.
pub const HARD_MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_ID_LEN: usize = 32;
pub const ID_PLACEHOLDER: &str = "{id}";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtExt {
    Png,
    Jpg,
    Webp,
}

impl ArtExt {
    pub fn as_str(self) -> &'static str {
        match self {
            ArtExt::Png => "png",
            ArtExt::Jpg => "jpg",
            ArtExt::Webp => "webp",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtSource {
    pub art_source_version: u32,
    /// Shown to the player (for example the name of the source).
    pub title: String,
    /// `https://...{id}...`: the one place `{id}` is replaced by a card id.
    pub url_template: String,
    pub extension: ArtExt,
    /// Plain text shown before anything is downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes_per_image: Option<u64>,
}

/// A card id that is safe to put in a web address and a file name: 1 to 32 of `A-Z a-z 0-9 . _ -`, starting with a letter or digit.
pub fn valid_art_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
        && !id.contains("..")
}

impl ArtSource {
    pub fn max_image_bytes(&self) -> u64 {
        self.max_bytes_per_image.unwrap_or(DEFAULT_MAX_IMAGE_BYTES)
    }

    /// The address of one card's image, or `None` if the id is not safe.
    pub fn url_for(&self, id: &str) -> Option<String> {
        valid_art_id(id).then(|| self.url_template.replace(ID_PLACEHOLDER, id))
    }
}

fn plain_text(s: &str) -> bool {
    !s.chars().any(|c| c.is_control())
}

fn check_template(file: &str, t: &str) -> Result<(), PackError> {
    let bad = |m: &str| Err(PackError::new(file, "url_template", m.to_string()));
    if t.len() > MAX_TEMPLATE {
        return bad(&format!("longer than {MAX_TEMPLATE} characters"));
    }
    let Some(rest) = t.strip_prefix("https://") else {
        return bad("must start with https:// (plain http is not allowed)");
    };
    if t.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '#' || !c.is_ascii()) {
        return bad("must be plain ASCII with no spaces, backslashes or # fragments");
    }
    if t.matches(ID_PLACEHOLDER).count() != 1 {
        return bad("must contain {id} exactly once");
    }
    if t.replace(ID_PLACEHOLDER, "").contains(['{', '}']) {
        return bad("the only placeholder allowed is {id}");
    }
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains(['@', '{', '}']) || authority.starts_with(['.', '-', ':']) {
        return bad("needs a plain host name (no user name, and {id} may not be part of the host)");
    }
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
        return bad("the host name has characters that are not allowed");
    }
    if let Some(p) = port {
        if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return bad("the port must be a number");
        }
    }
    Ok(())
}

/// Parse and check `ruleset/art_source.json`.
pub fn parse_art_source(file: &str, text: &str) -> Result<ArtSource, PackError> {
    if text.len() > MAX_ART_SOURCE_BYTES {
        return Err(PackError::new(file, "", format!("larger than {} KB", MAX_ART_SOURCE_BYTES / 1024)));
    }
    let a: ArtSource = parse_file(file, text)?;
    if a.art_source_version != ART_SOURCE_VERSION {
        return Err(PackError::new(file, "art_source_version", format!("this app reads art source version {ART_SOURCE_VERSION}, the file says {}", a.art_source_version)));
    }
    if a.title.trim().is_empty() || a.title.chars().count() > MAX_TITLE || !plain_text(&a.title) {
        return Err(PackError::new(file, "title", format!("must be 1 to {MAX_TITLE} characters of plain text")));
    }
    if let Some(n) = &a.notice {
        if n.chars().count() > MAX_NOTICE || !plain_text(n) {
            return Err(PackError::new(file, "notice", format!("must be at most {MAX_NOTICE} characters of plain text")));
        }
    }
    check_template(file, &a.url_template)?;
    if let Some(m) = a.max_bytes_per_image {
        if m == 0 || m > HARD_MAX_IMAGE_BYTES {
            return Err(PackError::new(file, "max_bytes_per_image", format!("must be 1 to {HARD_MAX_IMAGE_BYTES} bytes (8 MB)")));
        }
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: &str = ART_SOURCE_FILE;
    fn ok_text() -> String {
        r#"{"art_source_version":1,"title":"Example images","url_template":"https://img.example.invalid/cards/{id}.png","extension":"png","notice":"Images belong to their owners."}"#.into()
    }
    fn with(url: &str) -> String {
        format!(r#"{{"art_source_version":1,"title":"T","url_template":"{url}","extension":"png"}}"#)
    }
    fn add(extra: &str) -> String {
        let t = ok_text();
        format!("{},{}}}", &t[..t.len() - 1], extra.trim_start_matches(','))
    }
    fn err(text: &str) -> String {
        parse_art_source(F, text).expect_err(text).to_string()
    }

    #[test]
    fn a_good_file_parses_with_defaults() {
        let a = parse_art_source(F, &ok_text()).unwrap();
        assert_eq!(a.extension, ArtExt::Png);
        assert_eq!(a.max_image_bytes(), 3 * 1024 * 1024);
        assert_eq!(a.url_for("FIX-001").unwrap(), "https://img.example.invalid/cards/FIX-001.png");
        let b = parse_art_source(F, r#"{"art_source_version":1,"title":"T","url_template":"https://a.example.invalid:8443/x?c={id}&s=1","extension":"webp","max_bytes_per_image":8388608}"#).unwrap();
        assert_eq!(b.max_image_bytes(), HARD_MAX_IMAGE_BYTES);
    }

    #[test]
    fn bad_templates_are_rejected() {
        assert!(err(&with("http://img.example.invalid/{id}.png")).contains("https"));
        assert!(err(&with("ftp://img.example.invalid/{id}.png")).contains("https"));
        assert!(err(&with("//img.example.invalid/{id}.png")).contains("https"));
        assert!(err(&with("https://img.example.invalid/card.png")).contains("{id}"));
        assert!(err(&with("https://img.example.invalid/{id}/{id}.png")).contains("exactly once"));
        assert!(err(&with("https://img.example.invalid/{name}/{id}.png")).contains("placeholder"));
        assert!(err(&with("https://{id}.example.invalid/x.png")).contains("host"));
        assert!(err(&with("https://user@img.example.invalid/{id}.png")).contains("host"));
        assert!(err(&with("https://img.example.invalid/{id}.png#x")).contains("fragments"));
        assert!(err(&with("https://img.example.invalid/a b/{id}.png")).contains("spaces"));
        assert!(err(&with("https://img.example.invalid:80a/{id}.png")).contains("port"));
        assert!(err(&with("https://img_x.example.invalid/{id}.png")).contains("host"));
        assert!(err(&with(&format!("https://img.example.invalid/{}{{id}}", "a".repeat(600)))).contains("longer"));
    }

    #[test]
    fn bad_fields_are_rejected() {
        assert!(err(&ok_text().replace("\"extension\":\"png\"", "\"extension\":\"gif\"")).contains("gif"));
        assert!(err(&ok_text().replace("\"art_source_version\":1", "\"art_source_version\":2")).contains("art_source_version"));
        assert!(err(&add(",\"extra\":1")).contains("extra"));
        assert!(err(&add(",\"title\":\"again\"")).contains("duplicate"));
        assert!(err(&ok_text().replace("Example images", "")).contains("title"));
        assert!(err(&ok_text().replace("Example images", &"x".repeat(61))).contains("title"));
        assert!(err(&ok_text().replace("Images belong", "Images\\nbelong")).contains("notice"));
        assert!(err(&add(",\"max_bytes_per_image\":8388609")).contains("max_bytes_per_image"));
        assert!(err(&add(",\"max_bytes_per_image\":0")).contains("max_bytes_per_image"));
        assert!(err(&add(",\"max_bytes_per_image\":99999999999")).contains("max_bytes_per_image"));
        let big = format!("{}{}", ok_text(), " ".repeat(17 * 1024));
        assert!(err(&big).contains("16 KB"));
    }

    #[test]
    fn card_ids_must_be_safe() {
        for good in ["FIX-001", "a", "FIX_001.v2", "0"] {
            assert!(valid_art_id(good), "{good}");
        }
        for bad in ["", ".", "..", ".hidden", "-x", "a/b", "a\\b", "a b", "a..b", "a?b", "a%2fb", "é", &"a".repeat(33), "a\0b", "a:b", "a#b"] {
            assert!(!valid_art_id(bad), "{bad:?}");
        }
        let a = parse_art_source(F, &ok_text()).unwrap();
        assert!(a.url_for("../x").is_none());
        assert!(a.url_for("a/b").is_none());
    }
}
