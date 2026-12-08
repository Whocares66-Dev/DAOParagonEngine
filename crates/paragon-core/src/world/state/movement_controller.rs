//! What the rules keep of a creature's movement, beside the creature: its movement controller's off byte
//! ([`MovementOff`]), whether the controller is moving as its walker last answered ([`Moving`]) and its move direction
//! ([`MoveDirection`]), its path's walk target ([`PathTarget`]) and its path blocker ([`PathBlocker`]); and a
//! creature's command ends its walker has yet to be given ([`crate::game::end_shared::CommandEnds`]). Each is a
//! component of the object's entity, found by the object's id through [`World`]'s accessors, and goes with the entity.
//! What the rules tell the host of a creature's walker and of an object placed as a teleport ([`Placed`]) are messages.
//! The walker itself is a Bevy component of the host that the rules cannot reach; these are what the rules read of it
//! (#532, plan-objects step B5). To go to `ai/movement/`.

use crate::math::Vec2;
use crate::world::World;
use bevy_ecs::component::{Component, Mutable};
use bevy_ecs::entity::Entity;
use bevy_ecs::world::EntityWorldMut;

/// A creature whose movement controller is moving as its walker last answered (`MovementController::IsMoving`
/// 0x00A630E0, [`crate::ai::movement::movement_controller::MovementController::is_moving`]: walking, running, stopping
/// or turning in place, or gone idle with its movement tree not yet faded); the host marks it as its walkers move
/// (walk.rs). The snap's search is NearestFree for it. Kept on the creature because the walker is a Bevy component that
/// `Functions` cannot reach, and the creature's current command is not its state (follows, approaches, flee and jumps
/// drive the walker too). Read through [`World::moving`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Component)]
pub struct Moving;

/// A creature whose movement controller is off: its byte +0x75 (the creature's +0xAA5) clear. The constructor sets it
/// (0x00A63322); `Conversation::BindLookAt` clears it (0x007F25BD, [`crate::conversation::participants::bind_effects`])
/// and `Conversation::ReleaseLookAt` sets it again after its placing (0x007F2A9D, `scene_objects::release_look_at`).
/// While it is clear `MovementController::IsMoving` (0x00A630E0) answers false whatever the state. Read through
/// [`World::movement_enabled`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Component)]
pub struct MovementOff;

/// A moving creature's movement direction in x and y (the controller's +0x80, `creature+0xAB0`, which `SnapToGround`
/// 0x006B1790 negates for NearestFree's direction); the host keeps it with [`Moving`].
#[derive(Clone, Copy, Debug, PartialEq, Component)]
pub struct MoveDirection(pub Vec2);

/// A creature's path's walk target (`MovementPath` +0x94): the object its last move update walked to, its sub-action's
/// object 0, which `CSSubActionHandler::MoveUpdate` (0x007A9130) writes before each `RequestPath` where it is not
/// invalid (0x007A92BB-0x007A92DA) and zeroes with the path's `Reset` (0x00A62890, at 0x00A628CB) as a walk or a repath
/// settles its search. A stop does not clear it (`MovementPath::Clear` 0x00A62F30 resets the inner path alone), so it
/// outlasts the walk. None is the exe's 0. `CCArea::IsSegmentClearOfCreatures` (0x0073D780) passes over that creature
/// (0x0073DA4B).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Component)]
pub struct PathTarget(pub u32);

/// A creature's path blocker (`CCCreature::PathBlocker`, 0x006A7E10): the placeable over the cell its last path search
/// barred (answer 6), noted when `RequestPath` answers 6; COMMAND_COMPLETE with status -9 (`PATH_ACTION_REQUIRED`)
/// carries it as object 2 (0x00743DD0, DAOLib dev/COMBAT.md). Each search drops it first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Component)]
pub struct PathBlocker(pub u32);

/// An object a script placed or turned (SetPosition, SetLocation, SetFacing, SetOrientation, SetFacingPosition,
/// SetFacingObject, a pooled creature taken by CreateObject, a move that ends where `CCObject::SetLocation` 0x00696F90
/// would: `World::after_set_location`), told to the host ([`World::tell`]) as a teleport: what shows it is put at its
/// new place with its effects' emitters' motion frames reset (`SetPlaceTeleport`, Object slot 6, 0x00547940), not drawn
/// along a move, and a cut's actor is put there too. That a script's placing goes through `SetPlaceTeleport` and not
/// through `SetPlace` is inferred (#169). The drawing follows the object's place whatever moves it; this tells only
/// that the move was a teleport. Read through [`World::is_placed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct Placed {
    pub object: u32,
}

/// A creature's movement path cleared (`MovementPath::Clear` 0x00A62F30, which `CCCreature::RemoveFromArea` 0x006B6E60
/// runs on its `Movement` at 0x006B6E93, and `GameModeLoading::PlaceParty` 0x006C73C0 on each creature of the party
/// pool at 0x006C74D7), told to the host ([`World::tell`]): it drops the walker's path and its search, as the exe's
/// zeroed record is, the controller's state left to the path's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct PathCleared {
    pub creature: u32,
}

/// A creature's movement controller stopped hard (`MovementController::HardStop` 0x00A63AF0, which
/// `GameModeLoading::PlaceParty` 0x006C73C0 runs on each creature of the party pool at 0x006C74C9), told to the host
/// ([`World::tell`]): it sets the controller idle at once, with no stop clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct HardStopped {
    pub creature: u32,
}

/// A creature's movement path set up (`CCCreature::SetupMovementPath` 0x006A2A40, which `CCCreature::SetLocation`
/// 0x006B6BC0 calls at 0x006B6D22), with the model level it read (the model holder's slot 0x64, 0x006A2AB5; none for
/// the holder's -1), told to the host ([`World::tell`]): it gives the level to the creature's movement controller
/// ([`crate::ai::movement::movement_controller::MovementController::model_lod`]), where it has one (`Movement`
/// non-null, 0x006A2A4C).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct MovementPathSetUp {
    pub creature: u32,
    pub model_level: Option<i32>,
}

/// The movement components of one object, taken off its entity and put on another's: what a world moved in carries
/// (`World::replace_objects`).
pub(crate) struct MovementParts {
    moving: Option<Moving>,
    off: Option<MovementOff>,
    direction: Option<MoveDirection>,
    target: Option<PathTarget>,
    blocker: Option<PathBlocker>,
    ends: Option<crate::game::end_shared::CommandEnds>,
}

impl MovementParts {
    /// The movement components taken off `entity`.
    pub(crate) fn take(entity: &mut EntityWorldMut) -> Self {
        Self {
            moving: entity.take(),
            off: entity.take(),
            direction: entity.take(),
            target: entity.take(),
            blocker: entity.take(),
            ends: entity.take(),
        }
    }

    /// The movement components put on `entity`.
    pub(crate) fn put(self, entity: &mut EntityWorldMut) {
        fn put<T: Component>(entity: &mut EntityWorldMut, part: Option<T>) {
            if let Some(part) = part {
                entity.insert(part);
            }
        }
        put(entity, self.moving);
        put(entity, self.off);
        put(entity, self.direction);
        put(entity, self.target);
        put(entity, self.blocker);
        put(entity, self.ends);
    }
}

impl World {
    /// The creature's movement controller's byte +0x75 (`MovementController::IsMoving` 0x00A630E0 tests it first,
    /// 0x00A630E0): set but between a bind and its release ([`MovementOff`]). Set for an id naming no object.
    pub fn movement_enabled(&self, id: u32) -> bool {
        self.part::<MovementOff>(id).is_none()
    }

    /// The byte of [`Self::movement_enabled`] set (a release) or cleared (a bind); nothing for an id naming no object.
    pub fn set_movement_enabled(&mut self, id: u32, enabled: bool) {
        self.mark::<MovementOff>(id, !enabled);
    }

    /// Whether the creature's movement controller is moving as its walker last answered ([`Moving`]); false for an id
    /// naming no object.
    pub fn moving(&self, id: u32) -> bool {
        self.part::<Moving>(id).is_some()
    }

    /// [`Self::moving`] as the walker answers it; nothing for an id naming no object.
    pub fn set_moving(&mut self, id: u32, moving: bool) {
        self.mark::<Moving>(id, moving);
    }

    /// The creature's movement direction ([`MoveDirection`]); none for one the host has not stepped or has let stand,
    /// and for an id naming no object.
    pub fn move_direction(&self, id: u32) -> Option<Vec2> {
        self.part::<MoveDirection>(id).map(|d| d.0)
    }

    /// [`Self::move_direction`] set to `direction`; nothing for an id naming no object.
    pub fn insert_move_direction(&mut self, id: u32, direction: Vec2) {
        self.insert_part(id, MoveDirection(direction));
    }

    /// [`Self::move_direction`] let go, as the creature stands.
    pub fn remove_move_direction(&mut self, id: u32) {
        self.remove_part::<MoveDirection>(id);
    }

    /// The creature's path's walk target ([`PathTarget`]); none for the exe's 0 and for an id naming no object.
    pub fn path_target(&self, id: u32) -> Option<u32> {
        self.part::<PathTarget>(id).map(|t| t.0)
    }

    /// [`Self::path_target`] written; nothing for an id naming no object.
    pub fn insert_path_target(&mut self, id: u32, target: u32) {
        self.insert_part(id, PathTarget(target));
    }

    /// [`Self::path_target`] zeroed, as the path's `Reset` does.
    pub fn remove_path_target(&mut self, id: u32) {
        self.remove_part::<PathTarget>(id);
    }

    /// The creature's path blocker ([`PathBlocker`]): none while its last search barred no path, and for an id naming
    /// no object.
    pub fn path_blocker(&self, id: u32) -> Option<u32> {
        self.part::<PathBlocker>(id).map(|b| b.0)
    }

    /// [`Self::path_blocker`] noted; nothing for an id naming no object.
    pub fn insert_path_blocker(&mut self, id: u32, blocker: u32) {
        self.insert_part(id, PathBlocker(blocker));
    }

    /// [`Self::path_blocker`] dropped, as each search does first.
    pub fn remove_path_blocker(&mut self, id: u32) {
        self.remove_part::<PathBlocker>(id);
    }

    /// The path blockers that name an object of `gone` dropped from the creatures that stay (an area's objects let go,
    /// [`World::unload`]): a creature gone takes its own with its entity. Each creature is changed alone, so the
    /// entities are taken in any order.
    pub(crate) fn forget_path_blockers(&mut self, gone: &std::collections::HashSet<u32>) {
        let mut blockers = self.0.query::<(Entity, &PathBlocker)>();
        let barred: Vec<Entity> = blockers
            .iter(&self.0)
            .filter(|(_, b)| gone.contains(&b.0))
            .map(|(e, _)| e)
            .collect();
        for entity in barred {
            self.0.entity_mut(entity).remove::<PathBlocker>();
        }
    }

    /// Whether the object of id `id` was told to the host as placed by a teleport ([`Placed`]) and the telling is still
    /// kept ([`World::told_iter`]); false for an id naming no object.
    pub fn is_placed(&self, id: u32) -> bool {
        self.told_iter::<Placed>().any(|p| p.object == id)
    }

    /// The object of id `id` told to the host as placed by a teleport ([`Placed`]); nothing for an id naming no object.
    pub fn mark_placed(&mut self, id: u32) {
        if self.entity_of(id).is_some() {
            self.tell(Placed { object: id });
        }
    }

    /// What was told of the object of id `id` placed ([`Placed`]) and not yet taken let go, the others told kept in
    /// their order: a place filed for it that no longer stands (a transition's,
    /// [`crate::world::transition::put_hero`]).
    pub fn unmark_placed(&mut self, id: u32) {
        for placed in self.take_told::<Placed>().into_iter().filter(|p| p.object != id) {
            self.tell(placed);
        }
    }

    /// The objects told to the host as placed ([`Placed`]), in ascending id order, each once, taken.
    #[cfg(test)]
    pub(crate) fn take_placed(&mut self) -> Vec<u32> {
        let mut placed: Vec<u32> = self.take_told::<Placed>().into_iter().map(|p| p.object).collect();
        placed.sort_unstable();
        placed.dedup();
        placed
    }

    /// The marker `T` put on the object of id `id` (`on`) or taken off it; nothing for an id naming no object.
    fn mark<T: Component<Mutability = Mutable> + Default>(&mut self, id: u32, on: bool) {
        if on {
            self.insert_part(id, T::default());
        } else {
            self.remove_part::<T>(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// Fixture: a creature's movement direction.
    const DIRECTION: Vec2 = Vec2::new(3.0, 0.0);

    /// A creature with each of its movement records set, its walk target and its blocker the placeable made with it:
    /// (creature, placeable).
    fn set_all(w: &mut World) -> (u32, u32) {
        let area = w.module();
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        w.set_moving(c, true);
        w.set_movement_enabled(c, false);
        w.insert_move_direction(c, DIRECTION);
        w.insert_path_target(c, p);
        w.insert_path_blocker(c, p);
        (c, p)
    }

    /// Each of a creature's movement records read: (moving, enabled, direction, walk target, blocker).
    fn records(w: &World, c: u32) -> (bool, bool, Option<Vec2>, Option<u32>, Option<u32>) {
        (
            w.moving(c),
            w.movement_enabled(c),
            w.move_direction(c),
            w.path_target(c),
            w.path_blocker(c),
        )
    }

    /// A creature's movement records shall be found by its id while it lives, each let go alone, and go with it.
    #[test]
    fn a_creatures_movement_records_are_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let (c, p) = set_all(&mut w);
        assert_eq!(records(&w, c), (true, false, Some(DIRECTION), Some(p), Some(p)));
        let entity = w.entity_of(c).unwrap();
        assert!(w.ecs().get::<Moving>(entity).is_some(), "on its entity");
        w.set_moving(c, false);
        w.set_movement_enabled(c, true);
        w.remove_move_direction(c);
        w.remove_path_target(c);
        w.remove_path_blocker(c);
        assert_eq!(records(&w, c), (false, true, None, None, None), "each let go alone");
        let (d, _) = set_all(&mut w);
        let entity = w.entity_of(d).unwrap();
        w.destroy(d);
        assert_eq!(
            records(&w, d),
            (false, true, None, None, None),
            "gone with the creature"
        );
        assert!(w.ecs().get_entity(entity).is_err(), "its entity despawned");
    }

    /// When an area's objects are let go, a creature that stays shall keep no path blocker that names one of them, and
    /// its walk target as it was.
    #[test]
    fn a_blocker_let_go_with_its_area_is_no_creatures_blocker() {
        let mut w = World::default();
        let (c, p) = set_all(&mut w);
        let (d, _) = set_all(&mut w);
        w.unload(&[p, d]);
        assert_eq!(w.path_blocker(c), None, "its blocker gone");
        assert_eq!(w.path_target(c), Some(p), "its walk target kept");
    }

    /// Cancelling a placement removes all its copies and preserves the other messages' write order
    /// and multiplicity, including messages kept across a buffer update.
    #[test]
    fn cancelling_a_placement_preserves_the_other_messages() {
        let mut w = World::default();
        let (c, p) = set_all(&mut w);
        w.forget_told::<Placed>();
        w.mark_placed(c);
        w.mark_placed(p);
        w.0.resource_mut::<bevy_ecs::message::Messages<Placed>>().update();
        w.mark_placed(c);
        w.mark_placed(p);
        w.unmark_placed(c);
        assert!(!w.is_placed(c));
        assert_eq!(w.take_told::<Placed>(), [Placed { object: p }, Placed { object: p }]);
        assert!(!w.is_placed(p));
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each creature shall bring its
    /// movement records.
    #[test]
    fn a_world_moved_in_brings_each_creatures_movement_records() {
        let mut made = World::default();
        let (c, p) = set_all(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(records(world, c), (true, false, Some(DIRECTION), Some(p), Some(p)));
    }
}
