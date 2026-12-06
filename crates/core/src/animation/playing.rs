//! What a body is playing: the three animation rows the rest of the game reads off a creature's animation.
//!
//! The game does not ask a creature's pose what it is doing; it asks three numbers its animation keeps: the row it is
//! playing now (an attack, a gesture, the pause, a death), the row it played before, and the row it will play when
//! the one now ends. A command waits on the first, the idle twitch tests it for the pause, a clip's end compares its
//! own row with it, and the end plays the third.
//!
//! What this holds: [`PlayingRows`], one per body, a component of the entity of the object the body draws, written by
//! every play and read by everyone: the rules read it off the object ([`World::playing`]) as the exe reads the base the
//! object holds, and the body's clip set records each play in it.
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

use crate::animation::{BodyModel, body_animation_loops};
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

/// The rows a body is playing, has played and will play next: on the entity of the object whose body plays them, there
/// while the object has a body (the host puts it there with the body and takes it with it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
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
}

impl Default for PlayingRows {
    fn default() -> Self {
        Self {
            current: MOVEMENT_TREE,
            previous: MOVEMENT_TREE,
            next: PAUSE,
            plays: 0,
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

    /// A play of `row` recorded (`AnimBase::SetCurrentAnimation` 0x00A5FCC0), the next row worked out from the
    /// Animations table in `data` and the body's loaded `model` (`IsAnimationLooping` 0x00A5E940 asks its trees before
    /// the table: [`body_animation_loops`]); with no table (a body made without the install) the next row stays as it
    /// was.
    pub fn play(&mut self, row: i32, data: Option<&dyn Data>, model: Option<BodyModel>) {
        self.previous = self.current;
        self.current = row;
        self.plays = self.plays.wrapping_add(1);
        if let Some(data) = data {
            self.next = next_after(self.next, row, body_animation_loops(data, model, row), data);
        }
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
    pub fn load_saved(&mut self, row: i32, data: Option<&dyn Data>) {
        self.set_next(row);
        self.play(row, data, None);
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
/// `next` as it was.
fn next_after(next: i32, row: i32, loops: bool, data: &dyn Data) -> i32 {
    if loops {
        return row;
    }
    match row_transition(data, row) {
        0 => next,
        to => i32::from(to as u16),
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

    /// A body before its first play is in the movement tree, and its next row is the pause (0x00A60B50).
    #[test]
    fn a_new_body_plays_the_movement_tree_and_will_hand_to_the_pause() {
        let rows = PlayingRows::default();
        assert_eq!(
            (rows.current(), rows.previous(), rows.next()),
            (MOVEMENT_TREE, MOVEMENT_TREE, PAUSE)
        );
    }

    /// Each play makes the row current and the one before it previous; the next row follows the table: a loop is its
    /// own, a one-shot its `TransitionTo`, a one-shot without one keeps what was there, a wide `TransitionTo` its low
    /// word.
    #[test]
    fn a_play_records_the_row_and_works_out_the_next() {
        let mut rows = PlayingRows::default();
        for (row, current, previous, next) in [
            (LOOP, LOOP, MOVEMENT_TREE, LOOP),
            (GESTURE, GESTURE, LOOP, LOOP),
            (ENTER, ENTER, GESTURE, LOOP),
            (WIDE, WIDE, ENTER, LOOP),
        ] {
            rows.play(row, Some(&ROWS), None);
            assert_eq!(
                (rows.current(), rows.previous(), rows.next()),
                (current, previous, next),
                "row {row}"
            );
        }
        assert_eq!(rows.plays(), 4);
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
        rows.play(GESTURE, Some(&ROWS), None);
        let entity = w.entity_of(drawn).expect("the creature's entity");
        w.ecs_mut().entity_mut(entity).insert(rows);
        assert_eq!(w.playing(drawn), Some(GESTURE));
        assert_eq!(w.playing_rows(drawn), Some(&rows));
        assert_eq!(w.playing(undrawn), None);
    }

    /// A looping row asked for again is still recorded: the previous row becomes that same row.
    #[test]
    fn a_loop_asked_again_is_its_own_previous() {
        let mut rows = PlayingRows::default();
        rows.play(LOOP, Some(&ROWS), None);
        rows.play(LOOP, Some(&ROWS), None);
        assert_eq!((rows.current(), rows.previous(), rows.plays()), (LOOP, LOOP, 2));
    }

    /// Whether a played row loops is the body's (`SetCurrentAnimation` 0x00A5FCC0 and `SetNextAnimationIfNotLooping`
    /// 0x00A5F480 ask `AnimBase::IsAnimationLooping` 0x00A5E940): with a model, the clip's node in its trees before the
    /// table. A comm_v1 (Type 5, a loop by the table) whose node plays once hands to its TransitionTo; with no model,
    /// and in a restore from a save (the model not yet built), the table makes it its own next.
    #[test]
    fn set_current_animation_0x00a5fcc0_asks_the_bodys_trees_before_the_table() {
        /// Fixture: a comm_v1 row, its Type (bit 0, a loop, and bit 2), the row it hands to, and a model.
        const COMM: i32 = 20;
        const COMM_TYPE: i32 = 5;
        const AFTER: i32 = 21;
        const MODEL: BodyModel = BodyModel {
            appearance: 3,
            gender: 1,
        };
        struct OnceNode;
        impl Data for OnceNode {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                match (table, column, row) {
                    (crate::tables::anim_base::ID, "Type", COMM) => Some(COMM_TYPE),
                    (crate::tables::anim_base::ID, "TransitionTo", COMM) => Some(AFTER),
                    _ => None,
                }
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == crate::tables::anim_base::ID && column == "AnimName" && row == COMM).then(|| "comm_v1".into())
            }
            fn clip_loops(&self, _: i32, _: i32, _: i32) -> crate::animation::ClipNodeLoops {
                Some(Some(false))
            }
        }
        let mut rows = PlayingRows::default();
        rows.play(COMM, Some(&OnceNode), Some(MODEL));
        assert_eq!(rows.next(), AFTER, "the node plays once");
        let mut rows = PlayingRows::default();
        rows.play(COMM, Some(&OnceNode), None);
        assert_eq!(rows.next(), COMM, "no model: the table's loop");
        let mut rows = PlayingRows::default();
        rows.load_saved(COMM, Some(&OnceNode));
        assert_eq!(rows.next(), COMM, "restored before its model: the table's loop");
    }
}
