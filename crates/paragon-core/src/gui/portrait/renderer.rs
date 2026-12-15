//! Portrait render target setup and the appearance and expression of the clone.

/// What `PortraitRenderer::Setup` names a renderer's target by before the creature's tag (`Setup::s_namePrefix`, the
/// pointer at 0x00C11C48 to the wide string at 0x00B246B4, pushed at 0x007F3F30).
const PORTRAIT_NAME_PREFIX: &str = "portrait_";

/// The side of a portrait in pixels: `PUSH 0x92` twice for the driver's viewport (0x007F3E91, 0x007F3E96, from the
/// corner (0, 0) with depths 0.0 to 1.0) and twice for the target `CreateRenderTarget` (0x00847330) makes (0x007F3F8A,
/// 0x007F3F8F).
pub const PORTRAIT_SIZE: u32 = 0x92;

/// The colour the portrait's off-screen renderer clears its target to: the four floats `Setup` gives
/// `Renderer::SetClearColor` (0x004597B0), all `FLDZ` (0x007F4165-0x007F4189): black, and transparent.
pub const PORTRAIT_CLEAR_COLOR: [f32; 4] = [0.0; 4];

/// The portrait scene's flag at +0x8C, which `Setup` sets (`MOV byte ptr [ECX + 0x8c], 0x1`, 0x007F41A4): the scene
/// keeps its target's alpha, each blended pass leaving the larger of the pixel's and the target's.
pub const PORTRAIT_SCENE_KEEPS_ALPHA: bool = true;

/// The model the portrait scene's light rig (`portrait_lightrig`, renderer +0x10) is loaded from: the wide string at
/// 0x00B21D6C (`PUSH` at 0x007F404A), given to the graphics' slot +0x80 at 0x007F4082.
pub const PORTRAIT_LIGHT_RIG: &str = "el_lr_new_day2";

/// The model the portrait scene's light probe (`portrait_lightprobe`, renderer +0x14) is loaded from: the wide string
/// at 0x00B21D1C (`PUSH` at 0x007F40AF), given to the graphics' slot +0x80 at 0x007F40EB.
pub const PORTRAIT_LIGHT_PROBE: &str = "el_lp_outside_day";

/// What `PortraitRenderer::Setup` (0x007F3E20) settles of a new renderer from its creature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The render target's name (+0xD4C), which is also the creature's `Portrait` token (creature +0x4C0, slot +0x54 at
    /// 0x007F3FD5): what the portraits movie asks `img://` for.
    pub name: String,
    /// The appearance type the clone's movement controller (+0xA50) is given (`SetAppearanceType` 0x00A63D10 at
    /// 0x007F3FF4): the creature's own as it stands (+0x58 of its appearance, 0x007F3FE3), not its original one.
    pub appearance: i32,
    /// The gender given with it (`CCCreature::GetGender` 0x006A3650 at 0x007F3FE7): the creature's.
    pub gender: i32,
}

/// `PortraitRenderer::Setup` (0x007F3E20), what it settles that is no device's: the target's name,
/// [`PORTRAIT_NAME_PREFIX`], the creature's tag as it stands (+0xB8, `FUN_004c35f0` at 0x007F3F36; no case change) and
/// the count of the renderers set up before it (`Setup::s_counter` 0x00C3905C, read at 0x007F3F0F and raised at
/// 0x007F3F1C whatever follows, appended in decimal by `FUN_004c3580` at 0x007F3F4F); and the clone's appearance type
/// and gender, the creature's own. The name is handed over as the creature's `Portrait` token at once (0x007F3FD5).
///
/// The rest of Setup is the app's, by the consts here: a target and a viewport of [`PORTRAIT_SIZE`], cleared to
/// [`PORTRAIT_CLEAR_COLOR`], in a scene of its own that keeps its alpha ([`PORTRAIT_SCENE_KEEPS_ALPHA`]) with the rig
/// [`PORTRAIT_LIGHT_RIG`], the probe [`PORTRAIT_LIGHT_PROBE`] and the scene's camera (`SetCamera` 0x00537C60 at
/// 0x007F4132), the clone in it (its slot +0x104 at 0x007F414C) drawing its level 0 alone
/// ([`crate::rendering::model_node::CLONE_UNAVAILABLE_LEVELS`], 0x007F4009).
///
/// Left: the run-once flag (+0xD44, 0x007F3E4F-0x007F3E5B). The exe sets a creature's renderer up once and renders into
/// the one target after, which the movie shows live under the one name; the app's picture is a copy of the target the
/// movie loads by name, so each picture is set up anew and takes a new name, or the movie would keep the old copy. The
/// clone's animation base (`CCObject::CreateAnimBase` 0x00694DB0 with kind 8, 0x007F4000) is the engine's player of the
/// expression clip: the app's figure plays nothing, its bones are put where the clip has them. The clone kept from the
/// AI (slot +0x144 with 0 at 0x007F401A, `AIMaster::ClearAILevel` 0x0064B240) and its fade reset (`ResetFade`
/// 0x006951D0): the app's figure is no object of the world and nothing fades it. Not ported, as shipped play does not
/// reach them: a camera `operator new` could not make (0x007F3EAF), a scene the graphics did not give (0x007F402D) and
/// a target the device did not give (0x007F414E).
pub fn setup(counter: &mut u32, tag: &str, appearance: i32, gender: i32) -> Setup {
    let count = *counter;
    *counter = count.wrapping_add(1);
    Setup {
        name: format!("{PORTRAIT_NAME_PREFIX}{tag}{count}"),
        appearance,
        gender,
    }
}

/// The portrait expression clip of a male figure: anim_base 677 (`MOV EBP, 0x2A5`, 0x007F48D3).
const EXPRESSION_CLIP_MALE: i32 = 0x2A5;

/// The portrait expression clip of a female figure (gender 2): anim_base 678 (`MOV EBP, 0x2A6`, 0x007F48E1).
const EXPRESSION_CLIP_FEMALE: i32 = 0x2A6;

/// The gender byte that takes the female clip (`CMP AL, 0x2`, 0x007F48DD).
pub const GENDER_FEMALE: i32 = 2;

/// The expression clip Render (0x007F46E0) poses a figure of `gender` by (0x007F48D3-0x007F48E1): the female one for
/// gender 2, the male one for any other.
fn expression_clip(gender: i32) -> i32 {
    if gender == GENDER_FEMALE {
        EXPRESSION_CLIP_FEMALE
    } else {
        EXPRESSION_CLIP_MALE
    }
}

/// The appearance slots `PortraitRenderer::RefreshClone` (0x007F4440) empties in the clone's copy of the creature's
/// appearance, in its order: the `PUSH 0x5`, `PUSH 0x3` and `PUSH 0x4` at 0x007F44B7, 0x007F44DE and 0x007F44FE, each
/// handed to `CAppearance::SetSlotBaseItem` (0x00747D10) with 0xFFFF, no base item, and to `SetSlotVariation`
/// (0x00747D50) with 0xFF, no variation. They are the head's, the main hand's and the off hand's
/// ([`crate::animation::character::slot_of_inventory_slot`]).
const CLONE_BARE_SLOTS: [u8; 3] = [5, 3, 4];

/// Whether `inventory_slot` maps to one of [`CLONE_BARE_SLOTS`] (head/helmet, main hand, off hand, or ranged ammo),
/// which [`refresh_clone`] strips before photographing the portrait clone.
pub fn is_clone_bare_inventory_slot(inventory_slot: i32) -> bool {
    CLONE_BARE_SLOTS.contains(&crate::animation::character::slot_of_inventory_slot(inventory_slot))
}

/// What `PortraitRenderer::RefreshClone` (0x007F4440) makes of the renderer's clone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshClone<T> {
    /// What the clone wears: the creature's items but those drawn in [`CLONE_BARE_SLOTS`].
    pub wears: Vec<T>,
    /// The expression clip the clone is held in, none where it is held in none.
    pub clip: Option<i32>,
}

/// `PortraitRenderer::RefreshClone` (0x007F4440): the renderer's clone (+0x20) dressed anew from a copy of the
/// creature's appearance and posed for the picture.
///
/// - `worn` is what the creature wears, each item's inventory slot given by `inventory_slot`. The items drawn in the
///   appearance slots [`CLONE_BARE_SLOTS`] are taken off the copy (0x007F44B2-0x007F4514) before it is loaded
///   (`CCCreature::LoadAppearance` 0x006C1E00 at 0x007F45A3): the clone holds no weapon and is bare-headed with the
///   hair its helmet hides; every other item stays.
/// - The clone is posed only where the creature's appearance type (+0x58, `appearance`) is its original one (+0x5A,
///   `original`; `CMP CX, AX` at 0x007F45F0) and it is a humanoid (`ForScript_IsHumanoid` 0x006A25A0 at 0x007F45FF,
///   `humanoid`); the clip is then [`expression_clip`] of its `gender` (0x007F4612-0x007F4623), played from its start
///   (slot +0xB0 at 0x007F464E) and pinned at the record's expression time (+0x7C at 0x007F4681, [`Pose::expression`];
///   `AnimBase::SetAnimationTimeById` 0x00A5C980). A creature changed into another shape, or no humanoid, is given no
///   clip.
///
/// The clone's appearance type and gender for its clips (`SetAppearanceType` 0x00A63D10 at 0x007F4536) and its level 0
/// alone (`SetUnavailableLevels` with 0xE at 0x007F454B) are as [`setup`] gives them. Its model's gore threshold is put
/// at 0 (`SetModelGoreThreshold` 0x006B1BC0 at 0x007F45CD), so the picture shows no blood: the host's figure is no
/// creature of the world and is given no gore.
///
/// Left: the appearance given in place of the creature's own (0x007F449E), which the host hands over as `worn`, the
/// creature's own untouched; the return for a renderer with no creature or no scene (0x007F448D-0x007F4498), which
/// Render (0x007F46E0) rules out by calling Setup first; the clone's script local 0xB set to 1 (`ForScript_SetLocalInt`
/// 0x00703DB0 at 0x007F457A), the clone kept out of the AI (slot +0x144 with 0 at 0x007F455B), its animation base made
/// anew (`CreateAnimBase` 0x00694DB0 with 8) and its fade reset (`ResetFade` 0x006951D0 at 0x007F45D7): the host's
/// figure is no object of the world, runs no script, plays nothing (its bones are put where the clip has them at that
/// time) and is faded by nothing. The texture manager's byte +0xA8 cleared for the load and put back
/// (0x007F4584-0x007F45AF): the host reads the picture once the figure's materials have settled. And the developer's
/// time `s_expressionTimeOverride` (0x00C39058, 0x007F4652), which stands in for the record's only where it is not
/// zero: nothing shipped writes it.
pub fn refresh_clone<T>(
    mut worn: Vec<T>,
    inventory_slot: impl Fn(&T) -> i32,
    appearance: i32,
    original: i32,
    humanoid: bool,
    gender: i32,
) -> RefreshClone<T> {
    worn.retain(|item| !is_clone_bare_inventory_slot(inventory_slot(item)));
    RefreshClone {
        wears: worn,
        clip: (appearance == original && humanoid).then(|| expression_clip(gender)),
    }
}

#[cfg(test)]
#[path = "renderer_tests.rs"]
mod tests;
