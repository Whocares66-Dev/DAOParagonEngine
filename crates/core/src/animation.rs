//! A creature's animation as game logic: what its body plays, and what the rest of the game reads off it. The game
//! never samples a pose; it decides which row of the Animations table a body plays, how one clip hands over to the
//! next, what a clip's marks tell the game, and when a body at rest twitches. The pose itself, and the clips' weights
//! as Bevy blends them, are the app's (crates/paragon's creature/).
//!
//! The mechanisms, in the order a play runs through them:
//! - [`play`]: a play of a row: the blend code, the look rows queued as requests, the replacement, the pause's speed;
//! - [`playing`]: the rows the body is playing, played before and will play next;
//! - [`trees`]: the creature's animation trees in the order a row's clip is looked for in them;
//! - [`clip_events`]: a clip's marks handed out a frame later to their readers; [`clip_end`]: a clip's end and its
//!   BlendStart, the hand-on to the next row;
//! - [`idle_twitch`]: the twitch of a creature standing idle; [`body_overlay`]: the overlay clip's weight;
//! - [`clip_set`]: the weight tween, the exe's rule for how a weight moves.
//!
//! The controllers that sit on these (the movement's animation, root motion, the look-at, the sync tie) are
//! [`look_at`], [`sync_align`] and `ai/movement`; the appearance is [`character`], the face [`face`], the body tilt
//! [`tilt`]. Rotations are [`crate::math::Quat`] (x, y, z, w) and places [`crate::math::Vec3`] (the game's own space, z
//! up).

use crate::world::game::Data;

pub mod body_overlay;
pub mod character;
pub mod clip_end;
pub mod clip_events;
pub mod clip_set;
pub mod clip_time;
#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod controller_contract_tests;
pub mod controllers;
pub mod face;
pub mod idle_twitch;
pub mod look_at;
pub mod looking;
pub mod play;
pub mod playing;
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
/// (`AnimClip::GetLengthMs` 0x00A38ED0: the float times the double 1000.0 at 0x00AEBC00, a product exact before the
/// truncation, so no length a float step under a millisecond rounds up to it); else, where the row has an AnimName
/// (`GdaTables::GetAnimName` 0x005CB720's found flag, 0x00A5F7FB), [`crate::game::cast::MISSING_NODE_MS`], as
/// `GetNodeLengthByName` (0x00A5EE50) answers it where no tree has the clip; else 0.
pub fn get_node_length_by_id(row: i32, own_seconds: Option<f32>, has_anim_name: bool) -> i32 {
    if row == 0 {
        return 0;
    }
    match own_seconds {
        Some(seconds) => (f64::from(seconds) * f64::from(crate::ai::ai_slice::MS_PER_SECOND)) as i32,
        None if has_anim_name => crate::game::cast::MISSING_NODE_MS,
        None => 0,
    }
}

/// The mask `AnimBase::IsAnimationLooping` (0x00A5E940) asks the Animations table's `Type` with (`GdaTables::AnimTypeHasFlag`,
/// `PUSH 0x1` at 0x00A5E9A7 and 0x00A5E9C3): bit 0, the row loops.
pub const ANIM_TYPE_LOOPS: i32 = 1;

/// What an object's model says of the clip of an animation row, for [`is_animation_looping`]: `None` where the object has no
/// model (`AnimBase` +0x18's +4 null, 0x00A5E947); `Some(None)` where none of its trees has the row's own clip
/// (`FindTreeNameForClip` 0x00A5E730 null); `Some(Some(loops))` the clip node's flag in the first tree that has it
/// (`IsAnimationNodeLooping`, the model's slot 0x78, to `ModelAnimationTree::IsLooping` 0x00813CA0: see
/// [`trees::is_looping`]).
pub type ClipNodeLoops = Option<Option<bool>>;

/// `AnimBase::IsAnimationLooping` (0x00A5E940): whether the clip of an animation row loops. With no model, the Animations
/// table's `Type` has [`ANIM_TYPE_LOOPS`] (`AnimTypeHasFlag` 0x005CA610, 0x00A5E9C6: false for row 0). With one, a row with
/// no AnimName (`GdaTables::GetAnimName` 0x005CB720's found flag, 0x00A5E966) does not loop; else the clip node's own flag in
/// the first tree that has the clip decides (0x00A5E998), and where no tree has it the table's bit again (0x00A5E9AA).
pub fn is_animation_looping(data: &dyn Data, row: i32, model: ClipNodeLoops) -> bool {
    let type_loops = || crate::world::objects::placeables::anim_type_has_flag(data, row, ANIM_TYPE_LOOPS);
    let Some(node) = model else {
        return type_loops();
    };
    if rows::get_anim_name(data, row).is_none() {
        return false;
    }
    node.unwrap_or_else(type_loops)
}

/// `AnimBase::IsAnimationLooping` (0x00A5E940) of a body: [`is_animation_looping`] over what its current trees say of
/// the row's clip (`FindTreeNameForClip` 0x00A5E730 walks the base's list, +0x64, in order: the set as the exe's
/// functions composed it, [`trees::TreeSet`], the body's [`playing::PlayingRows::trees`]); with no model loaded
/// (`None`), the table's `Type` bit alone (0x00A5E947). The two answers differ: of the 4,252 pairs of a creature tree's
/// clip node (anims.erf with the patches over it, 1,113 trees) and the Animations row of its AnimName, 76 in 49 trees
/// disagree, among them humanoid_overlay.anb's look rows and the bow and staff overlays' (which the weapon style puts
/// in the set), noble.anb's greetings and pose_bow_ready.anb's enter and exit; every monster dialogue tree's comm_v1 to
/// comm_v3 too, but no function of the exe and no file of the game names a `_dlg.anb` tree, so none is ever in a set
/// (#579).
pub fn body_animation_loops(data: &dyn Data, trees: Option<&trees::TreeSet>, row: i32) -> bool {
    is_animation_looping(data, row, trees.and_then(|t| data.clip_loops(t, row)))
}

/// `CCCreature::AnimationLength` (0x00694E50): the length in ms of the clip a creature plays for an animation row. 0 for a
/// creature with no animation object (`animated` false: its +0x154 null, the test at 0x00694E56), whatever the row; else
/// the object's [`get_node_length_by_id`] (the tail jump at 0x00694E5A) of the row, with its own node's length in seconds
/// and whether the row has an AnimName.
pub fn animation_length(animated: bool, row: i32, own_seconds: Option<f32>, has_anim_name: bool) -> i32 {
    if !animated {
        return 0;
    }
    get_node_length_by_id(row, own_seconds, has_anim_name)
}

/// `AnimBase::GetAnimationTimeById` (0x00A5F980) through `AnimBase::GetAnimationTime` (0x00A5F1E0): how far a clip has played,
/// whole milliseconds (the seconds the animation's slot 0x3C answers, the getter of the time its slot 0x38 sets for
/// `AnimBase::SetAnimationTime` 0x00A5F100, times 1000.0 at 0x00A5F21A and truncated by 0x008E34F0); 0 for a clip not
/// playing (no row, no name, no tree for it: 0x00A5F9B5, 0x00A5F234).
pub fn animation_time_ms(seconds: Option<f32>) -> i32 {
    seconds.map_or(0, |s| (s * crate::ai::ai_slice::MS_PER_SECOND) as i32)
}

/// `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780): the time in whole milliseconds (the seconds x 1000.0, 0x00AEBC00,
/// truncated) of the first event of the clip with this id, in the file's order; none for no such event (-1 in the exe).
pub fn event_time_ms(events: impl IntoIterator<Item = (u32, f64)>, id: u32) -> Option<i32> {
    // 0x00AEBC00 is 1000.0, the product truncated by 0x008E34F0.
    events.into_iter().find(|e| e.0 == id).map(|e| (e.1 * 1000.0) as i32)
}

/// `CCCreature::GetDeathblowAttackAnimationId` (0x006A9140): the row of a creature's deathblow attack, from its weapon set
/// (`CCCombatData` +0x1C, read by 0x00616C20): one weapon with or without a shield (the records 0x00C38C40 and 0x00C38C7C)
/// 0x150, two-handed (0x00C38CB8, set by 0x00AD3100) 0x151, dual (0x00C38CF4, set by 0x00AD31A0) 0x152; none, 0.
pub fn get_deathblow_attack_animation_id(record: crate::game::combat::combat_data::WeaponSet) -> i32 {
    use crate::game::combat::combat_data::WeaponSet;
    match record {
        WeaponSet::OneWeapon | WeaponSet::WeaponAndShield => 0x150,
        WeaponSet::TwoHanded => 0x151,
        WeaponSet::DualWield => 0x152,
        WeaponSet::None => 0,
    }
}

/// `CCCreature::GetKillerDeathAnimation` (0x006BF8A0) for a killer with this weapon-set record: 0x16C, 0x16D or 0x16E as
/// `deathblow_attack_row`'s 0x150 to 0x152; 0 for any other record (the exe's EDI cleared at 0x006BF8D2).
pub fn get_killer_death_animation(record: crate::game::combat::combat_data::WeaponSet) -> i32 {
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

/// Frames a figure goes unseen before it is let go unposed.
pub const POSE_GATE_GRACE: u8 = 2;

/// The app's pose gate (creature/pose_gate.rs; a rule of Paragon's own, no exe address): what a gate does this
/// frame, from whether the figure was seen: the frames unseen so far, and whether it holds (true),
/// lets go (false) or changes nothing (none).
pub fn pose_gate_step(unseen: u8, seen: bool, held: bool) -> (u8, Option<bool>) {
    if seen {
        (0, held.then_some(false))
    } else {
        let unseen = unseen.saturating_add(1);
        (unseen, (unseen >= POSE_GATE_GRACE && !held).then_some(true))
    }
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

    /// Fixture: an Animations table (worksheet 0) of rows with a Type and, where given, an AnimName; and the model's answer
    /// for a creature's clip.
    struct AnimRows {
        rows: &'static [(i32, i32, Option<&'static str>)],
        model: ClipNodeLoops,
    }

    impl crate::world::game::Data for AnimRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column) {
                (0, "Type") => self.rows.iter().find(|r| r.0 == row).map(|r| r.1),
                // The swings' table: a reader that took it first would see a loop here.
                (104, "Type") => Some(ANIM_TYPE_LOOPS),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 0 && column == "AnimName")
                .then(|| self.rows.iter().find(|r| r.0 == row).and_then(|r| r.2))
                .flatten()
                .map(str::to_owned)
        }
        fn clip_loops(&self, _: &trees::TreeSet, _: i32) -> ClipNodeLoops {
            self.model
        }
    }

    /// Fixture: a named row of Type 1, a loop.
    const LOOP_ROW: i32 = 5;
    /// Fixture: a named row of Type 4096, no loop.
    const ONCE_ROW: i32 = 6;
    /// Fixture: a named row of Type 4097, a loop.
    const HIGH_LOOP_ROW: i32 = 7;
    /// Fixture: a row of Type 1 with no AnimName.
    const UNNAMED_LOOP_ROW: i32 = 8;
    /// Fixture: a row the table lacks.
    const MISSING_ROW: i32 = 9;
    /// Fixture: the rows above, and row 0 of Type 1.
    const TABLE: &[(i32, i32, Option<&str>)] = &[
        (0, 1, Some("zero")),
        (LOOP_ROW, 1, Some("loop")),
        (ONCE_ROW, 4096, Some("once")),
        (HIGH_LOOP_ROW, 4097, Some("high")),
        (UNNAMED_LOOP_ROW, 1, None),
    ];

    fn rows(model: ClipNodeLoops) -> AnimRows {
        AnimRows { rows: TABLE, model }
    }

    /// 0x00A5E947 `JZ 0x00A5E9BF`: with no model the answer is `AnimTypeHasFlag(row, 1)` (0x00A5E9C6), the Type's bit 0
    /// alone; the AnimName is not asked, so an unnamed row of Type 1 loops.
    #[test]
    fn is_animation_looping_0x00a5e940_with_no_model_takes_the_type_bit() {
        let d = rows(None);
        assert!(is_animation_looping(&d, LOOP_ROW, None));
        assert!(!is_animation_looping(&d, ONCE_ROW, None));
        assert!(is_animation_looping(&d, HIGH_LOOP_ROW, None));
        assert!(is_animation_looping(&d, UNNAMED_LOOP_ROW, None));
    }

    /// `AnimTypeHasFlag` 0x005CA616 `JBE`: row 0 never loops, though its Type has bit 0.
    #[test]
    fn is_animation_looping_0x00a5e940_row_0_never_loops_with_no_model() {
        assert!(!is_animation_looping(&rows(None), 0, None));
    }

    /// `AnimTypeHasFlag` 0x005CA63E: a row the table lacks has no Type, and does not loop.
    #[test]
    fn is_animation_looping_0x00a5e940_a_missing_row_does_not_loop_with_no_model() {
        assert!(!is_animation_looping(&rows(None), MISSING_ROW, None));
    }

    /// 0x00A5E966 `JZ 0x00A5E9E2`: with a model, a row with no AnimName does not loop, whatever its Type and its node.
    #[test]
    fn is_animation_looping_0x00a5e940_with_a_model_a_row_with_no_name_does_not_loop() {
        let d = rows(None);
        assert!(!is_animation_looping(&d, UNNAMED_LOOP_ROW, Some(Some(true))));
        assert!(!is_animation_looping(&d, UNNAMED_LOOP_ROW, Some(None)));
        assert!(!is_animation_looping(&d, MISSING_ROW, Some(Some(true))));
    }

    /// 0x00A5E998 then `SETNZ` at 0x00A5E99F: a tree that has the clip decides by its node's flag
    /// (`ModelAnimationTree::IsLooping` 0x00813CA0), over the table's bit either way.
    #[test]
    fn is_animation_looping_0x00a5e940_the_clips_node_decides_over_the_table() {
        let d = rows(None);
        let once = trees::is_looping(Some(trees::NODE_PLAYS_ONCE));
        let looping = trees::is_looping(Some(0));
        assert!(!is_animation_looping(&d, LOOP_ROW, Some(once)));
        assert!(is_animation_looping(&d, ONCE_ROW, Some(looping)));
        assert!(is_animation_looping(&d, LOOP_ROW, Some(looping)));
        assert!(!is_animation_looping(&d, ONCE_ROW, Some(once)));
    }

    /// 0x00A5E98D `JZ 0x00A5E9A7`: where no tree has the clip (`FindTreeNameForClip` 0x00A5E730 null) the table's bit 0
    /// decides (0x00A5E9AA), not false.
    #[test]
    fn is_animation_looping_0x00a5e940_no_tree_with_the_clip_takes_the_type_bit() {
        let d = rows(None);
        assert!(is_animation_looping(&d, LOOP_ROW, Some(None)));
        assert!(is_animation_looping(&d, HIGH_LOOP_ROW, Some(None)));
        assert!(!is_animation_looping(&d, ONCE_ROW, Some(None)));
    }

    /// 0x00A5E983: the tree is looked for by the row's own name, so a row whose own clip no tree has is `Some(None)` and takes
    /// its own Type bit; the bit is the Animations table's (worksheet 0, `CRules::GetInt(0, ..)` 0x005CA637), not table 104's.
    #[test]
    fn is_animation_looping_0x00a5e940_reads_the_rows_own_type_in_the_animations_table() {
        let d = rows(None);
        assert!(!is_animation_looping(&d, ONCE_ROW, Some(None)));
        assert!(!is_animation_looping(&d, ONCE_ROW, None));
    }

    /// `CCObject::IsAnimationLooping` 0x00695390 over a creature: the host's model answer goes through this rule. A clip no
    /// tree has falls to the row's Type bit; a node decides over it; no model takes the bit.
    #[test]
    fn cc_object_is_animation_looping_0x00695390_asks_is_animation_looping_0x00a5e940() {
        let loops = |model: ClipNodeLoops, row: i32| {
            let mut world = crate::world::World::default();
            let c = world.add(
                crate::world::state::object::ObjectType::Creature,
                "c",
                "",
                0,
                crate::math::Vec3::ZERO,
            );
            let d = rows(model);
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&d);
            crate::game::effects::animation::animation_loops(f.game.world, f.game.tables, c, row)
        };
        assert!(loops(Some(None), LOOP_ROW));
        assert!(!loops(Some(None), ONCE_ROW));
        assert!(!loops(Some(Some(false)), LOOP_ROW));
        assert!(loops(Some(Some(true)), ONCE_ROW));
        assert!(!loops(Some(Some(true)), UNNAMED_LOOP_ROW));
        assert!(loops(None, UNNAMED_LOOP_ROW));
        assert!(!loops(None, 0));
    }

    /// `AnimBase::GetAnimationTime` 0x00A5F1E0: the time played in whole milliseconds, truncated (0x00A5F21A, 0x008E34F0); 0
    /// for no clip playing (0x00A5F9B5).
    #[test]
    fn get_animation_time_0x00a5f1e0_truncates_to_whole_milliseconds() {
        assert_eq!(animation_time_ms(Some(CLIP_SECONDS)), CLIP_MS);
        assert_eq!(animation_time_ms(Some(0.0)), 0);
        assert_eq!(animation_time_ms(None), 0);
    }

    /// `AnimBase::GetNodeLengthById` 0x00A5F7A0: 0 for row 0 (0x00A5F7AD); a node's own length in whole ms; no node and an
    /// AnimName is `MISSING_NODE_MS` (0x00A5F7FB not taken); no node and no AnimName is 0.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0() {
        use crate::game::cast::MISSING_NODE_MS;
        assert_eq!(get_node_length_by_id(NO_ROW, Some(CLIP_SECONDS), true), 0);
        assert_eq!(get_node_length_by_id(ROW, Some(CLIP_SECONDS), true), CLIP_MS);
        assert_eq!(get_node_length_by_id(ROW, None, true), MISSING_NODE_MS);
        assert_eq!(get_node_length_by_id(ROW, None, false), 0);
    }

    /// `CCCreature::AnimationLength` 0x00694E50: a creature with no animation object (+0x154 null, the JZ at 0x00694E58)
    /// is 0 for any row: one with a clip of its own, a named row with no node and row 0 alike.
    #[test]
    fn animation_length_0x00694e50_no_animation_object_is_0() {
        assert_eq!(animation_length(false, ROW, Some(CLIP_SECONDS), true), 0);
        assert_eq!(animation_length(false, ROW, None, true), 0, "not MISSING_NODE_MS");
        assert_eq!(animation_length(false, ROW, None, false), 0);
        assert_eq!(animation_length(false, NO_ROW, None, false), 0);
    }

    /// `CCCreature::AnimationLength` 0x00694E50 with an animation object: `GetNodeLengthById` (the jump at 0x00694E5A), the
    /// node's own length truncated to whole milliseconds (`AnimClip::GetLengthMs` 0x00A38ED0), its AnimName not asked.
    #[test]
    fn animation_length_0x00694e50_an_own_node_is_its_whole_milliseconds() {
        assert_eq!(animation_length(true, ROW, Some(CLIP_SECONDS), true), CLIP_MS);
        assert_eq!(animation_length(true, ROW, Some(CLIP_SECONDS), false), CLIP_MS);
        assert_eq!(animation_length(true, ROW, Some(0.0), true), 0);
    }

    /// `CCCreature::AnimationLength` 0x00694E50 with an animation object and no node of the row's own: `MISSING_NODE_MS`
    /// where the row has an AnimName (`GetNodeLengthByName` 0x00A5EE50, past 0x00A5F7FB), else 0.
    #[test]
    fn animation_length_0x00694e50_a_missing_node_is_missing_node_ms_where_named() {
        use crate::game::cast::MISSING_NODE_MS;
        assert_eq!(animation_length(true, ROW, None, true), MISSING_NODE_MS);
        assert_eq!(animation_length(true, ROW, None, false), 0);
    }

    /// `CCCreature::AnimationLength` 0x00694E50 with an animation object: row 0 is 0 (0x00A5F7AD), whatever its node or name.
    #[test]
    fn animation_length_0x00694e50_row_0_is_0() {
        assert_eq!(animation_length(true, NO_ROW, Some(CLIP_SECONDS), true), 0);
        assert_eq!(animation_length(true, NO_ROW, None, true), 0);
    }

    /// The conjure of `Commands::UseAbilityStart` (0x00743F50) over `AnimationLength` (0x00694E50, called at 0x007445F8 and
    /// 0x0074460B): a creature with no model measures its start and loop clips at 0, so its conjure with loops and no
    /// command time is 0 s (each clip 0, by 0x00694E5F) and with a command time only that time; a conjure clip named but
    /// missing from the trees counts −1000 ms; a clip of its own counts its length.
    #[test]
    fn animation_length_0x00694e50_measures_the_conjures_clips() {
        use crate::game::cast::MISSING_NODE_MS;
        let seconds = |ms: i32| crate::ai::movement::ms_seconds(ms);
        let none = seconds(animation_length(false, ROW, None, true));
        assert_eq!(
            crate::game::combat::ability::conjure_seconds(none, Some(none), 2, -1.0),
            0.0
        );
        assert_eq!(
            crate::game::combat::ability::conjure_seconds(none, Some(none), 2, 0.5),
            0.5
        );
        let missing = seconds(animation_length(true, ROW, None, true));
        assert_eq!(missing, MISSING_NODE_MS as f32 / 1000.0);
        assert_eq!(
            crate::game::combat::ability::conjure_seconds(missing, Some(missing), 2, -1.0),
            -3.0
        );
        let own = seconds(animation_length(true, ROW, Some(1.5), true));
        assert_eq!(
            crate::game::combat::ability::conjure_seconds(own, Some(own), 2, -1.0),
            4.5
        );
    }

    /// The rows of the step-length tests: 10 runs on into 11 and then the loop 12; 20 is the deathblow attack row, 21 the
    /// killer's death row.
    fn step_length(r: i32) -> i32 {
        match r {
            10 => 1000,
            11 => 300,
            12 => 4000,
            20 => 500,
            21 => 800,
            _ => 0,
        }
    }
    fn step_has_node(r: i32) -> bool {
        (10..=12).contains(&r)
    }
    fn step_loops(r: i32) -> bool {
        r == 12
    }
    fn step_next(r: i32) -> i32 {
        if r == 10 { 11 } else { 12 }
    }
    fn no_events(_: i32, _: i32) -> Option<i32> {
        None
    }
    fn never_asked(_: i32, _: i32) -> Option<i32> {
        panic!("no clip event is asked here")
    }
    /// Rows 10 to 12 with a node each, the given events, and a creature whose rows are 20 and 21.
    fn step_rows(event_ms: &dyn Fn(i32, i32) -> Option<i32>) -> StepRows<'_> {
        StepRows {
            length_ms: &step_length,
            has_node: &step_has_node,
            loops: &step_loops,
            transition_to: &step_next,
            event_ms,
            killer: Some((20, 21)),
        }
    }

    /// 0x006957B8 to 0x006957D0: a looping row is its own length; its events are not asked, its TransitionTo not followed.
    #[test]
    fn animation_step_length_0x006957a0_a_looping_row_is_its_own_length() {
        assert_eq!(animation_step_length(&step_rows(&never_asked), 12), 4000);
    }

    /// 0x006957EC, 0x00695836 to 0x00695864: event 0x1F adds the deathblow attack row's length, also where 0x20 is there too.
    #[test]
    fn animation_step_length_0x006957a0_event_0x1f_adds_the_deathblow_attack_row() {
        let only = |r: i32, id: i32| (r == 10 && id == 0x1f).then_some(400);
        assert_eq!(animation_step_length(&step_rows(&only), 10), 1000 + 500);
        let both = |r: i32, id: i32| (r == 10 && (id == 0x1f || id == 0x20)).then_some(400);
        assert_eq!(animation_step_length(&step_rows(&both), 10), 1000 + 500);
    }

    /// 0x006957FA, 0x0069586F to 0x00695891: no event 0x1F but event 0x20 adds the killer's death row's length.
    #[test]
    fn animation_step_length_0x006957a0_event_0x20_adds_the_killers_death_row() {
        let event = |r: i32, id: i32| (r == 10 && id == 0x20).then_some(400);
        assert_eq!(animation_step_length(&step_rows(&event), 10), 1000 + 800);
    }

    /// 0x0069584F, 0x00695888: with no creature to ask, an event row is its own length alone, TransitionTo not followed.
    #[test]
    fn animation_step_length_0x006957a0_an_event_row_with_no_creature_is_its_own_length() {
        let e1f = |r: i32, id: i32| (r == 10 && id == 0x1f).then_some(400);
        let e20 = |r: i32, id: i32| (r == 10 && id == 0x20).then_some(400);
        for event in [&e1f as &dyn Fn(i32, i32) -> Option<i32>, &e20] {
            let rows = StepRows {
                killer: None,
                ..step_rows(event)
            };
            assert_eq!(animation_step_length(&rows, 10), 1000);
        }
    }

    /// 0x006957DE and 0x006957FA to 0x0069582B: a row with neither event, or with no node (its events then not asked), sums
    /// its length and its TransitionTo's on to the first looping row, whose own length is not added.
    #[test]
    fn animation_step_length_0x006957a0_other_rows_sum_up_to_the_first_loop() {
        assert_eq!(animation_step_length(&step_rows(&no_events), 10), 1000 + 300);
        assert_eq!(animation_step_length(&step_rows(&no_events), 11), 300);
        let no_node = StepRows {
            has_node: &|_| false,
            ..step_rows(&never_asked)
        };
        assert_eq!(animation_step_length(&no_node, 10), 1000 + 300);
    }

    /// 0x0069581C, 0x00695828: a chain that never reaches a loop sums five rows and no more.
    #[test]
    fn animation_step_length_0x006957a0_sums_at_most_five_rows() {
        let rows = StepRows {
            length_ms: &|r| r,
            has_node: &|_| false,
            loops: &|_| false,
            transition_to: &|r| r * 10,
            event_ms: &never_asked,
            killer: None,
        };
        assert_eq!(animation_step_length(&rows, 1), 1 + 10 + 100 + 1000 + 10000);
        // A loop reached sooner ends it there, its own length not added.
        let rows = StepRows {
            loops: &|r| r == 10000,
            ..rows
        };
        assert_eq!(animation_step_length(&rows, 1), 1 + 10 + 100 + 1000);
    }

    /// 0x006957E9, 0x006957F7: only -1 (none, `GetEventTimeMs` 0x00A38780) is no event; an event at time 0 counts.
    #[test]
    fn animation_step_length_0x006957a0_an_event_at_time_zero_counts() {
        let at_zero = |r: i32, id: i32| {
            if r == 10 {
                event_time_ms([(id as u32, 0.0)], 0x1f)
            } else {
                None
            }
        };
        assert_eq!(at_zero(10, 0x1f), Some(0));
        assert_eq!(animation_step_length(&step_rows(&at_zero), 10), 1000 + 500);
        let missing = |r: i32, id: i32| {
            if r == 10 {
                event_time_ms([(5, 0.0)], id as u32)
            } else {
                None
            }
        };
        assert_eq!(animation_step_length(&step_rows(&missing), 10), 1000 + 300);
    }

    /// The rows of the state-loop tests: 10 to 13 are of state 4, 20 of state 5, 30 and 31 of none (0), -1 of a row with no
    /// State; 12 loops, and each row's TransitionTo is the next row.
    fn skip_state(r: i32) -> i32 {
        match r {
            10..=13 => 4,
            20 => 5,
            40..=41 => -1,
            _ => 0,
        }
    }
    fn skip_loops(r: i32) -> bool {
        r == 12 || r == 42
    }
    fn skip_next(r: i32) -> i32 {
        r + 1
    }
    fn skip_rows() -> StateRows<'static> {
        StateRows {
            state: &skip_state,
            loops: &skip_loops,
            transition_to: &skip_next,
        }
    }

    /// 0x00696080: an effect row of another state than the current row's is returned as it is.
    #[test]
    fn skip_to_state_loop_0x00696060_another_state_is_left() {
        assert_eq!(skip_to_state_loop(&skip_rows(), 10, 20), 20);
        assert_eq!(skip_to_state_loop(&skip_rows(), 20, 10), 10);
        assert_eq!(skip_to_state_loop(&skip_rows(), 30, 10), 10);
    }

    /// 0x00696084: two rows of state 0 are not skipped; a shared state of -1 is non-zero and is.
    #[test]
    fn skip_to_state_loop_0x00696060_state_zero_is_left_and_minus_one_skips() {
        assert_eq!(skip_to_state_loop(&skip_rows(), 30, 31), 31);
        assert_eq!(skip_to_state_loop(&skip_rows(), 41, 40), 42);
    }

    /// 0x00696089 to 0x00696090: an effect row that loops is returned as it is, whatever its TransitionTo.
    #[test]
    fn skip_to_state_loop_0x00696060_a_looping_row_is_left() {
        assert_eq!(skip_to_state_loop(&skip_rows(), 10, 12), 12);
    }

    /// 0x00696094 to 0x006960A9: a one-shot of the current row's state goes on to the first looping row along TransitionTo,
    /// whichever row of the state is current.
    #[test]
    fn skip_to_state_loop_0x00696060_a_one_shot_goes_on_to_its_loop() {
        assert_eq!(skip_to_state_loop(&skip_rows(), 10, 10), 12);
        assert_eq!(skip_to_state_loop(&skip_rows(), 13, 11), 12);
    }

    /// 0x006960AB to 0x006960B1: a chain that never loops ends at the row reached by the fifth step.
    #[test]
    fn skip_to_state_loop_0x00696060_a_chain_with_no_loop_ends_after_five_steps() {
        let rows = StateRows {
            state: &|_| 4,
            loops: &|_| false,
            transition_to: &skip_next,
        };
        assert_eq!(skip_to_state_loop(&rows, 100, 100), 105);
        // A loop one step further is not reached; one at the fourth step is.
        let rows = StateRows {
            loops: &|r| r == 106 || r == 204,
            ..rows
        };
        assert_eq!(skip_to_state_loop(&rows, 100, 100), 105);
        assert_eq!(skip_to_state_loop(&rows, 200, 200), 204);
    }

    /// `ChooseAmbientIdle`'s walk (0x006A2750): a looping row is itself, else the first loop along TransitionTo, five steps
    /// at most.
    #[test]
    fn first_looping_row_walks_at_most_five_steps() {
        assert_eq!(first_looping_row(&skip_rows(), 12), 12);
        assert_eq!(first_looping_row(&skip_rows(), 10), 12);
        let rows = StateRows {
            loops: &|_| false,
            ..skip_rows()
        };
        assert_eq!(first_looping_row(&rows, 10), 15);
    }

    /// A figure is held after two frames unseen, let go the frame it is seen, and nothing changes in between.
    #[test]
    fn a_figure_is_held_after_two_unseen_frames_and_let_go_when_seen() {
        assert_eq!(pose_gate_step(0, false, false), (1, None));
        assert_eq!(pose_gate_step(1, false, false), (2, Some(true)));
        assert_eq!(pose_gate_step(2, false, true), (3, None));
        assert_eq!(pose_gate_step(7, true, true), (0, Some(false)));
        assert_eq!(pose_gate_step(0, true, false), (0, None));
    }

    /// 0x00A38848, 0x00A3884E: the event's seconds times 1000.0, the fraction cut off.
    #[test]
    fn event_time_ms_is_the_seconds_in_whole_milliseconds_truncated() {
        assert_eq!(event_time_ms([(7, 1.5)], 7), Some(1500));
        assert_eq!(event_time_ms([(7, 0.2349)], 7), Some(234));
        assert_eq!(event_time_ms([(7, 2.0009)], 7), Some(2000));
    }

    /// 0x00A387FE: the list is walked from index 0 and the first event of the id is answered.
    #[test]
    fn event_time_ms_answers_the_first_event_of_the_id() {
        assert_eq!(event_time_ms([(3, 0.5), (3, 0.25)], 3), Some(500));
        assert_eq!(event_time_ms([(3, 0.9), (4, 0.1), (3, 0.05)], 3), Some(900));
    }

    /// 0x00A38802: an event of another id is passed over, its time unread.
    #[test]
    fn event_time_ms_skips_events_of_other_ids() {
        assert_eq!(event_time_ms([(1, 0.1), (2, 0.2), (9, 0.75)], 9), Some(750));
        assert_eq!(event_time_ms([(9, 0.75), (1, 0.1)], 1), Some(100));
    }

    /// 0x00A3879A, 0x00A387A5, 0x00A38813: no list, an empty one, or no event of the id answers -1 (none).
    #[test]
    fn event_time_ms_is_none_without_an_event_of_the_id() {
        assert_eq!(event_time_ms(Vec::<(u32, f64)>::new(), 5), None);
        assert_eq!(event_time_ms([(4, 1.0), (6, 2.0)], 5), None);
    }

    /// 0x00A3881D: an event at time 0 answers 0, not the -1 of none.
    #[test]
    fn event_time_ms_at_time_zero_is_zero_not_none() {
        assert_eq!(event_time_ms([(5, 0.0)], 5), Some(0));
        assert_eq!(event_time_ms([(5, 0.0004)], 5), Some(0));
    }

    /// Fixture: sounds kept under the clip "walk" and one under "idle".
    fn kept_sounds() -> Vec<(std::sync::Arc<str>, u32)> {
        let (walk, idle): (std::sync::Arc<str>, std::sync::Arc<str>) = ("walk".into(), "idle".into());
        vec![(walk.clone(), 1), (idle, 2), (walk, 3)]
    }

    /// Fixture: a tree set of these names, in order.
    fn tree_set(names: &[&str]) -> trees::TreeSet {
        let mut s = trees::TreeSet::default();
        for n in names {
            s.add(n);
        }
        s
    }

    /// `GetNodeLengthByName` (0x00A5EE50), read by `ReleaseClipAttachments` (0x00A603C0): the seconds times 1000.0
    /// (0x00AEBC00, FMUL at 0x00A5EEA0) truncated (0x00A5EEA6): 1.5 s stops, 0.9 ms is 0 and stops nothing, 1 ms stops.
    #[test]
    fn get_node_length_by_name_0x00a5ee50_is_the_seconds_in_whole_milliseconds() {
        use crate::audio::clip_sounds::release_clip_attachments;
        assert_eq!(release_clip_attachments(&mut kept_sounds(), "walk", 1.5), vec![1, 3]);
        assert!(release_clip_attachments(&mut kept_sounds(), "walk", 0.0009).is_empty());
        assert_eq!(release_clip_attachments(&mut kept_sounds(), "walk", 0.001), vec![1, 3]);
    }

    /// 0x00A5EEA0: the float's seconds times 1000.0 in double are exact, then truncated: a length one float step under
    /// 1 ms is 0 ms, not rounded up to 1.
    #[test]
    fn get_node_length_by_name_0x00a5ee50_truncates_the_exact_product() {
        let under_one_ms = f32::from_bits(0.001f32.to_bits() - 1);
        assert!(f64::from(under_one_ms) * 1000.0 < 1.0);
        assert!(
            crate::audio::clip_sounds::release_clip_attachments(&mut kept_sounds(), "walk", under_one_ms).is_empty()
        );
    }

    /// 0x00A5EE86, 0x00A5EEC0: no tree has the clip, the empty name asks every tree, none answers, and the -1.0 s
    /// (`NO_CLIP_LENGTH`) is -1000 ms (`MISSING_NODE_MS`).
    #[test]
    fn get_node_length_by_name_0x00a5ee50_no_tree_with_the_clip_is_missing_node_ms() {
        let s = tree_set(&["a", "b"]);
        let asked = std::cell::RefCell::new(Vec::new());
        let answer = s.ask("", |t| {
            asked.borrow_mut().push(t.to_owned());
            None::<f32>
        });
        assert_eq!(*asked.borrow(), ["a", "b"]);
        let seconds = trees::model_animation_tree_get_clip_length(answer);
        assert_eq!(seconds, trees::NO_CLIP_LENGTH);
        assert_eq!((f64::from(seconds) * 1000.0) as i32, crate::game::cast::MISSING_NODE_MS);
        // ReleaseClipAttachments' JLE at 0x00A6043F: -1000 ms stops nothing.
        assert!(crate::audio::clip_sounds::release_clip_attachments(&mut kept_sounds(), "walk", seconds).is_empty());
    }

    /// 0x00A5E730, 0x00A5EE97: the length is the first tree's, in the list's order, that has the clip; a later tree with
    /// it is not asked.
    #[test]
    fn get_node_length_by_name_0x00a5ee50_takes_the_first_tree_with_the_clip() {
        let mut s = tree_set(&["a", "b", "c"]);
        let clips = [("b", 2.0f32), ("c", 3.0)];
        let asked = std::cell::RefCell::new(Vec::new());
        let length = |t: &str| {
            asked.borrow_mut().push(t.to_owned());
            clips.iter().find(|c| c.0 == t).map(|c| c.1)
        };
        assert_eq!(s.ask("", length), Some(2.0));
        assert_eq!(*asked.borrow(), ["a", "b"]);
        s.move_tree("c", 0);
        asked.borrow_mut().clear();
        let length = |t: &str| {
            asked.borrow_mut().push(t.to_owned());
            clips.iter().find(|c| c.0 == t).map(|c| c.1)
        };
        assert_eq!(s.ask("", length), Some(3.0));
        assert_eq!(*asked.borrow(), ["c"]);
    }

    /// `GetNodeLengthById` (0x00A5F7A0, the CALL at 0x00A5F800): no node of its own and an AnimName gives
    /// `GetNodeLengthByName`'s -1000 ms for a clip no tree has; no AnimName never asks it, 0.
    #[test]
    fn get_node_length_by_name_0x00a5ee50_through_get_node_length_by_id() {
        assert_eq!(
            get_node_length_by_id(ROW, None, true),
            crate::game::cast::MISSING_NODE_MS
        );
        assert_eq!(crate::game::cast::MISSING_NODE_MS, -1000);
        assert_eq!(get_node_length_by_id(ROW, None, false), 0);
    }

    /// 0x00A5F7AD: row 0 answers 0 before its node or AnimName is asked.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0_row_zero_is_zero() {
        assert_eq!(get_node_length_by_id(NO_ROW, Some(CLIP_SECONDS), true), 0);
        assert_eq!(get_node_length_by_id(NO_ROW, None, true), 0);
        assert_eq!(get_node_length_by_id(NO_ROW, None, false), 0);
    }

    /// 0x00A5F7BF, `GetLengthMs` 0x00A38ED0: an own node answers its whole milliseconds, AnimName or not.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0_an_own_node_is_its_whole_milliseconds() {
        assert_eq!(get_node_length_by_id(ROW, Some(CLIP_SECONDS), true), CLIP_MS);
        assert_eq!(get_node_length_by_id(ROW, Some(CLIP_SECONDS), false), CLIP_MS);
        assert_eq!(get_node_length_by_id(ROW, Some(1.5), false), 1500);
        assert_eq!(get_node_length_by_id(ROW, Some(0.0), true), 0);
    }

    /// 0x00A38F0B: the float times the double 1000.0 is exact, then truncated: a length whose exact milliseconds fall a
    /// hair under a whole one answers the one below, though a float product would round up to it. The float 5.001 is
    /// 10487857 / 2^21, whose milliseconds are 5001 - 19 / 2^18: 5000, where the float product rounds to 5001.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0_truncates_the_exact_product() {
        assert_eq!(get_node_length_by_id(ROW, Some(5.001), false), 5000);
        assert_eq!(get_node_length_by_id(ROW, Some(0.0009), true), 0);
    }

    /// 0x00A5F7FB not taken, 0x00A5F800: no own node and an AnimName is `GetNodeLengthByName`'s `MISSING_NODE_MS`.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0_no_node_with_an_anim_name_is_missing_node_ms() {
        assert_eq!(
            get_node_length_by_id(ROW, None, true),
            crate::game::cast::MISSING_NODE_MS
        );
    }

    /// 0x00A5F7FB taken: no own node and no AnimName is 0.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0_no_node_without_an_anim_name_is_zero() {
        assert_eq!(get_node_length_by_id(ROW, None, false), 0);
    }

    /// `CCCreature::AnimationLength` (0x00694E50): no animation object is 0 whatever the row; with one, this length.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0_through_animation_length() {
        assert_eq!(animation_length(false, ROW, Some(CLIP_SECONDS), true), 0);
        assert_eq!(animation_length(false, ROW, None, true), 0);
        assert_eq!(animation_length(true, ROW, Some(CLIP_SECONDS), true), CLIP_MS);
        assert_eq!(
            animation_length(true, ROW, None, true),
            crate::game::cast::MISSING_NODE_MS
        );
        assert_eq!(animation_length(true, NO_ROW, Some(CLIP_SECONDS), true), 0);
    }

    /// `ReleaseClipAttachments` (0x00A603C0, JLE at 0x00A6043F) over this length: 0 ms or less drops the clip's sounds
    /// unstopped, the others' kept; 1 ms or more stops them in the order kept.
    #[test]
    fn get_node_length_by_name_0x00a5ee50_through_release_clip_attachments() {
        for seconds in [0.0, -0.0005, trees::NO_CLIP_LENGTH] {
            let mut attached = kept_sounds();
            assert!(crate::audio::clip_sounds::release_clip_attachments(&mut attached, "walk", seconds).is_empty());
            assert_eq!(attached, kept_sounds()[1..2]);
        }
        let mut attached = kept_sounds();
        assert_eq!(
            crate::audio::clip_sounds::release_clip_attachments(&mut attached, "walk", 2.0),
            vec![1, 3]
        );
        assert_eq!(attached, kept_sounds()[1..2]);
    }
}

/// Contracts of a creature's animation play, through core's public API (the exe's address in each name): `CCObject::Play`
/// 0x0069B3D0 and what it asks of `AnimationStepLength` 0x006957A0 and the look-at's resume 0x006A53D0.
#[cfg(test)]
mod animation_tests {
    use crate::animation::play::{Animation, Played, RequestStep, Requests, play};
    use crate::animation::{
        StepRows, animation_step_length, event_time_ms, get_deathblow_attack_animation_id, get_killer_death_animation,
    };
    use crate::game::effects::EffectData;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// anim_base's columns the play reads, by row: Type, Replacement, TransitionTo.
    fn anim_base(rows: Vec<(i32, i32, i32, i32)>) -> crate::test_support::TableRows {
        rows.into_iter().fold(
            crate::test_support::TableRows::default(),
            |t, (row, kind, replacement, to)| {
                t.int(crate::test_support::ANY, "Type", row, kind)
                    .int(crate::test_support::ANY, "Replacement", row, replacement)
                    .int(crate::test_support::ANY, "TransitionTo", row, to)
            },
        )
    }

    /// The clips' lengths in the step-length test, in ms.
    fn length_of(r: i32) -> i32 {
        match r {
            10 => 1000,
            0x152 => 700,
            0x16D => 900,
            11 => 300,
            _ => 0,
        }
    }

    /// A creature with a death effect made by `killer`, and the weapon-set record each of the two holds.
    fn victim_and_killer(w: &mut World, area: u32, victim_record: i32, killer_record: i32) -> (u32, u32) {
        let victim = creature(w, area, 0, Vec3::ZERO);
        let killer = creature(w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.creature_data_mut(victim)
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(victim_record));
        w.creature_data_mut(killer)
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(killer_record));
        *w.effects_mut(victim).unwrap() = vec![EffectData {
            kind: 7,
            creator: killer,
            ..EffectData::default()
        }]
        .into();
        (victim, killer)
    }

    /// 0x006957EC and 0x006957FA (`AnimationStepLength`): a row whose clip has event 0x1F is its own length and the length of the
    /// deathblow attack row of its creature's weapon set (0x150 one weapon, 0x151 two-handed, 0x152 dual); event 0x20 its own and
    /// the death row of its killer's (0x16C, 0x16D, 0x16E); neither, the sum along TransitionTo. 0x006957AC is the base missing (the
    /// host's: no step), 0x006957C5 a looping row's own length, 0x006957DE no node: the sum, 0x00695826 and 0x0069582B the sum's end.
    #[test]
    fn animation_step_length_adds_the_deathblow_rows_of_the_event_branch() {
        let (mut w, area) = world();
        let (victim, _) = victim_and_killer(&mut w, area, 3, 2);
        let rows = crate::game::effects::death::killer_rows(&w, victim);
        // 0x0069584F, 0x00695888: the victim's own record 3 (dual) gives 0x152, its killer's 2 (two-handed) 0x16D.
        assert_eq!(rows, Some((0x152, 0x16D)));
        let event_1f = |r: i32, id: i32| (r == 10 && id == 0x1f).then_some(400);
        let event_20 = |r: i32, id: i32| (r == 10 && id == 0x20).then_some(400);
        let no_event = |_: i32, _: i32| None;
        let with_event = |event: &'static dyn Fn(i32, i32) -> Option<i32>| StepRows {
            length_ms: &length_of,
            has_node: &|r| r == 10,
            loops: &|r| r == 12,
            transition_to: &|r| if r == 10 { 11 } else { 12 },
            event_ms: event,
            killer: rows,
        };
        let (event_1f, event_20, no_event): (&'static _, &'static _, &'static _) = (
            Box::leak(Box::new(event_1f)),
            Box::leak(Box::new(event_20)),
            Box::leak(Box::new(no_event)),
        );
        assert_eq!(animation_step_length(&with_event(event_1f), 10), 1700);
        assert_eq!(animation_step_length(&with_event(event_20), 10), 1900);
        // No such event: the row's length and what TransitionTo runs on into up to the loop.
        assert_eq!(animation_step_length(&with_event(no_event), 10), 1300);
        // A looping row is its own length whatever its events say.
        let looping = StepRows {
            loops: &|r| r == 10,
            ..with_event(event_1f)
        };
        assert_eq!(animation_step_length(&looping, 10), 1000);
        // No node for the row: the sum, the events not asked.
        let no_node = StepRows {
            has_node: &|_| false,
            ..with_event(event_1f)
        };
        assert_eq!(animation_step_length(&no_node, 10), 1300);
        // No creature to ask (0x0069584F, 0x00695888 taken): the row's own length.
        let none = StepRows {
            killer: None,
            ..with_event(event_1f)
        };
        assert_eq!(animation_step_length(&none, 10), 1000);
    }

    /// 0x006957EC: an object that is no creature has no killer rows, and a creature killed by none adds the row 0.
    #[test]
    fn animation_step_length_killer_rows_follow_the_death_effect() {
        let (mut w, area) = world();
        let (victim, killer) = victim_and_killer(&mut w, area, 0, 1);
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, victim),
            Some((0x150, 0x16C))
        );
        w.creature_data_mut(killer)
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(-1));
        assert_eq!(crate::game::effects::death::killer_rows(&w, victim), Some((0x150, 0)));
        // 0x006BF931: no invalid-word filter, so an invalid death effect's creator still gives the row.
        w.creature_data_mut(killer)
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(1));
        for e in w.effects_mut(victim).unwrap().iter_mut() {
            e.invalid = true;
        }
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, victim),
            Some((0x150, 0x16C))
        );
        w.effects_mut(victim).unwrap().clear();
        assert_eq!(crate::game::effects::death::killer_rows(&w, victim), Some((0x150, 0)));
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        assert_eq!(crate::game::effects::death::killer_rows(&w, door), None);
        // GetEventTimeMs 0x00A38780: the first event of the id, in whole milliseconds.
        assert_eq!(event_time_ms([(5, 0.1), (31, 1.2349), (31, 2.0)], 31), Some(1234));
        assert_eq!(event_time_ms([(5, 0.1)], 31), None);
    }

    /// 0x006A916B and 0x006A9173 to 0x006A9193: one weapon, with a shield (id 1) or without (id 0), is the deathblow attack row 0x150.
    #[test]
    fn get_deathblow_attack_animation_id_of_one_weapon_is_0x150() {
        assert_eq!(
            get_deathblow_attack_animation_id(crate::game::combat::combat_data::WeaponSet::of_id(0)),
            0x150
        );
        assert_eq!(
            get_deathblow_attack_animation_id(crate::game::combat::combat_data::WeaponSet::of_id(1)),
            0x150
        );
    }

    /// 0x006A917D: the two-handed record (id 2) is the row 0x151.
    #[test]
    fn get_deathblow_attack_animation_id_of_two_handed_is_0x151() {
        assert_eq!(
            get_deathblow_attack_animation_id(crate::game::combat::combat_data::WeaponSet::of_id(2)),
            0x151
        );
    }

    /// 0x006A918C: the dual record (id 3) is the row 0x152.
    #[test]
    fn get_deathblow_attack_animation_id_of_dual_weapons_is_0x152() {
        assert_eq!(
            get_deathblow_attack_animation_id(crate::game::combat::combat_data::WeaponSet::of_id(3)),
            0x152
        );
    }

    /// 0x006A915A: any other record leaves the row 0, none (-1) too; a creature made with no record adds the row 0 as its own
    /// deathblow row to `AnimationStepLength` (0x006957EC), as it reads the creature's own record and not its killer's.
    #[test]
    fn get_deathblow_attack_animation_id_of_any_other_record_is_0() {
        assert_eq!(
            get_deathblow_attack_animation_id(crate::game::combat::combat_data::WeaponSet::of_id(-1)),
            0
        );
        assert_eq!(
            get_deathblow_attack_animation_id(crate::game::combat::combat_data::WeaponSet::of_id(4)),
            0
        );
        let (mut w, area) = world();
        let (victim, killer) = victim_and_killer(&mut w, area, 2, 3);
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, victim).map(|r| r.0),
            Some(0x151)
        );
        w.creature_data_mut(victim)
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::None);
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, victim).map(|r| r.0),
            Some(0)
        );
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, killer).map(|r| r.0),
            Some(0x152)
        );
    }

    /// 0x006BF98C to 0x006BF99A and 0x006BF9BA: a killer with one weapon, with a shield (id 1) or without (id 0), gives the death row 0x16C.
    #[test]
    fn get_killer_death_animation_of_one_weapon_is_0x16c() {
        assert_eq!(
            get_killer_death_animation(crate::game::combat::combat_data::WeaponSet::of_id(0)),
            0x16C
        );
        assert_eq!(
            get_killer_death_animation(crate::game::combat::combat_data::WeaponSet::of_id(1)),
            0x16C
        );
        let (mut w, area) = world();
        let (victim, _) = victim_and_killer(&mut w, area, -1, 0);
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, victim).map(|r| r.1),
            Some(0x16C)
        );
    }

    /// 0x006BF99C to 0x006BF9A4: a killer with the two-handed record (id 2) gives 0x16D.
    #[test]
    fn get_killer_death_animation_of_two_handed_is_0x16d() {
        assert_eq!(
            get_killer_death_animation(crate::game::combat::combat_data::WeaponSet::of_id(2)),
            0x16D
        );
    }

    /// 0x006BF9AB to 0x006BF9B3: a killer with the dual record (id 3) gives 0x16E.
    #[test]
    fn get_killer_death_animation_of_dual_weapons_is_0x16e() {
        assert_eq!(
            get_killer_death_animation(crate::game::combat::combat_data::WeaponSet::of_id(3)),
            0x16E
        );
    }

    /// 0x006BF8D2 and 0x006BF9B1: any other record, or none, leaves the row 0, not 0x1C past it. A killer created with no
    /// record gives 0 too.
    #[test]
    fn get_killer_death_animation_of_any_other_record_is_0() {
        assert_eq!(
            get_killer_death_animation(crate::game::combat::combat_data::WeaponSet::of_id(-1)),
            0
        );
        assert_eq!(
            get_killer_death_animation(crate::game::combat::combat_data::WeaponSet::of_id(4)),
            0
        );
        let (mut w, area) = world();
        let (victim, killer) = victim_and_killer(&mut w, area, 0, 2);
        w.creature_data_mut(killer)
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::None);
        assert_eq!(crate::game::effects::death::killer_rows(&w, victim), Some((0x150, 0)));
    }

    /// 0x006BF900 to 0x006BF965: the killer is the creator of the first death effect (type 7) the creature holds. An effect of
    /// another type ahead of it is passed over (the TypeIs(7) matcher), and the record is the first collected one's creator
    /// (`*local_78`, 0x006BF963), so a later death effect's creator gives nothing.
    #[test]
    fn get_killer_death_animation_reads_the_first_death_effects_creator() {
        let (mut w, area) = world();
        let (victim, killer) = victim_and_killer(&mut w, area, 0, 3);
        let other = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.creature_data_mut(other)
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(2));
        let effects = w.effects_mut(victim).unwrap();
        effects.insert(
            0,
            EffectData {
                kind: 8,
                creator: other,
                ..EffectData::default()
            },
        );
        effects.push(EffectData {
            kind: 7,
            creator: other,
            ..EffectData::default()
        });
        // The killer's record 3, not the victim's 0 (0x16C) nor the other creature's 2 (0x16D).
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, victim).map(|r| r.1),
            Some(0x16E)
        );
        assert_eq!(
            crate::game::effects::death::killer_rows(&w, killer).map(|r| r.0),
            Some(0x152)
        );
    }

    /// 0x006BF94D, 0x006BF958: no death effect gives 0; 0x006BF976: a first death effect whose creator is no creature
    /// (`GetCreatureById` 0x005D58C0 answers none) gives 0, and the later death effect from a creature is not tried.
    #[test]
    fn get_killer_death_animation_without_a_creature_killer_is_0() {
        let (mut w, area) = world();
        let (victim, killer) = victim_and_killer(&mut w, area, 0, 2);
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        let effects = w.effects_mut(victim).unwrap();
        effects.insert(
            0,
            EffectData {
                kind: 7,
                creator: door,
                ..EffectData::default()
            },
        );
        assert_eq!(crate::game::effects::death::killer_rows(&w, victim), Some((0x150, 0)));
        // Only effects of other types: none is a death effect.
        *w.effects_mut(victim).unwrap() = vec![EffectData {
            kind: 8,
            creator: killer,
            ..EffectData::default()
        }]
        .into();
        assert_eq!(crate::game::effects::death::killer_rows(&w, victim), Some((0x150, 0)));
    }

    /// A play call on `object`: the creature has every row below 100, plays on a base, and its step is a second.
    fn play_row(
        w: &mut World,
        data: &crate::test_support::TableRows,
        object: u32,
        row: i32,
        blend: f32,
    ) -> Option<Played> {
        play(
            w,
            data,
            object,
            row,
            1.0,
            blend,
            &Animation {
                base: true,
                has: &|r| r < 100,
                step_ms: &|_| 1000,
            },
        )
    }

    /// 0x0069B453 and 0x0069B60D: a row whose Type has bit 2 is queued as an animation request and nothing is played: a looping one
    /// held with mode -1, any other in the once-queue with mode 0; 0x0069B413: a blend over -2.0 is as given.
    #[test]
    fn ccobject_play_queues_the_rows_with_type_bit_2() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = anim_base(vec![(20, 2, 0, 0), (21, 3, 0, 0), (22, 0, 0, 0)]);
        assert_eq!(play_row(&mut w, &rows, c, 20, -1.0), None);
        assert_eq!(play_row(&mut w, &rows, c, 21, -1.0), None);
        let queued = w.animation_requests(c).unwrap();
        assert_eq!(queued.once.len(), 1);
        assert_eq!(queued.held.len(), 1);
        assert_eq!((queued.once[0].row, queued.once[0].mode), (20, 0));
        assert_eq!((queued.held[0].row, queued.held[0].mode), (21, -1));
        // A request queued does not resume the look-at (0x006A53D0 is not reached).
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 0);
        // An ordinary row is played with the blend given.
        let played = play_row(&mut w, &rows, c, 22, -1.0).unwrap();
        assert_eq!((played.row, played.speed, played.blend), (22, 1.0, -1.0));
    }

    /// 0x0069B416: the blend code -2.0 fades over a fifth of the row's step (`BlendLength` of `AnimationStepLength`), the rate being
    /// 1000 over the fade's milliseconds; -3.0 over a twentieth.
    #[test]
    fn ccobject_play_fades_a_blend_code_over_the_step_length() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = anim_base(vec![(30, 0, 0, 0)]);
        let fifth = play_row(&mut w, &rows, c, 30, -2.0).unwrap();
        assert_eq!(fifth.blend, 1000.0 / 200.0);
        let twentieth = play_row(&mut w, &rows, c, 30, -3.0).unwrap();
        assert_eq!(twentieth.blend, 1000.0 / 50.0);
        // A blend just above -2.0 is no code (0x0069B413) and is handed on as given.
        let given = play_row(&mut w, &rows, c, 30, -1.999).unwrap();
        assert_eq!(given.blend, -1.999);
    }

    /// 0x0069B460, 0x0069B535 and 0x0069B553: a creature without the row plays its Replacement; an object that is no creature, or a
    /// creature whose replacement is missing too, plays nothing and does not resume the look-at.
    #[test]
    fn ccobject_play_falls_back_to_a_creatures_replacement() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        let rows = anim_base(vec![(150, 0, 60, 0), (151, 0, 170, 0)]);
        let ask = |w: &mut World, object: u32, row: i32, base: bool| {
            play(
                w,
                &rows,
                object,
                row,
                1.0,
                -1.0,
                &Animation {
                    base,
                    has: &|r| r < 100,
                    step_ms: &|_| 0,
                },
            )
        };
        assert_eq!(ask(&mut w, c, 150, true).map(|p| p.row), Some(60));
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 1);
        w.clear_look_at_writes();
        assert_eq!(ask(&mut w, c, 151, true), None);
        assert_eq!(ask(&mut w, door, 150, true), None);
        assert_eq!(
            (
                crate::test_support::look_at_resumes(&w, c),
                crate::test_support::look_at_resumes(&w, door)
            ),
            (0, 0)
        );
    }

    /// 0x006A53D0 and its jump at 0x006A53DB (`ClearByte_0x250`, slot 0x114 of `CCObject::Play` at 0x0069B5F3): a creature's look-at
    /// is resumed after every play that is not queued, once for each play.
    #[test]
    fn ccreature_clear_byte_0x250_resumes_the_look_at_at_every_play() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = anim_base(vec![(7, 0, 0, 0), (8, 0, 0, 0)]);
        play_row(&mut w, &rows, c, 7, -1.0);
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 1);
        play_row(&mut w, &rows, c, 8, -1.0);
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 2);
    }

    /// 0x00695970 (`CCObject::ClearByte_0x250`, the slot 0x114 of an object that is no creature): only the byte is cleared, so a
    /// play on such an object resumes no look-at.
    #[test]
    fn ccobject_clear_byte_0x250_resumes_no_look_at() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        let rows = anim_base(vec![(7, 0, 0, 0)]);
        assert!(play_row(&mut w, &rows, door, 7, -1.0).is_some());
        assert_eq!(crate::test_support::look_at_resumes(&w, door), 0);
    }

    /// 0x00697C90 (`UpdateMovement`'s request queues, which a play of a bit-2 row feeds): a request is started at the base once, a
    /// once-request leaves the frame after it began, its animation left playing; a held request is taken off the base when its
    /// time is over (mode -1, which skips the countdown only, on the next turn).
    #[test]
    fn animation_requests_start_once_and_end_by_their_timers() {
        let mut r = Requests::default();
        r.queue_play_request(20, false, 1.0);
        r.queue_play_request(21, true, 0.5);
        let steps = r.update(true, 0.1);
        assert_eq!(
            steps,
            [
                RequestStep::Start { row: 20, speed: 1.0 },
                RequestStep::Start { row: 21, speed: 0.5 }
            ]
        );
        // The once-request leaves on its next turn. The held one's mode -1 skips its countdown but not the test below 0
        // (0x00697E89), so it is taken off the base on that turn too.
        assert_eq!(r.update(true, 0.1), [RequestStep::Stop { row: 21 }]);
        assert!(r.once.is_empty() && r.held.is_empty());
        // A held request of 150 ms: started, then counted down by the whole milliseconds of each turn, taken off below 0.
        r.queue_play_request(23, true, 1.0);
        r.held[0].mode = 150;
        assert_eq!(r.update(true, 0.1), [RequestStep::Start { row: 23, speed: 1.0 }]);
        assert!(r.update(true, 0.1).is_empty());
        assert_eq!(r.update(true, 0.1), [RequestStep::Stop { row: 23 }]);
        assert!(r.held.is_empty());
    }

    /// `CCCreature::SkipToStateLoop` (0x00696060): a row with no State is -1 (`GetAnimState`), so two such rows share a
    /// non-zero state (0x00696080, 0x00696084) and a one-shot effect row goes on along TransitionTo to its loop.
    #[test]
    fn skip_to_state_loop_0x00696060_takes_a_missing_state_as_minus_one() {
        use crate::animation::rows::get_anim_state;
        use crate::animation::{StateRows, skip_to_state_loop};
        let data = anim_base(vec![(10, 0, 0, 12), (12, 0, 0, 12), (20, 0, 0, 12)]);
        assert_eq!(get_anim_state(&data, 10), -1);
        let rows = StateRows {
            state: &|r| get_anim_state(&data, r),
            loops: &|r| r == 12,
            transition_to: &|r| data.m2da_int(0, "TransitionTo", r, "").unwrap_or(0),
        };
        assert_eq!(skip_to_state_loop(&rows, 20, 10), 12);
    }

    /// CAppearance::SetSlotFromItem 0x00748DA0 (0x00748E2C) and ClearInventorySlot 0x007489C0 (0x00748A1B): an item with a body tint
    /// mask gives the appearance its tint and mask, the last such item worn winning; with it taken off the creature's own come back.
    #[test]
    fn clear_inventory_slot_body_tint_restore() {
        use crate::animation::character::body_tint_with_items;
        let own = (3, 2);
        // No item, or items without a mask (an armour): the creature's own.
        assert_eq!(body_tint_with_items(own, []), own);
        assert_eq!(body_tint_with_items(own, [(9, 0), (8, 0)]), own);
        // War paint (gen_im_spc_dog_pnt_p01: BodyTint 52, BodyTintMask 7) over it, whatever else is worn.
        assert_eq!(body_tint_with_items(own, [(0, 0), (52, 7)]), (52, 7));
        // Two with masks: the later slot's.
        assert_eq!(body_tint_with_items(own, [(52, 7), (55, 11)]), (55, 11));
        // Taken off: the items worn are none of them painted, so the own tint again.
        assert_eq!(body_tint_with_items(own, [(0, 0)]), own);
    }

    /// A paired animation (`SyncAlign`): `Commands::DeathblowStart` 0x00745E10 binds the attacker to its victim and places its cast
    /// (`ComputeClipPlacement` 0x007A5A30), the clips' attach-point events (`CCCreature::OnAttachPointEvent` 0x0069E5B0) set the sync-align's rate
    /// (`SyncAlign::SetRate` 0x007C1690), `ApplyRootMotion` (0x006A3150) walks the root by it (`AdjustRootMotion` 0x007C1B70, `StepToGoal`
    /// 0x007C1880), and the deathblow's end (`Commands::DeathblowEnd` 0x00747360) reverses it.
    mod paired_animation {
        use crate::animation::sync_align::{ATTACKER_ATTACH_EVENT, HOOK_ID, SyncRequest, VICTIM_ATTACH_EVENT};
        use crate::game::combat::attack::reach::ranged_spaces;
        use crate::game::commands::CommandData;
        use crate::game::commands::DEATHBLOW;
        use crate::math::Quat;
        use crate::math::Vec3;
        use crate::test_support::{creature, world};
        use crate::world::World;

        /// Fixture: how close two floats of a test must be to be the same.
        const TOLERANCE: f32 = 1e-5;

        fn near(a: f32, b: f32) -> bool {
            (a - b).abs() <= TOLERANCE
        }

        /// No tables: every appearance has the default personal space, no sync row, no dwarf offset.
        const NO_TABLES: crate::test_support::Tables = crate::test_support::Tables {
            ..crate::test_support::Tables::NONE
        };

        /// Fixture: where the victim stands, along +x.
        const VICTIM_AT: Vec3 = Vec3::new(4.0, 0.0, 0.0);
        /// Fixture: the victim's group.
        const VICTIM_GROUP: i32 = 2;
        /// Fixture: one second.
        const SECOND: f32 = 1.0;
        /// Fixture: the rate the clips' events give, as their text.
        const RATE: f32 = 2.0;

        /// An attacker at the origin and a victim along +x, each with the node the other's record asks for.
        fn deathblow_pair() -> (World, u32, u32) {
            let (mut w, area) = world();
            let attacker = creature(&mut w, area, 1, Vec3::ZERO);
            let victim = creature(&mut w, area, VICTIM_GROUP, VICTIM_AT);
            w.model_state_mut(victim).unwrap().posed.crust_nodes = vec![(HOOK_ID, VICTIM_AT)];
            w.model_state_mut(attacker).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
            (w, attacker, victim)
        }

        /// A paired deathblow's placement: the start binds the attacker to its victim, sets its manual placement and places its cast the stand-off
        /// (both personal spaces and 1.2 m) from the victim, facing it, over 0.15 of the clip; its clips' events walk the root onto the victim's hook;
        /// its end gives the placement back (snapped to the ground) and turns the rate to a reverse.
        #[test]
        fn a_paired_deathblow_places_its_attacker_walks_its_root_and_ends_in_a_reverse() {
            let (mut w, attacker, victim) = deathblow_pair();
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&NO_TABLES);
            let stand_off =
                ranged_spaces(f.game.world, f.game.tables(), attacker, victim) + crate::game::sync::DEATHBLOW_STAND_OFF;
            let placed = crate::game::combat::deathblow::deathblow_bind(
                f.game.world,
                f.game.tables(),
                attacker,
                victim,
                0,
                Some(1),
                Some(1),
            )
            .unwrap();
            let at = placed.position.unwrap();
            assert!(
                near(at.x, VICTIM_AT.x - stand_off) && near(at.y, 0.0),
                "{at:?} for a stand-off of {stand_off}"
            );
            assert!(near(placed.facing.unwrap(), Vec3::X.to_angle()), "faces the victim");
            assert_eq!(placed.percentage, crate::game::sync::DEATHBLOW_SLIDE_SHARE);
            // Bound to the victim, its controller off (+0x420).
            assert_eq!(w.sync_align(attacker).unwrap().bound, Some(victim));
            assert_eq!(i32::from(w.place(attacker).unwrap().placement.manual), 1);

            // The attacker's clip says where the pair's root goes, at 2 m a second; the root is walked toward the victim's hook.
            crate::animation::sync_align::on_attach_point_event(
                &mut w,
                attacker,
                ATTACKER_ATTACH_EVENT,
                &RATE.to_string(),
            );
            crate::animation::sync_align::on_attach_point_event(&mut w, victim, VICTIM_ATTACH_EVENT, &RATE.to_string());
            assert!(
                w.sync_rate_runs(attacker),
                "the victim is bound only once its death is shown"
            );
            let model = (Vec3::ZERO, Quat::IDENTITY);
            let step = w.sync_root_pose(attacker, SECOND, model, Vec3::ZERO, Vec3::Y).unwrap();
            // `StepToGoal` (0x007C1880) moves by the step times the direction over the length of (x, y, z, 1) (CALL 0x007C1984).
            let hook = VICTIM_AT.x;
            assert!(
                near(step.goal.x, RATE * SECOND * hook / (hook * hook + 1.0).sqrt()),
                "{:?}",
                step.goal
            );

            // The command's end, however it ends: the placement given back and the rate turned to a reverse.
            w.orders_mut(attacker).unwrap().current = Some(CommandData {
                kind: DEATHBLOW,
                ..CommandData::default()
            });
            w.sync_requests.clear();
            assert!(w.clear_current_command(&crate::test_support::GROUNDED, attacker, true, true));
            assert!(!w.place(attacker).unwrap().placement.manual);
            assert!(crate::test_support::snapped(&w, attacker), "snapped inside the end");
            assert!(w.sync_align(attacker).unwrap().is_rate_negative());
            assert!(w.sync_requests.contains(&SyncRequest::RebaseRootMotion(attacker)));
        }

        /// A creature that begins any other command lets go of the pair, its partner too (`OnCommandStarted` 0x006A00B0, `StopPartnerRate` 0x007C1EA0).
        #[test]
        fn a_creature_that_begins_another_command_ends_its_pairs_rate() {
            let (mut w, attacker, victim) = deathblow_pair();
            w.sync_bind(attacker, victim);
            crate::animation::sync_align::on_attach_point_event(
                &mut w,
                attacker,
                ATTACKER_ATTACH_EVENT,
                &RATE.to_string(),
            );
            assert!(w.sync_rate_runs(attacker));
            crate::animation::sync_align::on_command_started(&mut w, attacker, crate::game::commands::PLAY_ANIMATION);
            assert!(!w.sync_rate_runs(attacker));
        }

        /// A deathblow's attacker is placed plainly by the root motion (`ApplyRootMotion` 0x006A3150 tests only +0x420, 0x006A3492), alive as it is.
        #[test]
        fn a_living_attacker_with_its_manual_placement_set_is_placed_plainly() {
            let (mut w, attacker, victim) = deathblow_pair();
            assert!(!crate::ai::movement::plain_placed(&w, &NO_TABLES, attacker));
            crate::game::combat::deathblow::deathblow_bind(
                &mut w,
                &crate::game::NoTables,
                attacker,
                victim,
                0,
                Some(1),
                Some(1),
            );
            assert!(crate::ai::movement::plain_placed(&w, &NO_TABLES, attacker));
        }
    }

    /// `WeightTween::Update` 0x008151F0, mode 3: a frame of no more than 1/30 s (the float at 0x00C12420, tested at 0x008152C8 on the
    /// frame's own step) does not search the curve and gives its weight at s = 0; a longer one searches it by false position; past
    /// the last point the weight is that point's (one minus it for the incoming clip) and the tween is done.
    #[test]
    fn weight_tween_update_0x008151f0_curve_search_runs_only_for_a_long_step() {
        use crate::animation::clip_set::WeightTween;
        // A blend curve that is the straight line y = x over 0.3 s, four (time, weight) points.
        /// Fixture: line.
        const LINE: [(f32, f32); 4] = [(0.0, 0.0), (0.1, 0.1), (0.2, 0.2), (0.3, 0.3)];
        /// Fixture: short step.
        const SHORT_STEP: f32 = 1.0 / 60.0;
        /// Fixture: long step.
        const LONG_STEP: f32 = 0.15;
        /// Fixture: past the end.
        const PAST_THE_END: f32 = 0.4;
        /// Fixture: last weight.
        const LAST_WEIGHT: f32 = 0.3;
        /// Fixture: tolerance.
        const TOLERANCE: f32 = 1e-5;
        let mut short = WeightTween::at(0.0);
        short.set_curve(LINE, false);
        assert_eq!(short.update(SHORT_STEP), 0.0, "a short step: the Bezier's y at s = 0");
        let mut long = WeightTween::at(0.0);
        long.set_curve(LINE, false);
        assert!(
            (long.update(LONG_STEP) - LONG_STEP).abs() < TOLERANCE,
            "a long step: x = 0.15 is s = 0.5, y = 0.15"
        );
        let mut incoming = WeightTween::at(0.0);
        incoming.set_curve(LINE, true);
        assert!(
            (incoming.update(PAST_THE_END) - (1.0 - LAST_WEIGHT)).abs() < TOLERANCE,
            "past the end: one minus the last weight"
        );
        assert!(!incoming.is_out());
    }

    /// `CCCreature::OnAttachPointEvent` 0x0069E5B0: the event's string is read by `ForScript_StringToFloat` 0x004C09D0 (the CRT's `wcstod`):
    /// a number then junk is the number, a bad string is 0 and attaches nothing. `SyncAlign::SetDwarfOffsetFromTable` 0x007C1600: the
    /// column's value is taken only when the getter finds it, for kind 3, above 1e-6.
    #[test]
    fn on_attach_point_event_0x0069e5b0_reads_its_rate_as_wcstod_does() {
        use crate::animation::sync_align::{ATTACKER_ATTACH_EVENT, SyncAlign, on_attach_point_event};
        /// Fixture: table value.
        const TABLE_VALUE: f32 = 1.4;
        /// Fixture: the owner's group.
        const OWNER_GROUP: i32 = 1;
        /// Fixture: the partner's group.
        const PARTNER_GROUP: i32 = 2;
        /// Fixture: where the partner stands, along +x.
        const PARTNER_AT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        let (mut w, area) = world();
        let partner = creature(&mut w, area, PARTNER_GROUP, PARTNER_AT);
        let good = creature(&mut w, area, OWNER_GROUP, Vec3::ZERO);
        let bad = creature(&mut w, area, OWNER_GROUP, Vec3::ZERO);
        w.sync_bind(good, partner);
        w.sync_bind(bad, partner);
        on_attach_point_event(&mut w, good, ATTACKER_ATTACH_EVENT, "2.5e0 metres");
        assert!(
            w.sync_align(good).and_then(|s| s.record()).is_some_and(|r| r.attacker),
            "2.5 is above 0: the record is attached"
        );
        on_attach_point_event(&mut w, bad, ATTACKER_ATTACH_EVENT, "fast");
        assert!(
            w.sync_align(bad).and_then(|s| s.record()).is_none(),
            "no digits is 0: nothing attached"
        );
        let mut d = SyncAlign::new(good);
        d.set_dwarf_offset_from_table(true, None::<f32>);
        d.set_dwarf_offset_from_table(true, Some(TABLE_VALUE));
        assert_eq!(d.record().map(|r| r.dwarf_offset), Some(TABLE_VALUE));
    }

    /// A sync effect's start as the apply makes it (`EffectsManager::ApplyEffect` 0x007A0E30: `TryStartEffectAnimation` 0x0079F180, then
    /// the holder's slot 0x70, `CCCreature::SEffectsHolder_OnSyncEffectApplied` 0x006B9170) and its give-back at the 32's end
    /// (`Commands::ExecuteEffectEnd` 0x00747250).
    mod sync_effect_start {
        use crate::game::commands::CommandData;
        use crate::game::commands::EXECUTE_EFFECT;
        use crate::game::data_arrays::DataArrays;
        use crate::game::data_arrays::Lists;
        use crate::game::effects::EffectData;
        use crate::game::effects::sync_pair::Taken;
        use crate::math::Vec3;
        use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::test_support::{creature, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use std::sync::Arc;

        /// Fixture: the sync ability (a row of syncabilityanimations, table 101, with a `Percentage`).
        const ABILITY: i32 = 90;
        /// Fixture: the attacker's appearance row, whose apr_base `OverrideTree` names a sync tree.
        const ATTACKER_APPEARANCE: i32 = 40;
        /// Fixture: a scripted effect type (any of 1000 and up has no native handler).
        const SCRIPTED_TYPE: i32 = 1100;
        /// Fixture: the effect's animation priority.
        const PRIORITY: i32 = 10;
        /// Fixture: the effect's animation row.
        const ANIMATION: i32 = 600;
        /// Fixture: how long the effect lasts.
        const SECONDS: f32 = 5.0;
        /// Fixture: the row's share (`Percentage`), above 0 so the effect is sync.
        const SHARE: f32 = 0.1;
        /// Fixture: the effect's engine int 0 at 1, which takes the holder out of the controllers' sweeps (0x006B92D4).
        const UNCOLLIDE: i32 = 1;

        const TABLES: crate::test_support::Tables = crate::test_support::Tables {
            floats: &[(crate::game::sync::TABLE_SYNC_ABILITIES, "Percentage", ABILITY, SHARE)],
            strings: &[(
                crate::TABLE_APPEARANCE,
                "OverrideTree",
                ATTACKER_APPEARANCE,
                "sync_tree",
            )],
            ..crate::test_support::Tables::NONE
        };

        /// `ApplyEffectOnObject` run by `attacker` on `victim` with the tables: the sync effect, its engine int 0 `int0`.
        fn apply(w: &mut World, attacker: u32, victim: u32, int0: i32) {
            use Value::{Engine as E, Float, Int, Object};
            let id = EngineData::Effect(EffectData {
                kind: SCRIPTED_TYPE,
                priority: PRIORITY,
                animation: ANIMATION,
                engine: DataArrays::from(Lists {
                    ints: vec![int0],
                    ..Default::default()
                }),
                ..Default::default()
            });
            let effect = E(Engine::new(crate::game::effects::EFFECT, id));
            let args = [
                Int(crate::game::effects::DURATION_TEMPORARY),
                effect,
                Object(victim),
                Float(SECONDS),
                Object(attacker),
                Int(ABILITY),
            ];
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = attacker;
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&TABLES);
            machine.run(&script, &mut f).unwrap();
        }

        fn listed(w: &World, victim: u32) -> EffectData {
            w.effects(victim)
                .unwrap()
                .iter()
                .find(|e| e.kind == SCRIPTED_TYPE)
                .cloned()
                .expect("the effect is listed")
        }

        /// `OnSyncEffectApplied` (0x006B9170): flag 0 marks the clip started, flag 1 the creator's sync tree added, and an effect of
        /// int 0 at 1 takes its holder out of the other controllers' sweeps (count 0, 0x006B92E7) and places it plainly (+0x420,
        /// 0x006B92EC), flag 2 set.
        #[test]
        fn on_sync_effect_applied_0x006b9170_marks_the_start_and_uncollides_the_holder() {
            let (mut w, area) = world();
            let attacker = creature(&mut w, area, 0, Vec3::ZERO);
            let victim = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
            w.model_state_mut(attacker).unwrap().appearance = ATTACKER_APPEARANCE;
            apply(&mut w, attacker, victim, UNCOLLIDE);
            let e = listed(&w, victim);
            for taken in [Taken::Clip, Taken::Tree, Taken::Controller] {
                assert!(e.took(taken), "{taken:?}");
            }
            let v_place = w.place(victim).unwrap();
            assert_eq!(w.creature_data(victim).controller.interaction_count, 0);
            assert!(v_place.placement.manual);
        }

        /// Without int 0 at 1 the holder keeps its controller (0x006B92D7), and a creator with no sync tree adds none (0x006B91FE).
        #[test]
        fn on_sync_effect_applied_0x006b92d7_leaves_the_controller_without_int_0() {
            let (mut w, area) = world();
            let attacker = creature(&mut w, area, 0, Vec3::ZERO);
            let victim = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
            apply(&mut w, attacker, victim, 0);
            let e = listed(&w, victim);
            assert!(e.took(Taken::Clip));
            assert!(!e.took(Taken::Tree));
            assert!(!e.took(Taken::Controller));
            let v_place = w.place(victim).unwrap();
            assert!(!v_place.placement.manual);
            assert_ne!(w.creature_data(victim).controller.interaction_count, 0);
        }

        /// `ExecuteEffectEnd` (0x00747250): the 32's end, however it ends, counts the creature's controller in again (0x0074727F) and
        /// ends its manual placement (slot +0x178 at 0x0074728E, `EndManualPlacement` 0x006BA870), which snaps it to the ground
        /// inside the end (`SnapToGround(0)` 0x006B1790).
        #[test]
        fn execute_effect_end_0x00747250_gives_the_controller_back() {
            let (mut w, area) = world();
            let attacker = creature(&mut w, area, 0, Vec3::ZERO);
            let victim = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
            apply(&mut w, attacker, victim, UNCOLLIDE);
            w.orders_mut(victim).unwrap().current = Some(CommandData {
                kind: EXECUTE_EFFECT,
                ..CommandData::default()
            });
            assert!(w.clear_current_command(&crate::test_support::GROUNDED, victim, true, true));
            let v_place = w.place(victim).unwrap();
            assert_eq!(w.creature_data(victim).controller.interaction_count, 1);
            assert!(!v_place.placement.manual);
            assert!(crate::test_support::snapped(&w, victim), "snapped inside the end");
        }
    }
}

/// `AnimTypeHasFlag` (0x005CA610): whether an animation row's `Type` has a bit, as the loop test asks it.
#[cfg(test)]
mod anim_type_flag_tests {
    use crate::world::objects::placeables::anim_type_has_flag;

    /// An Animations table (worksheet 0) whose `Type` is 1 at row 0, 3 at row 5, 0 at row 6 and 4 at row 7; worksheet 1
    /// gives `Type` 1 at row 9; there is nothing else.
    const TYPES: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (0, "Type", 0, 1),
            (0, "Type", 5, 3),
            (0, "Type", 6, 0),
            (0, "Type", 7, 4),
            (1, "Type", 9, 1),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// 0x005CA614 `TEST EAX, EAX` / `JBE`: row 0 answers false, though its `Type` has every bit asked.
    #[test]
    fn anim_type_has_flag_0x005ca610_row_0_has_no_flag() {
        assert!(!anim_type_has_flag(&TYPES, 0, 1));
        assert!(!anim_type_has_flag(&TYPES, 0, -1));
    }

    /// 0x005CA63C `CMP AL, 0x1` / `JNZ`: a row with no `Type` cell in worksheet 0 answers false, whatever the mask; a cell
    /// of another worksheet is not asked (`PUSH 0x0` at 0x005CA62D).
    #[test]
    fn anim_type_has_flag_0x005ca610_a_row_with_no_type_answers_false() {
        assert!(!anim_type_has_flag(&TYPES, 8, -1));
        assert!(!anim_type_has_flag(&TYPES, 9, 1));
    }

    /// 0x005CA640..0x005CA64C: `Type & mask` non-zero answers true, one shared bit enough.
    #[test]
    fn anim_type_has_flag_0x005ca610_a_shared_bit_answers_true() {
        assert!(anim_type_has_flag(&TYPES, 5, crate::animation::ANIM_TYPE_LOOPS));
        assert!(anim_type_has_flag(&TYPES, 5, 2));
        assert!(anim_type_has_flag(&TYPES, 7, 6));
        assert!(anim_type_has_flag(&TYPES, 5, -1));
    }

    /// 0x005CA644 `AND` giving 0: no shared bit answers false, `Type` 0 and mask 0 included.
    #[test]
    fn anim_type_has_flag_0x005ca610_no_shared_bit_answers_false() {
        assert!(!anim_type_has_flag(&TYPES, 7, crate::animation::ANIM_TYPE_LOOPS));
        assert!(!anim_type_has_flag(&TYPES, 6, -1));
        assert!(!anim_type_has_flag(&TYPES, 5, 0));
        assert!(!anim_type_has_flag(&TYPES, 5, 4));
    }

    /// `AnimBase::IsAnimationLooping` (0x00A5E940) with no model asks it with [`crate::animation::ANIM_TYPE_LOOPS`]
    /// (0x00A5E9C3): row 0 does not loop though its `Type` has bit 0; row 5 loops, row 7 does not.
    #[test]
    fn anim_type_has_flag_0x005ca610_decides_looping_without_a_model() {
        assert!(!crate::animation::is_animation_looping(&TYPES, 0, None));
        assert!(crate::animation::is_animation_looping(&TYPES, 5, None));
        assert!(!crate::animation::is_animation_looping(&TYPES, 7, None));
    }
}
