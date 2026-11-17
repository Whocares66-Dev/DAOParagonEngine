//! `GameModePartyPicker`'s stage rules: the figures' order, opening poses and effect steps.

use crate::world::game::Data;

/// The sort key of a stage entry whose creature has no row in the `partypicker` table (`GameModePartyPicker::BuildEntries`
/// 0x0076C170 starts the entry's key at 0x7FFFFFFF and the row's ID replaces it).
pub const STAGE_NO_ROW_KEY: i32 = 0x7FFF_FFFF;

/// The order the picker's stage places its figures in (`GameModePartyPicker::SortAndPlaceEntries` 0x0076AE90 sorts the entries
/// by key before it gives each its mark; `operator<(PartyPickerEntry, PartyPickerEntry)` 0x007657C0 is `a.key < b.key`, and the
/// sort 0x00769F60 is an insertion sort for the few entries a pool has, so entries of one key keep their order). Each entry is
/// (creature, key), the key its `partypicker` row's ID or [`STAGE_NO_ROW_KEY`].
pub fn order_stage_entries(entries: &mut [(u32, i32)]) {
    entries.sort_by_key(|e| e.1);
}

/// The party picker's stage (the app's ui/picker_stage.rs): whether an event at `at` seconds was passed as a clip's time went from `before` to `after` (a looping clip's wrapping past its
/// end passes the events on both sides of it; one at the very start fires with the first step).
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
    /// `EndEffect` (0x00765400) of a picked or locked entry: `StartHeldEffect` (0x0079D810), starting it at its first phase.
    pub start: bool,
    /// `EndEffect` of any other state: the effect removed.
    pub remove: bool,
}

/// The effect's rules for one frame. `opening`: the clone's first frame (`SetOpeningPoses`, 0x00766AB0: a picked or locked entry
/// places its effect and ends it at once, `EndEffect(immediate)`). Else a pick places it (`SelectEntry`, 0x007660FD; a let-go
/// does nothing to it), and `flag` (+0xCF4, set by the pose's event 8) has the update call `EndEffect`, which starts it for a
/// picked entry and removes it for any other.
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

/// `GameModePartyPicker::SetOpeningPoses` (0x00766AB0), for one entry: the anim_base row its clone opens in. A chosen (1) or
/// locked (7) entry rests in the `TransitionTo` of its row's AddAnimation (+0x14, 0x00766B72), any other in that of its
/// RemoveAnimation (+0x18, 0x00766B4B), each read once (`GdaTables::GetAnimTransitionTo` 0x005CA6B0,
/// [`crate::game::performing::row_transition`]); a row with no `TransitionTo` (0) opens in the pause (0x00766BCC). The clone plays
/// the row at once (slot 0xB0 at 0x00766BF5: speed 1.0, blend -1.0 from 0x00AE2E00), which is the caller's. The tint
/// (`RefreshTint`, [`refresh_tint`]) and a chosen or locked entry's effect, placed and ended at once ([`crust_step`]'s
/// `opening`), are its other work.
///
/// Left: the move of the row's root tree to the front of the clone's tree list (`AnimBase::MoveTreeToPosition`, 0x00766BC7),
/// with the AddAnimation 100 that names the tree by itself rather than by its TransitionTo (0x00766B8B): a picker clone
/// here has no tree list, its rows 673 to 676 are read from the picker row's own blend tree and the pause from the
/// creature's clips, so which tree answers a row is fixed. The `ECDynArray` default entry (0x00766B32) is behind the bounds
/// test the loop has already passed (0x00766AF7).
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Figures go to the stage's marks in table order, those without a row last, and creatures with equal keys in the order
    /// they were given (0x0076AE90 sorting by 0x007657C0).
    #[test]
    fn the_stage_places_figures_by_their_table_row_and_the_unlisted_last() {
        let mut entries = [
            (10, STAGE_NO_ROW_KEY),
            (11, 3),
            (12, 0),
            (13, STAGE_NO_ROW_KEY),
            (14, 1),
        ];
        order_stage_entries(&mut entries);
        assert_eq!(entries.map(|e| e.0), [12, 14, 11, 10, 13]);
    }

    #[test]
    fn event_is_passed_once_per_crossing() {
        assert!(event_passed(0.1, 0.2, 1.0, false, 0.15));
        assert!(!event_passed(0.2, 0.3, 1.0, false, 0.15));
        // An event at the very start fires with the first step.
        assert!(event_passed(0.0, 0.016, 1.0, false, 0.0));
        // A loop's wrap passes events on both sides.
        assert!(event_passed(0.95, 0.02, 1.0, true, 0.98));
        assert!(event_passed(0.95, 0.02, 1.0, true, 0.01));
        assert!(!event_passed(0.95, 0.02, 1.0, true, 0.5));
        // A one-shot held at its end passes nothing.
        assert!(!event_passed(0.99, 0.99, 1.0, false, 0.99));
    }

    #[test]
    fn effect_follows_the_entry() {
        let place_start = CrustStep {
            place: true,
            start: true,
            remove: false,
        };
        let place_only = CrustStep {
            place: true,
            start: false,
            remove: false,
        };
        // Opening picked or locked: placed and started at once (SetOpeningPoses).
        assert_eq!(crust_step(true, true, true, true, false, false), place_start);
        // Opening available: nothing.
        assert_eq!(crust_step(true, true, false, false, false, false), CrustStep::default());
        // Picked later: placed, held until the event.
        assert_eq!(crust_step(true, false, true, false, false, false), place_only);
        // The event with a picked entry starts it; with a let-go entry removes it.
        assert!(crust_step(true, false, true, true, true, true).start);
        assert!(crust_step(true, false, false, true, true, true).remove);
        // The event with no effect does nothing (EndEffect on handle -1).
        assert_eq!(crust_step(true, false, false, false, false, true), CrustStep::default());
        // A row without a VFX has no effect.
        assert_eq!(crust_step(false, true, true, true, false, true), CrustStep::default());
        // A let-go alone leaves the effect until the event.
        assert_eq!(crust_step(true, false, false, true, true, false), CrustStep::default());
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): an entry already holding an effect (+0x30 not -1, the JNZ at
    /// 0x00765FBA) places none, on a pick or on the opening frame.
    #[test]
    fn place_effect_places_nothing_over_an_effect_held() {
        assert!(!crust_step(true, false, true, false, true, false).place);
        assert!(!crust_step(true, true, true, true, true, false).place);
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): a row naming no effect (+0x2C zero, the JZ at 0x00765FC1) places
    /// nothing, whatever the entry's state.
    #[test]
    fn place_effect_places_nothing_for_a_row_without_one() {
        for opening in [false, true] {
            for picked in [false, true] {
                for was_picked in [false, true] {
                    for flag in [false, true] {
                        assert_eq!(
                            crust_step(false, opening, picked, was_picked, false, flag),
                            CrustStep::default()
                        );
                    }
                }
            }
        }
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): a row's effect with none held is placed and its id kept in +0x30
    /// (0x00766013), so the next call, with the effect held, places no second one.
    #[test]
    fn place_effect_places_once_and_keeps_it() {
        assert!(crust_step(true, false, true, false, false, false).place);
        assert!(crust_step(true, true, true, true, false, false).place);
        assert!(!crust_step(true, false, true, true, true, false).place);
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): the effect placed is held unstarted. A pick (`SelectEntry`
    /// 0x00766040) leaves it held until the pose's event 8, while the opening frame (`SetOpeningPoses` 0x00766AB0)
    /// starts it at once by `EndEffect` (0x00765400).
    #[test]
    fn place_effect_holds_the_effect_until_end_effect() {
        let held = crust_step(true, false, true, false, false, false);
        assert!(held.place && !held.start && !held.remove);
        let opening = crust_step(true, true, true, true, false, false);
        assert!(opening.place && opening.start);
        assert!(crust_step(true, false, true, true, true, true).start);
    }

    /// The Animations table of the tests: TransitionTo sends 10 to 11, 11 to 12 and 20 to 21, row 40's cell is 0, row 30
    /// has other columns only and row 50 a TransitionTo in another table only.
    struct Transitions;

    impl Data for Transitions {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            use crate::game::commands::animation::TABLE_ANIMATIONS;
            match (table, column, row) {
                (TABLE_ANIMATIONS, "TransitionTo", 10) => Some(11),
                (TABLE_ANIMATIONS, "TransitionTo", 11) => Some(12),
                (TABLE_ANIMATIONS, "TransitionTo", 20) => Some(21),
                (TABLE_ANIMATIONS, "TransitionTo", 40) => Some(0),
                (TABLE_ANIMATIONS, "Type" | "State", 30) => Some(31),
                (t, "TransitionTo", 50) if t != TABLE_ANIMATIONS => Some(51),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `GameModePartyPicker::SetOpeningPoses` (0x00766AB0): a chosen or locked entry opens in its AddAnimation's (+0x14)
    /// TransitionTo (0x00766B72).
    #[test]
    fn set_opening_poses_a_chosen_or_locked_entry_rests_after_its_add_animation() {
        for state in [
            crate::game::party::membership::ACTIVE,
            crate::game::party::membership::LOCKED_ACTIVE,
        ] {
            assert_eq!(set_opening_poses(&Transitions, state, 10, 20), 11);
            assert_eq!(set_opening_poses(&Transitions, state, 10, 0), 11);
        }
    }

    /// 0x00766B4B: any other state opens in its RemoveAnimation's (+0x18) TransitionTo, whatever its AddAnimation.
    #[test]
    fn set_opening_poses_any_other_entry_rests_after_its_remove_animation() {
        for state in [
            0,
            crate::game::party::membership::AVAILABLE,
            crate::game::party::membership::UNAVAILABLE,
            crate::game::party::membership::SUSPENDED,
        ] {
            assert_eq!(set_opening_poses(&Transitions, state, 10, 20), 21);
            assert_eq!(set_opening_poses(&Transitions, state, 0, 20), 21);
        }
    }

    /// 0x00766BCC: a row with no TransitionTo (`GetAnimTransitionTo` 0x005CA6B0 answers 0: a 0 cell, no cell, no row) opens
    /// in the pause, picked or not.
    #[test]
    fn set_opening_poses_a_row_without_a_transition_opens_in_the_pause() {
        use crate::game::party::membership::ACTIVE;
        use crate::game::party::membership::AVAILABLE;
        use crate::game::performing::PAUSE_ROW;
        for none in [40, 30, 999, 0] {
            assert_eq!(set_opening_poses(&Transitions, ACTIVE, none, 20), PAUSE_ROW);
            assert_eq!(set_opening_poses(&Transitions, AVAILABLE, 10, none), PAUSE_ROW);
        }
    }

    /// One call of 0x005CA6B0 per entry, on the entry's own column (+0x14 or +0x18): the TransitionTo of the row played is
    /// not followed further, and only the Animations table's TransitionTo column answers.
    #[test]
    fn set_opening_poses_reads_one_transition_of_the_animations_table() {
        use crate::game::party::membership::ACTIVE;
        use crate::game::party::membership::AVAILABLE;
        assert_eq!(set_opening_poses(&Transitions, ACTIVE, 10, 0), 11);
        assert_eq!(set_opening_poses(&Transitions, AVAILABLE, 0, 10), 11);
        assert_eq!(
            set_opening_poses(&Transitions, ACTIVE, 50, 0),
            crate::game::performing::PAUSE_ROW
        );
    }

    /// 0x00766BA3-0x00766BAC: a chosen or locked entry with an effect row places it and ends it at once on the opening
    /// frame, `EndEffect(1)` starting it then, with no event 8; an entry in any other state gets none.
    #[test]
    fn set_opening_poses_places_and_starts_a_picked_entrys_effect() {
        let step = crust_step(true, true, true, true, false, false);
        assert!(step.place && step.start && !step.remove);
        assert_eq!(crust_step(true, true, false, false, false, false), CrustStep::default());
    }

    /// An effect placed by a pick on the frame of the event 8 is the one `EndEffect` (0x00765400) starts: the place's
    /// id is in +0x30 before the update reads it.
    #[test]
    fn place_effect_on_the_events_frame_is_started() {
        let step = crust_step(true, false, true, false, false, true);
        assert!(step.place && step.start && !step.remove);
    }

    /// `PartyPickerEntry::Update` (0x00765880): a set +0xCF4 with a chosen or locked entry ends its effect by
    /// `EndEffect` (0x007658D4), which starts the held effect and neither places nor removes it.
    #[test]
    fn the_update_with_the_flag_set_starts_a_picked_entrys_effect() {
        let start = CrustStep {
            place: false,
            start: true,
            remove: false,
        };
        assert_eq!(crust_step(true, false, true, true, true, true), start);
    }

    /// `PartyPickerEntry::Update` (0x00765880): with the flag set, an entry in any state but chosen or locked has its
    /// effect removed by `EndEffect` (0x00765400).
    #[test]
    fn the_update_with_the_flag_set_removes_a_let_go_entrys_effect() {
        let remove = CrustStep {
            place: false,
            start: false,
            remove: true,
        };
        assert_eq!(crust_step(true, false, false, true, true, true), remove);
        assert_eq!(crust_step(true, false, false, false, true, true), remove);
    }

    /// `PartyPickerEntry::Update` (0x00765880): a clear flag skips `EndEffect` (the JZ at 0x007658C4), so a held
    /// effect is neither started nor removed, picked or not.
    #[test]
    fn the_update_with_the_flag_clear_leaves_the_effect() {
        assert_eq!(crust_step(true, false, true, true, true, false), CrustStep::default());
        assert_eq!(crust_step(true, false, false, true, true, false), CrustStep::default());
        assert_eq!(crust_step(true, false, false, false, true, false), CrustStep::default());
    }

    /// `PartyPickerEntry::Update` (0x00765880) zeroes +0xCF4 as it takes it (0x007658CA): the event's frame ends the
    /// effect, and the next frame, with no new event, asks nothing.
    #[test]
    fn the_flag_ends_the_effect_once() {
        assert!(crust_step(true, false, false, true, true, true).remove);
        assert_eq!(crust_step(true, false, false, false, true, false), CrustStep::default());
        assert!(crust_step(true, false, true, true, true, true).start);
        assert_eq!(crust_step(true, false, true, true, true, false), CrustStep::default());
    }

    /// `PartyPickerEntry::Update` (0x00765880) advances the clone's animation by dt (slot +0x110); an event 8 the
    /// advance passes sets the flag, one ahead of the new time or behind the old does not.
    #[test]
    fn the_advance_by_dt_passes_the_event_it_crosses() {
        let dt = 0.1;
        assert!(event_passed(0.5, 0.5 + dt, 2.0, false, 0.55));
        assert!(!event_passed(0.5, 0.5 + dt, 2.0, false, 0.7));
        assert!(!event_passed(0.5, 0.5 + dt, 2.0, false, 0.4));
    }
}
