use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;

impl World {
    /// `CCCreature::EndManualPlacement` (0x006BA870, the creature's slot +0x178): where +0x420 is set it is cleared and
    /// the creature snapped to the ground inside the call (`SnapToGround(this, 0)`, 0x006B1790): put on the ground
    /// under it where that is elsewhere ([`placement::snap_placement`], over `tables`' walk grid). Nothing where +0x420
    /// is clear.
    pub fn end_manual_placement(&mut self, tables: &dyn Data, creature: u32) {
        let Some(o) = self.place_mut(creature) else { return };
        if !std::mem::take(&mut o.placement.manual) {
            return;
        }
        let at = o.position;
        let snapped = placement::snap_placement(self, tables, creature, at);
        if snapped != at {
            if let Some(o) = self.place_mut(creature) {
                o.position = snapped;
            }
            self.after_set_location(creature);
        }
    }
}

/// Whether a dead creature's root motion places it plainly, by `CCObject::SetPosition`
/// ([`plain_placement`](crate::ai::movement::plain_placement)), instead of stepping a capsule: its manual placement flag is set
/// ([`Placement::manual`](crate::world::state::object::Placement::manual), +0x420, by
/// [`super::disable_controller_collision`]), or it has no standing capsule. `CreatePhysicsController` (0x006B1ED0) builds one unless
/// the creature is not active (slot 0x6C, 0x006B1F11), is dead with a `DecayBehaviour` other than 2 (`IsDead` slot
/// 0x1D0 at 0x006B1F29, `CMP EAX, 2` at 0x006B1F36 keeping the refusal), holds `SimulateDeath` (0x006B1F49), has script
/// local int 11 set (0x006B1F5F, 0x006B1F6E), has no area (0x006B1F94) or has its ghost byte +0xC90 set (0x006B1FBE,
/// the `ghost` state); a dying creature keeps its standing controller until `finish_death` destroys it
/// (`placement::controller_stands`), and a creature without a standing capsule is moved by `UpdateController`
/// (0x006B6880) through `CCObject::SetPosition`. A creature that is not dead is never placed plainly here unless
/// manual placement is set.
pub fn plain_placed(world: &World, tables: &dyn Data, creature: u32) -> bool {
    // `ApplyRootMotion` (0x006A3150) tests +0x420 alone (CMP byte ptr [ESI + 0x420], 0 at 0x006A3492, the JNZ at
    // 0x006A349D to the plain `SetPosition`): a creature that is not dead too, a deathblow's attacker (`DeathblowStart`
    // sets it, 0x007463D9) among them.
    if world.place(creature).is_some_and(|o| o.placement.manual) {
        return true;
    }
    if !world.creature_dead(creature) {
        return false;
    }
    !placement::controller_stands(world, tables, creature)
}

/// `CCCreature::UpdateController` (0x006B6880)'s last branch (`CCCreature.cpp`, the move after the controller's tests),
/// for a creature with no physics controller (a ghost, one playing dead, one whose script turned its physics off, a
/// corpse after its DEATH: [`placement::controller_stands`]) that is in an area: the creature is moved toward `target`
/// only where `CCArea::WalkLine` (0x00685920) from its place (+0x120, the rules'
/// [`Place`](crate::world::state::object::place::Place)) answers 1, asked with its appearance's radius (`CAppearance`
/// +0x60, the personal space) and its `GetHeight(0)` as the lift (0x006B6B55 `push 0`, the collision out; 0x006B6B5A
/// `push 0` and the `call eax` at 0x006B6B69, slot 0x1B0 `GetHeight`, its answer stored as the fourth argument; `call
/// 0x685920` at 0x006B6B8E), WalkLine handing that height to each `WalkSegment` (0x00685790) as the segments' lift
/// while the climb is the area grid's clearance ([`World::grid_clearance`]). Where it answers 1, the target is put on
/// the ground (`SnapToGround(float*)` 0x006A5DE0: GroundHeight under it asked from the creature's own z) and the
/// creature set there (`CCObject::SetPosition`, unforced: [`World::move_place`]): no capsule, so no wall slide and no
/// other creature stops it. The answer is the creature's place after the branch, its own where the line is refused;
/// none for a creature that has its controller or is in no area, which this branch does not move. The test at
/// 0x006B6B1D is of the creature's appearance (+0x7B0), which every creature has.
///
/// Left: `SnapToGround(float*)`'s far-ground guard (a ground more than the creature's height from the one cached under
/// it is taken only where a ray from the creature reaches it, else the cached ground's height stays).
pub fn no_capsule_move(
    world: &mut World,
    tables: &dyn Data,
    scene: &dyn crate::ai::pathfinding::placement::Scene,
    creature: u32,
    target: Vec3,
) -> Option<Vec3> {
    let entity = world.ecs().get_entity(world.entity_of(creature)?).ok()?;
    if entity.get::<Object>()?.kind != ObjectType::Creature {
        return None;
    }
    let model = entity.get::<ModelState>()?;
    let place = entity.get::<Place>()?;
    let area = place.area;
    if world.get(area)?.kind != ObjectType::Area || placement::controller_stands(world, tables, creature) {
        return None;
    }
    let radius = crate::game::combat::attack::reach::per_space_of(tables, model.appearance);
    let lift = crate::world::creature::appearance::height(world, tables, creature);
    let Some(placed) = walk_without_capsule(scene, place, target, radius, lift, world.grid_clearance(area)) else {
        return Some(place.position);
    };
    world.move_place(creature, Some(placed), None);
    Some(placed)
}

/// Find the destination of a walk without a capsule. A blocked line leaves the caller's placement untouched.
pub fn walk_without_capsule(
    scene: &dyn crate::ai::pathfinding::placement::Scene,
    place: &Place,
    target: Vec3,
    radius: f32,
    lift: f32,
    clearance: f32,
) -> Option<Vec3> {
    let from = place.position;
    if !scene.walk_line(from, target, radius, lift, clearance) {
        return None;
    }
    // SnapToGround(float*) (0x006A5DE0): the target's z made the creature's, then GroundHeight there.
    Some(Vec3::new(
        target.x,
        target.y,
        scene.ground_height(Vec3::new(target.x, target.y, from.z)),
    ))
}
