//! Loop flags and bounded walks along a row's TransitionTo chain.

use super::{rows, trees};
use crate::world::game::Data;

/// The mask `AnimBase::IsAnimationLooping` (0x00A5E940) asks the Animations table's `Type` with
/// (`GdaTables::AnimTypeHasFlag`, `PUSH 0x1` at 0x00A5E9A7 and 0x00A5E9C3): bit 0, the row loops.
pub const ANIM_TYPE_LOOPS: i32 = 1;

/// What an object's model says of the clip of an animation row, for [`is_animation_looping`]: `None` where the object
/// has no model (`AnimBase` +0x18's +4 null, 0x00A5E947); `Some(None)` where none of its trees has the row's own clip
/// (`FindTreeNameForClip` 0x00A5E730 null); `Some(Some(loops))` the clip node's flag in the first tree that has it
/// (`IsAnimationNodeLooping`, the model's slot 0x78, to `ModelAnimationTree::IsLooping` 0x00813CA0: see
/// [`trees::is_looping`]).
pub type ClipNodeLoops = Option<Option<bool>>;

/// `AnimBase::IsAnimationLooping` (0x00A5E940): whether the clip of an animation row loops. With no model, the
/// Animations table's `Type` has [`ANIM_TYPE_LOOPS`] (`AnimTypeHasFlag` 0x005CA610, 0x00A5E9C6: false for row 0). With
/// one, a row with no AnimName filed ([`rows::get_anim_name`]'s found flag, 0x00A5E966: an empty name is filed) does
/// not loop; else the clip node's own flag in the first tree that has the clip decides (0x00A5E998), and where no tree
/// has it the table's bit again (0x00A5E9AA).
pub fn is_animation_looping(data: &dyn Data, row: i32, model: ClipNodeLoops) -> bool {
    let type_loops = || crate::world::objects::placeables::anim_type_has_flag(data, row, ANIM_TYPE_LOOPS);
    let Some(node) = model else {
        return type_loops();
    };
    rows::get_anim_name(data, row).is_some() && node.unwrap_or_else(type_loops)
}

/// Part of `AnimBase::IsAnimationLooping` (0x00A5E940): a body's [`is_animation_looping`] over what its current trees
/// say of the row's clip (`FindTreeNameForClip` 0x00A5E730 walks the base's list, +0x64, in order: the set as the exe's
/// functions composed it, [`trees::TreeSet`], the body's [`super::playing::PlayingRows::trees`]); with no model loaded
/// (`None`), the table's `Type` bit alone (0x00A5E947). The two answers differ: of the 4,252 pairs of a creature tree's
/// clip node (anims.erf with the patches over it, 1,113 trees) and the Animations row of its AnimName, 76 in 49 trees
/// disagree, among them humanoid_overlay.anb's look rows and the bow and staff overlays' (which the weapon style puts
/// in the set), noble.anb's greetings and pose_bow_ready.anb's enter and exit; every monster dialogue tree's comm_v1 to
/// comm_v3 too, but no function of the exe and no file of the game names a `_dlg.anb` tree, so none is ever in a set
/// (#579).
pub fn body_animation_loops(data: &dyn Data, trees: Option<&trees::TreeSet>, row: i32) -> bool {
    is_animation_looping(data, row, trees.and_then(|t| data.clip_loops(t, row)))
}

/// CCObject::SetNextAnimation (0x006956D0) accepts only a looping row.
/// A rejected request leaves the animation base's previous next row alone.
pub(crate) fn next_animation(row: i32, loops: impl FnOnce(i32) -> bool) -> Option<i32> {
    loops(row).then_some(row)
}

/// The state of an animation row (`GdaTables::GetAnimState`, anim_base's `State`), and a row's looping and
/// TransitionTo, as the transition walks below read them.
pub struct StateRows<'a> {
    /// anim_base's `State` of the row; 0 for none.
    pub state: &'a dyn Fn(i32) -> i32,
    pub loops: &'a dyn Fn(i32) -> bool,
    pub transition_to: &'a dyn Fn(i32) -> i32,
}

/// The first looping row along TransitionTo from `row`, five steps at most; `row` itself where it loops, and the row
/// reached after the five where none does (`CCCreature::ChooseAmbientIdle` 0x006A26D0 walks it so, 0x006A2750).
pub fn first_looping_row(rows: &StateRows, row: i32) -> i32 {
    let mut at = row;
    if (rows.loops)(at) {
        return at;
    }
    for _ in 0..5 {
        at = (rows.transition_to)(at);
        if (rows.loops)(at) {
            break;
        }
    }
    at
}

/// `CCCreature::SkipToStateLoop` (0x00696060), which `ExecuteEffect` (0x007AAC10, at 0x007AACFD) runs on the effect's
/// row when the effect's flag asks for no skip, with the creature's next animation (`CCObject::GetNextAnimation`) as
/// `current`: where the effect's row `effect` is not looping and shares the non-zero state of `current`, the loop of
/// that state: the first looping row along TransitionTo, at most five steps, and the row reached after the fifth where
/// none loops. Else `effect` itself.
pub fn skip_to_state_loop(rows: &StateRows, current: i32, effect: i32) -> i32 {
    let state = (rows.state)(current);
    if state != (rows.state)(effect) || state == 0 || (rows.loops)(effect) {
        return effect;
    }
    first_looping_row(rows, effect)
}
