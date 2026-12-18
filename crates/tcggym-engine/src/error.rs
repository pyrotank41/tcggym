//! Error types. Data errors always name the file and the field.

use std::fmt;

/// A problem in pack data (ruleset, cards, decks, manifest).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackError {
    pub file: String,
    pub field: String,
    pub message: String,
}

impl PackError {
    pub fn new(file: &str, field: impl Into<String>, message: impl Into<String>) -> PackError {
        PackError { file: file.to_string(), field: field.into(), message: message.into() }
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.field.is_empty() {
            write!(f, "{}: {}", self.file, self.message)
        } else {
            write!(f, "{}: field `{}`: {}", self.file, self.field, self.message)
        }
    }
}

impl std::error::Error for PackError {}

/// A problem starting or playing a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameError {
    UnknownDeck(String),
    /// The number of decks given does not match the ruleset's number of players.
    WrongPlayerCount { expected: usize, got: usize },
    IllegalChoice,
    GameOver,
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GameError::UnknownDeck(d) => write!(f, "unknown deck `{d}`"),
            GameError::WrongPlayerCount { expected, got } => write!(f, "this ruleset has {expected} players but {got} decks were given"),
            GameError::IllegalChoice => write!(f, "that choice is not in the legal choice list"),
            GameError::GameOver => write!(f, "the game is over"),
        }
    }
}

impl std::error::Error for GameError {}

/// A problem replaying a recorded game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    Mismatch(String),
    Game { step: usize, error: GameError },
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayError::Mismatch(m) => write!(f, "replay does not match this pack: {m}"),
            ReplayError::Game { step, error } => write!(f, "replay step {step}: {error}"),
        }
    }
}

impl std::error::Error for ReplayError {}

/// A problem reading a saved game state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// The text is not a valid save (syntax, unknown or repeated field, wrong type).
    Parse(String),
    /// The text is larger than `MAX_SAVE_BYTES`.
    TooLarge(usize),
    /// The save belongs to another pack, ruleset or format.
    Mismatch(String),
    /// The save is well formed but describes a state that cannot occur in this pack.
    Invalid(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Parse(m) => write!(f, "cannot read the saved game: {m}"),
            SaveError::TooLarge(n) => write!(f, "saved game is too large ({n} bytes)"),
            SaveError::Mismatch(m) => write!(f, "saved game does not match this pack: {m}"),
            SaveError::Invalid(m) => write!(f, "saved game is not a possible state: {m}"),
        }
    }
}

impl std::error::Error for SaveError {}

/// A problem building a full state from an observation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SampleError {
    /// The observation belongs to another pack, ruleset or format.
    Mismatch(String),
    /// The observation contradicts itself or the pack (for example more known cards than a deck has).
    Inconsistent(String),
    /// The observation hides something that is needed to rebuild the state.
    Unsupported(String),
}

impl fmt::Display for SampleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SampleError::Mismatch(m) => write!(f, "observation does not match this pack: {m}"),
            SampleError::Inconsistent(m) => write!(f, "observation is not consistent: {m}"),
            SampleError::Unsupported(m) => write!(f, "cannot rebuild a state from this observation: {m}"),
        }
    }
}

impl std::error::Error for SampleError {}
