//! Clip and event times and the duration of an animation step.

/// What `CCObject::AnimationStepLength` (0x006957A0) asks of a creature's animation set, row by row. Lengths are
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
    /// The killer's deathblow attack row (`GetDeathblowAttackAnimationId`) and death row (`GetKillerDeathAnimation`),
    /// where the creature has a killer.
    pub killer: Option<(i32, i32)>,
}

pub use paragon_math::time::get_node_length_by_id;

/// `CCObject::AnimationLength` (0x00694E50): the length in ms of the clip a creature plays for an animation row. 0
/// for a creature with no animation object (`animated` false: its +0x154 null, the test at 0x00694E56), whatever the
/// row; else the object's [`get_node_length_by_id`] (the tail jump at 0x00694E5A) of the row, with its own node's
/// length in seconds and whether the row has an AnimName.
pub fn animation_length(animated: bool, row: i32, own_seconds: Option<f32>, has_anim_name: bool) -> i32 {
    if !animated {
        return 0;
    }
    get_node_length_by_id(row, own_seconds, has_anim_name)
}

/// `AnimBase::GetAnimationTimeById` (0x00A5F980) through `AnimBase::GetAnimationTime` (0x00A5F1E0): how far a clip has
/// played, whole milliseconds (the seconds the animation's slot 0x3C answers, the getter of the time its slot 0x38 sets
/// for `AnimBase::SetAnimationTime` 0x00A5F100, times 1000.0 at 0x00A5F21A and truncated by 0x008E34F0); 0 for a clip
/// not playing (no row, no name, no tree for it: 0x00A5F9B5, 0x00A5F234).
pub fn animation_time_ms(seconds: Option<f32>) -> i32 {
    seconds.map_or(0, |s| (s * crate::ai::ai_slice::MS_PER_SECOND) as i32)
}

/// `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780): the time in whole milliseconds (the seconds x 1000.0,
/// 0x00AEBC00, truncated) of the first event of the clip with this id, in the file's order; none for no such event (-1
/// in the exe).
pub fn event_time_ms(events: impl IntoIterator<Item = (u32, f64)>, id: u32) -> Option<i32> {
    // ReadDouble feeds the EVT file's double directly to FMUL. Its product rounds to 24 bits before truncation.
    events
        .into_iter()
        .find(|e| e.0 == id)
        .map(|e| (e.1 * 1000.0) as f32 as i32)
}

/// `CCCreature::GetDeathblowAttackAnimationId` (0x006A9140): the row of a creature's deathblow attack, from its weapon
/// set (`CCCombatData` +0x1C, read by 0x00616C20): one weapon with or without a shield (the records 0x00C38C40 and
/// 0x00C38C7C) 0x150, two-handed (0x00C38CB8, set by 0x00AD3100) 0x151, dual (0x00C38CF4, set by 0x00AD31A0) 0x152;
/// none, 0.
pub fn get_deathblow_attack_animation_id(record: crate::game::combat::combat_data::WeaponSet) -> i32 {
    use crate::game::combat::combat_data::WeaponSet;
    match record {
        WeaponSet::OneWeapon | WeaponSet::WeaponAndShield => 0x150,
        WeaponSet::TwoHanded => 0x151,
        WeaponSet::DualWield => 0x152,
        WeaponSet::None => 0,
    }
}

/// `CCCreature::GetKillerDeathAnimation` (0x006BF8A0) for a killer with this weapon-set record: 0x16C, 0x16D or 0x16E
/// as `deathblow_attack_row`'s 0x150 to 0x152; 0 for any other record (the exe's EDI cleared at 0x006BF8D2).
pub fn get_killer_death_animation(record: crate::game::combat::combat_data::WeaponSet) -> i32 {
    match get_deathblow_attack_animation_id(record) {
        0 => 0,
        row => row + 0x1C,
    }
}

/// `CCObject::AnimationStepLength` (0x006957A0), for a creature with a model (none: 0): a looping row is its node's
/// length; a row with the clip event 0x1F adds the killer's deathblow attack row's length, with 0x20 the killer's death
/// row's; any other sums the lengths along TransitionTo up to the first looping row, at most 5 steps. Milliseconds.
pub fn animation_step_length(rows: &StepRows, row: i32) -> i32 {
    if (rows.loops)(row) {
        return (rows.length_ms)(row);
    }
    if (rows.has_node)(row) {
        // `GetEventTimeMs(..) != -1` (daodecomp `CCObject.cpp:703-705`): an event at -1 ms is as none.
        let has = |id| (rows.event_ms)(row, id).is_some_and(|ms| ms != -1);
        let other = if has(0x1f) {
            Some(true)
        } else if has(0x20) {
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
