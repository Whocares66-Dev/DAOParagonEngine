//! Read a saved game and validate the hero required by the game loader.

use paragon_formats::gff4::File;
use paragon_formats::save::{Meta, Save};
use std::path::Path;
use std::sync::Arc;

/// The save in a `.das`'s bytes, read whole: an error for bytes that are no save, and for a save with no hero, which
/// the engine's load refuses (`LoadFromSavegame` fails, `LoadFailureCharacter`).
pub fn parse(bytes: &[u8]) -> Result<Save, String> {
    let gff = File::parse(bytes).map_err(|e| e.to_string())?;
    parse_save(&gff)
}

fn parse_save(gff: &File<'_>) -> Result<Save, String> {
    let save = Save::parse_file(gff).map_err(|e| e.to_string())?;
    if save.hero.is_none() {
        return Err("the save has no hero (SavegamePlayerCharChar)".to_owned());
    }
    Ok(save)
}

/// Like [`parse`], also retaining the shared GFF4 schema for subsequent reads and writes.
pub fn parse_with_file(bytes: Arc<[u8]>) -> Result<(Save, crate::fields::SavedFile), String> {
    let gff = File::parse(&bytes).map_err(|e| e.to_string())?;
    let save = parse_save(&gff)?;
    let schema = gff.over(&[]);
    Ok((save, crate::fields::SavedFile { bytes, schema }))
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
