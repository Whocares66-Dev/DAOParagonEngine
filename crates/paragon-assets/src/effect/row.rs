use crate::{Cell, Error, Index, Result, Row};
use paragon_formats::gda;

/// An effect's row of the visual effects table (table 8).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectRow {
    pub id: i64,
    pub label: String,
    /// "D" duration, "F" fire and forget, "T", "C".
    pub kind: String,
    /// ModelName: the .mmh without its extension, as written (one has a leading space).
    pub model: String,
    /// BlendTreeName: the .anb without its extension.
    pub tree: String,
    pub crust: bool,
    pub fixed_orientation: bool,
    pub align_to_ground: bool,
    pub pause_animate: bool,
    pub sound_impact: String,
    pub sound_duration: String,
    pub sound_cessation: String,
    /// SoundImpactVolume and SoundImpactPitch, each where the row loader read one (`load_row`): `None` for a row
    /// whose SoundImpact is empty, or with no such cell.
    pub sound_impact_volume: Option<f32>,
    pub sound_impact_pitch: Option<f32>,
    /// SoundDurationVolume and SoundDurationPitch, as the impact's.
    pub sound_duration_volume: Option<f32>,
    pub sound_duration_pitch: Option<f32>,
    /// SoundCessationVolume and SoundCessationPitch, as the impact's.
    pub sound_cessation_volume: Option<f32>,
    pub sound_cessation_pitch: Option<f32>,
    /// ModelName1 to 3 with Size1 to 3, those that name a model: the engine loads the one whose
    /// size is nearest its owner's (lib-agent-2's reading of 0x007EA550; it never reads ModelName).
    pub sizes: Vec<(String, f32)>,
    /// Tint as written ("0xAARRGGBB" or decimal); "" or "0" for none.
    pub tint: String,
    /// ShowInPaperDoll: the paperdoll copies the effect from the hero (`CopyEquipmentToPaperCreature` 0x007B8950).
    pub show_in_paper_doll: bool,
}

/// m2da_base's Visual Effects, vfx_base: the table the row loader asks `GdaStore::FindTable` for (`PUSH 0x8` at
/// 0x007E9E10).
const VISUAL_EFFECTS: i32 = 8;

/// The impact sound's columns by their hashes: SoundImpact (0x007E9F0C), SoundImpactVolume (0x007E9F31) and
/// SoundImpactPitch (0x007E9F4A).
const SOUND_IMPACT_COLUMNS: [u32; 3] = [0x1416_9941, 0x4F23_F2A0, 0xF068_B861];

/// The duration sound's columns by their hashes: SoundDuration (0x007E9F60), SoundDurationVolume (0x007E9F7F) and
/// SoundDurationPitch (0x007E9F95).
const SOUND_DURATION_COLUMNS: [u32; 3] = [0x17FB_7406, 0x1CE8_F87B, 0x6E4A_E829];

/// The cessation sound's columns by their hashes: SoundCessation (0x007E9FAE), SoundCessationVolume (0x007E9FD3) and
/// SoundCessationPitch (0x007E9FEC).
const SOUND_CESSATION_COLUMNS: [u32; 3] = [0x896C_1D4F, 0xBB9B_D79B, 0x6697_4335];

/// `VisualEffectCache::VisualEffectEntry::LoadRow` (0x007E9E00), its sounds' volumes and pitches: each of the row's
/// three sounds, the impact's (0x007E9F00), the duration's (0x007E9F54) and the cessation's (0x007E9F9F), has its
/// volume and its pitch read only when its name was read and is not empty (`TEST AL, AL` and the length's `CMP` at
/// 0x007E9F16, 0x007E9F6A and 0x007E9FB8), the name as written: one of only spaces is a name. The float getter
/// (`M2DA::GetFloatByRowId` 0x004EBDD0, the table's slot +0x24) answers false and writes nothing where the table has
/// no row of the ID or no column of the hash (`C2DASource::FindRowAndColumn` 0x004EBBF0, `JZ` at 0x004EBDF0), and
/// the loader drops its answer, so each of the two values is read or skipped on its own. A value skipped is `None`:
/// the exe's entry keeps what it held (an entry is reused from the cache's queue as it is,
/// `TwoDimArrayCache::GetEntry` 0x004E1140), and `PlayPhaseSound` (0x007EA220) plays no impact or cessation sound
/// without a name (0x007EA32A, 0x007EA487).
///
/// Left to core's `effect::RowOf`, which [`Index::effect_row`] takes the rest of the row from, the same cells of
/// the same table: PauseAnimate (0x007E9E9E), CrustEffect (0x007E9EB4), FixedOrientation (0x007E9ECA), BlendTreeName
/// (0x007E9EE0), Tint (0x007E9EF6) and the sounds' names. ModelName1 to 3 with Size1 to 3 too: the exe keeps three
/// slots whatever the names (0x007EA001, 0x007EA010) and reads the second and third only with Size1 above 0
/// (0x007EA063), where `RowOf` keeps the names up to the first empty one; `LoadFromRow` (0x007EA550), the slots' one
/// reader known, counts the names up to the first empty one itself and takes the first slot unless Size1 is above 0,
/// so it chooses the same model from either.
///
/// Left: the byte at the entry's +0x0C, set when any of three int cells is above 0 (0x007E9E74 to 0x007E9E96), their
/// columns' hashes 0xBB94F826, 0xB7C35E1B and 0xADBB18BD (0x007E9E30, 0x007E9E53, 0x007E9E6A). The game's vfx_base
/// has no column of those hashes (DAOLib dev/gda_schema.csv lists table 8's), so the getter writes none and the byte
/// is 0 in every row; no reader of it is known.
///
/// Left: what the getters answer for a cell of another type than they ask for, a name column holding a number or a
/// volume or pitch column holding text. The game's vfx_base holds text in the three name columns and floats in the
/// six others (DAOLib dev/gda_schema.csv, table 8), so no row of it reaches that; here such a cell is skipped. It
/// rests on `M2DA::GetStringByRowId` (0x004EBD80, slot +0x20) and `M2DA::GetFloatByIndices` (0x004EC370, called at
/// 0x004EBE08), code the facts store does not hold.
fn load_row(cells: &Row, out: &mut EffectRow) {
    let levels = |[name, volume, pitch]: [u32; 3]| {
        let named = cells.hashed(name).and_then(Cell::text).is_some_and(|n| !n.is_empty());
        let number = |column: u32| {
            named
                .then(|| cells.hashed(column).and_then(Cell::number))
                .flatten()
                .map(|n| n as f32)
        };
        (number(volume), number(pitch))
    };
    (out.sound_impact_volume, out.sound_impact_pitch) = levels(SOUND_IMPACT_COLUMNS);
    (out.sound_duration_volume, out.sound_duration_pitch) = levels(SOUND_DURATION_COLUMNS);
    (out.sound_cessation_volume, out.sound_cessation_pitch) = levels(SOUND_CESSATION_COLUMNS);
}

impl Index {
    /// The row the game takes for a visual effect's ID; an error for an ID the table has none of.
    pub fn effect_row(&self, id: i64) -> Result<EffectRow> {
        let row_id = i32::try_from(id).map_err(|_| Error(format!("the visual effects table has no row {id}")))?;
        let cells = self.worksheet_cells(VISUAL_EFFECTS, row_id)?;
        Ok(EffectRow::from_cells(id, cells))
    }
}

fn take_text(cells: &mut Row, column: &str) -> String {
    let hash = gda::hash(column);
    match cells.0.iter_mut().find(|(key, _)| *key == hash) {
        Some((_, Cell::Text(text))) => std::mem::take(text),
        _ => String::new(),
    }
}

impl EffectRow {
    fn from_cells(id: i64, mut cells: Row) -> Self {
        let mut sizes: Vec<(String, f32)> = Vec::new();
        for (model_col, size_col) in [
            ("ModelName1", "Size1"),
            ("ModelName2", "Size2"),
            ("ModelName3", "Size3"),
        ] {
            if sizes.first().is_some_and(|(_, size)| *size <= 0.0) {
                break;
            }
            let mut name = take_text(&mut cells, model_col);
            name.truncate(name.trim_end_matches([' ', '\t']).len());
            if name.is_empty() {
                break;
            }
            let start = name.len() - name.trim_start_matches([' ', '\t']).len();
            name.drain(..start);
            let size = cells.hashed(gda::hash(size_col)).and_then(Cell::number).unwrap_or(0.0);
            sizes.push((name, size as f32));
        }
        // The model the engine takes for no owner size (core's ModelFor(0.0): ModelName was never read,
        // DAOLib #193); a creature's own is chosen by size from `sizes`.
        let model = sizes.first().map_or_default(|(name, _)| name.clone());
        let cell_number = |column: &str| cells.hashed(gda::hash(column)).and_then(Cell::number).unwrap_or(0.0);
        let mut row = Self {
            id,
            model,
            crust: cell_number("CrustEffect") != 0.0,
            fixed_orientation: cell_number("FixedOrientation") != 0.0,
            align_to_ground: cell_number("AlignToGround") != 0.0,
            pause_animate: cell_number("PauseAnimate") != 0.0,
            sizes,
            show_in_paper_doll: cell_number("ShowInPaperDoll") != 0.0,
            ..Self::default()
        };
        // The sounds' volumes and pitches by the row loader's rule (0x007E9E00), from the row's own cells.
        load_row(&cells, &mut row);
        row.label = take_text(&mut cells, "Label");
        row.kind = take_text(&mut cells, "Type");
        row.tree = take_text(&mut cells, "BlendTreeName");
        row.sound_impact = take_text(&mut cells, "SoundImpact");
        row.sound_duration = take_text(&mut cells, "SoundDuration");
        row.sound_cessation = take_text(&mut cells, "SoundCessation");
        row.tint = take_text(&mut cells, "Tint");
        row
    }
}

#[cfg(test)]
mod tests;
