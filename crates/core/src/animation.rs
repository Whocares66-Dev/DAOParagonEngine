//! A creature's animation rules as plain data (issue #392): the clip set's weights, the look-at's parts, the face's hold and
//! fade, the body tilt and the animation step length, with rotations as [`quat::Quat`] (x, y, z, w) and places as arrays (the
//! game's own space, z up) and no engine, asset or clock in them. The app crate (`paragon`, creature/) reads its components,
//! calls these with the frame's seconds and writes the answer to the bones and the players.

pub mod body_overlay;
pub mod character;
pub mod clip_set;
pub mod face;
pub mod look_at;
pub mod quat;
pub mod rows;
pub mod sync_align;
pub mod tilt;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
