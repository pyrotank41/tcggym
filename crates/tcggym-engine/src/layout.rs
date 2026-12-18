//! The optional board layout of a pack (`ruleset/layout.json`): where each zone of ONE seat's half of the
//! table goes, as a grid. Plain data only: numbers, listed words and zone names. It is display data: the
//! rules never read it, and it is not part of the pack hash (changing it cannot break a save or a replay).
//! The interface draws the other seat's half as the same layout turned half a circle (see docs/FORMAT_V0.md).

use crate::error::PackError;
use crate::catalog::Ruleset;
use crate::pack::parse_file;
use serde::{Deserialize, Serialize};

pub const LAYOUT_FILE: &str = "ruleset/layout.json";
pub const LAYOUT_VERSION: u32 = 1;
/// Largest layout file read (the file is tiny; anything bigger is a mistake or an attack).
pub const MAX_LAYOUT_BYTES: usize = 16 * 1024;
pub const MAX_GRID: usize = 12;
pub const MAX_PLACEMENTS: usize = 32;
pub const MAX_SLOTS: u32 = 16;
pub const MIN_WEIGHT: f64 = 0.1;
pub const MAX_WEIGHT: f64 = 20.0;
pub const MIN_CARD_SIZE: f64 = 0.25;
pub const MAX_CARD_SIZE: f64 = 2.0;
/// Largest `overlap` a placement may ask for (a card is never hidden completely).
pub const MAX_OVERLAP: f64 = 0.9;
/// Most sections one sidebar may list (there are only seven kinds, each at most once in a layout).
pub const MAX_SECTIONS: usize = 7;

/// How the cards of a zone are drawn in its cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Draw {
    /// Cards side by side, overlapping when they do not fit (a hand, a cost area).
    Fan,
    /// Cards one above the other, overlapping (a life stack).
    Stack,
    /// Fixed slots side by side (the characters); empty slots are drawn as outlines.
    Row,
    /// One pile: the top card when the viewer may see it, else a card back, with a count.
    Pile,
}

/// How a rested (tired) card is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RestStyle {
    /// Turned a quarter turn, like on a real table.
    Rotate,
    /// Not turned, only faded.
    Fade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    Start,
    Center,
    End,
}

/// How a card is turned when it is not resting: `upright` (tall) or `sideways` (wide, like a life card on a mat).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Orientation {
    Upright,
    Sideways,
}

/// Where cards attached to a unit (resources given to it) are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Attached {
    /// Upright, narrower, tucked under the unit with a small part showing past its edge (the far half: past its other edge).
    Under,
    /// ONE card of the attached ones drawn behind the unit, shifted the same distance right and down (up and left in the far half)
    /// so it peeks out on both sides equally, with a small round count of how many are attached. It takes no room of its own, and it
    /// does not move when the unit rests (only the unit turns).
    Behind,
}

/// How the board is sized in the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fit {
    /// Each half stretches to the room it is given (the original behaviour).
    #[default]
    Fill,
    /// Every row is one card tall: the board takes the shape its cards need (as large as the window height allows) and the sidebars
    /// get the rest of the width.
    Natural,
}

/// How the hand section of a sidebar draws the hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HandStyle {
    /// Cards in a grid of two columns that scrolls.
    #[default]
    Grid,
    /// ONE row spanning the sidebar, cards overlapped when they do not fit; the card under the pointer (or focus) pops up larger and on top.
    Row,
}

/// One block of a sidebar of the page. The names are the interface's own parts; the pack only orders them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    /// The opponent's hand as small face-down cards, with the count.
    OpponentHand,
    /// The event log.
    Log,
    /// Your own hand, as readable cards.
    Hand,
    /// The large preview of the card the pointer is on.
    Preview,
    /// The open question (block, counter, target, trigger, yes/no...).
    Prompt,
    /// The turn controls: the button that ends the phase, the list of all moves when switched on.
    Controls,
    /// Save game, Concede, Leave game.
    Session,
}

/// The blocks left and right of the board, top to bottom.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sidebars {
    #[serde(default)]
    pub left: Vec<Section>,
    #[serde(default)]
    pub right: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// A zone name of the ruleset.
    pub zone: String,
    /// First column and row (0 is the top left of the player's own half).
    pub col: u32,
    pub row: u32,
    #[serde(default = "one")]
    pub col_span: u32,
    #[serde(default = "one")]
    pub row_span: u32,
    pub draw: Draw,
    /// For `row`: the number of slots (default: the zone's capacity).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<u32>,
    /// Card size relative to the largest card the cells allow (1 = as large as fits).
    #[serde(default = "one_f")]
    pub card_size: f64,
    #[serde(default = "rotate")]
    pub rest: RestStyle,
    #[serde(default = "center")]
    pub align: Align,
    /// Show the zone's name and count as a caption.
    #[serde(default = "yes")]
    pub label: bool,
    /// How a card that is not resting is turned (default `upright`).
    #[serde(default = "upright", skip_serializing_if = "is_upright")]
    pub orientation: Orientation,
    /// The most a card may be covered by its neighbour (0 to 0.9). The app lets cards touch when they fit and
    /// overlaps them only as much as needed, never more than this; then it makes the cards smaller.
    /// Default: 0 for a `row`, 0.85 for a `fan` or a `stack`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlap: Option<f64>,
    /// Draw the cards attached to a unit of this zone (default: not drawn as separate cards, only a count).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached: Option<Attached>,
    /// How far the zone hangs outside the board's edge, in card widths (0 to 0.5). Only for a zone in the first or last column;
    /// a zone in the first column hangs out of the left edge, one in the last column out of the right edge (in the far half, which is turned half a circle, the other way). Only for `stack`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overhang: Option<f64>,
}

fn one() -> u32 {
    1
}
fn one_f() -> f64 {
    1.0
}
fn rotate() -> RestStyle {
    RestStyle::Rotate
}
fn center() -> Align {
    Align::Center
}
fn yes() -> bool {
    true
}
fn upright() -> Orientation {
    Orientation::Upright
}
fn is_upright(o: &Orientation) -> bool {
    *o == Orientation::Upright
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub layout_version: u32,
    /// Relative widths of the columns of one seat's half.
    pub columns: Vec<f64>,
    /// Relative heights of the rows.
    pub rows: Vec<f64>,
    pub zones: Vec<Placement>,
    /// The page around the board (optional; without it the interface uses its default arrangement and the hand zone must be placed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebars: Option<Sidebars>,
    /// How the board is sized (default `fill`).
    #[serde(default, skip_serializing_if = "is_default_fit")]
    pub fit: Fit,
    /// How the hand section draws the hand (default `grid`).
    #[serde(default, skip_serializing_if = "is_default_hand")]
    pub hand_style: HandStyle,
}

fn is_default_fit(f: &Fit) -> bool {
    *f == Fit::Fill
}
fn is_default_hand(h: &HandStyle) -> bool {
    *h == HandStyle::Grid
}
/// Largest `overhang` (card widths).
pub const MAX_OVERHANG: f64 = 0.5;

fn weights(file: &str, field: &str, v: &[f64]) -> Result<(), PackError> {
    if v.is_empty() || v.len() > MAX_GRID {
        return Err(PackError::new(file, field, format!("needs between 1 and {MAX_GRID} entries")));
    }
    for (i, w) in v.iter().enumerate() {
        if !w.is_finite() || *w < MIN_WEIGHT || *w > MAX_WEIGHT {
            return Err(PackError::new(file, format!("{field}[{i}]"), format!("must be a number between {MIN_WEIGHT} and {MAX_WEIGHT}")));
        }
    }
    Ok(())
}

/// Parse and check `ruleset/layout.json` against the ruleset it belongs to.
pub fn parse_layout(file: &str, text: &str, rs: &Ruleset) -> Result<Layout, PackError> {
    if text.len() > MAX_LAYOUT_BYTES {
        return Err(PackError::new(file, "", format!("larger than {} KB", MAX_LAYOUT_BYTES / 1024)));
    }
    let l: Layout = parse_file(file, text)?;
    if l.layout_version != LAYOUT_VERSION {
        return Err(PackError::new(file, "layout_version", format!("this app reads layout version {LAYOUT_VERSION}, the file says {}", l.layout_version)));
    }
    weights(file, "columns", &l.columns)?;
    weights(file, "rows", &l.rows)?;
    if l.zones.is_empty() || l.zones.len() > MAX_PLACEMENTS {
        return Err(PackError::new(file, "zones", format!("needs between 1 and {MAX_PLACEMENTS} entries")));
    }
    let (nc, nr) = (l.columns.len() as u32, l.rows.len() as u32);
    let mut taken = vec![vec![None::<usize>; l.columns.len()]; l.rows.len()];
    for (i, z) in l.zones.iter().enumerate() {
        let at = |f: &str| format!("zones[{i}].{f}");
        if !rs.zones.iter().any(|x| x.name == z.zone) {
            return Err(PackError::new(file, at("zone"), format!("unknown zone `{}` (the ruleset has no zone of that name)", z.zone)));
        }
        if l.zones[..i].iter().any(|o| o.zone == z.zone) {
            return Err(PackError::new(file, at("zone"), format!("zone `{}` is placed twice", z.zone)));
        }
        if z.col_span == 0 || z.row_span == 0 || z.col.saturating_add(z.col_span) > nc || z.row.saturating_add(z.row_span) > nr {
            return Err(PackError::new(file, at("col"), "the cells are outside the grid (col, row and the spans must fit in `columns` and `rows`)"));
        }
        if !z.card_size.is_finite() || z.card_size < MIN_CARD_SIZE || z.card_size > MAX_CARD_SIZE {
            return Err(PackError::new(file, at("card_size"), format!("must be a number between {MIN_CARD_SIZE} and {MAX_CARD_SIZE}")));
        }
        if let Some(o) = z.overlap {
            if !o.is_finite() || !(0.0..=MAX_OVERLAP).contains(&o) {
                return Err(PackError::new(file, at("overlap"), format!("must be a number between 0 and {MAX_OVERLAP}")));
            }
        }
        if let Some(o) = z.overhang {
            if !o.is_finite() || !(0.0..=MAX_OVERHANG).contains(&o) {
                return Err(PackError::new(file, at("overhang"), format!("must be a number between 0 and {MAX_OVERHANG}")));
            }
            if z.col != 0 && z.col + z.col_span != nc {
                return Err(PackError::new(file, at("overhang"), "only a zone in the first or the last column can hang outside the board"));
            }
            if z.draw != Draw::Stack {
                return Err(PackError::new(file, at("overhang"), "only a `stack` can hang outside the board (it has no effect on other zones)"));
            }
        }
        if let Some(s) = z.slots {
            if z.draw != Draw::Row {
                return Err(PackError::new(file, at("slots"), "only a `row` has slots"));
            }
            if s == 0 || s > MAX_SLOTS {
                return Err(PackError::new(file, at("slots"), format!("must be between 1 and {MAX_SLOTS}")));
            }
        }
        for r in z.row..z.row + z.row_span {
            for c in z.col..z.col + z.col_span {
                let cell = &mut taken[r as usize][c as usize];
                if let Some(o) = cell {
                    return Err(PackError::new(file, at("col"), format!("overlaps the cells of zone `{}`", l.zones[*o].zone)));
                }
                *cell = Some(i);
            }
        }
    }
    if let Some(sb) = &l.sidebars {
        let mut seen: Vec<Section> = Vec::new();
        for (side, list) in [("left", &sb.left), ("right", &sb.right)] {
            if list.len() > MAX_SECTIONS {
                return Err(PackError::new(file, format!("sidebars.{side}"), format!("at most {MAX_SECTIONS} sections")));
            }
            for (i, s) in list.iter().enumerate() {
                if seen.contains(s) {
                    return Err(PackError::new(file, format!("sidebars.{side}[{i}]"), "a section may appear only once in a layout"));
                }
                seen.push(*s);
            }
        }
        for (s, what) in [(Section::Prompt, "the question could not be answered"), (Section::Controls, "players could not end their phase")] {
            if !seen.contains(&s) {
                return Err(PackError::new(file, "sidebars", format!("must list the `{}` section ({what} without it)", if s == Section::Prompt { "prompt" } else { "controls" })));
            }
        }
    }
    if l.hand_style == HandStyle::Row && !l.sidebars.as_ref().is_some_and(|sb| sb.left.contains(&Section::Hand) || sb.right.contains(&Section::Hand)) {
        return Err(PackError::new(file, "hand_style", "`row` draws the hand section of a sidebar: list `hand` in `sidebars`"));
    }
    let hand_in_bar = l.sidebars.as_ref().is_some_and(|sb| sb.left.contains(&Section::Hand) || sb.right.contains(&Section::Hand));
    for (role, idx) in [("hand", rs.roles.hand), ("board", rs.roles.board)] {
        let name = &rs.zones[idx].name;
        if role == "hand" && hand_in_bar {
            if l.zones.iter().any(|z| &z.zone == name) {
                return Err(PackError::new(file, "zones", format!("the hand zone `{name}` is drawn by the `hand` section of a sidebar: do not place it on the board too")));
            }
            continue;
        }
        if !l.zones.iter().any(|z| &z.zone == name) {
            return Err(PackError::new(file, "zones", format!("the {role} zone `{name}` must be placed (players could not play without it)")));
        }
    }
    Ok(l)
}
