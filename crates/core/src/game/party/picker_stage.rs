//! `GameModePartyPicker`'s stage rules: the figures' order, opening poses and effect steps.

use crate::world::game::Data;

/// The sort key of a stage entry whose creature has no row in the `partypicker` table
/// (`GameModePartyPicker::BuildEntries` 0x0076C170 starts the entry's key at 0x7FFFFFFF and the row's ID replaces it).
pub const STAGE_NO_ROW_KEY: i32 = 0x7FFF_FFFF;

/// The order the picker's stage places its figures in (`GameModePartyPicker::SortAndPlaceEntries` 0x0076AE90 sorts the
/// entries by key before it gives each its mark; `operator<(PartyPickerEntry, PartyPickerEntry)` 0x007657C0 is `a.key <
/// b.key`, and the sort 0x00769F60 is an insertion sort for the few entries a pool has, so entries of one key keep
/// their order). Each entry is (creature, key), the key its `partypicker` row's ID or [`STAGE_NO_ROW_KEY`].
pub fn order_stage_entries(entries: &mut [(u32, i32)]) {
    entries.sort_by_key(|e| e.1);
}

/// The party picker's stage (the app's ui/picker_stage.rs): whether an event at `at` seconds was passed as a clip's
/// time went from `before` to `after` (a looping clip's wrapping past its end passes the events on both sides of it;
/// one at the very start fires with the first step).
pub fn event_passed(before: f32, after: f32, len: f32, repeat: bool, at: f32) -> bool {
    if after > before {
        (before < at && at <= after) || (before == 0.0 && at == 0.0)
    } else {
        repeat && after < before && (at > before || at <= after) && at <= len
    }
}

/// What the entry's effect asks this frame.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CrustStep {
    /// `PlaceEffect` (0x00765F90): make the entry's effect on the clone, held unstarted, if it has none.
    pub place: bool,
    /// `EndEffect` (0x00765400) of a picked or locked entry: `StartHeldEffect` (0x0079D810), starting it at its first
    /// phase.
    pub start: bool,
    /// `EndEffect` of any other state: the effect removed.
    pub remove: bool,
}

/// The effect's rules for one frame. `opening`: the clone's first frame (`SetOpeningPoses`, 0x00766AB0: a picked or
/// locked entry places its effect and ends it at once, `EndEffect(immediate)`). Else a pick places it (`SelectEntry`,
/// 0x007660FD; a let-go does nothing to it), and `flag` (+0xCF4, set by the pose's event 8) has the update call
/// `EndEffect`, which starts it for a picked entry and removes it for any other.
pub fn crust_step(
    has_row: bool,
    opening: bool,
    picked: bool,
    was_picked: bool,
    has_effect: bool,
    flag: bool,
) -> CrustStep {
    let mut step = CrustStep::default();
    if !has_row {
        return step;
    }
    if opening && picked {
        step.place = !has_effect;
        step.start = true;
    } else if picked && !was_picked {
        step.place = !has_effect;
    }
    if flag && (has_effect || step.place) {
        if picked {
            step.start = true;
        } else {
            step.remove = true;
        }
    }
    step
}

/// `GameModePartyPicker::SetOpeningPoses` (0x00766AB0), for one entry: the anim_base row its clone opens in. A chosen
/// (1) or locked (7) entry rests in the `TransitionTo` of its row's AddAnimation (+0x14, 0x00766B72), any other in that
/// of its RemoveAnimation (+0x18, 0x00766B4B), each read once (`GdaTables::GetAnimTransitionTo` 0x005CA6B0,
/// [`crate::game::performing::row_transition`]); a row with no `TransitionTo` (0) opens in the pause (0x00766BCC). The
/// clone plays the row at once (slot 0xB0 at 0x00766BF5: speed 1.0, blend -1.0 from 0x00AE2E00), which is the caller's.
/// The tint (`RefreshTint`, [`refresh_tint`](crate::game::party::picker_entry::refresh_tint)) and a chosen or locked
/// entry's effect, placed and ended at once ([`crust_step`]'s `opening`), are its other work.
///
/// Left: the move of the row's root tree to the front of the clone's tree list (`AnimBase::MoveTreeToPosition`,
/// 0x00766BC7), with the AddAnimation 100 that names the tree by itself rather than by its TransitionTo (0x00766B8B): a
/// picker clone here has no tree list, its rows 673 to 676 are read from the picker row's own blend tree and the pause
/// from the creature's clips, so which tree answers a row is fixed. The `ECDynArray` default entry (0x00766B32) is
/// behind the bounds test the loop has already passed (0x00766AF7).
pub fn set_opening_poses(data: &dyn Data, state: i32, add_animation: i32, remove_animation: i32) -> i32 {
    let from = if matches!(
        state,
        crate::game::party::membership::ACTIVE | crate::game::party::membership::LOCKED_ACTIVE
    ) {
        add_animation
    } else {
        remove_animation
    };
    match crate::game::performing::row_transition(data, from) {
        0 => crate::game::performing::PAUSE_ROW,
        row => row,
    }
}
