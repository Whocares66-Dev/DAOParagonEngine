//! A creature's animation rules as plain data (issue #392): the clip set's weights, the look-at's parts, the face's hold and
//! fade, the body tilt and the animation step length, with rotations as [`quat::Quat`] (x, y, z, w) and places as arrays (the
//! game's own space, z up) and no engine, asset or clock in them. The app crate (`paragon`, creature/) reads its components,
//! calls these with the frame's seconds and writes the answer to the bones and the players.

pub mod body_overlay;
pub mod character;
pub mod clip_set;
pub mod face;
pub mod look_at;
pub mod play;
pub mod quat;
pub mod rows;
pub mod sync_align;
pub mod tilt;
pub mod trees;

/// What `CCCreature::AnimationStepLength` (0x006957A0) asks of a creature's animation set, row by row. Lengths are
/// milliseconds (`AnimBase::GetNodeLengthById` 0x00A5F7A0: 0 for a row with no clip).
pub struct StepRows<'a> {
    /// The row's clip length in ms; 0 where the creature has none.
    pub length_ms: &'a dyn Fn(i32) -> i32,
    /// Whether the creature's trees have a node for the row (`FindNodeByAnimationId`).
    pub has_node: &'a dyn Fn(i32) -> bool,
    /// Whether the row loops (`IsAnimationLooping`).
    pub loops: &'a dyn Fn(i32) -> bool,
    /// The row's TransitionTo (`GdaTables::GetAnimTransitionTo`).
    pub transition_to: &'a dyn Fn(i32) -> i32,
    /// The time in ms of the row's clip event with this id (`ClipEventsEntry::GetEventTimeMs`), if it has one.
    pub event_ms: &'a dyn Fn(i32, i32) -> Option<i32>,
    /// The killer's deathblow attack row (`GetDeathblowAttackAnimationId`) and death row (`GetKillerDeathAnimation`), where
    /// the creature has a killer.
    pub killer: Option<(i32, i32)>,
}

/// `AnimBase::GetNodeLengthById` (0x00A5F7A0): the length in ms of the clip an animation row plays. 0 for row 0 (0x00A5F7AD); the
/// length of the node the creature's own trees have for the row (0x00A5F7BF), `own_seconds` truncated to whole milliseconds
/// (`AnimClip::GetLengthMs` 0x00A38ED0); else, where the row has an AnimName (`GdaTables::GetAnimName` 0x005CB720's found
/// flag, 0x00A5F7FB), [`crate::cast::MISSING_NODE_MS`], as `GetNodeLengthByName` (0x00A5EE50) answers it where no tree has the clip;
/// else 0.
pub fn get_node_length_by_id(row: i32, own_seconds: Option<f32>, has_anim_name: bool) -> i32 {
    if row == 0 {
        return 0;
    }
    match own_seconds {
        Some(seconds) => (seconds * crate::ai_slice::MS_PER_SECOND) as i32,
        None if has_anim_name => crate::cast::MISSING_NODE_MS,
        None => 0,
    }
}

/// `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780): the time in whole milliseconds (the seconds x 1000.0, 0x00AEBC00,
/// truncated) of the first event of the clip with this id, in the file's order; none for no such event (-1 in the exe).
pub fn event_time_ms(events: impl IntoIterator<Item = (u32, f64)>, id: u32) -> Option<i32> {
    // 0x00AEBC00 is 1000.0, the product truncated by 0x008E34F0.
    events.into_iter().find(|e| e.0 == id).map(|e| (e.1 * 1000.0) as i32)
}

/// `CCCreature::GetDeathblowAttackAnimationId` (0x006A9140): the row of a creature's deathblow attack, from the id of its
/// weapon-set record (`CCCombatData` +0x1C, [`crate::world::creature::WEAPON_RECORD`], read by 0x00616C20): one weapon with or
/// without a shield (ids 0 and 1, the records 0x00C38C40 and 0x00C38C7C) 0x150, two-handed (2, 0x00C38CB8) 0x151, dual (3,
/// 0x00C38CF4) 0x152; any other record, none, 0.
pub fn get_deathblow_attack_animation_id(record: i32) -> i32 {
    match record {
        0 | 1 => 0x150,
        // The two-handed record's id 2 (set by 0x00AD3100) and the dual's 3 (0x00AD31A0), whose rows are 0x151 and 0x152.
        2 => 0x151,
        // The dual record's id 3 (0x00AD31A0).
        3 => 0x152,
        _ => 0,
    }
}

/// `CCCreature::GetKillerDeathAnimation` (0x006BF8A0) for a killer with this weapon-set record: 0x16C, 0x16D or 0x16E as
/// [`deathblow_attack_row`]'s 0x150 to 0x152; 0 for any other record (the exe's EDI cleared at 0x006BF8D2).
pub fn get_killer_death_animation(record: i32) -> i32 {
    match get_deathblow_attack_animation_id(record) {
        0 => 0,
        row => row + 0x1C,
    }
}

/// `CCCreature::AnimationStepLength` (0x006957A0), for a creature with a model (none: 0): a looping row is its node's
/// length; a row with the clip event 0x1F adds the killer's deathblow attack row's length, with 0x20 the killer's death
/// row's; any other sums the lengths along TransitionTo up to the first looping row, at most 5 steps. Milliseconds.
pub fn animation_step_length(rows: &StepRows, row: i32) -> i32 {
    if (rows.loops)(row) {
        return (rows.length_ms)(row);
    }
    if (rows.has_node)(row) {
        let other = if (rows.event_ms)(row, 0x1f).is_some() {
            Some(true)
        } else if (rows.event_ms)(row, 0x20).is_some() {
            Some(false)
        } else {
            None
        };
        if let Some(attack) = other {
            let own = (rows.length_ms)(row);
            return match rows.killer {
                None => own,
                Some((attack_row, death_row)) => own + (rows.length_ms)(if attack { attack_row } else { death_row }),
            };
        }
    }
    let (mut sum, mut at) = (0, row);
    for _ in 0..5 {
        sum += (rows.length_ms)(at);
        at = (rows.transition_to)(at);
        if (rows.loops)(at) {
            break;
        }
    }
    sum
}

/// The state of an animation row (`GdaTables::GetAnimState`, anim_base's `State`), and a row's looping and TransitionTo, as
/// the transition walks below read them.
pub struct StateRows<'a> {
    /// anim_base's `State` of the row; 0 for none.
    pub state: &'a dyn Fn(i32) -> i32,
    pub loops: &'a dyn Fn(i32) -> bool,
    pub transition_to: &'a dyn Fn(i32) -> i32,
}

/// The first looping row along TransitionTo from `row`, five steps at most; `row` itself where it loops, and the row reached
/// after the five where none does (`CCCreature::ChooseAmbientIdle` 0x006A26D0 walks it so, 0x006A2750).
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

/// `CCCreature::SkipToStateLoop` (0x00696060), which `ExecuteEffect` (0x007AAC10, at 0x007AACFD) runs on the effect's row
/// when the effect's flag asks for no skip, with the creature's next animation (`CCObject::GetNextAnimation`) as `current`:
/// where the effect's row `effect` is not looping and shares the non-zero state of `current`, the loop of that state: the
/// first looping row along TransitionTo, at most five steps, and the row reached after the fifth where none loops. Else
/// `effect` itself.
pub fn skip_to_state_loop(rows: &StateRows, current: i32, effect: i32) -> i32 {
    let state = (rows.state)(current);
    if state != (rows.state)(effect) || state == 0 || (rows.loops)(effect) {
        return effect;
    }
    let mut at = effect;
    for _ in 0..5 {
        at = (rows.transition_to)(at);
        if (rows.loops)(at) {
            return at;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: row 0, which has no clip.
    const NO_ROW: i32 = 0;
    /// Fixture: an animation row.
    const ROW: i32 = 5;
    /// Fixture: a clip's length in seconds.
    const CLIP_SECONDS: f32 = 2.2679;
    /// Fixture: `CLIP_SECONDS` in whole milliseconds.
    const CLIP_MS: i32 = 2267;

    /// `AnimBase::GetNodeLengthById` 0x00A5F7A0: 0 for row 0 (0x00A5F7AD); a node's own length in whole ms; no node and an
    /// AnimName is `MISSING_NODE_MS` (0x00A5F7FB not taken); no node and no AnimName is 0.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0() {
        use crate::cast::MISSING_NODE_MS;
        assert_eq!(get_node_length_by_id(NO_ROW, Some(CLIP_SECONDS), true), 0);
        assert_eq!(get_node_length_by_id(ROW, Some(CLIP_SECONDS), true), CLIP_MS);
        assert_eq!(get_node_length_by_id(ROW, None, true), MISSING_NODE_MS);
        assert_eq!(get_node_length_by_id(ROW, None, false), 0);
    }

    /// `AnimationStepLength`: a death row's length is its own when its TransitionTo loops; a chain sums to the first loop, at
    /// most 5 rows; a looping row is its own; a row with event 0x1F adds the killer's attack row.
    #[test]
    fn the_step_length_sums_to_the_first_loop() {
        let length = |r: i32| match r {
            250 => 2700,
            3 => 900,
            10 => 1000,
            11 => 2000,
            12 => 4000,
            90 => 1500,
            91 => 700,
            _ => 0,
        };
        let transition = |r: i32| match r {
            250 => 3,
            10 => 11,
            11 => 12,
            r => r + 1000,
        };
        let loops = |r: i32| matches!(r, 3 | 12 | 1000..);
        let events = |r: i32, id: i32| (r == 90 && id == 0x1f).then_some(100);
        let rows = StepRows {
            length_ms: &length,
            has_node: &|r| r != 0,
            loops: &loops,
            transition_to: &transition,
            event_ms: &events,
            killer: Some((91, 0)),
        };
        assert_eq!(animation_step_length(&rows, 250), 2700);
        assert_eq!(animation_step_length(&rows, 3), 900);
        assert_eq!(animation_step_length(&rows, 10), 3000);
        assert_eq!(animation_step_length(&rows, 90), 2200);
        let alone = StepRows { killer: None, ..rows };
        assert_eq!(animation_step_length(&alone, 90), 1500);
    }

    /// `SkipToStateLoop` (0x00696060): a one-shot of the effect's state is skipped to its state's loop, a loop or another
    /// state's row is left as it is, and a chain that never loops ends after five steps.
    #[test]
    fn an_effect_row_skips_to_its_states_loop() {
        let state = |r: i32| match r {
            10..=12 => 4,
            20 => 5,
            _ => 0,
        };
        let loops = |r: i32| r == 12;
        let transition = |r: i32| if r < 100 { r + 1 } else { r };
        let rows = StateRows {
            state: &state,
            loops: &loops,
            transition_to: &transition,
        };
        assert_eq!(
            skip_to_state_loop(&rows, 10, 10),
            12,
            "the one-shot goes on to the loop"
        );
        assert_eq!(skip_to_state_loop(&rows, 10, 12), 12, "a loop stays");
        assert_eq!(skip_to_state_loop(&rows, 10, 20), 20, "another state stays");
        assert_eq!(skip_to_state_loop(&rows, 30, 31), 31, "no state, no skip");
        // A chain with no loop ends at the fifth step.
        let never = |_: i32| false;
        let rows = StateRows { loops: &never, ..rows };
        assert_eq!(skip_to_state_loop(&rows, 10, 10), 15);
        assert_eq!(first_looping_row(&rows, 10), 15);
    }
}
