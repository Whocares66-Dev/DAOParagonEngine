//! Ground snapping and position-change bookkeeping.

use super::controller::extents_after_rescue;
use super::{
    Controller, ControllerState, PlacementScene, SafeProbe, SafeSearch, WorldScene, has_controller, placement_overlaps,
    safe_probe,
};
use crate::ai::movement::{Motion, creature_stamps};
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::game::combat::aoe;
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::creature::records::Extents;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;

/// How far the snap's GetSafeLocation goes for a standing creature (0x00B0F298, 10.0).
pub const SNAP_REACH: f32 = 10.0;
/// How far the snap's NearestFree goes for a moving creature (`SnapToGround` 0x006B1790 pushes 0x3F800000 at
/// 0x006B1896).
pub const NEAREST_FREE_REACH: f32 = 1.0;

/// A creature put at `at` through the snap, kept for the host to move: `CCCreature::SnapToGround`'s (0x006B1790) own
/// `SetPosition(spot, 0)` (0x006B18FD), which stores nothing where the spot is the creature's place already
/// (0x0069555E) and runs OnPositionChanged with the snap's +0x774 byte set, so it does not snap again (0x006B5F20).
/// Asked of the creature's own place by `EndManualPlacement` (0x006BA870) and a trap's controller test, and of another
/// place by the remote control's `paragon/setposition`. Answers where it landed.
pub fn put_with_snap(world: &mut World, tables: &dyn Data, object: u32, at: Vec3) -> Vec3 {
    let landing = snap_to_ground(world, tables, object, at, false);
    apply_snap(world, tables, object, landing.at);
    shrink_after_rescue(world, tables, object, landing);
    landing.at
}

/// Where a snap leaves a creature, and whether its search moved it there (the search's answer 1, the `TEST EAX, EAX`
/// at 0x006B18E5) rather than the ground point standing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    /// Where the creature lands: the spot the search found, else the ground point.
    pub at: Vec3,
    /// Whether the search moved it, which is when the capsule is shrunk after it ([`Landing::extents_after`]).
    pub rescued: bool,
}

impl Landing {
    /// The extents the snap leaves the capsule of a creature landed so, where they change: those that had reached the
    /// creature's `own` set small and asked for again once the search has moved it (the exe's 0x006B1902..0x006B1977,
    /// [`extents_after_rescue`] over the extents it `was` held at). `None` where the search moved nothing (the `JZ` at
    /// 0x006B18E7 past the shrink), and where neither extent changes. For a host that keeps the creature's place
    /// itself and so applies the snap's shrink itself; the rules' own placements do it in `shrink_after_rescue`.
    pub fn extents_after(self, own: Controller, was: Option<Extents>) -> Option<Extents> {
        self.rescued.then(|| extents_after_rescue(own, was)).flatten()
    }
}

/// Part of `CCCreature::SnapToGround` (0x006B1790), after its own `SetPosition` of the spot its search found
/// (0x006B18FD): the capsule's extents that had reached the creature's own are set small and asked for again
/// (0x006B1902..0x006B1977, [`Landing::extents_after`]). Nothing where the search moved nothing.
fn shrink_after_rescue(world: &mut World, tables: &dyn Data, object: u32, landing: Landing) {
    if !landing.rescued {
        return;
    }
    let state = ControllerState::from_world(world, object);
    let was = state.creature.and_then(|c| c.controller.extents);
    if let Some(shrunk) = landing.extents_after(state.controller_wanted(tables), was)
        && let Some(c) = world.creature_mut(object)
    {
        c.controller.extents = Some(shrunk);
    }
}

/// The controller has already selected the point. Its nested SetPosition must not snap again.
pub(crate) fn apply_snap(world: &mut World, tables: &dyn Data, object: u32, landed: Vec3) {
    if world.place(object).is_some_and(|p| p.position != landed) {
        apply_position(world, tables, object, landed, None);
    }
}

/// `CCObject::SetPosition(p, force)` (0x00695540) of an object at run time, as the engine's own callers make it (the
/// script's SetPosition 0x006554B0, a release 0x007F2948, a deathblow's end 0x00747360): without `force` nothing where
/// `p` equals the object's place already (`Vector3::NotEquals` 0x004D4EF0 at 0x0069555E: exact float equality of x, y
/// and z, a NaN unequal); else the place stored and OnPositionChanged (vtable +0x7C, 0x006955A7) run with the place it
/// left and the flag 0: for a creature the snap (0x006B1790, [`snap_placement`]) for a squared displacement over 0.05 m² (0xAF70B0)
/// outside the loading mode (0x006B5F76), else the place as given, and its regions refreshed; kept for
/// the host to move. The ground cache the store clears (+0x1C4, 0x006955A0) is not kept: the ground is asked afresh.
pub(crate) fn set_position(world: &mut World, tables: &dyn Data, object: u32, p: Vec3, force: bool) {
    let Some(place) = world.place(object) else {
        return;
    };
    if !force && place.position == p {
        return;
    }
    // SetPosition always passes flag 0 to the handler, including a forced write.
    let landing = if should_snap(place, place.position, p, false)
        && world.get(object).is_some_and(|o| o.kind == ObjectType::Creature)
        && world.game_mode_controller().mode() != GameMode::Loading
    {
        snap_to_ground(world, tables, object, p, false)
    } else {
        Landing { at: p, rescued: false }
    };
    apply_position(world, tables, object, landing.at, None);
    shrink_after_rescue(world, tables, object, landing);
}

/// SetPosition for an undrawn walk (`MoveUpdate` 0x007A9130 -> `SetPosition` 0x00695540). A short step leaves the
/// capsule where it was, so the next step compares against the same feet until the accumulated displacement warrants
/// a snap. A jump or other external placement invalidates the previous pair of (creature, capsule). A creature with no
/// physics controller keeps the place as given: `CCCreature::OnPositionChanged` (0x006B5EF0) snaps only through its
/// controller.
pub(crate) fn set_undrawn_position(
    world: &mut World,
    tables: &dyn Data,
    object: u32,
    to: Vec3,
    motion: Motion,
    capsule: &mut Option<(Vec3, Vec3)>,
) {
    let Some(place) = world.place(object) else { return };
    if to == place.position {
        return;
    }
    let feet = capsule
        .take()
        .filter(|(was, _)| *was == place.position)
        .map_or(place.position, |(_, feet)| feet);
    let placed = Landing { at: to, rescued: false };
    let landing = if place.placement.manual
        || world.game_mode_controller().mode() == GameMode::Loading
        || !has_controller(world, tables, object)
    {
        placed
    } else if should_snap(place, feet, to, false) {
        snap_to_ground(world, tables, object, to, false)
    } else {
        *capsule = Some((to, feet));
        placed
    };
    apply_position(world, tables, object, landing.at, Some(motion));
    shrink_after_rescue(world, tables, object, landing);
}

fn apply_position(world: &mut World, tables: &dyn Data, object: u32, position: Vec3, motion: Option<Motion>) {
    let Some(place) = world.place_mut(object) else {
        return;
    };
    let was = std::mem::replace(&mut place.position, position);
    let kind = world.get(object).map(|o| o.kind);
    if kind == Some(ObjectType::AreaOfEffect) {
        // CCAreaOfEffectObject::OnPositionChanged (0x007E64A0) scans the new and old centres.
        // An attached effect following its owner needs no teleport notification or AI update.
        aoe::scan_area_of_effect(world, object, Some(position), Some(was));
        return;
    }
    // SetPosition (0x00695540) leaves the AI level alone. SetLocation updates it separately
    // at 0x00697042. Only external placements need a teleport notice for the renderer.
    if motion.is_none() {
        world.mark_placed(object);
    }
    if kind == Some(ObjectType::Creature) {
        on_position_changed(world, tables, object, position, motion);
    }
}

/// `CCCreature::OnPositionChanged` (0x006B5EF0) after the controller has settled. First
/// move the attached effects (0x006B5FC3), then sample the new cell (0x006B6084) and
/// vegetation (0x006B60F8) before refreshing the creature's own crossings (0x006B610A).
fn on_position_changed(world: &mut World, tables: &dyn Data, object: u32, position: Vec3, motion: Option<Motion>) {
    aoe::move_linked_objects(world, object);
    crate::audio::movement_sound_state::update_position_sound(world, tables, object, position);
    // OnPositionChanged lifts even a retained corpse (0x006B609C). PlaceObstacle (0x006B60A3)
    // uses the settled feet and the live controller, which MoveUpdate may currently own.
    if let Some(grid) = world.walk_grid_of_mut(object) {
        grid.lift_creature(object);
        creature_stamps::place_current_obstacle(world, tables, object, motion);
    }
    aoe::refresh_trigger_membership(world, object);
}

/// NearestFree's direction for the snap of a moving creature (0x006B1790 at 0x006B1896): minus the normalised movement
/// direction (`Vector3::Normalized(creature+0xAB0)` 0x00451A30 at 0x006B1850, scaled by the double at 0x00AF0E48, the
/// controller's move direction, `World::move_direction`, flat here), a zero one being the normalizer's (1, 0, 0). None
/// for a creature that is not moving (`MovementController::IsMoving` 0x00A630E0, called at 0x006B183B):
/// GetSafeLocation. Whether it moves is asked as the walker last answered
/// ([`World::moving`](crate::world::World::moving)); `IsMoving`'s test of the controller's off byte (+0x75) never fails
/// here, since a creature whose movement controller is off has no physics controller to snap ([`has_controller`]: a
/// scene's bind turns off the one and destroys the other).
fn toward(Vec2 { x, y }: Vec2) -> Vec2 {
    let Vec3 { x, y, z: _ } = Vec3::new(x, y, 0.0).normalized();
    Vec2::new(-x, -y)
}

/// The snap (0x006B1790) for a creature put at `at`: the ground's z there, and where its capsule overlaps something
/// there the nearest safe place (GetSafeLocation, [`SNAP_REACH`]) when the host finds one, else the ground point.
pub fn snap_placement(world: &World, tables: &dyn Data, object: u32, at: Vec3) -> Vec3 {
    snap_to_ground(world, tables, object, at, false).at
}

/// The snap CreatePhysicsController (0x006B1ED0) makes when a creature is put into an area outside the loading mode:
/// `SnapToGround(1)` (0x006B1790), whose flag skips the overlap test, so GetSafeLocation always runs and the creature
/// is moved from any spot that is not itself safe (the walk grid's IsFree and the ray), as a spot in the void. The
/// capsule it is called for is as made, both its extents still asked for, so the snap's shrink finds nothing to do
/// (the `JP`s at 0x006B1920 and 0x006B1955).
pub fn snap_placement_forced(world: &World, tables: &dyn Data, object: u32, at: Vec3) -> Vec3 {
    snap_to_ground(world, tables, object, at, true).at
}

/// `CCCreature::SnapToGround` (0x006B1790) with its `forced` flag: nothing for a creature with no physics controller
/// (+0x770, the JZ at 0x006B17A4: `at` as given); else the ground's z (`RefreshGroundCache` 0x006954C0, +0x1C0), and
/// the search (NearestFree for a moving creature, else GetSafeLocation) where the flag is set or the capsule overlaps
/// there (ControllerOverlaps 0x006B1600); the spot it finds, else the ground point. The exe's test of the area before
/// the search (slot 0xA0 `GetArea`, the JZ at 0x006B1801) has no case here: [`has_controller`] already answers false
/// for a creature in no area, as CreatePhysicsController (0x006B1ED0) builds no controller for one.
///
/// The spot is answered and the exe's own `SetPosition` of it (0x006B18FD) left to the caller, with what follows it
/// where the search found the spot: the capsule's extents that had reached the creature's own set small and asked for
/// again (0x006B1902..0x006B1977, [`shrink_after_rescue`]).
///
/// Not kept, each being the PhysX controller's own state: the +0x774 "in snap" byte about the exe's SetPosition
/// (0x006B18F6, this answers the spot and calls none); the controller's own place at the ground point plus +0x784
/// (slot 0x1C, 0x006B1979: Paragon keeps one position, the feet's).
fn snap_to_ground(world: &World, tables: &dyn Data, object: u32, at: Vec3, forced: bool) -> Landing {
    if !has_controller(world, tables, object) {
        return Landing { at, rescued: false };
    }
    let direction = world
        .moving(object)
        .then(|| world.move_direction(object).unwrap_or(Vec2::ZERO));
    let grid = world.place(object).and_then(|p| world.area_grids().get(p.area));
    snap_ground(
        &WorldScene(world, tables),
        grid,
        at,
        direction,
        |ground| forced || placement_overlaps(world, tables, object, ground),
        || safe_probe(world, tables, object, false),
    )
}

/// Snap an existing capsule to the ground. `search_needed` tests the grounded point, and `probe` supplies the
/// collision data only if a search runs. A movement direction selects NearestFree, including a zero direction.
/// Answers where the capsule lands and whether the search found that spot ([`Landing`]), which is when the capsule is
/// shrunk after it: a host that steps a creature's capsule itself (the walk's airborne step) applies
/// [`Landing::extents_after`] to the creature it placed.
pub fn snap_ground(
    scene: &dyn PlacementScene,
    grid: Option<&crate::ai::pathfinding::grid::WalkGrid>,
    at: Vec3,
    direction: Option<Vec2>,
    search_needed: impl FnOnce(Vec3) -> bool,
    probe: impl FnOnce() -> SafeProbe,
) -> Landing {
    let mut ground = at;
    if let Some(z) = scene.ground_height(at) {
        ground.z = z;
    }
    let stands = Landing {
        at: ground,
        rescued: false,
    };
    if !search_needed(ground) {
        return stands;
    }
    // A moving creature: NearestFree within 1 m (0x006B18A9); else GetSafeLocation within 10 m, reachable 0, snap 1,
    // from radius 0 (0x006B18E0). Only an answer 1 moves it.
    let found = if let Some(direction) = direction {
        scene.nearest_free(grid, ground, toward(direction), NEAREST_FREE_REACH, &probe())
    } else {
        let ask = SafeLocationAsk {
            min_radius: 0.0,
            max_radius: SNAP_REACH,
            reachable: false,
            snap: true,
        };
        scene.get_safe_location(grid, ground, ask, &probe())
    };
    match found {
        Some(SafeSearch::Found(spot)) => Landing {
            at: spot,
            rescued: true,
        },
        _ => stands,
    }
}

/// The gate before the snap in [`on_position_changed`]: the creature has a physics controller (+0x770,
/// the JZ at 0x006B5F06; [`has_controller`]), is not in manual placement (+0x420, 0x006B5F13;
/// [`Placement::manual`](crate::world::state::object::Placement::manual)) and not inside its own snap (+0x774,
/// 0x006B5F20: `SnapToGround` sets it around its own SetPosition, 0x006B18F6 to 0x006B1914; [`snap_placement`] places
/// through no SetPosition, so it is never set here); then the new place is more than
/// [`crate::world::objects::script_commands::SNAP_MOVE_SQUARED`] squared from the controller's (its position less the
/// +0x784 lift, 0x006B5F36: the creature's place before the move, as each OnPositionChanged leaves the controller), or
/// `force` (the call's flag, 0x006B5F61). Undrawn walks keep the capsule's feet separately so short moves accumulate
/// against the same threshold (see `set_undrawn_position`). The squared distance is `DistanceSquared`
/// (0x0045B080) with x, y and z summed as a float. A NaN goes to the flag.
pub(crate) fn should_snap_controller(
    world: &World,
    tables: &dyn Data,
    object: u32,
    was: Vec3,
    to: Vec3,
    force: bool,
) -> bool {
    has_controller(world, tables, object) && world.place(object).is_some_and(|p| should_snap(p, was, to, force))
}

fn should_snap(place: &Place, was: Vec3, to: Vec3, force: bool) -> bool {
    if place.placement.manual {
        return false;
    }
    let (Vec3 { x: tx, y: ty, z: tz }, Vec3 { x: wx, y: wy, z: wz }) = (to, was);
    let [dx, dy, dz] = [tx - wx, ty - wy, tz - wz];
    let squared = dz * dz + (dy * dy + dx * dx);
    squared > crate::world::objects::script_commands::SNAP_MOVE_SQUARED || force
}

#[cfg(test)]
mod rescue_shrink_tests {
    use super::super::controller::EXTENTS_AFTER_RESCUE;
    use super::{put_with_snap, set_position};
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::ai::pathfinding::placement::SafeLocationAsk;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::creature::records::Extents;
    use crate::world::placement::{SafeProbe, SafeSearch, controller_wanted, update_controller_extents};
    use crate::world::state::object::ObjectType;

    /// Fixture: where the creature stands before it is put elsewhere, clear of the host's shape.
    const START: Vec3 = Vec3::new(5.0, 0.0, 0.0);
    /// Fixture: a place whose capsule overlaps the host's shape.
    const BLOCKED: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    /// Fixture: where the host's search puts a creature.
    const SPOT: Vec3 = Vec3::new(3.0, 0.0, 0.0);
    /// Fixture: the capsule the snap leaves after its search moved the creature.
    const SMALL: Extents = Extents {
        radius: EXTENTS_AFTER_RESCUE,
        height: EXTENTS_AFTER_RESCUE,
    };

    /// A host with level ground at z 0, where a capsule west of x = 1 overlaps a shape and the search for a safe
    /// place answers [`SPOT`] or finds nothing.
    struct Cramped {
        found: bool,
    }
    impl crate::world::game::Data for Cramped {
        fn ground_height(&self, _: &World, _: Vec3) -> Option<f32> {
            Some(0.0)
        }
        fn capsule_overlaps(&self, _: &World, feet: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
            Some(feet.x < 1.0)
        }
        fn get_safe_location(
            &self,
            _: &World,
            _: Option<&WalkGrid>,
            _: Vec3,
            _: SafeLocationAsk,
            _: &SafeProbe,
        ) -> Option<SafeSearch> {
            Some(if self.found {
                SafeSearch::Found(SPOT)
            } else {
                SafeSearch::Nothing
            })
        }
    }

    /// A creature at [`START`] whose capsule has grown to its own extents under `host`, and those extents.
    fn grown(host: &Cramped) -> (World, u32, Extents) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, START);
        w.activity_mut(c).unwrap().active = true;
        update_controller_extents(&mut crate::game::Game::new(&mut w, host, None), c);
        let own = controller_wanted(&w, host, c);
        let whole = Extents {
            radius: own.radius,
            height: own.height,
        };
        assert_eq!(extents(&w, c), Some(whole), "fixture: grown to its own");
        (w, c, whole)
    }

    fn extents(w: &World, c: u32) -> Option<Extents> {
        w.creature(c).unwrap().controller.extents
    }

    /// When the snap's search moves a creature whose capsule had reached its own extents, the capsule shall be set
    /// to 0.01 by 0.01, and the next update of its extents shall grow it back where it stands clear.
    /// [CCCreature::SnapToGround 0x006B1790: SetPosition of the spot at 0x006B18FD, then SetRadius and SetHeight of
    /// the float at 0x00AF7498, 0x006B1902..0x006B1977; CCCreature::UpdateControllerExtents 0x006B11D0]
    #[test]
    fn a_snap_whose_search_moves_the_creature_shrinks_its_capsule() {
        let host = Cramped { found: true };
        let (mut w, c, whole) = grown(&host);
        assert_eq!(put_with_snap(&mut w, &host, c, BLOCKED), SPOT);
        assert_eq!(w.place(c).unwrap().position, SPOT);
        assert_eq!(extents(&w, c), Some(SMALL));
        update_controller_extents(&mut crate::game::Game::new(&mut w, &host, None), c);
        assert_eq!(extents(&w, c), Some(whole), "grown back at the spot");
    }

    /// The same through `CCObject::SetPosition`'s handler: a script's move onto a blocked place.
    /// [CCCreature::OnPositionChanged 0x006B5EF0 calling SnapToGround(0)]
    #[test]
    fn a_set_position_whose_snap_moves_the_creature_shrinks_its_capsule() {
        let host = Cramped { found: true };
        let (mut w, c, _) = grown(&host);
        set_position(&mut w, &host, c, BLOCKED, false);
        assert_eq!(w.place(c).unwrap().position, SPOT);
        assert_eq!(extents(&w, c), Some(SMALL));
    }

    /// When the snap's search finds no place, or no search runs, the capsule shall keep its extents.
    /// [CCCreature::SnapToGround 0x006B1790: the JZ at 0x006B18E7 past the shrink on an answer 0]
    #[test]
    fn a_snap_that_moves_nothing_keeps_the_capsule() {
        let host = Cramped { found: false };
        let (mut w, c, whole) = grown(&host);
        assert_eq!(
            put_with_snap(&mut w, &host, c, BLOCKED),
            BLOCKED,
            "the ground point stands"
        );
        assert_eq!(extents(&w, c), Some(whole), "no place found");
        let host = Cramped { found: true };
        let (mut w, c, whole) = grown(&host);
        let clear = Vec3::new(2.0, 0.0, 4.0);
        assert_eq!(put_with_snap(&mut w, &host, c, clear), Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(extents(&w, c), Some(whole), "nothing overlapped, no search");
    }
}
