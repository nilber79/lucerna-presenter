//! What came in from the people in the room: their questions, and the votes
//! on the polls. Kept in one file, so a restart loses nothing.

use std::{collections::BTreeMap, path::Path};

use lucerna_core::audience::Votes;
use serde::{Deserialize, Serialize};

use crate::{StorageError, write};

/// A question someone sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Asked {
    /// A stable id.
    pub id: u32,
    /// Their words.
    pub text: String,
    /// Who they said they are, if they did.
    pub by: String,
    /// The day and time it came in, such as "2026-12-28 10:32".
    pub at: String,
    /// Whether it was on the screens.
    pub shown: bool,
}

/// Everything that came in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameIn {
    /// The questions, oldest first.
    pub questions: Vec<Asked>,
    /// The votes, by the poll's id.
    pub votes: BTreeMap<u32, Votes>,
    /// How often the votes on a poll were cleared, by its id, so the phones
    /// can vote again.
    pub rounds: BTreeMap<u32, u32>,
}

/// Reads the file. Nothing came in if there is none, or a damaged one.
pub fn load(path: &Path) -> CameIn {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes the file.
pub fn save(path: &Path, came_in: &CameIn) -> Result<(), StorageError> {
    let text = serde_json::to_vec(came_in).map_err(StorageError::encode)?;
    write::replace(path, &text)
}
