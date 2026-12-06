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
    /// The killer's deathblow attack row (`GetDeathblowAttackAnimationId`) and death row (`GetKillerDeathAnimation`),
    /// where the creature has a killer.
    pub killer: Option<(i32, i32)>,
}

/// `AnimBase::GetNodeLengthById` (0x00A5F7A0): the length in ms of the clip an animation row plays. 0 for row 0
/// (0x00A5F7AD); the length of the node the creature's own trees have for the row (0x00A5F7BF), `own_seconds` truncated
/// to whole milliseconds (`AnimClip::GetLengthMs` 0x00A38ED0: the float times the double 1000.0 at 0x00AEBC00, a
/// product exact before the truncation, so no length a float step under a millisecond rounds up to it); else, where the
/// row has an AnimName (`GdaTables::GetAnimName` 0x005CB720's found flag, 0x00A5F7FB),
/// [`crate::game::cast::MISSING_NODE_MS`], as `GetNodeLengthByName` (0x00A5EE50) answers it where no tree has the clip;
/// else 0.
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
/// one, a row with no AnimName (`GdaTables::GetAnimName` 0x005CB720's found flag, 0x00A5E966) does not loop; else the
/// clip node's own flag in the first tree that has the clip decides (0x00A5E998), and where no tree has it the table's
/// bit again (0x00A5E9AA).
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

/// `CCCreature::AnimationLength` (0x00694E50): the length in ms of the clip a creature plays for an animation row. 0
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
    // 0x00AEBC00 is 1000.0, the product truncated by 0x008E34F0.
    events.into_iter().find(|e| e.0 == id).map(|e| (e.1 * 1000.0) as i32)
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

    /// Fixture: an Animations table (worksheet 0) of rows with a Type and, where given, an AnimName; and the model's
    /// answer for a creature's clip.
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

    /// `AnimBase::IsAnimationLooping` (0x00A5E940). With no model (0x00A5E947 `JZ 0x00A5E9BF`) the answer is
    /// `AnimTypeHasFlag(row, 1)` (0x00A5E9C6), the Type's bit 0 alone, the AnimName not asked, so an unnamed row of
    /// Type 1 loops; row 0 never loops though its Type has bit 0 (`AnimTypeHasFlag` 0x005CA616 `JBE`), nor a row the
    /// table lacks (0x005CA63E). With a model (0x00A5E966 `JZ 0x00A5E9E2`) a row with no AnimName does not loop,
    /// whatever its Type and its node; a tree that has the clip decides by its node's flag (0x00A5E998 then `SETNZ` at
    /// 0x00A5E99F, `ModelAnimationTree::IsLooping` 0x00813CA0), over the table's bit either way; where no tree has the
    /// clip (0x00A5E98D `JZ 0x00A5E9A7`, `FindTreeNameForClip` 0x00A5E730 null) the table's bit 0 decides (0x00A5E9AA),
    /// not false. The tree is looked for by the row's own name (0x00A5E983) and the bit is the Animations table's
    /// (worksheet 0, `CRules::GetInt(0, ..)` 0x005CA637), not table 104's.
    #[test]
    fn is_animation_looping_0x00a5e940() {
        let d = rows(None);
        let once = Some(trees::is_looping(Some(trees::NODE_PLAYS_ONCE)));
        let looping = Some(trees::is_looping(Some(0)));
        for (row, model, loops) in [
            (LOOP_ROW, None, true),
            (ONCE_ROW, None, false),
            (HIGH_LOOP_ROW, None, true),
            (UNNAMED_LOOP_ROW, None, true),
            (0, None, false),
            (MISSING_ROW, None, false),
            (UNNAMED_LOOP_ROW, Some(Some(true)), false),
            (UNNAMED_LOOP_ROW, Some(None), false),
            (MISSING_ROW, Some(Some(true)), false),
            (LOOP_ROW, once, false),
            (ONCE_ROW, looping, true),
            (LOOP_ROW, looping, true),
            (ONCE_ROW, once, false),
            (LOOP_ROW, Some(None), true),
            (HIGH_LOOP_ROW, Some(None), true),
            (ONCE_ROW, Some(None), false),
        ] {
            assert_eq!(is_animation_looping(&d, row, model), loops, "row {row} model {model:?}");
        }
    }

    /// `CCObject::IsAnimationLooping` 0x00695390 over a creature: the host's model answer goes through this rule. A
    /// clip no tree has falls to the row's Type bit; a node decides over it; no model takes the bit.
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

    /// `AnimBase::GetAnimationTime` 0x00A5F1E0: the time played in whole milliseconds, truncated (0x00A5F21A,
    /// 0x008E34F0); 0 for no clip playing (0x00A5F9B5).
    #[test]
    fn get_animation_time_0x00a5f1e0_truncates_to_whole_milliseconds() {
        assert_eq!(animation_time_ms(Some(CLIP_SECONDS)), CLIP_MS);
        assert_eq!(animation_time_ms(Some(0.0)), 0);
        assert_eq!(animation_time_ms(None), 0);
    }

    /// `AnimBase::GetNodeLengthById` 0x00A5F7A0: row 0 answers 0 before its node or AnimName is asked (0x00A5F7AD); an
    /// own node answers its whole milliseconds, AnimName or not (0x00A5F7BF, `GetLengthMs` 0x00A38ED0); no own node and
    /// an AnimName is `GetNodeLengthByName`'s `MISSING_NODE_MS`, -1000 ms for a clip no tree has (0x00A5F7FB not taken,
    /// the CALL at 0x00A5F800); no own node and no AnimName never asks it: 0 (0x00A5F7FB taken). The float times the
    /// double 1000.0 is exact, then truncated (0x00A38F0B): a length whose exact milliseconds fall a hair under a whole
    /// one answers the one below, though a float product would round up to it. The float 5.001 is 10487857 / 2^21,
    /// whose milliseconds are 5001 - 19 / 2^18: 5000, where the float product rounds to 5001.
    #[test]
    fn get_node_length_by_id_0x00a5f7a0() {
        use crate::game::cast::MISSING_NODE_MS;
        assert_eq!(MISSING_NODE_MS, -1000);
        for (row, own, named, ms) in [
            (NO_ROW, Some(CLIP_SECONDS), true, 0),
            (NO_ROW, None, true, 0),
            (NO_ROW, None, false, 0),
            (ROW, Some(CLIP_SECONDS), true, CLIP_MS),
            (ROW, Some(CLIP_SECONDS), false, CLIP_MS),
            (ROW, Some(1.5), false, 1500),
            (ROW, Some(0.0), true, 0),
            (ROW, Some(5.001), false, 5000),
            (ROW, Some(0.0009), true, 0),
            (ROW, None, true, MISSING_NODE_MS),
            (ROW, None, false, 0),
        ] {
            assert_eq!(
                get_node_length_by_id(row, own, named),
                ms,
                "row {row} own {own:?} named {named}"
            );
        }
    }

    /// `CCCreature::AnimationLength` 0x00694E50: a creature with no animation object (+0x154 null, the JZ at
    /// 0x00694E58) is 0 for any row: one with a clip of its own, a named row with no node (not `MISSING_NODE_MS`) and
    /// row 0 alike. With an animation object it is `GetNodeLengthById` (the jump at 0x00694E5A).
    #[test]
    fn animation_length_0x00694e50_is_0_without_an_animation_object() {
        for (row, own, named) in [
            (ROW, Some(CLIP_SECONDS), true),
            (ROW, None, true),
            (ROW, None, false),
            (NO_ROW, None, false),
        ] {
            assert_eq!(animation_length(false, row, own, named), 0);
            assert_eq!(
                animation_length(true, row, own, named),
                get_node_length_by_id(row, own, named)
            );
        }
        // With an animation object: an own node is its whole milliseconds, its AnimName not asked
        // (`AnimClip::GetLengthMs` 0x00A38ED0); a missing node is `MISSING_NODE_MS` where the row is named
        // (`GetNodeLengthByName` 0x00A5EE50, past 0x00A5F7FB), else 0; row 0 is 0 (0x00A5F7AD), whatever its node or
        // name.
        for (row, own, named, ms) in [
            (ROW, Some(CLIP_SECONDS), true, CLIP_MS),
            (ROW, Some(CLIP_SECONDS), false, CLIP_MS),
            (ROW, Some(0.0), true, 0),
            (ROW, None, true, crate::game::cast::MISSING_NODE_MS),
            (ROW, None, false, 0),
            (NO_ROW, Some(CLIP_SECONDS), true, 0),
            (NO_ROW, None, true, 0),
        ] {
            assert_eq!(
                animation_length(true, row, own, named),
                ms,
                "row {row} own {own:?} named {named}"
            );
        }
    }

    /// The conjure of `Commands::UseAbilityStart` (0x00743F50) over `AnimationLength` (0x00694E50, called at 0x007445F8
    /// and 0x0074460B): a creature with no model measures its start and loop clips at 0, so its conjure with loops and
    /// no command time is 0 s (each clip 0, by 0x00694E5F) and with a command time only that time; a conjure clip named
    /// but missing from the trees counts −1000 ms; a clip of its own counts its length.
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

    /// The rows of the step-length tests: 10 runs on into 11 and then the loop 12; 20 is the deathblow attack row, 21
    /// the killer's death row.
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

    /// 0x006957B8 to 0x006957D0: a looping row is its own length; its events are not asked, its TransitionTo not
    /// followed.
    #[test]
    fn animation_step_length_0x006957a0_a_looping_row_is_its_own_length() {
        assert_eq!(animation_step_length(&step_rows(&never_asked), 12), 4000);
    }

    /// 0x006957EC, 0x00695836 to 0x00695864: event 0x1F adds the deathblow attack row's length, also where 0x20 is
    /// there too; 0x006957FA, 0x0069586F to 0x00695891: no event 0x1F but event 0x20 adds the killer's death row's
    /// length; 0x0069584F, 0x00695888: with no creature to ask, an event row is its own length alone, TransitionTo not
    /// followed.
    #[test]
    fn animation_step_length_0x006957a0_events_0x1f_and_0x20_add_the_killers_rows() {
        let e1f = |r: i32, id: i32| (r == 10 && id == 0x1f).then_some(400);
        let e20 = |r: i32, id: i32| (r == 10 && id == 0x20).then_some(400);
        let both = |r: i32, id: i32| (r == 10 && (id == 0x1f || id == 0x20)).then_some(400);
        for (event, added) in [
            (&e1f as &dyn Fn(i32, i32) -> Option<i32>, 500),
            (&e20, 800),
            (&both, 500),
        ] {
            assert_eq!(animation_step_length(&step_rows(event), 10), 1000 + added);
            let alone = StepRows {
                killer: None,
                ..step_rows(event)
            };
            assert_eq!(animation_step_length(&alone, 10), 1000);
        }
    }

    /// 0x006957DE and 0x006957FA to 0x0069582B: a row with neither event, or with no node (its events then not asked),
    /// sums its length and its TransitionTo's on to the first looping row, whose own length is not added.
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

    /// The rows of the state-loop tests: 10 to 13 are of state 4, 20 of state 5, 30 and 31 of none (0), -1 of a row
    /// with no State; 12 loops, and each row's TransitionTo is the next row.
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

    /// `CCCreature::SkipToStateLoop` (0x00696060): an effect row of another state than the current row's is returned as
    /// it is (0x00696080); two rows of state 0 are not skipped, a shared state of -1 is non-zero and is (0x00696084);
    /// an effect row that loops is returned as it is, whatever its TransitionTo (0x00696089 to 0x00696090); a one-shot
    /// of the current row's state goes on to the first looping row along TransitionTo, whichever row of the state is
    /// current (0x00696094 to 0x006960A9), and a chain that never loops ends at the row reached by the fifth step
    /// (0x006960AB to 0x006960B1).
    #[test]
    fn skip_to_state_loop_0x00696060() {
        for (current, effect, to) in [
            (10, 20, 20),
            (20, 10, 10),
            (30, 10, 10),
            (30, 31, 31),
            (41, 40, 42),
            (10, 12, 12),
            (10, 10, 12),
            (13, 11, 12),
        ] {
            assert_eq!(
                skip_to_state_loop(&skip_rows(), current, effect),
                to,
                "{current} {effect}"
            );
        }
        // A loop one step past the fifth is not reached; one at the fourth step is.
        let rows = StateRows {
            state: &|_| 4,
            loops: &|r| r == 106 || r == 204,
            transition_to: &skip_next,
        };
        assert_eq!(skip_to_state_loop(&rows, 100, 100), 105);
        assert_eq!(skip_to_state_loop(&rows, 200, 200), 204);
    }

    /// `ChooseAmbientIdle`'s walk (0x006A2750): a looping row is itself, else the first loop along TransitionTo, five
    /// steps at most.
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

    /// `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780): the list is walked from index 0 (0x00A387FE), an event
    /// of another id passed over, its time unread (0x00A38802), and the first event of the id answers its seconds times
    /// 1000.0, the fraction cut off (0x00A38848, 0x00A3884E), an event at time 0 answering 0 (0x00A3881D); no list, an
    /// empty one, or no event of the id answers -1, none (0x00A3879A, 0x00A387A5, 0x00A38813).
    #[test]
    fn event_time_ms_0x00a38780() {
        for (events, id, ms) in [
            (vec![(7, 1.5)], 7, Some(1500)),
            (vec![(7, 0.2349)], 7, Some(234)),
            (vec![(7, 2.0009)], 7, Some(2000)),
            (vec![(3, 0.5), (3, 0.25)], 3, Some(500)),
            (vec![(3, 0.9), (4, 0.1), (3, 0.05)], 3, Some(900)),
            (vec![(1, 0.1), (2, 0.2), (9, 0.75)], 9, Some(750)),
            (vec![(9, 0.75), (1, 0.1)], 1, Some(100)),
            (vec![(5, 0.0)], 5, Some(0)),
            (vec![(5, 0.0004)], 5, Some(0)),
            (Vec::new(), 5, None),
            (vec![(4, 1.0), (6, 2.0)], 5, None),
        ] {
            assert_eq!(event_time_ms(events.clone(), id), ms, "{events:?} {id}");
        }
    }
}

/// Contracts of what a creature's animation reads of its killer and its state rows, through core's public API (the
/// exe's address in each name): `AnimationStepLength` 0x006957A0, `GetDeathblowAttackAnimationId` 0x006A9140 and
/// `SkipToStateLoop` 0x00696060.
#[cfg(test)]
mod animation_tests {
    use crate::animation::{
        StepRows, animation_step_length, event_time_ms, get_deathblow_attack_animation_id, get_killer_death_animation,
    };
    use crate::game::combat::combat_data::WeaponSet;
    use crate::game::effects::EffectData;
    use crate::game::effects::death::killer_rows;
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
            .set_weapon_set(WeaponSet::of_id(victim_record));
        w.creature_data_mut(killer)
            .combat
            .set_weapon_set(WeaponSet::of_id(killer_record));
        *w.effects_mut(victim).unwrap() = vec![EffectData {
            kind: 7,
            creator: killer,
            ..EffectData::default()
        }]
        .into();
        (victim, killer)
    }

    /// 0x006957EC and 0x006957FA (`AnimationStepLength`): a row whose clip has event 0x1F is its own length and the
    /// length of the deathblow attack row of its creature's weapon set (0x150 one weapon, 0x151 two-handed, 0x152
    /// dual); event 0x20 its own and the death row of its killer's (0x16C, 0x16D, 0x16E); neither, the sum along
    /// TransitionTo. 0x006957AC is the base missing (the host's: no step), 0x006957C5 a looping row's own length,
    /// 0x006957DE no node: the sum, 0x00695826 and 0x0069582B the sum's end.
    #[test]
    fn animation_step_length_adds_the_deathblow_rows_of_the_event_branch() {
        let (mut w, area) = world();
        let (victim, _) = victim_and_killer(&mut w, area, 3, 2);
        let rows = killer_rows(&w, victim);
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
        assert_eq!(killer_rows(&w, victim), Some((0x150, 0x16C)));
        w.creature_data_mut(killer).combat.set_weapon_set(WeaponSet::of_id(-1));
        assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
        // 0x006BF931: no invalid-word filter, so an invalid death effect's creator still gives the row.
        w.creature_data_mut(killer).combat.set_weapon_set(WeaponSet::of_id(1));
        for e in w.effects_mut(victim).unwrap().iter_mut() {
            e.invalid = true;
        }
        assert_eq!(killer_rows(&w, victim), Some((0x150, 0x16C)));
        w.effects_mut(victim).unwrap().clear();
        assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        assert_eq!(killer_rows(&w, door), None);
        // GetEventTimeMs 0x00A38780: the first event of the id, in whole milliseconds.
        assert_eq!(event_time_ms([(5, 0.1), (31, 1.2349), (31, 2.0)], 31), Some(1234));
        assert_eq!(event_time_ms([(5, 0.1)], 31), None);
    }

    /// `CCCreature::GetDeathblowAttackAnimationId` (0x006A9140): one weapon, with a shield (id 1) or without (id 0), is
    /// the deathblow attack row 0x150 (0x006A916B and 0x006A9173 to 0x006A9193), two-handed (id 2) 0x151 (0x006A917D),
    /// dual (id 3) 0x152 (0x006A918C); any other record, none (-1) too, 0 (0x006A915A).
    /// `CCCreature::GetKillerDeathAnimation` (0x006BF8A0) gives a killer with those records 0x16C (0x006BF98C to
    /// 0x006BF99A and 0x006BF9BA), 0x16D (0x006BF99C to 0x006BF9A4) and 0x16E (0x006BF9AB to 0x006BF9B3), and with any
    /// other or none 0, not 0x1C past it (0x006BF8D2 and 0x006BF9B1).
    #[test]
    fn get_deathblow_attack_animation_id_0x006a9140_and_get_killer_death_animation_0x006bf8a0() {
        for (id, attack, death) in [
            (0, 0x150, 0x16C),
            (1, 0x150, 0x16C),
            (2, 0x151, 0x16D),
            (3, 0x152, 0x16E),
            (-1, 0, 0),
            (4, 0, 0),
        ] {
            assert_eq!(get_deathblow_attack_animation_id(WeaponSet::of_id(id)), attack, "{id}");
            assert_eq!(get_killer_death_animation(WeaponSet::of_id(id)), death, "{id}");
        }
    }

    /// `AnimationStepLength` (0x006957EC) reads the creature's own record for its deathblow row and its killer's for
    /// the death row: a creature made with no record adds the row 0 as its own deathblow row, and a killer with no
    /// record gives 0 too.
    #[test]
    fn killer_rows_read_the_creatures_own_record_and_its_killers() {
        let (mut w, area) = world();
        let (victim, killer) = victim_and_killer(&mut w, area, 2, 3);
        assert_eq!(killer_rows(&w, victim), Some((0x151, 0x16E)));
        assert_eq!(killer_rows(&w, killer).map(|r| r.0), Some(0x152));
        w.creature_data_mut(victim).combat.set_weapon_set(WeaponSet::None);
        assert_eq!(killer_rows(&w, victim), Some((0, 0x16E)));
        w.creature_data_mut(killer).combat.set_weapon_set(WeaponSet::None);
        assert_eq!(killer_rows(&w, victim), Some((0, 0)));
    }

    /// 0x006BF900 to 0x006BF965: the killer is the creator of the first death effect (type 7) the creature holds. An
    /// effect of another type ahead of it is passed over (the TypeIs(7) matcher), and the record is the first collected
    /// one's creator (`*local_78`, 0x006BF963), so a later death effect's creator gives nothing.
    #[test]
    fn get_killer_death_animation_reads_the_first_death_effects_creator() {
        let (mut w, area) = world();
        let (victim, killer) = victim_and_killer(&mut w, area, 0, 3);
        let other = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.creature_data_mut(other).combat.set_weapon_set(WeaponSet::of_id(2));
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
        assert_eq!(killer_rows(&w, victim).map(|r| r.1), Some(0x16E));
        assert_eq!(killer_rows(&w, killer).map(|r| r.0), Some(0x152));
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
        assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
        // Only effects of other types: none is a death effect.
        *w.effects_mut(victim).unwrap() = vec![EffectData {
            kind: 8,
            creator: killer,
            ..EffectData::default()
        }]
        .into();
        assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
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
}
