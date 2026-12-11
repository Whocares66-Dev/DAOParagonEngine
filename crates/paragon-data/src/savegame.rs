//! Thin save-file parsing helpers over [`paragon_formats::save`], with [`StorySoFar`] conversion for `paragon-core`.

use paragon_core::save::story_so_far::StorySoFar;
use paragon_formats::save::{Meta, Save};
use std::path::Path;
use std::sync::Arc;

mod story;

pub use story::story_for_file;

use story::story_of;

/// The save in a `.das`'s bytes, read whole: an error for bytes that are no save, and for a save with no hero, which
/// the engine's load refuses (`LoadFromSavegame` fails, `LoadFailureCharacter`).
pub fn parse(bytes: &[u8]) -> Result<Save, String> {
    parse_with_story(bytes).map(|(save, _)| save)
}

/// [`parse`], with the save's story so far as core holds it (16008, [`paragon_core::save::story_so_far`]).
pub fn parse_with_story(bytes: &[u8]) -> Result<(Save, StorySoFar), String> {
    let gff = paragon_formats::gff4::File::parse(bytes).map_err(|e| e.to_string())?;
    let save = Save::parse_file(&gff).map_err(|e| e.to_string())?;
    if save.hero.is_none() {
        return Err("the save has no hero (SavegamePlayerCharChar)".to_owned());
    }
    let story = save.story.clone().map_or_default(story_of);
    Ok((save, story))
}

/// [`parse_with_story`], also returning the shared GFF4 schema handle ([`crate::fields::SavedFile`]) without parsing
/// the header/templates a second time.
pub fn parse_with_file(bytes: Arc<[u8]>) -> Result<(Save, StorySoFar, crate::fields::SavedFile), String> {
    let gff = paragon_formats::gff4::File::parse(&bytes).map_err(|e| e.to_string())?;
    let save = Save::parse_file(&gff).map_err(|e| e.to_string())?;
    if save.hero.is_none() {
        return Err("the save has no hero (SavegamePlayerCharChar)".to_owned());
    }
    let story = save.story.clone().map_or_default(story_of);
    let schema = gff.over(&[]);
    let raw = crate::fields::SavedFile { bytes, schema };
    Ok((save, story, raw))
}

/// A save's `.das` file, read whole.
pub fn open(path: &Path) -> Result<Save, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes)
}

/// A save's metadata (`.das.met`), every string whole.
pub fn meta(bytes: &[u8]) -> Result<Meta, String> {
    Meta::parse(bytes).map_err(|e| e.to_string())
}
