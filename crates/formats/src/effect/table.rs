use crate::gda::{self, Cell};
use crate::m2da;

/// A sound a row plays: its event's name and its volume and pitch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
}

/// A model a row takes at a size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SizedModel {
    /// `ModelNameN` trimmed of spaces and tabs, as the engine loads it, without `.mmh`.
    pub model: String,
    /// `SizeN`.
    pub size: f32,
}

impl SizedModel {
    /// Returns the model's file, e.g. `"fxc_wisp_c.mmh"`; empty if [`SizedModel::model`] is empty.
    pub fn file(&self) -> String {
        with_extension(&self.model, ".mmh")
    }
}

/// The model an effect is drawn with and how much it is scaled.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub model: SizedModel,
    /// The owner's size over the model's: 1 where either is 0.
    pub scale: f32,
}

impl Default for Chosen {
    fn default() -> Self {
        Self {
            model: SizedModel::default(),
            scale: 1.0,
        }
    }
}

/// An effect's row of the visual effects table (`vfx_base.gda`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: i32,
    pub label: String,
    /// `"D"`, `"F"`, `"T"`, `"C"`.
    pub kind: String,
    pub fixed_orientation: bool,
    pub align_to_ground: bool,
    /// `ModelName1..3` with `Size1..3`: the leading ones that name a model, and `ModelName2` and `3` only when
    /// `Size1` is above 0, as the engine's row loader reads them.
    pub sizes: Vec<SizedModel>,
    /// `BlendTreeName`: the `.anb` without its extension.
    pub tree: String,
    /// `CrustEffect`.
    pub crust: bool,
    pub impact: Sound,
    pub duration: Sound,
    pub cessation: Sound,
    pub tint: String,
    pub load_global: i64,
    pub pause_animate: bool,
    pub priority: i64,
    pub show_in_paper_doll: bool,
}

impl Row {
    /// Returns the model the engine takes for an owner of a size (0x007EA550): with a size and `Size1` above 0 and
    /// several models, the one whose size is nearest the owner's (a tie the smaller, one past the last size the last),
    /// else the first; scaled by owner size over its size. `None` for a row with no model.
    pub fn model_for(&self, owner_size: f32) -> Option<Chosen> {
        if self.sizes.is_empty() {
            return None;
        }
        let mut at = 0;
        if owner_size > 0.0 && self.sizes[0].size > 0.0 && self.sizes.len() > 1 && owner_size > self.sizes[0].size {
            at = self.sizes.len() - 1;
            for i in 1..self.sizes.len() {
                if owner_size <= self.sizes[i].size {
                    let upper = self.sizes[i].size - owner_size < owner_size - self.sizes[i - 1].size;
                    at = if upper { i } else { i - 1 };
                    break;
                }
            }
        }
        let taken = self.sizes[at].clone();
        let scale = if owner_size > 0.0 && taken.size > 0.0 {
            owner_size / taken.size
        } else {
            1.0
        };
        Some(Chosen { model: taken, scale })
    }

    /// Returns the tree's file, e.g. `"fxc_wisp_c.anb"`; empty for a row with no tree.
    pub fn tree_file(&self) -> String {
        with_extension(&self.tree, ".anb")
    }
}

/// Returns an effect's row from the merged visual effects table (`vfx_`), or `None` if `id` is absent.
pub fn row_of(effects: &m2da::Merged, id: i32) -> Option<Row> {
    let row = effects.find_row(id)?;
    let number = |column: &str| cell_number(effects, row, column);
    let text = |column: &str| cell_text(effects, row, column);
    let mut out = Row {
        id,
        label: text("Label"),
        kind: text("Type"),
        fixed_orientation: number("FixedOrientation") != 0.0,
        align_to_ground: number("AlignToGround") != 0.0,
        sizes: Vec::new(),
        tree: text("BlendTreeName"),
        crust: number("CrustEffect") != 0.0,
        impact: sound_of(effects, row, ["SoundImpact", "SoundImpactVolume", "SoundImpactPitch"]),
        duration: sound_of(
            effects,
            row,
            ["SoundDuration", "SoundDurationVolume", "SoundDurationPitch"],
        ),
        cessation: sound_of(
            effects,
            row,
            ["SoundCessation", "SoundCessationVolume", "SoundCessationPitch"],
        ),
        tint: text("Tint"),
        load_global: number("LoadGlobal") as i64,
        pause_animate: number("PauseAnimate") != 0.0,
        priority: number("Priority") as i64,
        show_in_paper_doll: number("ShowInPaperDoll") != 0.0,
    };
    for (model_col, size_col) in [
        ("ModelName1", "Size1"),
        ("ModelName2", "Size2"),
        ("ModelName3", "Size3"),
    ] {
        let mut name = text(model_col);
        let start = name.len() - name.trim_start_matches([' ', '\t']).len();
        let end = name.trim_end_matches([' ', '\t']).len();
        if start >= end || out.sizes.first().is_some_and(|model| model.size <= 0.0) {
            break;
        }
        name.truncate(end);
        name.drain(..start);
        out.sizes.push(SizedModel {
            model: name,
            size: number(size_col) as f32,
        });
    }
    Some(out)
}

fn cell_text(table: &m2da::Merged, row: usize, column: &str) -> String {
    let Some(col) = table.find_column(gda::hash(column)) else {
        return String::new();
    };
    match table.cell(row, col) {
        Some(Cell::Text(s)) => s,
        _ => String::new(),
    }
}

fn cell_number(table: &m2da::Merged, row: usize, column: &str) -> f64 {
    let Some(col) = table.find_column(gda::hash(column)) else {
        return 0.0;
    };
    match table.cell(row, col) {
        Some(Cell::Int(n)) => n as f64,
        Some(Cell::Float(v)) => v,
        _ => 0.0,
    }
}

fn sound_of(table: &m2da::Merged, row: usize, [name, volume, pitch]: [&str; 3]) -> Sound {
    Sound {
        name: cell_text(table, row, name),
        volume: cell_number(table, row, volume) as f32,
        pitch: cell_number(table, row, pitch) as f32,
    }
}

fn with_extension(stem: &str, extension: &str) -> String {
    if stem.is_empty() {
        String::new()
    } else {
        format!("{stem}{extension}")
    }
}
