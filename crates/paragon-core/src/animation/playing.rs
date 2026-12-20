//! What a body is playing: the three animation rows the rest of the game reads off a creature's animation.
//!
//! The game does not ask a creature's pose what it is doing; it asks three numbers its animation keeps: the row it is
//! playing now (an attack, a gesture, the pause, a death), the row it played before, and the row it will play when
//! the one now ends. A command waits on the first, the idle twitch tests it for the pause, a clip's end compares its
//! own row with it, and the end plays the third.
//!
//! What this holds: [`PlayingRows`], one per body, a component of the entity of the object the body draws, written by
//! every play and read by everyone: the rules read it off the object ([`World::playing`]) as the exe reads the base the
//! object holds, and the body's clip set records each play in it. With the rows it holds the base's other record a play
//! reads, its trees' list (+0x64, [`PlayingRows::trees`]): the set the exe's functions compose (`BuildModel`
//! 0x006BDC70, `ApplyAnimationTree` 0x006B5B30, `SetCombatTrees` 0x006A7F30, `UpdateWeaponTrees` 0x006A56B0), in which
//! `IsAnimationLooping` (0x00A5E940) finds a row's node.
//!
//! What happens, in order, at each play of a row (`AnimBase::SetCurrentAnimation` 0x00A5FCC0):
//! 1. A looping row becomes its own next row (`IsAnimationLooping` 0x00A5E940, then the store).
//! 2. The row playing becomes the previous one (+0x144), the row asked the current one (+0x13C).
//! 3. A row that plays once and names a `TransitionTo` makes that the next row (`SetNextAnimationIfNotLooping`
//!    0x00A5F480); one that names none leaves the next row as it was.
//!
//! The record is made whether or not the body then starts the clip again: a looping clip asked for again goes on as it
//! was (`PlayCurrentAnimation` 0x00A5F9C0 returns at 0x00A5FA21), but it is still the row played, and the previous row
//! is now that row too. Which clip the body starts, and how its weight moves, is the host's (crates/paragon's
//! creature/clipset.rs); the rows are the game's.

use crate::animation::body_animation_loops;
use crate::animation::trees::TreeSet;
use crate::game::performing::row_transition;
use crate::world::World;
use crate::world::game::Data;

/// Row 0 of the Animations table: the movement tree, which a body plays while its movement controller runs the walk
/// and run loops; a body's current and previous rows before its first play (`AnimBase::AnimBase` 0x00A60B50 stores 0
/// at 0x00A60C66 and 0x00A60C76).
pub const MOVEMENT_TREE: i32 = 0;

/// Row 1, the pause: the next row a body has before its first play (the 1 stored at +0x140 by `AnimBase::AnimBase`
/// 0x00A60B50), and the row a body at rest plays.
pub const PAUSE: i32 = 1;

/// Row 904 (`wicrouch_activate`, `Crouch Activate`) in `anim_base.gda`: the one-shot crouch interaction played by
/// trap disarm (`placeable_core.ncs`), trap placement (`abi_base.gda`), and low placeables (`bhn000ip_door_pantry`,
/// `cli220ip_ballista_top`, `ran950_placeable_axe`).
///
/// Intentional improvement over vanilla DAO: `anim_base.gda` chains `904 -> 907 (wicrouch_loop, looping) -> 906
/// (wicrouch_exit) -> 1 (pause)`, while `placeable_core.ncs` calls `CommandPlayAnimation(904, 0, FALSE, TRUE)`
/// without `bPlayNext` or a follow-up exit, leaving the character crouched indefinitely until movement input. When
/// played from a non-crouching state (`previous != 907`), skip the crouch loop and hand straight on to its exit
/// (`906 -> 1`), while preserving `907` if the creature was already crouching and leaving `*_enter` rows (`905`,
/// `910`, etc.) untouched for ambient NPCs.
const CROUCH_ACTIVATE: i32 = 904;

/// The rows a body is playing, has played and will play next, and the trees it finds their clips in: on the entity of
/// the object whose body plays them, there while the object has a body (the host puts it there with the body and takes
/// it with it).
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct PlayingRows {
    /// The row playing now (+0x13C, `CCObject::GetPlayingAnimation` 0x006956B0).
    current: i32,
    /// The row played before it (+0x144).
    previous: i32,
    /// The row a finished one-shot hands to (+0x140, `CCObject::GetNextAnimation` 0x00695700).
    next: i32,
    /// How many plays have been recorded: Paragon's own count, by which a reader tells a new play of the same row
    /// (the body tilt marks a play by it).
    plays: u32,
    /// ExecuteEffect deliberately kept this body's current pose instead of playing a death row.
    pub(crate) held_for_death: bool,
    /// The base's trees, in their order (`AnimBase` +0x64): what the body's clips are found in, and what
    /// `IsAnimationLooping` (0x00A5E940) asks of a row before the table.
    trees: TreeSet,
    /// The arrangement of the trees the current row was played in ([`TreeSet::stamp`]), standing for its root tree
    /// (+0x150, `FindTreeNameForClip` 0x00A5E730 at the play).
    root: u64,
    /// Whether the combat trees and combat movement flag are active (`CCCreature` +0xB29 / `MovementController` +0xF9,
    /// `SetCombatTrees` 0x006A7F30).
    combat_trees: bool,
    /// The `apr_base` appearance row this body was built for (used as fallback when `ModelState::appearance == 0`).
    appearance: i32,
}

impl Default for PlayingRows {
    fn default() -> Self {
        Self {
            current: MOVEMENT_TREE,
            previous: MOVEMENT_TREE,
            next: PAUSE,
            plays: 0,
            held_for_death: false,
            trees: TreeSet::default(),
            root: 0,
            combat_trees: false,
            appearance: 0,
        }
    }
}

impl PlayingRows {
    /// The row playing now.
    pub fn current(&self) -> i32 {
        self.current
    }

    /// The row played before the current one.
    pub fn previous(&self) -> i32 {
        self.previous
    }

    /// The row the current one hands to when it is done.
    pub fn next(&self) -> i32 {
        self.next
    }

    /// The plays recorded so far.
    pub fn plays(&self) -> u32 {
        self.plays
    }

    /// The body's trees, in their order.
    pub fn trees(&self) -> &TreeSet {
        &self.trees
    }

    /// The body's trees to change, as the exe's functions change the base's list.
    pub fn trees_mut(&mut self) -> &mut TreeSet {
        &mut self.trees
    }

    /// Whether the combat trees and combat movement flag are active (`SetCombatTrees` 0x006A7F30).
    pub fn combat_trees(&self) -> bool {
        self.combat_trees
    }

    /// Sets the combat trees flag (`SetCombatTrees` 0x006A7F30).
    pub fn set_combat_trees_flag(&mut self, on: bool) {
        self.combat_trees = on;
    }

    /// The `apr_base` appearance row this body was built for (0 if unset).
    pub fn appearance(&self) -> i32 {
        self.appearance
    }

    /// Records the `apr_base` appearance row this body was built for.
    pub fn set_appearance(&mut self, appearance: i32) {
        self.appearance = appearance;
    }

    /// What is left in the rows' place while the host holds them out of the world for a call over it: a body's first
    /// rows with its trees, so that the rules' loop answers for the object ([`body_animation_loops`]) stay its own.
    pub fn held_out(&self) -> Self {
        Self {
            trees: self.trees.clone(),
            combat_trees: self.combat_trees,
            appearance: self.appearance,
            ..Self::default()
        }
    }

    /// A play of `row` recorded (`AnimBase::SetCurrentAnimation` 0x00A5FCC0), the next row worked out from the
    /// Animations table in `data` and the body's trees (`IsAnimationLooping` 0x00A5E940 asks them before the table:
    /// [`body_animation_loops`]); with no table (a body made without the install) the next row stays as it was.
    /// Whether the row's clip is started again (`AnimBase::PlayCurrentAnimation` 0x00A5F9C0): always, but for a looping
    /// row that was already the current one in the same root tree (the return at 0x00A5FA21), which goes on as it was;
    /// a row with no table to read is taken as a one-shot.
    ///
    /// Not ported: the root tree's own name (+0x150, compared without case at 0x00A5F9F6). It is taken as the same
    /// where the trees' arrangement is ([`TreeSet::stamp`]), so a looping row played again after a change of the trees
    /// that leaves the row in the same tree is started again here.
    pub fn play(&mut self, row: i32, data: Option<&dyn Data>) -> bool {
        let loops = data.map(|data| body_animation_loops(data, Some(&self.trees), row));
        self.record(row, data, loops)
    }

    /// `AnimBase::PlayCurrentAnimation` (0x00A5F9C0) as the rows answer it, after the play is recorded (`loops`
    /// whether the row loops where there is a table to read): whether its clip starts again, which is all but a looping
    /// row already current in the same root tree (the return at 0x00A5FA21). The clip's start and the weights' blend are
    /// the host's (the engine's clip set carries it out), the root motion's start
    /// core's play ([`crate::animation::play::play`]).
    fn record(&mut self, row: i32, data: Option<&dyn Data>, loops: Option<bool>) -> bool {
        self.previous = self.current;
        self.current = row;
        self.plays = self.plays.wrapping_add(1);
        if let (Some(data), Some(loops)) = (data, loops) {
            self.next = next_after(self.next, self.previous, row, loops, data);
        }
        let root = std::mem::replace(&mut self.root, self.trees.stamp());
        !(loops == Some(true) && self.previous == row && root == self.root)
    }

    /// `AnimBase::ReapplyCurrentAnimation` (0x00A5FDA0): passing through row zero makes even a
    /// looping clip start again on the model just released by a scene.
    pub fn reapply(&mut self, current: i32, data: Option<&dyn Data>) {
        self.play(MOVEMENT_TREE, data);
        self.play(current, data);
    }

    /// The next row set outright, as the movement controller sets the pause when it comes to rest
    /// (`MovementAnimController::EnterIdle` 0x00A6ABF0 stores 1 at +0x140, 0x00A6ACA8).
    pub fn set_next(&mut self, row: i32) {
        self.next = row;
    }

    /// The row a body's object was saved looping (SavegameObjectLoopingAnimation, 0x3F80), as the object's restore from
    /// a save gives it back (`CCObject::LoadFromStruct` 0x00698ED0, where the struct has the field and the object an
    /// animation base): made the next row first (the store at +0x140, 0x00698FDC), then played (`SetCurrentAnimation`
    /// 0x00A5FCC0, the call at 0x00699045, at [`LOAD_BLEND`]). A looping row is its own next; a one-shot hands to its
    /// `TransitionTo`, or, naming none, to itself, where a plain play would leave the next row it had.
    ///
    /// Whether it loops is the table's alone: the object is restored before its model is built (`CCCreature::Load`
    /// 0x006ABDC0 holds the build off around its `LoadFromStruct`: +0x7B4 cleared at 0x006ABE2B, given back at
    /// 0x006AC03B), and a base with no model loaded answers `IsAnimationLooping` (0x00A5E940) by the `Type` bit
    /// (0x00A5E947).
    pub fn load_saved(&mut self, row: i32, data: Option<&dyn Data>) -> bool {
        self.set_next(row);
        let loops = data.map(|data| body_animation_loops(data, None, row));
        self.record(row, data, loops)
    }
}

/// Part of `CCCreature::BuildModel` (0x006BDC70): where the equipment change did not preserve the
/// clip, the new model plays the next row. In either case reapply the top effect, if any.
pub fn model_rebuilt(game: &mut crate::game::Game<'_>, object: u32, preserve: bool) {
    if !preserve && let Some(rows) = game.world.playing_rows(object) {
        let next = rows.next();
        super::play::played(
            game.world,
            game.tables,
            object,
            next,
            1.0,
            super::play::BLEND_AT_ONCE,
            true,
        );
    }
    if let Some(row) = crate::game::effects::animation::replay_effect_animation(game.world, game.tables, object, false)
    {
        super::play::played(
            game.world,
            game.tables,
            object,
            row,
            1.0,
            super::play::BLEND_AT_ONCE,
            true,
        );
    }
}

impl World {
    /// The rows of the body of the object of id `id`, none where the object has no body.
    pub fn playing_rows(&self, id: u32) -> Option<&PlayingRows> {
        self.ecs().get::<PlayingRows>(self.entity_of(id)?)
    }

    /// The object's playing animation row (`CCObject::GetPlayingAnimation` 0x006956B0, the recorded +0x13C at
    /// 0x006956B8), if it has a body.
    pub fn playing(&self, id: u32) -> Option<i32> {
        self.playing_rows(id).map(PlayingRows::current)
    }
}

/// The blend a restored object's saved looping row is played at (`CCObject::LoadFromStruct` 0x00698ED0): the float 2.5
/// at 0x00B03B08, pushed at 0x0069902F, a rate in weight a second (0.4 s).
pub const LOAD_BLEND: f32 = 2.5;

/// The next rows of creatures whose bodies are not drawn, by object. In the exe the animation base, and its next row
/// (+0x140), lives with the creature whether or not it is drawn: `CCCreature::ReadFields` (0x006C06F0) makes it as the
/// template is read (`CCObject::CreateAnimBase` 0x00694DB0), so a save's load reaches every creature with one
/// (`CCObject::LoadFromStruct` 0x00698ED0, after the template in `CCCreature::Load` 0x006ABDC0: an area's creature, the
/// hero through `CCPlayer::CreateHero` 0x0069D910, a pool member through `CCParty::Load` 0x00637D50), and every save
/// writes it (`CCObject::SaveToStruct` 0x00697EE0). Paragon's body is its drawing's, so the row is kept here while a
/// creature has none: given back by a save to a creature drawn later or never (a pool member out of the party, an area
/// of the list in memory not shown), or kept from a drawing let go while its creature stays (an area left within the
/// list in memory), until a drawing takes it up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptRows(std::collections::HashMap<u32, i32>);

impl KeptRows {
    /// The next row of a creature without a drawn body kept, over any kept before.
    pub fn keep(&mut self, object: u32, row: i32) {
        self.0.insert(object, row);
    }

    /// The row a creature drawn now takes up, no longer kept here.
    pub fn take(&mut self, object: u32) -> Option<i32> {
        self.0.remove(&object)
    }

    /// A creature let go (its area dropped): nothing kept for it.
    pub fn forget(&mut self, object: u32) {
        self.0.remove(&object);
    }

    /// Whether no row is kept.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The row a creature is saved looping (SavegameObjectLoopingAnimation, written by `CCObject::SaveToStruct`
    /// 0x00697EE0 from the base's +0x140, 0x00697FB2 to 0x00697FF2): its drawn body's next row (`drawn_next`), else the
    /// row kept for it, else the pause, the next row a base has before any play (`AnimBase::AnimBase` 0x00A60B50).
    pub fn saved(&self, object: u32, drawn_next: Option<i32>) -> i32 {
        drawn_next.or_else(|| self.0.get(&object).copied()).unwrap_or(PAUSE)
    }
}

/// The next row after a play of `row`, which `loops` or not: a looping row is its own next; a one-shot's is its
/// `TransitionTo` where that is not 0, its low word (`MOVZX EAX, AX` at 0x00A5F49F); a one-shot without one leaves
/// `next` as it was. For [`CROUCH_ACTIVATE`] played from outside its crouch loop (`previous != to`), skip the
/// looping crouch hold and hand straight on to its exit row (`TransitionTo(to)`) so trap disarm/placement stands
/// back up into idle instead of staying crouched forever.
fn next_after(next: i32, previous: i32, row: i32, loops: bool, data: &dyn Data) -> i32 {
    if loops {
        return row;
    }
    match row_transition(data, row) {
        0 => next,
        to => {
            let to = i32::from(to as u16);
            // INTENTIONAL IMPROVEMENT OVER VANILLA (documented in docs/DIFFERENCES.md — do not revert for vanilla
            // parity): `placeable_core.ncs` (trap disarm) and trap-placing abilities play `904` (`wicrouch_activate`)
            // from standing without queueing `906` (`wicrouch_exit`) or `1` (`pause`). Vanilla `anim_base.gda` chains
            // `904 -> 907 (wicrouch_loop)`, leaving the creature stuck crouched indefinitely until further movement
            // input. When `904` starts from outside `907`, skip `907` straight to `906` (`wicrouch_exit -> pause`);
            // ambient/already-crouched `907 -> 904` and explicit `905` (`wicrouch_enter -> 907`) stay untouched.
            if row == CROUCH_ACTIVATE && previous != to {
                let exit = row_transition(data, to);
                if exit != 0 {
                    return i32::from(exit as u16);
                }
            }
            to
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A looping row, a one-shot that hands to it, a one-shot that hands to nothing, and one whose `TransitionTo` names
    /// the loop above the low word.
    const LOOP: i32 = 10;
    const ENTER: i32 = 11;
    const GESTURE: i32 = 12;
    const WIDE: i32 = 13;
    const ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (crate::tables::anim_base::ID, "Type", LOOP, 1),
            (crate::tables::anim_base::ID, "TransitionTo", ENTER, LOOP),
            (crate::tables::anim_base::ID, "TransitionTo", WIDE, 0x1_0000 + LOOP),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// Each play makes the row current and the one before it previous; the next row follows the table: a loop is its
    /// own, a one-shot its `TransitionTo`, a one-shot without one keeps what was there, a wide `TransitionTo` its low
    /// word.
    #[test]
    fn a_play_records_the_row_and_works_out_the_next() {
        let mut rows = PlayingRows::default();
        for (row, current, previous, next) in [
            (LOOP, LOOP, 0, LOOP),
            (LOOP, LOOP, LOOP, LOOP),
            (GESTURE, GESTURE, LOOP, LOOP),
            (ENTER, ENTER, GESTURE, LOOP),
            (WIDE, WIDE, ENTER, LOOP),
        ] {
            // Both transitions must replace a different next row (0x00A5F480).
            if matches!(row, ENTER | WIDE) {
                rows.set_next(GESTURE);
            }
            rows.play(row, Some(&ROWS));
            assert_eq!(
                (rows.current(), rows.previous(), rows.next()),
                (current, previous, next),
                "row {row}"
            );
        }
        assert_eq!(rows.plays(), 5);
    }

    /// A body whose object is restored from a save plays the row it was saved looping and hands on to it
    /// (`CCObject::LoadFromStruct` 0x00698ED0, #566): a creature saved sitting plays its sitting loop, its own next; a
    /// one-shot saved there hands to its `TransitionTo`, or, naming none, to itself.
    #[test]
    fn load_from_struct_0x00698ed0_plays_the_row_saved_looping_and_hands_on_to_it() {
        for (row, next) in [(LOOP, LOOP), (ENTER, LOOP), (GESTURE, GESTURE)] {
            let mut rows = PlayingRows::default();
            rows.load_saved(row, Some(&ROWS));
            assert_eq!(
                (rows.current(), rows.previous(), rows.next()),
                (row, MOVEMENT_TREE, next),
                "row {row}"
            );
        }
    }

    /// A creature is saved with the next row of its animation base (`CCObject::SaveToStruct` 0x00697EE0, 0x00697FB2,
    /// #571): its drawn body's where it is drawn; where it is not, the row its load gave back or its drawing left,
    /// until a drawing takes that row up; with neither, the pause a base starts with (0x00A60B50).
    #[test]
    fn save_to_struct_0x00697ee0_writes_the_next_row_drawn_or_kept() {
        const SITTING: u32 = 7;
        const STANDING: u32 = 8;
        let mut kept = KeptRows::default();
        kept.keep(SITTING, LOOP);
        assert_eq!(kept.saved(SITTING, None), LOOP, "not drawn: the row kept");
        assert_eq!(kept.saved(SITTING, Some(GESTURE)), GESTURE, "drawn: its body's");
        assert_eq!(kept.saved(STANDING, None), PAUSE, "neither: the base's own");
        assert_eq!(kept.take(SITTING), Some(LOOP));
        assert_eq!(kept.saved(SITTING, None), PAUSE, "taken up by a drawing");
        assert!(kept.is_empty());
    }

    /// A creature's playing animation (`CCObject::GetPlayingAnimation` 0x006956B0) shall be the current row its body
    /// recorded last, read off the creature's object; a creature with no body shall have none.
    #[test]
    fn get_playing_animation_0x006956b0_is_the_bodys_last_play_and_none_without_a_body() {
        let mut w = World::default();
        let area = w.module();
        let drawn = w.add(
            crate::world::state::object::ObjectType::Creature,
            "drawn",
            "",
            area,
            crate::math::Vec3::ZERO,
        );
        let undrawn = w.add(
            crate::world::state::object::ObjectType::Creature,
            "undrawn",
            "",
            area,
            crate::math::Vec3::ZERO,
        );
        let mut rows = PlayingRows::default();
        rows.play(GESTURE, Some(&ROWS));
        let entity = w.entity_of(drawn).expect("the creature's entity");
        w.ecs_mut().entity_mut(entity).insert(rows);
        assert_eq!(w.playing(drawn), Some(GESTURE));
        w.part_mut::<PlayingRows>(drawn).unwrap().play(ENTER, Some(&ROWS));
        assert_eq!(w.playing(drawn), Some(ENTER));
        assert_eq!(w.playing(undrawn), None);
    }

    /// Whether a played row loops is the body's (`SetCurrentAnimation` 0x00A5FCC0 and `SetNextAnimationIfNotLooping`
    /// 0x00A5F480 ask `AnimBase::IsAnimationLooping` 0x00A5E940): the clip's node in its trees before the table. A row
    /// of Type 5 (a loop by the table) whose node in the body's trees plays once hands to its TransitionTo; in a
    /// restore from a save (the model not yet built), the table makes it its own next.
    #[test]
    fn set_current_animation_0x00a5fcc0_asks_the_bodys_trees_before_the_table() {
        /// Fixture: a row of Type 5 (bit 0, a loop, and bit 2), the row it hands to, and the tree whose node of it
        /// plays once.
        const COMM: i32 = 20;
        const COMM_TYPE: i32 = 5;
        const AFTER: i32 = 21;
        const ONCE_TREE: &str = "once";
        struct OnceNode;
        impl Data for OnceNode {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                match (table, column, row) {
                    (crate::tables::anim_base::ID, "Type", COMM) => Some(COMM_TYPE),
                    (crate::tables::anim_base::ID, "TransitionTo", COMM) => Some(AFTER),
                    _ => None,
                }
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == crate::tables::anim_base::ID && column == "AnimName" && row == COMM).then(|| "comm_v1".into())
            }
            fn clip_loops(&self, trees: &TreeSet, _: i32) -> crate::animation::ClipNodeLoops {
                trees.index_of(ONCE_TREE).is_some().then_some(Some(false))
            }
        }
        let mut rows = PlayingRows::default();
        rows.trees_mut().add(ONCE_TREE);
        rows.play(COMM, Some(&OnceNode));
        assert_eq!(rows.next(), AFTER, "the node plays once");
        let mut rows = PlayingRows::default();
        rows.play(COMM, Some(&OnceNode));
        assert_eq!(rows.next(), COMM, "no trees: the table's loop");
        let mut rows = PlayingRows::default();
        rows.trees_mut().add(ONCE_TREE);
        rows.load_saved(COMM, Some(&OnceNode));
        assert_eq!(rows.next(), COMM, "restored before its model: the table's loop");
    }

    /// The rules ask whether a row of an object loops of its body's trees (`CCObject::IsAnimationLooping` 0x00695390
    /// over `AnimBase::IsAnimationLooping` 0x00A5E940): a creature whose body's set has a tree whose node of the row
    /// plays once does not loop it; the rows the host holds out of the world for a call leave the trees in their place
    /// ([`PlayingRows::held_out`]), so the answer is the same; a creature with no body (no model loaded) has the
    /// table's.
    #[test]
    fn is_animation_looping_0x00695390_asks_the_bodys_trees_and_the_held_out_rows_keep_them() {
        use crate::game::effects::animation::object_animation_loops;
        /// Fixture: a row the table loops, and the tree whose node of it plays once.
        const ROW: i32 = 30;
        const ONCE_TREE: &str = "once";
        struct Trees;
        impl Data for Trees {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == crate::tables::anim_base::ID && column == "Type" && row == ROW).then_some(1)
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == crate::tables::anim_base::ID && column == "AnimName" && row == ROW).then(|| "row".into())
            }
            fn clip_loops(&self, trees: &TreeSet, _: i32) -> crate::animation::ClipNodeLoops {
                trees.names().next()?;
                Some(trees.index_of(ONCE_TREE).map(|_| false))
            }
        }
        let mut w = World::default();
        let area = w.module();
        let c = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "",
            area,
            crate::math::Vec3::ZERO,
        );
        assert!(object_animation_loops(&w, &Trees, c, ROW), "no body: the table's loop");
        let mut rows = PlayingRows::default();
        rows.trees_mut().add(ONCE_TREE);
        let entity = w.entity_of(c).expect("the creature's entity");
        w.ecs_mut().entity_mut(entity).insert(rows.held_out());
        assert!(
            !object_animation_loops(&w, &Trees, c, ROW),
            "held out: the body's trees still answer"
        );
        w.ecs_mut().entity_mut(entity).insert(rows);
        assert!(
            !object_animation_loops(&w, &Trees, c, ROW),
            "the body's node plays once"
        );
    }

    /// Trap disarm / placement plays `904` (`wicrouch_activate`) from standing (`PAUSE` or `MOVEMENT_TREE`).
    /// Instead of handing on to `907` (`wicrouch_loop`, leaving the character crouched until movement input),
    /// it must skip the crouch loop and transition through `906` (`wicrouch_exit`) back to `PAUSE` (1).
    /// Playing `904` while already crouching in `907` keeps `907`, and `905` (`wicrouch_enter`) still enters `907`.
    #[test]
    fn crouch_activate_from_standing_exits_to_idle_while_crouch_enter_and_crouched_activate_keep_loop() {
        const CROUCH_ENTER: i32 = 905;
        const CROUCH_EXIT: i32 = 906;
        const CROUCH_LOOP: i32 = 907;
        const CROUCH_ROWS: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[
                (crate::tables::anim_base::ID, "Type", PAUSE, 1),
                (crate::tables::anim_base::ID, "TransitionTo", PAUSE, PAUSE),
                (crate::tables::anim_base::ID, "Type", CROUCH_ACTIVATE, 4),
                (
                    crate::tables::anim_base::ID,
                    "TransitionTo",
                    CROUCH_ACTIVATE,
                    CROUCH_LOOP,
                ),
                (crate::tables::anim_base::ID, "Type", CROUCH_ENTER, 4),
                (crate::tables::anim_base::ID, "TransitionTo", CROUCH_ENTER, CROUCH_LOOP),
                (crate::tables::anim_base::ID, "Type", CROUCH_EXIT, 4),
                (crate::tables::anim_base::ID, "TransitionTo", CROUCH_EXIT, PAUSE),
                (crate::tables::anim_base::ID, "Type", CROUCH_LOOP, 5),
                (crate::tables::anim_base::ID, "TransitionTo", CROUCH_LOOP, CROUCH_EXIT),
            ],
            ..crate::test_support::Tables::NONE
        };

        // Standing idle -> 904 -> clip_done plays 906 -> clip_done plays 1 (PAUSE).
        let mut rows = PlayingRows::default();
        rows.play(PAUSE, Some(&CROUCH_ROWS));
        rows.play(CROUCH_ACTIVATE, Some(&CROUCH_ROWS));
        assert_eq!(rows.next(), CROUCH_EXIT, "standing -> 904 must hand to crouch exit 906");
        rows.play(rows.next(), Some(&CROUCH_ROWS));
        assert_eq!(rows.current(), CROUCH_EXIT);
        assert_eq!(rows.next(), PAUSE, "crouch exit 906 must hand to pause 1");

        // Fresh/walking (current == 0) -> 904 also stands back up through 906.
        let mut walking = PlayingRows::default();
        walking.play(CROUCH_ACTIVATE, Some(&CROUCH_ROWS));
        assert_eq!(walking.next(), CROUCH_EXIT);

        // Already crouched in 907 -> 904 stays in 907.
        let mut crouched = PlayingRows::default();
        crouched.play(CROUCH_LOOP, Some(&CROUCH_ROWS));
        crouched.play(CROUCH_ACTIVATE, Some(&CROUCH_ROWS));
        assert_eq!(
            crouched.next(),
            CROUCH_LOOP,
            "crouched -> 904 must stay in crouch loop 907"
        );

        // Explicit crouch enter (905) from standing still enters 907 for ambient NPCs.
        let mut npc = PlayingRows::default();
        npc.play(PAUSE, Some(&CROUCH_ROWS));
        npc.play(CROUCH_ENTER, Some(&CROUCH_ROWS));
        assert_eq!(
            npc.next(),
            CROUCH_LOOP,
            "905 crouch enter must still enter crouch loop 907"
        );
    }
}
