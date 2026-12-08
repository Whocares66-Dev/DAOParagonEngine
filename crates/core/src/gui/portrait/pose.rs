//! Portrait table selection and the camera, expression, and tint it supplies.

use super::sliders::BACKGROUND_SLIDER;
use crate::math::Vec3;

/// The row index Render's static-portrait search starts at: `MOV EBP, 0x1` (0x007F47A7), so row 0 is never examined.
const OVERRIDE_START_INDEX: usize = 1;

/// A creature's static portrait, the override check of `PortraitRenderer::Render` (0x007F46E0, 0x007F4775-0x007F4803):
/// the first of the table's rows from index 1 (`EBP = 1`, 0x007F47A7) whose Appearance is the creature's appearance
/// type (+0x58, 0x007F47D4) gives its Override (0x007F47FC), and a non-empty one is the portrait (0x007F47FE). The
/// search stops at that row whatever its Override, and no appearance type is left out.
pub fn static_portrait<R: Copy>(
    rows: &[R],
    appearance_of: impl Fn(R) -> Option<i32>,
    override_of: impl Fn(R) -> Option<String>,
    appearance: i32,
) -> Option<String> {
    rows.iter()
        .skip(OVERRIDE_START_INDEX)
        .copied()
        .find(|&r| appearance_of(r) == Some(appearance))
        .and_then(override_of)
        .filter(|o| !o.is_empty())
}

/// The hero's tag (`g_TagPlayer` 0x00C39060).
const TAG_PLAYER: &str = "player";

/// The paper creature's tag (`g_TagPaperdoll` 0x00C3907C).
pub const TAG_PAPERDOLL: &str = "paperdoll";

/// The portraits row a renderer starts with, and where `ReadPortraitRow` (0x007F3740) and PlaceCamera's appearance
/// search (0x007F31DC) start: the constructor (0x007F3D80) sets +0xD48 to 1, and both searches count from `EBX`/`EDI` =
/// 1, so row 0 is never examined.
const RENDERER_START_INDEX: usize = 1;

/// The value PlaceCamera's callers pass where the row is to give it: 65505.0 (0x477FE100: Render 0x007F46E0 passes it
/// for every value of a creature framed by its row, and for the lights of the hero and the paper creature; PlaceCamera
/// compares each parameter with the double at 0x00B1D9C8, 0x007F3234).
pub const UNSET: f32 = 65505.0;

/// The appearance type PlaceCamera never searches the table for when the renderer's row is the start row: 15, Human
/// (apr_base; `CMP word ptr [EAX + 0x58], 0xf`, 0x007F31A9).
const APPEARANCE_HUMAN: i32 = 15;

/// The renderer's row (+0xD48), as `ReadPortraitRow` (0x007F3740) sets it when the renderer is made: the first row
/// index from 1 whose Tag, lower-cased (`String::ToLowerAscii`), is the creature's tag lower-cased; else the start row.
/// The hero's tag (the tags differ, 0x004C0E50, is false) skips the search: its row is the start row whatever the table
/// has.
fn renderer_row(row_count: usize, tag_of: impl Fn(usize) -> Option<String>, tag: &str) -> usize {
    if tag == TAG_PLAYER {
        return RENDERER_START_INDEX;
    }
    (RENDERER_START_INDEX..row_count)
        .find(|&i| tag_of(i).is_some_and(|t| t.eq_ignore_ascii_case(tag)))
        .unwrap_or(RENDERER_START_INDEX)
}

/// The Label of the portraits row character creation copies the paper creature's camera from (the narrow string at
/// 0x00AEA918, `PUSH 0xaea918` at 0x00739EE4).
const DEFAULT_LABEL: &str = "default";

/// The row index `GUICharGen::HandleMessage_CharGenStartAppearanceSceneMessage` (0x00739D20) copies the paper
/// creature's portrait record from: the first, from index 0 (`XOR EBX,EBX` at 0x00739EB9), whose Label (the column of
/// hash 0xB49CA166, 0x00739EDA; not the Tag) is [`DEFAULT_LABEL`] without regard to case (`EqualsNoCase` 0x004C0A50 at
/// 0x00739EFF; `MOV EBP,EBX` at 0x00739F2B); with none, [`DEFAULT_ROW_ELSE`].
fn default_row(row_count: usize, label_of: impl Fn(usize) -> Option<String>) -> usize {
    (0..row_count)
        .find(|&i| label_of(i).is_some_and(|l| l.eq_ignore_ascii_case(DEFAULT_LABEL)))
        .unwrap_or(DEFAULT_ROW_ELSE)
}

/// The row index [`default_row`] gives where no Label is [`DEFAULT_LABEL`]: EBP, still the 1 of 0x00739DA5 at the reads
/// (`PUSH EBP`, 0x00739F52 on).
const DEFAULT_ROW_ELSE: usize = 1;

/// PlaceCamera's forcing flag (0x007F3130, 0x007F3175-0x007F31D1): never for the paper creature (0x007F317A); otherwise
/// set when the appearance type (+0x58) is not the original type (+0x5A, `SETNZ` at 0x007F319B), or when the renderer's
/// row is still the start row (0x007F31A0), the type is not Human (0x007F31A9) and the tag is not the hero's
/// (0x007F31BB). The tags are compared exactly (`std::wstring::compare`, 0x004C0E50).
pub fn camera_forced(tag: &str, renderer_row: usize, appearance: i32, original: i32) -> bool {
    if tag == TAG_PAPERDOLL {
        return false;
    }
    let changed = appearance != original;
    let untagged = renderer_row == RENDERER_START_INDEX && appearance != APPEARANCE_HUMAN && tag != TAG_PLAYER;
    changed || untagged
}

/// The row PlaceCamera reads (0x007F3130): the renderer's, but where the flag is set, the first row index from 1 whose
/// Appearance cell (`0x052BEA01`, read at 0x007F3202; a failed read is passed over, 0x007F3204) is the appearance type
/// (0x007F3218; 0x007F3229 takes the index), else still the renderer's (0x007F322D).
fn camera_row(
    renderer_row: usize,
    forced: bool,
    row_count: usize,
    appearance_of: impl Fn(usize) -> Option<i32>,
    appearance: i32,
) -> usize {
    if !forced {
        return renderer_row;
    }
    (RENDERER_START_INDEX..row_count)
        .find(|&i| appearance_of(i) == Some(appearance))
        .unwrap_or(renderer_row)
}

/// One of PlaceCamera's eight values (pitch, turn, distance, up, sideways, the lights' X, Y, Z; 0x007F3231-0x007F3381):
/// the row's where it was passed [`UNSET`] or the flag is set, else the value passed. A cell that cannot be read leaves
/// the value passed (the read writes nothing).
fn camera_value(passed: f32, forced: bool, row: impl FnOnce() -> Option<f32>) -> f32 {
    if passed == UNSET || forced {
        row().unwrap_or(passed)
    } else {
        passed
    }
}

/// A portrait's pose: its portraits-table row's camera (pitch, rotation in degrees, distance in metres, up and sideways
/// offsets), its lights' place, its expression and its backdrop's tint, as PlaceCamera (0x007F3130) and the renderer's
/// row (`ReadPortraitRow` 0x007F3740) give them, the record's where the portrait sliders moved them
/// ([`Pose::apply_moves`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pitch: f32,
    pub rotation: f32,
    pub distance: f32,
    pub z: f32,
    pub x: f32,
    /// LightXAdjust, LightYAdjust, LightZAdjust: where the lights' rig and the probe stand in the scene's frame
    /// (`PlaceCamera` gives both nodes, +0x10 and +0x14, the position of its last three parameters whatever the camera
    /// does).
    pub light: Vec3,
    /// The Expression column: the time, in seconds, the portrait expression clip is held at.
    pub expression: f32,
    /// The PortraitTint column: the backdrop's tint (`PortraitProperties.PortraitTint`).
    pub tint: i32,
}

impl Pose {
    /// The shipped portraits table's Default row, which stands in for a value the table has no cell for.
    pub const DEFAULT: Self = Self {
        pitch: -7.5,
        rotation: 23.5,
        distance: 0.675,
        z: 0.038,
        x: 0.007,
        light: Vec3::new(-5.0, 80.0, 5.0),
        expression: 0.0,
        tint: 1,
    };

    /// A creature's portrait pose (`row_count` rows of the portraits table, read by index through `text` and `number`):
    /// the camera and lights PlaceCamera (0x007F3130) gives it, the tint and expression its renderer's row gives it
    /// (`ReadPortraitRow` 0x007F3740).
    ///
    /// Two rows, picked apart. The renderer's (+0xD48) is its Tag's, else the start row (index 1), and the hero's is
    /// always the start row ([`renderer_row`]); the tint and the expression are that row's, but the hero keeps tint 1
    /// and expression 0.0 with no read (0x007F379B). PlaceCamera's own starts as the renderer's and is forced to the
    /// appearance type's row ([`camera_forced`], [`camera_row`]): every value is read from it where forced, else only
    /// those passed unset ([`camera_value`]). Render (0x007F46E0) passes the hero's and the paper creature's camera
    /// from their record (`record`, the save's: pitch, turn, distance, up and sideways as Render gives them; else the
    /// Default row's, as character creation copies it, 0x00739D20), X the other way, and every other value unset.
    /// `appearance` is the creature's appearance type (+0x58) and `original` its original one (+0x5A).
    pub fn of_rows(
        row_count: usize,
        text: impl Fn(usize, &str) -> Option<String>,
        number: impl Fn(usize, &str) -> Option<f32>,
        tag: &str,
        (appearance, original): (i32, i32),
        record: Option<(f32, f32, f32, f32, f32)>,
    ) -> Self {
        let renderer = renderer_row(row_count, |i| text(i, "Tag"), tag);
        let forced = camera_forced(tag, renderer, appearance, original);
        let camera = camera_row(
            renderer,
            forced,
            row_count,
            |i| number(i, "Appearance").map(|a| a as i32),
            appearance,
        );
        let d = Self::DEFAULT;
        // The values Render passes PlaceCamera: the record's camera for the hero and the paper creature, X given the
        // other way (the record's H times -1.0, the double at 0x00AF0E48), and the unset marker for the rest.
        let passed = if framed_by_record(tag) {
            record.unwrap_or_else(|| {
                // The record character creation copies from the Default row ([`default_row`]; 0x00739FDB to
                // 0x0073A042).
                let default = default_row(row_count, |i| text(i, "Label"));
                let copied = |column: &str, fallback: f32| number(default, column).unwrap_or(fallback);
                (
                    copied("CameraPitch", d.pitch),
                    copied("CameraRotation", d.rotation),
                    copied("CameraDistance", d.distance),
                    copied("CameraZAdjust", d.z),
                    -copied("CameraXAdjust", d.x),
                )
            })
        } else {
            (UNSET, UNSET, UNSET, UNSET, UNSET)
        };
        // A value still unset is one the table has no cell for, where the game would place the camera at the marker:
        // the Default row's values ([`Pose::DEFAULT`]) stand in.
        let value = |passed: f32, column: &str, fallback: f32| {
            let v = camera_value(passed, forced, || number(camera, column));
            if v == UNSET { fallback } else { v }
        };
        let hero = tag == TAG_PLAYER;
        let renderer_value = |column: &str, fallback: f32| number(renderer, column).unwrap_or(fallback);
        Self {
            pitch: value(passed.0, "CameraPitch", d.pitch),
            rotation: value(passed.1, "CameraRotation", d.rotation),
            distance: value(passed.2, "CameraDistance", d.distance),
            z: value(passed.3, "CameraZAdjust", d.z),
            x: value(passed.4, "CameraXAdjust", d.x),
            light: Vec3::new(
                value(UNSET, "LightXAdjust", d.light.x),
                value(UNSET, "LightYAdjust", d.light.y),
                value(UNSET, "LightZAdjust", d.light.z),
            ),
            expression: if hero {
                d.expression
            } else {
                renderer_value("Expression", d.expression)
            },
            // The record's PortraitTint (+0x6C), set by 0x007F3740 from the renderer's row; for the hero the table step
            // is skipped (0x004C0E50 on `g_TagPlayer`) and the record takes the tint's starting value, 1.
            tint: if hero {
                d.tint
            } else {
                renderer_value("PortraitTint", d.tint as f32) as i32
            },
        }
    }

    /// The record's fields the sliders write, as the setters and getters have them (0x007FE900 to 0x007FE9C0): the
    /// pitch (Look Up / Down, +0x58), the turn (+0x5C), the camera's distance (+0x60), the move left / right (+0x64,
    /// which Render gives the camera the other way: `x`), the move up / down (+0x68, `z`), the backdrop (+0x6C,
    /// `PortraitTint`) and the expression (+0x7C).
    pub fn apply_moves(&mut self, moves: &[(u8, f32)]) {
        for &(id, v) in moves {
            match id {
                0x32 => self.pitch = v,
                0x33 => self.rotation = v,
                0x34 => self.distance = v,
                0x35 => self.x = -v,
                0x36 => self.z = v,
                BACKGROUND_SLIDER => self.tint = v.round() as i32,
                0x39 => self.expression = v,
                _ => {}
            }
        }
    }

    /// A portrait slider's value as the record holds it, the inverse of [`Pose::apply_moves`]: the getters 0x007FE900
    /// (pitch), 0x007FE920 (turn), 0x007FE940 (distance), 0x007FE960 (left / right), 0x007FE980 (up / down), 0x007FE9A0
    /// (background), 0x007FE9C0 (expression).
    pub fn slider_value(&self, id: u8) -> Option<f32> {
        Some(match id {
            0x32 => self.pitch,
            0x33 => self.rotation,
            0x34 => self.distance,
            0x35 => -self.x,
            0x36 => self.z,
            BACKGROUND_SLIDER => self.tint as f32,
            0x39 => self.expression,
            _ => return None,
        })
    }
}

/// Whether Render (0x007F46E0) frames a creature of `tag` by its own record: the paperdoll's (`g_TagPaperdoll`
/// 0x00C3907C, 0x007F494F) and the hero's (`g_TagPlayer` 0x00C39060, 0x007F4969); any other is framed by its row (every
/// parameter the unset marker, 0x007F4977).
fn framed_by_record(tag: &str) -> bool {
    tag.eq_ignore_ascii_case(TAG_PLAYER) || tag.eq_ignore_ascii_case(TAG_PAPERDOLL)
}

#[cfg(test)]
#[path = "pose_tests.rs"]
mod tests;
