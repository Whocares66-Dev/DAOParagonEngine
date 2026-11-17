//! Projectiles: fired by the scripts, flown and landed on their event's target.

use crate::game::combat::ability::{Flight, PROJECTILES_TABLE};
use crate::game::combat::projectile::Flying;
use crate::game::combat::projectile::Struck;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The source position (+0x4D0..+0x4D8) the constructor (0x007E8410) leaves: 0.0 each, the stores at 0x007E84A6..0x007E84B9.
pub(crate) const CONSTRUCTED_SOURCE: Vec3 = Vec3::ZERO;

/// The target point (+0x4E0..+0x4E8) the constructor (0x007E8410) leaves: 0.0 each, the stores at 0x007E84C4..0x007E84D0.
const CONSTRUCTED_POINT: Vec3 = Vec3::ZERO;

impl Functions<'_> {
    /// A projectile a script fires (FireProjectile, FireHomingProjectile: the shared handler
    /// 0x00661C70, DAOLib dev/script_commands/objects.md): none for nType 0 (OBJECT_INVALID);
    /// else a `CProjectile` with the fields the handler writes, its owner none (-1, never set),
    /// pushed by its id. Its flight is prj_base's row nType, the one flight of every projectile
    /// ([`Flying`], flown by [`fly_projectiles`] with the host's ray): it lands when it has flown from its source to the
    /// target point, or to the homing target where it stands now (the exe re-reads the destination each update,
    /// 0x007E7120), or is stopped by the level; a ballistic row flies its solved arc (`launch_angle`, `wide_angle` the high one) and is
    /// clamped onto the target point, or removed at the launch when it cannot reach it (DAOLib dev/EFFECTS.md, "Flight integration"). With no tables at hand it lands at once. The
    /// handler discards the area it looks up and the projectile manager's add (0x00679EA0) is given none (objects.md, "A projectile
    /// is put in no area", read 2026-10-29 by lib-agent-2), so its start takes the controlled creature's ([`Functions::add_projectile`]);
    /// its flight's wall sweep (0x007E8C10) meets the current area's scene, the host's to draw and sweep.
    pub(crate) fn fire_projectile(
        &mut self,
        kind: i32,
        source: Vec3,
        point: Vec3,
        target: u32,
        crust: i32,
        wide_angle: bool,
        event_target: u32,
    ) -> u32 {
        if kind == 0 {
            return OBJECT_INVALID;
        }
        self.add_projectile(kind, OBJECT_INVALID, source, |p| {
            p.point = point;
            p.target = target;
            p.crust = crust;
            p.wide_angle = wide_angle;
            p.event_target = event_target;
            p.flying = Flying::new(source).with_wide_angle(wide_angle);
            // The handler's `+0x448 = 2` (0x00661E22): flying from its making.
            p.launched = true;
        })
    }

    /// A projectile of prj_base row `kind` made (`CProjectile::New` 0x00679670, the constructor 0x007E8410: owner, target and
    /// event target -1 at 0x007E8574..0x007E8580; hook, crust and base item 0 at 0x007E8522..0x007E853A; not launched, +0x448
    /// 0 at 0x007E8568), `set` writing what its maker writes, and added (`CProjectileManager::AddProjectile` 0x00679EA0) at
    /// `source`. Its area is the one `CProjectile::Start` (0x007E8700, from `StartProjectile` 0x00679B10 at its load's end) writes
    /// at +0x254 (0x007E8728): `area` where it is one, else the controlled creature's (`GetControlledCreatureArea` 0x005D6B30 at
    /// 0x007E8717), else none, the constructor's. The start writes the id alone: the projectile joins no area's object list
    /// ([`crate::world::creature::nearest::area_by_x`]).
    ///
    /// Left of the start, with the reason. Its model's part is the host's: into the area's scene (`AddModelToArea` 0x007E69B0
    /// at 0x007E8731, [`drawn_projectile`]), HideLaunch's fade to 0 (0x007E875E..0x007E8799), the weapon trails off
    /// (0x007E879F) and the hold node (`AttachToHoldNode` 0x007E6F70 at 0x007E87A6). The slot +0x64 call (0x007E87B2) does
    /// nothing kept. The phase +0x444 = 1 (0x007E8747) has no state here, a projectile being made and started at once; it
    /// also writes over the 2 a failed model load left (`MarkForRemoval` 0x007E6850 from `LoadModel`, which runs before the
    /// start on both of `AddProjectile`'s paths), unless `CProjectileManager::Update` (0x00679D20) saw the 2 first and took
    /// the id off the active list, when `StartProjectile` deletes it unstarted. On the threaded path that is a race of the
    /// load's two tasks against the frame, which the code does not order: `marked_for_removal` keeps the removal.
    pub(crate) fn add_projectile(
        &mut self,
        kind: i32,
        area: u32,
        source: Vec3,
        set: impl FnOnce(&mut Projectile),
    ) -> u32 {
        let flight = self.data.and_then(|d| Flight::read(d, kind));
        // `CProjectile::LoadModel` (0x007E7390, CALL from AddProjectile at 0x00679F7E): a row whose model does not load marks
        // the projectile for removal (the branch at 0x007E746D, MarkForRemoval at 0x007E7471).
        let marked_for_removal = self.data.and_then(|d| d.projectile_model_loads(kind)) == Some(false);
        let last = self.world.now;
        let is_area = |id: u32| self.world.get(id).is_some_and(|a| a.kind == ObjectType::Area);
        let controlled = crate::game::party::player::controlled_area(self.world);
        let area = if is_area(area) {
            area
        } else if is_area(controlled) {
            controlled
        } else {
            OBJECT_INVALID
        };
        let id = self.world.add(ObjectType::Projectile, "", "", area, source);
        if let Some(o) = self.world.get_mut(id) {
            let mut projectile = Projectile {
                kind,
                point: CONSTRUCTED_POINT,
                target: OBJECT_INVALID,
                crust: 0,
                hook: 0,
                wide_angle: false,
                event_target: OBJECT_INVALID,
                owner: OBJECT_INVALID,
                base_item: 0,
                launched: false,
                impact: None,
                flight,
                flying: Flying::new(source),
                hits: Vec::new(),
                last,
                landed: false,
                marked_for_removal,
            };
            set(&mut projectile);
            o.projectile = Some(projectile);
        }
        id
    }
}

/// `CProjectile::AttachToHoldNode` (0x007E6F70), where a started projectile's model is put. With its owner (+0x4BC), the
/// owner's model and its hold node (`GetCasterHoldNode` 0x007E6DA0: the owner's crust hook +0x4B4 where that is not 0,
/// else its `Prop01`) it is made that node's child at this place in the node's frame: the unit z (`Math::Vector4f::UnitZW`
/// 0x0053DD30) scaled by the projectile's offset +0x4F0 (`ScaledXYZ` 0x00462010 at 0x007E701B), so (0, 0, `offset`). The
/// offset is an attack's main hand's `ProjectileOffset` (`Functions::weapon_projectile_offset`) and 0 for every other
/// projectile (the constructor's, which an ability's load and a placeable's leave).
///
/// The rest of the function is where its state is kept. With no owner, model or node the projectile is put at its source
/// instead (+0x4D0, `SetPosition` at 0x007E705D): a script's, which has no owner and is made at its source
/// (`Functions::add_projectile`). Its crust effect +0x4AC, where not 0, is then placed on it at scale 1 and kept at +0x480
/// (0x007E7062..0x007E70A7): the host's, from [`Projectile::crust`] and an attack's `Shot::crust`. Last, the state +0x448
/// goes from 0 to 1, held (0x007E70BA..0x007E70C2): `Shot::held`, and a script's projectile, made at 2, keeps its 2.
///
/// Left, each with its load. An ability's projectile (command type 0x19) is drawn only from its launch (the app's
/// scripting/abilities.rs makes it there, released from the hold node's place), so it is not shown held and the
/// ammunition's crust an archer's ability gives it (`ITEM_CRUST`, 0x006B7087) is not placed: its making at the load is
/// `OnAnimEventProjectileLoad`'s (0x006B6F60). A placeable's is not drawn held on its owner: nothing raises the event
/// that makes it ([`Functions::placeable_on_anim_event_projectile_load`]).
pub fn attach_to_hold_node(offset: f32) -> Vec3 {
    Vec3::Z * offset
}

/// A projectile a script fired, as the `CProjectile` (0x007E8410) keeps what the script handler
/// writes (DAOLib dev/script_commands/objects.md): its prj_base row (+0x4A4), the target point
/// (+0x4E0) and object (+0x4C0, none for FireProjectile), the crust effect (+0x4AC, the effect the start 0x007E7062
/// makes and keeps at +0x480), the wide angle (+0x4B9), the event target (+0x4C4), the custom impact event (+0x4F4,
/// SetProjectileImpactEvent's), its flight and where it is, and whether it has landed. Its source position (+0x4D0) is the object's position. The
/// caster's crust hook (+0x4B4, read only by the hold-node function 0x007E6DA0) keeps the constructor's 2 and is not
/// kept here: a script projectile has no caster (owner +0x4BC -1), so no hold node, and its model sits at its source
/// (objects.md, "The crust is two fields", read 2026-10-29 by lib-agent-2).
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    pub kind: i32,
    pub point: Vec3,
    pub target: u32,
    pub crust: i32,
    /// The crust hook it sticks to (+0x4A8): 0 as the constructor leaves it (0x007E8522, EBX zeroed at 0x007E847C), written when its
    /// load ends with a target (`projectile_manager::start_hook`, 0x00679B10), and made 1 by a read of its destination that
    /// finds the target's model without it (`cast::get_destination`, 0x007E6F4A); the look-at tries it first (0x006CAD18).
    pub hook: u32,
    pub wide_angle: bool,
    pub event_target: u32,
    /// The object that made it (+0x4BC): -1 as constructed and for a script's (`FireProjectile` writes none); a shooting
    /// placeable's id (`CCPlaceable::OnAnimEventProjectileLoad` 0x00751410, the store at 0x00751536).
    pub owner: u32,
    /// The base item of the item it was made from (+0x4B0): 0 as constructed; a shooting placeable's item's (0x00751540).
    pub base_item: i32,
    /// Flying (+0x448 is 2, the one state `CProjectile::Update` 0x007E9630 flies, the case at 0x007E9660): a script's from its
    /// making (0x00661E22); one made at a "Projectile Load" is held, the constructor's 0 (0x007E8568), until its launch
    /// (`CCObject::RaiseProjectileLaunched` 0x006985A0, the store at 0x006985C6).
    pub launched: bool,
    pub impact: Option<EventData>,
    /// The row's flight, none where no tables were at hand (the projectile then lands on its first update).
    pub flight: Option<Flight>,
    pub flying: Flying,
    /// The objects it has struck on its way (the hit list, +0x498): each is struck once.
    pub hits: Vec<u32>,
    /// The game time of its last update.
    pub last: f64,
    pub landed: bool,
    /// Marked for removal (+0x444 = 2, `CProjectile::MarkForRemoval` 0x007E6850): its model did not load, so the manager
    /// takes it away at its next update, with no flight and no impact.
    pub marked_for_removal: bool,
}

impl Projectile {
    /// Flying (+0x448 is 2, the one state `CProjectile::Update` 0x007E9630 flies): launched, not landed and not marked for
    /// removal.
    pub fn in_flight(&self) -> bool {
        self.launched && !self.landed && !self.marked_for_removal
    }
}

/// The projectile of `o` whose model is drawn while the area `shown` is: one in flight ([`Projectile::in_flight`]: its model
/// is the one `LoadModel` 0x007E7390 loads and the launch 0x007E80E0 plays), in the area shown: its start puts the model in
/// the scene (+0x62C) of the area it takes (`CProjectile::AddModelToArea` 0x007E69B0, CALL at 0x007E8731: a placeable's own,
/// else the controlled creature's, which is a script's). One in no area is drawn too, for a host with no areas: the exe puts
/// that model in no scene (the `JZ` at 0x007E69D9), a case play does not reach, a script firing only while a creature is
/// controlled in an area. None for any other object.
pub fn drawn_projectile(o: &crate::world::state::object::Object, shown: Option<u32>) -> Option<&Projectile> {
    let shown = shown.unwrap_or(OBJECT_INVALID);
    o.projectile
        .as_ref()
        .filter(|p| p.in_flight() && (o.area == OBJECT_INVALID || o.area == shown))
}

/// What `CProjectile::Arrive` (0x007E90B0) does with the object a projectile ends on ([`arrive`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectileArrival {
    /// It is made a child of the object's hook node (`StickInTarget` 0x007E79D0, [`stick_in_target`]).
    pub stick: bool,
    /// The event the object plays for it (its slot +0xD8), at the projectile's place; none where it plays nothing.
    pub impact_sound: Option<String>,
}

/// `CProjectile::Arrive` (0x007E90B0, from `UpdateFlying` 0x007E9170 at 0x007E961E as a flight ends: a swept stop, a step
/// under a micron, or a straight row within 1 cm of its destination): what the projectile of prj_base row `row` does with
/// the object it ends on, `ended_on`, its +0x4C0: its target, which a miss has cleared (`ScatterMissAim` 0x007E79C1), or
/// the object whose shape stopped it (0x007E949B; a wall leaves no object's id there). None where no such object is
/// (`GetObjectById` at 0x007E90D9, the `JZ` 0x007E90E2): a miss's flight, a wall, a target gone.
///
/// In the function's order:
/// - the impact is raised with no hit list (`RaiseImpact` 0x007E89F0 at 0x007E90B7): an arrow's strike
///   ([`crate::game::swing::fly_arrows`]), an ability's [`crate::game::combat::ability::queue_ability_cast_impact`], a script's `land_projectiles`;
/// - its weapon trails go off (0x007E7FC0 with 0) and the effect placed on it (+0x480, its crust) is stopped, not at
///   once, so it plays its cessation (`StopAttachedEffect` 0x007E6860: `VfxManager::Remove` 0x0079EAE0 with 0): the
///   host's, on its drawing;
/// - with the object, it sticks in it only where the row's `ImpactTimeout` (the cache entry's +0x34) is above 0
///   (`FLDZ / FCOMP / TEST AH,0x5 / JP` at 0x007E90F5..0x007E90FF: 0, a negative and a NaN do not stick), so a bolt
///   that does not stay is not attached; then the row's `SoundMatType` (column 0x35DB27AA of table 4, prj_base, read as an
///   int at 0x007E912A) is handed to the object's slot +0xD8 with the projectile's new place (0x007E9147), which plays
///   its impact ([`crate::audio::materials::play_impact_sound`]) whatever the attack's result was; a row without the
///   cell plays nothing (`JZ` 0x007E9131);
/// - its flight sound (+0x484) is stopped (0x007E9155) and its state (+0x448) becomes 3, the stay (the host's).
///
/// An arrow's and an ability's projectile ask this. A script's (`FireProjectile`, `FireHomingProjectile`) does not yet:
/// [`land_projectiles`] destroys its object as it lands and keeps no record of what stopped it, so it neither sticks in
/// nor sounds on the object it ends on.
pub fn arrive(data: &dyn Data, world: &World, row: i32, ended_on: u32) -> Option<ProjectileArrival> {
    let object = world.get(ended_on)?;
    let stick = data
        .m2da_float(PROJECTILES_TABLE, "ImpactTimeout", row, "")
        .is_some_and(|timeout| timeout > 0.0);
    let impact_sound = data
        .m2da_int(PROJECTILES_TABLE, "SoundMatType", row, "")
        .and_then(|material| crate::audio::materials::play_impact_sound(data, object, material));
    Some(ProjectileArrival { stick, impact_sound })
}

/// The two nodes of a projectile's model that `StickInTarget` measures, as world places (each node's transform of the origin,
/// the slot +8 calls at 0x007E7B61 and 0x007E7B71): `spawnhook` and `impacthook` (the names at 0x00C11830 and 0x00C11834).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickHooks {
    pub spawn: Vec3,
    pub impact: Vec3,
}

/// `CProjectile::StickInTarget` (0x007E79D0, from `CProjectile::Arrive` 0x007E90B0): the place and turn a projectile is given
/// in its target's hook node (`GetTargetHookNode` 0x007E6F00) as it is made that node's child (the model's slot +0xF0 at
/// 0x007E7CC4, whose answer is the stuck byte +0x441). `hook_turn` is the hook node's world turn (its slot +0x14, 0x007E7B97)
/// and `turn` the projectile's own (`AnimBase::GetOrientation` 0x00A5CD00).
///
/// A model lacking either node is put at the hook's origin unturned, the (0, 0, 0) and identity the code starts from
/// (0x007E7A54..0x007E7A82, the branch at 0x007E7B1D). With both, the offset is the spawnhook's place less the impacthook's
/// (`SubHomogeneous` 0x004D4750), or, for an attack result of 5 (blocked) or 3 (miss) (`GetAttackRecord` 0x007E68A0, the
/// tests at 0x007E7BF8..0x007E7C00: `blocked_or_missed`), the projectile's position (+0x120) less its destination
/// (`GetDestination` 0x007E7120, `destination`); the offset is turned by the hook's inverse turn (the conjugate, 0x007E7BAA..
/// 0x007E7BD6, `RotateVector` 0x004CB6D0) and the turn is that inverse times its own (`Quaternion::Multiply` 0x004CB640).
pub fn stick_in_target(
    hook_turn: crate::math::Quat,
    turn: crate::math::Quat,
    hooks: Option<StickHooks>,
    blocked_or_missed: bool,
    position: Vec3,
    destination: Vec3,
) -> (Vec3, crate::math::Quat) {
    let Some(hooks) = hooks else {
        return (Vec3::ZERO, crate::math::Quat::IDENTITY);
    };
    let inverse = hook_turn.conjugate();
    let offset = if blocked_or_missed {
        position - destination
    } else {
        hooks.spawn - hooks.impact
    };
    (inverse.rotate(offset), inverse * turn)
}

/// Every projectile a script fired flown to the game time now (`CProjectile::UpdateFlying`, 0x007E9170): its destination
/// re-read, its step swept by the host's `ray(from, to, mask)` (the level's, 0x007E8C10; a script projectile has no caster,
/// so no space of one to skip: `CProjectile::New` 0x00679670 takes none, the constructor stores -1 at +0x4BC, 0x007E8574, and
/// `FireProjectile` 0x00661C70 writes none), and its flight ended on a stop or an arrival, the projectile left where it is to
/// land ([`land_projectiles`]). One flown over 1000 m is removed with no impact before it flies again (0x007E9630); the
/// step that took it past is flown as any other. The host runs this before the
/// world's events are taken, in each frame the projectile manager is updated ([`World::projectile_update_secs`]: not paused,
/// and game time passed). `objects` is the host's `World::RaycastObjectIds`
/// (0x00648FC0) for the dynamic part: the ids of the objects whose shapes the mask meets along a segment, given the world as it
/// stands.
pub fn fly_projectiles(
    world: &mut World,
    ray: &mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>,
    objects: &mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
) {
    let now = world.now;
    for id in world.ids() {
        let Some(p) = world.get(id).and_then(|o| o.projectile.clone()) else {
            continue;
        };
        if p.marked_for_removal {
            world.destroy(id);
            continue;
        }
        // `CProjectile::Update` (0x007E9630) flies only one launched (+0x448 = 2): a held one stays as it was made. One
        // that has landed has arrived (state 3), its impact raised by `Arrive`: here it waits for `land_projectiles` to
        // raise it, and is not taken away before.
        if p.landed || !p.launched {
            continue;
        }
        // `CProjectile::Update` (0x007E9630) first begins the cessation of one flown over 1000 m: it is removed with no
        // flight and no impact.
        if p.flying.flown_too_far() {
            world.destroy(id);
            continue;
        }
        let mut hook = p.hook;
        let aim = crate::game::cast::get_destination(world, p.target, &mut hook, p.point);
        let from = world.get(id).map_or(p.flying.at, |o| o.position);
        let mut flying = p.flying;
        let dt = (now - p.last).max(0.0) as f32;
        let (stop, arrived) = match &p.flight {
            Some(flight) => flying.update(
                flight,
                dt,
                aim,
                0.0,
                // The static ray's hit on an object stops it unless the object is its target (+0x4C0) or its caster
                // (+0x4BC) (0x007E8CF9..0x007E8D07).
                p.owner,
                p.target,
                &mut || world.random.crt_rand(),
                &mut *ray,
            ),
            None => flying.finish(
                aim,
                None,
                0.0,
                OBJECT_INVALID,
                p.target,
                &mut || world.random.crt_rand(),
                &mut *ray,
            ),
        };
        // A launch that found no arc marks it for removal (0x007E6850): it goes with no impact.
        if arrived && stop.is_none() && flying.unreachable() {
            world.destroy(id);
            continue;
        }
        // The second part of the sweep (0x007E8C10), for a row with DynamicCollisions and where no static shape stopped it:
        // the objects its step passes through, each struck once, which the impact event names.
        // Only an update that flew a step sweeps: the launch's (`UpdateFlying` calls `Launch` and returns, 0x007E918A) and a
        // frame of no time do not reach the sweep.
        let stepped = p.flying.launched() && dt > 0.0;
        let passed = match (&p.flight, stop.is_none() && stepped) {
            (Some(flight), true) if flight.dynamic_collisions => {
                raycast_object_ids(&mut *objects, world, from, flying.at, flight.width, &p)
            }
            _ => Vec::new(),
        };
        // The sweep raises the impact itself (0x007E900D), before `UpdateFlying` moves the projectile (`SetPosition`
        // 0x007E94BA) and turns its model (0x007E95E0): the event's place and direction are those the step began with.
        if !passed.is_empty() {
            raise_impact(world, id, &passed);
        }
        if let Some(o) = world.get_mut(id) {
            o.position = flying.at;
            if let Some(p) = o.projectile.as_mut() {
                p.flying = flying;
                p.hook = hook;
                p.last = now;
                p.landed = stop.is_some() || arrived;
                // The ids struck join the hit list after the impact (0x007E9012..0x007E9087).
                p.hits.extend(&passed);
            }
        }
    }
}

/// The objects a step from `from` to `to` passes through that the hit list does not hold yet (`CProjectile::SweepCollision`
/// 0x007E8C10, part 2): `World::RaycastObjectIds` (0x00648FC0, called with the mask pushed at 0x007E8D5A and the
/// segment at 0x007E8D5F) under [`DYNAMIC_MASK`] along the step (0x007E8D71), and, for a
/// model wider than [`SIDE_RAYS_OVER`] (0x007E8D87), along two more, each shifted `width` to either side of the step
/// across its direction (`normalize(normalize(direction).cross(UnitZ))`, 0x007E8DA5 and 0x007E8DFB), the ids merged without
/// repeats (0x00648FC0 appends one only where `VectorIndexOf` does not find it). Then the ids in `p`'s hit list (+0x498), its
/// target (+0x4C0) and its caster (+0x4BC) are taken out (`VectorRemoveValue`, 0x007E8FB6..0x007E8FF4);
/// a script projectile has no caster (-1, which no object is). `objects` is the host's `RaycastObjectIds`: the ids of the
/// objects whose shapes the mask meets along the segment, in the order the scene reports them.
fn raycast_object_ids(
    objects: &mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
    world: &World,
    from: Vec3,
    to: Vec3,
    width: f32,
    p: &Projectile,
) -> Vec<u32> {
    let mut found: Vec<u32> = Vec::new();
    let mut cast = |a: Vec3, b: Vec3, found: &mut Vec<u32>| {
        for id in objects(world, a, b, DYNAMIC_MASK) {
            if !found.contains(&id) {
                found.push(id);
            }
        }
    };
    cast(from, to, &mut found);
    // The f32 width against the double (`FLD float` / `FCOMP double` at 0x007E8D76..0x007E8D7C; not above it, or a NaN, casts
    // no side rays: `TEST AH,0x41` / `JNZ` at 0x007E8D84).
    if f64::from(width) > SIDE_RAYS_OVER {
        // `Vector3::Normalized` (0x00451A30) of the step (0x007E8DA5), crossed with `UnitZ` (0x007E8DAA..0x007E8DF7) and
        // normalized again (0x007E8DFB): across the step, level; (1, 0, 0) where either is too short to have a direction.
        let side = (to - from).normalized().cross(Vec3::Z).normalized() * width;
        for shift in [side, -side] {
            cast(from + shift, to + shift, &mut found);
        }
    }
    found.retain(|id| !p.hits.contains(id) && *id != p.target && *id != p.owner);
    found
}

/// The mask of the dynamic sweep's `RaycastObjectIds` (the push at 0x007E8D5A and 0x007E8E14).
pub const DYNAMIC_MASK: u32 = 0x20002;

/// A model's width at most this casts no side rays (the double at 0x00AE7D70, compared at 0x007E8D7C with the f32 width
/// widened: a width of 0.1f32, just above the double, casts them).
const SIDE_RAYS_OVER: f64 = 0.1;

/// `CProjectile::RaiseImpact` with a hit list (0x007E87C0): `EVENT_TYPE_ATTACK_IMPACT` to the projectile's event target, object 0
/// the target and objects 1 and up the ids struck, due now. A script projectile has no attack record (result 0), and a result of
/// 0, 3 or 5 sends the event to no one else.
fn raise_impact(world: &mut World, projectile: u32, struck: &[u32]) {
    let now = world.now;
    let Some(o) = world.get(projectile) else { return };
    let (area, at, Some(p)) = (o.area, o.position, o.projectile.clone()) else {
        return;
    };
    if world.object(p.event_target).is_none() {
        return;
    }
    let event = impact_event(projectile, &p, area, at, Some(struck));
    // AddEventDeltaTime(0, 0, ...), the CALLs at 0x007E8935 and 0x007E89A7 (0x007E87C0): a queued event.
    world.queue_delayed_to(
        p.event_target,
        crate::scripting::events::Queued {
            at: now,
            event,
            script: None,
        },
    );
}

/// The default impact event of a script projectile at `at` (see [`land_projectiles`]): objects 1 and up the ids `struck`, or with
/// no hit list (a landing, not a sweep's hits) the attack record's target (`JNZ` at 0x007E88A8 on the list pointer; 0x007E88AA
/// pushes record[1]), which a script projectile's record is born with as -1 (0x00697254-0x00697264).
fn impact_event(id: u32, p: &Projectile, area: u32, at: Vec3, struck: Option<&[u32]>) -> EventData {
    let mut e = EventData::new(ATTACK_IMPACT);
    e.creator = id;
    e.target = p.event_target;
    e.objects = vec![p.event_target];
    match struck {
        Some(ids) => e.objects.extend(ids),
        None => e.objects.push(OBJECT_INVALID),
    }
    // No maker of a `Projectile` writes the attack record, which is born {0, -1, -1}
    // (0x00697254-0x00697264): int 0 its [0], int 1 its [8] (-1) (0x007E8848-0x007E885C). FireProjectile (0x00661C70)
    // writes none of it, read. Int 2 is the projectile's base item +0x4B0 (0x007E8861): the constructor's 0 for a
    // script's, the item's for a placeable's (0x00751540).
    e.ints = vec![0, -1, p.base_item];
    // Location 0 is where it is (+0x120), location 1 the model's Y axis (`GetYAxis` 0x004CBD30 of `GetModelRotation`
    // 0x007E6D80): the flight's direction.
    let heading = p.flying.heading();
    e.locations = vec![
        crate::game::commands::Location {
            area,
            position: at,
            facing: 0.0,
            orientation: None,
        },
        crate::game::commands::Location {
            area,
            orientation: Some(heading),
            ..Default::default()
        },
    ];
    e
}

/// The projectiles whose flight has ended land (the impact, 0x007E89F0, objects.md): each where it stopped, then is destroyed
/// at once; the exe keeps it `ImpactTimeout` seconds (0 on every spell row read) and plays its cessation
/// (EFFECTS.md:482-528): left for the visuals, not this port step. The event goes to the event
/// target, looked up with `GetObjectById`; with none (OBJECT_INVALID, the default, or an area,
/// the module or the party) nothing is sent, since a script projectile has no owner to fall back
/// on. A custom event of a type not 0 is sent in place of the default, its creator the
/// projectile, nothing added to it. The default is EVENT_TYPE_ATTACK_IMPACT (29, 0x007E87C0):
/// creator the projectile, object 0 the event target, ints 0 to 2 the attack record's result and
/// damage effect and the projectile's +0x4B0, location 0 where it is and location 1 an
/// orientation. A script projectile has no attack record, so object 0 stands alone and ints 0 and 1 are 0 and -1 (the
/// record's born values, 0x00697254; FireProjectile's handler leaves the record alone), int 2 being its base item (+0x4B0,
/// 0x007E8861: 0 for a script's, not nType; a placeable's item's);
/// location 1's orientation is the model's Y axis, the flight's direction (0x007E6D80). A result of 0 (COMBAT_RESULT_INVALID),
/// 3 or 5 sends it to no one else.
/// Both are queued due now, as `AIMaster::AddEventDeltaTime(0, 0, ...)` queues them.
pub(crate) fn land_projectiles(world: &mut World) {
    let now = world.now;
    let mut due: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .and_then(|o| o.projectile.as_ref())
                .is_some_and(|p| p.landed)
        })
        .collect();
    due.sort_unstable();
    for id in due {
        let Some(o) = world.get(id) else { continue };
        let (area, Some(p)) = (o.area, o.projectile.clone()) else {
            continue;
        };
        let at = o.position;
        if world.object(p.event_target).is_some() {
            let event = match p.impact.clone().filter(|e| e.kind != 0) {
                Some(mut e) => {
                    e.creator = id;
                    e
                }
                None => impact_event(id, &p, area, at, None),
            };
            // AddEventDeltaTime(0, 0, ...) in `CProjectile::RaiseImpact` (0x007E89F0, the CALL at 0x007E8A6C): a queued event.
            world.queue_delayed_to(
                p.event_target,
                crate::scripting::events::Queued {
                    at: now,
                    event,
                    script: None,
                },
            );
        }
        world.destroy(id);
    }
}

/// script.ldf's `EVENT_TYPE_ATTACK_IMPACT`.
const ATTACK_IMPACT: i32 = 29;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::projectile::LONGEST_FLIGHT;
    use crate::math::Quat;
    use std::f32::consts::FRAC_PI_2;

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    fn near_turn(a: Quat, b: Quat) -> bool {
        a.to_array().iter().zip(b.to_array()).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    /// A quarter turn about z.
    fn quarter() -> Quat {
        Quat::from_rotation_z(FRAC_PI_2)
    }

    /// A model's two nodes, spawnhook a metre along +x of impacthook.
    const HOOKS: StickHooks = StickHooks {
        spawn: Vec3::new(5.0, 2.0, 1.0),
        impact: Vec3::new(4.0, 2.0, 1.0),
    };

    /// Cells by (worksheet number, or the table's file where it is read by name; row; column in lower case).
    #[derive(Default)]
    struct Cells {
        ints: std::collections::HashMap<(String, i32, String), i32>,
        floats: std::collections::HashMap<(String, i32, String), f32>,
        texts: std::collections::HashMap<(String, i32, String), String>,
    }

    impl Cells {
        fn key(table: i32, file: &str, row: i32, column: &str) -> (String, i32, String) {
            let table = if file.is_empty() {
                table.to_string()
            } else {
                file.to_owned()
            };
            (table, row, column.to_ascii_lowercase())
        }

        fn int(mut self, table: &str, row: i32, column: &str, v: i32) -> Self {
            self.ints.insert((table.into(), row, column.to_ascii_lowercase()), v);
            self
        }

        fn float(mut self, table: &str, row: i32, column: &str, v: f32) -> Self {
            self.floats.insert((table.into(), row, column.to_ascii_lowercase()), v);
            self
        }

        fn text(mut self, table: &str, row: i32, column: &str, v: &str) -> Self {
            self.texts
                .insert((table.into(), row, column.to_ascii_lowercase()), v.into());
            self
        }
    }

    impl Data for Cells {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            self.ints.get(&Self::key(table, file, row, column)).copied()
        }

        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            self.floats.get(&Self::key(table, file, row, column)).copied()
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
            self.texts.get(&Self::key(table, file, row, column)).cloned()
        }
    }

    /// Fixture: a prj_base row, its sound material, a chest's material type and the sound material that turns into, and
    /// a placeable's appearance.
    const ARRIVING_ROW: i32 = 4;
    const SOUND_MATERIAL: i32 = 21;
    const CHEST_MATERIAL: i32 = 5;
    const CHAIN: i32 = 12;
    const CRATE: i32 = 40;

    /// The sound tables of the fixture, and prj_base's row with the `timeout` and the `material` given.
    fn arriving(timeout: Option<f32>, material: Option<i32>) -> Cells {
        let prj = PROJECTILES_TABLE.to_string();
        let mut t = Cells::default()
            .int("materialtypes", CHEST_MATERIAL, "Sound_MatType", CHAIN)
            .text("sound_item_materials", CHAIN, "Label", "Armor-Chain")
            .text("sound_item_materials", SOUND_MATERIAL, "Label", "Arrow")
            .text("sound_weapon_hits", SOUND_MATERIAL, "Armor-Chain", "hits/arrow/chain")
            .text("sound_weapon_hits", SOUND_MATERIAL, "Unknown", "hits/arrow/unknown")
            .text("placeable_types", CRATE, "Arrow", "crate/arrow");
        if let Some(timeout) = timeout {
            t = t.float(&prj, ARRIVING_ROW, "ImpactTimeout", timeout);
        }
        if let Some(material) = material {
            t = t.int(&prj, ARRIVING_ROW, "SoundMatType", material);
        }
        t
    }

    /// A world with a creature in chain, a placeable of the fixture's appearance, and their area.
    fn ended_on() -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        world
            .get_mut(creature)
            .expect("the creature")
            .creature
            .slot_looks
            .material[0] = CHEST_MATERIAL;
        let placeable = world.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        world.get_mut(placeable).expect("the placeable").appearance = CRATE;
        (world, creature, placeable, area)
    }

    /// `Arrive` (0x007E90B0): with no object at +0x4C0 (`GetObjectById` none at 0x007E90D9, the `JZ` 0x007E90E2: a miss's
    /// cleared target, a wall, a target gone) the stick and the impact's sound are both skipped.
    #[test]
    fn arrive_0x007e90b0_does_nothing_with_no_object_ended_on() {
        let (mut world, creature, _, _) = ended_on();
        let t = arriving(Some(3.0), Some(SOUND_MATERIAL));
        assert_eq!(arrive(&t, &world, ARRIVING_ROW, OBJECT_INVALID), None);
        assert!(arrive(&t, &world, ARRIVING_ROW, creature).is_some());
        world.destroy(creature);
        assert_eq!(arrive(&t, &world, ARRIVING_ROW, creature), None);
    }

    /// `Arrive` (0x007E90B0) sticks the projectile in the object only where the row's ImpactTimeout is above 0 (`FLDZ /
    /// FCOMP [entry+0x34] / TEST AH,0x5 / JP` at 0x007E90F5..0x007E90FF): 0, a negative timeout and a NaN do not stick.
    #[test]
    fn arrive_0x007e90b0_sticks_only_where_the_impact_timeout_is_above_zero() {
        let (world, creature, _, _) = ended_on();
        let sticks = |timeout: Option<f32>| {
            arrive(&arriving(timeout, None), &world, ARRIVING_ROW, creature)
                .expect("the object")
                .stick
        };
        assert!(sticks(Some(3.0)));
        assert!(sticks(Some(f32::MIN_POSITIVE)));
        assert!(!sticks(Some(0.0)));
        assert!(!sticks(Some(-1.0)));
        assert!(!sticks(Some(f32::NAN)));
        assert!(!sticks(None));
    }

    /// `Arrive` (0x007E90B0) hands the row's SoundMatType (column 0x35DB27AA, 0x007E912A) to the object's slot +0xD8
    /// (0x007E9147): a creature's (`PlayImpactSound` 0x006A0220) plays sound_weapon_hits' cell of that material under its
    /// armour's label.
    #[test]
    fn arrive_0x007e90b0_a_creature_plays_the_rows_material_on_its_armour() {
        let (world, creature, _, _) = ended_on();
        let arrival = arrive(
            &arriving(Some(3.0), Some(SOUND_MATERIAL)),
            &world,
            ARRIVING_ROW,
            creature,
        );
        assert_eq!(
            arrival,
            Some(ProjectileArrival {
                stick: true,
                impact_sound: Some("hits/arrow/chain".to_owned()),
            })
        );
    }

    /// `Arrive` (0x007E90B0) on a placeable (its slot +0xD8 is `CCPlaceable::PlayImpactSound` 0x0074C110): its
    /// placeable_types row's cell under the material's own label in sound_item_materials.
    #[test]
    fn arrive_0x007e90b0_a_placeable_plays_its_own_cell_under_the_materials_label() {
        let (world, _, placeable, _) = ended_on();
        let arrival = arrive(
            &arriving(Some(3.0), Some(SOUND_MATERIAL)),
            &world,
            ARRIVING_ROW,
            placeable,
        )
        .expect("the object");
        assert_eq!(arrival.impact_sound.as_deref(), Some("crate/arrow"));
    }

    /// `Arrive` (0x007E90B0): the slot +0xD8 it calls at 0x007E9147 plays only for a creature (0x006A0220) and a
    /// placeable (0x0074C110); any other object plays nothing, and the stick is decided all the same.
    #[test]
    fn arrive_0x007e90b0_an_object_of_another_kind_plays_nothing() {
        let (mut world, _, _, area) = ended_on();
        let waypoint = world.add(ObjectType::Waypoint, "w", "", area, Vec3::ZERO);
        let arrival = arrive(
            &arriving(Some(3.0), Some(SOUND_MATERIAL)),
            &world,
            ARRIVING_ROW,
            waypoint,
        );
        assert_eq!(
            arrival,
            Some(ProjectileArrival {
                stick: true,
                impact_sound: None,
            })
        );
    }

    /// `Arrive` (0x007E90B0): a row whose SoundMatType cannot be read (`CRules::GetInt` answers 0, the `JZ` 0x007E9131)
    /// skips the slot's call; the stick, decided before it, stands.
    #[test]
    fn arrive_0x007e90b0_a_row_with_no_sound_material_plays_nothing() {
        let (world, creature, _, _) = ended_on();
        let arrival = arrive(&arriving(Some(3.0), None), &world, ARRIVING_ROW, creature);
        assert_eq!(
            arrival,
            Some(ProjectileArrival {
                stick: true,
                impact_sound: None,
            })
        );
    }

    /// `Arrive` (0x007E90B0): both ways out of the ImpactTimeout test meet at 0x007E9109, before the SoundMatType is read,
    /// so a row that does not stay still sounds on the object it ends on.
    #[test]
    fn arrive_0x007e90b0_a_row_that_does_not_stick_still_plays_its_impact() {
        let (world, creature, _, _) = ended_on();
        let arrival = arrive(
            &arriving(Some(0.0), Some(SOUND_MATERIAL)),
            &world,
            ARRIVING_ROW,
            creature,
        );
        assert_eq!(
            arrival,
            Some(ProjectileArrival {
                stick: false,
                impact_sound: Some("hits/arrow/chain".to_owned()),
            })
        );
    }

    /// `AttachToHoldNode` (0x007E6F70): the model is made the hold node's child at `UnitZW` (0, 0, 1) scaled by the offset
    /// +0x4F0 (0x007E7006..0x007E701B, `ScaledXYZ` 0x00462010), in the node's frame: along its z alone, either way, and at
    /// the node's own origin for the 0 every projectile but an attack's has.
    #[test]
    fn attach_to_hold_node_0x007e6f70_is_the_unit_z_scaled_by_the_offset() {
        assert_eq!(attach_to_hold_node(0.5), Vec3::new(0.0, 0.0, 0.5));
        assert_eq!(attach_to_hold_node(-2.0), Vec3::new(0.0, 0.0, -2.0));
        assert_eq!(attach_to_hold_node(0.0), Vec3::ZERO);
    }

    /// `AttachToHoldNode` (0x007E6F70) for a script's projectile (FireProjectile, 0x00661C70): it has no owner (+0x4BC -1, so
    /// `GetObjectById` answers none, the JZ at 0x007E6FB2), and is put at its source +0x4D0 (`SetPosition` at 0x007E705D);
    /// its crust +0x4AC is kept for the effect placed on it (0x007E7062); and its state +0x448, made 2 by the handler
    /// (0x00661E22), is not 0 and stays flying (the JNZ at 0x007E70C0).
    #[test]
    fn a_scripts_projectile_sits_at_its_source_with_its_crust_and_stays_flying() {
        use crate::scripting::{
            machine::{Machine, Op, Script},
            value::Value,
        };
        /// Fixture: the prj_base row and the crust effect the script asks for.
        const ROW: i32 = 3;
        const CRUST: i32 = 1043;
        let source = Vec3::new(1.0, 2.0, 0.5);
        let point = Vec3::new(6.0, 2.0, 0.5);
        let mut world = World::default();
        // The compiler pushes the last argument first, a vector as its three floats, x first.
        let mut ops = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(CRUST)),
        ];
        for v in [point, source] {
            ops.extend(v.to_array().map(|f| Op::Const(Value::Float(f))));
        }
        ops.extend([
            Op::Const(Value::Int(ROW)),
            Op::Action {
                command: crate::scripting::commands::names::FIRE_PROJECTILE,
                args: 6,
            },
            Op::Retn,
        ]);
        let script = std::sync::Arc::new(Script::assemble("fire", ops));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut Functions::new(&mut world))
            .expect("FireProjectile runs");
        let id = match machine.stack().last() {
            Some(Value::Object(id)) => *id,
            other => panic!("FireProjectile answered {other:?}"),
        };
        let o = world.get(id).expect("the projectile");
        assert_eq!(o.position, source);
        let p = o.projectile.as_ref().expect("a projectile");
        assert_eq!((p.owner, p.crust, p.launched), (OBJECT_INVALID, CRUST, true));
    }

    /// A projectile of row `kind` made at `source` with its maker writing nothing, and the world it is in.
    fn constructed(kind: i32, source: Vec3) -> (World, u32) {
        let mut world = World::default();
        let id = Functions::new(&mut world).add_projectile(kind, OBJECT_INVALID, source, |_| {});
        (world, id)
    }

    fn constructed_projectile(world: &World, id: u32) -> &Projectile {
        world.get(id).and_then(|o| o.projectile.as_ref()).expect("a projectile")
    }

    /// `CProjectile::CProjectile` (0x007E8410) builds a `CCObject` of type 9, a projectile (0x007E8440).
    #[test]
    fn c_projectile_0x007e8410_is_an_object_of_type_projectile() {
        let (world, id) = constructed(3, Vec3::ZERO);
        assert_eq!(world.get(id).expect("the object").kind, ObjectType::Projectile);
    }

    /// 0x007E8410: EDI is -1 (0x007E843A), stored to the owner +0x4BC, the target +0x4C0 and the event target +0x4C4
    /// (0x007E8574..0x007E8580).
    #[test]
    fn c_projectile_0x007e8410_has_no_owner_target_or_event_target() {
        let (world, id) = constructed(3, Vec3::ZERO);
        let p = constructed_projectile(&world, id);
        assert_eq!(
            (p.owner, p.target, p.event_target),
            (OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID)
        );
    }

    /// 0x007E8410: the crust hook +0x4A8, the crust +0x4AC and the base item +0x4B0 are EBX, 0 (0x007E8522..0x007E853A).
    #[test]
    fn c_projectile_0x007e8410_has_hook_crust_and_base_item_zero() {
        let (world, id) = constructed(3, Vec3::ZERO);
        let p = constructed_projectile(&world, id);
        assert_eq!((p.hook, p.crust, p.base_item), (0, 0, 0));
    }

    /// 0x007E8410: the wide angle byte +0x4B9 is 0 (0x007E8550).
    #[test]
    fn c_projectile_0x007e8410_is_not_wide_angled() {
        let (world, id) = constructed(3, Vec3::ZERO);
        assert!(!constructed_projectile(&world, id).wide_angle);
    }

    /// 0x007E8410: the target point +0x4E0..+0x4E8 is 0.0 each (0x007E84C4..0x007E84D0).
    #[test]
    fn c_projectile_0x007e8410_aims_at_the_origin() {
        let (world, id) = constructed(3, Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(constructed_projectile(&world, id).point, Vec3::ZERO);
    }

    /// 0x007E8410: the custom impact event +0x4F4 is 0 (0x007E855C): none.
    #[test]
    fn c_projectile_0x007e8410_has_no_custom_impact_event() {
        let (world, id) = constructed(3, Vec3::ZERO);
        assert_eq!(constructed_projectile(&world, id).impact, None);
    }

    /// 0x007E8410: the state +0x448 is 0 (0x007E8568), held, not launched; so it is not in flight.
    #[test]
    fn c_projectile_0x007e8410_is_not_launched() {
        let (world, id) = constructed(3, Vec3::ZERO);
        let p = constructed_projectile(&world, id);
        assert!(!p.launched);
        assert!(!p.in_flight());
    }

    /// 0x007E8410: the hit list's vector (+0x494, 0x007E849F) is built empty.
    #[test]
    fn c_projectile_0x007e8410_has_struck_nothing() {
        let (world, id) = constructed(3, Vec3::ZERO);
        assert!(constructed_projectile(&world, id).hits.is_empty());
    }

    /// 0x007E8410 zeroes the row +0x4A4 (0x007E8516) and the source +0x4D0 (0x007E84A6..0x007E84B9); its maker
    /// (`CProjectile::New` 0x00679670, `AddProjectile` 0x00679EA0) writes both, so the projectile has the row and place given.
    #[test]
    fn c_projectile_0x007e8410_takes_its_makers_row_and_source() {
        let source = Vec3::new(1.0, 2.0, 3.0);
        let (world, id) = constructed(7, source);
        assert_eq!(world.get(id).expect("the object").position, source);
        assert_eq!(constructed_projectile(&world, id).kind, 7);
    }

    /// 0x007E8410: the maker's writes come after the constructor's, so a setter's values stand over its defaults.
    #[test]
    fn c_projectile_0x007e8410_defaults_are_written_over_by_its_maker() {
        let mut world = World::default();
        let id = Functions::new(&mut world).add_projectile(3, OBJECT_INVALID, Vec3::ZERO, |p| {
            p.owner = 9;
            p.crust = 2;
        });
        let p = constructed_projectile(&world, id);
        assert_eq!((p.owner, p.crust, p.target), (9, 2, OBJECT_INVALID));
    }

    /// A world with an area, a creature in it as the event target, and a projectile at (1, 2, 3) of base item `base_item`
    /// whose flight has ended, so the next drain lands it with no hit list (`Arrive` 0x007E90B0): (world, projectile, event
    /// target, area).
    fn impacting(base_item: i32) -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let receiver = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let id = Functions::new(&mut world).add_projectile(3, area, Vec3::new(1.0, 2.0, 3.0), |p| {
            p.event_target = receiver;
            p.base_item = base_item;
            p.landed = true;
        });
        (world, id, receiver, area)
    }

    /// The events due that the projectile made, each with its receiver and due time.
    fn raised(world: &mut World, projectile: u32) -> Vec<(u32, f64, EventData)> {
        let mut found = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            if q.event.creator == projectile {
                found.push((to, q.at, q.event));
            }
        }
        found
    }

    /// The one event a landing with no hit list raises.
    fn landing_impact(world: &mut World, projectile: u32) -> EventData {
        let mut found = raised(world, projectile);
        assert_eq!(found.len(), 1, "{found:?}");
        found.remove(0).2
    }

    /// A frame in which the sweep passes through nothing.
    fn clear_frame(world: &mut World) {
        frame(world, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    }

    /// A projectile flying along +x, launched and flown one clear step, whose next step's sweep passes through `struck`
    /// (`SweepCollision` 0x007E8C10 raises the impact with that hit list): (world, projectile, receiver, the events it
    /// raised).
    fn swept(struck: &[u32]) -> (World, u32, u32, Vec<(u32, f64, EventData)>) {
        let (mut world, id, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
        clear_frame(&mut world);
        clear_frame(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| struck.to_vec());
        let found = raised(&mut world, id);
        (world, id, receiver, found)
    }

    /// The one event of [`swept`].
    fn swept_impact(struck: &[u32]) -> (World, u32, u32, EventData) {
        let (world, id, receiver, mut found) = swept(struck);
        assert_eq!(found.len(), 1, "{found:?}");
        (world, id, receiver, found.remove(0).2)
    }

    /// `CProjectile::RaiseAttackImpact` (0x007E87C0): the event is EVENT_TYPE_ATTACK_IMPACT (0x1D at 0x007E8829), its creator
    /// the projectile's own id (+0x24, 0x007E8830..0x007E8835).
    #[test]
    fn raise_attack_impact_0x007e87c0_is_an_attack_impact_from_the_projectile() {
        let (mut world, id, _, _) = impacting(0);
        let e = landing_impact(&mut world, id);
        assert_eq!((e.kind, e.creator), (ATTACK_IMPACT, id));
        let (_, id, _, e) = swept_impact(&[40]);
        assert_eq!((e.kind, e.creator), (ATTACK_IMPACT, id));
    }

    /// 0x007E87C0: object 0 is the event target +0x4C4 (0x007E8838..0x007E8843), with a hit list or without.
    #[test]
    fn raise_attack_impact_0x007e87c0_object_0_is_the_event_target() {
        let (mut world, id, receiver, _) = impacting(0);
        assert_eq!(landing_impact(&mut world, id).objects[0], receiver);
        let (_, _, receiver, e) = swept_impact(&[40, 41]);
        assert_eq!(e.objects[0], receiver);
    }

    /// 0x007E87C0: ints 0 and 1 are the attack record's [0] and [8] (0x007E8848..0x007E885C), a record nothing writes
    /// for a script's or placeable's projectile: its born 0 and -1 (0x00697258..0x00697264).
    #[test]
    fn raise_attack_impact_0x007e87c0_ints_0_and_1_are_the_records_born_values() {
        let (mut world, id, _, _) = impacting(0);
        assert_eq!(landing_impact(&mut world, id).ints[..2], [0, -1]);
        let (_, _, _, e) = swept_impact(&[40]);
        assert_eq!(e.ints[..2], [0, -1]);
    }

    /// 0x007E87C0: int 2 is the projectile's base item +0x4B0 (0x007E8861..0x007E886C): a placeable's item's, and 0, the
    /// constructor's, for a script's; there are three ints, no more.
    #[test]
    fn raise_attack_impact_0x007e87c0_int_2_is_the_projectiles_base_item() {
        let (mut world, id, _, _) = impacting(7);
        assert_eq!(landing_impact(&mut world, id).ints, [0, -1, 7]);
        let (mut world, id, _, _) = impacting(0);
        assert_eq!(landing_impact(&mut world, id).ints, [0, -1, 0]);
    }

    /// 0x007E87C0: location 0 is the projectile's position +0x120 (0x007E8871..0x007E887C), in its area.
    #[test]
    fn raise_attack_impact_0x007e87c0_location_0_is_where_the_projectile_is() {
        let (mut world, id, _, area) = impacting(0);
        let e = landing_impact(&mut world, id);
        assert_eq!(
            (e.locations[0].area, e.locations[0].position),
            (area, Vec3::new(1.0, 2.0, 3.0))
        );
        // A sweep's: where it is as the sweep raises it (`RaiseImpact` at 0x007E900D), before `UpdateFlying` moves it on
        // (`SetPosition` 0x007E94BA): the place its step began, not where it was made or where the step ends.
        let (mut world, id, _, _) = sweep_world(sweeping(false, true, 0.0), false);
        clear_frame(&mut world);
        clear_frame(&mut world);
        let (before, _) = flown_projectile(&world, id);
        assert_ne!(before, Vec3::ZERO);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![40]);
        let (after, _) = flown_projectile(&world, id);
        assert_ne!(after, before);
        let found = raised(&mut world, id);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].2.locations[0].position, before);
    }

    /// 0x007E87C0: location 1 is the Y axis of the model's rotation (`GetModelRotation` 0x007E6D80, `GetYAxis`
    /// 0x004CBD30, at 0x007E889E): the way it flies, +x here.
    #[test]
    fn raise_attack_impact_0x007e87c0_location_1_is_the_flights_heading() {
        let (_, _, _, e) = swept_impact(&[40]);
        let heading = e.locations[1].orientation.expect("an orientation");
        assert!((heading - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-5, "{heading:?}");
    }

    /// 0x007E87C0: with a hit list, objects 1 and up are its ids in order, one each (the loop 0x007E88BD..0x007E8906).
    #[test]
    fn raise_attack_impact_0x007e87c0_objects_1_up_are_the_hit_list_in_order() {
        let (_, _, receiver, e) = swept_impact(&[42, 40, 41]);
        assert_eq!(e.objects, [receiver, 42, 40, 41]);
    }

    /// 0x007E87C0: with no hit list (the JNZ at 0x007E88A8 not taken), object 1 is the attack record's target (+4,
    /// 0x007E88AA), its born -1, and it is the one object after the event target.
    #[test]
    fn raise_attack_impact_0x007e87c0_without_a_hit_list_object_1_is_the_records_target() {
        let (mut world, id, receiver, _) = impacting(0);
        assert_eq!(landing_impact(&mut world, id).objects, [receiver, OBJECT_INVALID]);
    }

    /// 0x007E87C0: the event is queued to the receiver its caller looked up (+0x4C4), due now (`AddEventDeltaTime(0, 0,
    /// ...)` at 0x007E8935).
    #[test]
    fn raise_attack_impact_0x007e87c0_is_queued_to_the_event_target_due_now() {
        let (mut world, id, receiver, _) = impacting(0);
        world.now = 5.0;
        let found = raised(&mut world, id);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].0, found[0].1), (receiver, 5.0));
        // A sweep's, in the frame that struck.
        let (world, _, receiver, found) = swept(&[40]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].0, found[0].1), (receiver, world.now));
    }

    /// 0x007E87C0: a record result of 0, 3 or 5 skips the walk of the pending list (0x007E8940..0x007E894C), and a
    /// script's or placeable's record is born 0: the attack impact is the one event the projectile raises, to no one else.
    #[test]
    fn raise_attack_impact_0x007e87c0_a_result_of_0_sends_nothing_else() {
        let (mut world, id, receiver, _) = impacting(7);
        let sent: Vec<(u32, i32)> = raised(&mut world, id).iter().map(|(to, _, e)| (*to, e.kind)).collect();
        assert_eq!(sent, [(receiver, ATTACK_IMPACT)]);
        let (_, _, receiver, found) = swept(&[40, 41]);
        let sent: Vec<(u32, i32)> = found.iter().map(|(to, _, e)| (*to, e.kind)).collect();
        assert_eq!(sent, [(receiver, ATTACK_IMPACT)]);
    }

    /// 0x007E87C0: the receiver is looked up by its caller (`GetObjectById` at 0x007E8A16, the JZ at 0x007E8A1F): with no
    /// object at +0x4C4 nothing is raised, by a landing or a sweep.
    #[test]
    fn raise_attack_impact_0x007e87c0_is_not_raised_without_an_event_target() {
        let (mut world, id, receiver, _) = impacting(0);
        world.destroy(receiver);
        assert!(raised(&mut world, id).is_empty());
        let (mut world, id, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
        world.destroy(receiver);
        clear_frame(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![40]);
        assert!(raised(&mut world, id).is_empty());
    }

    /// A straight flight of 10 m/s with the collisions and model width given.
    fn sweeping(static_collisions: bool, dynamic_collisions: bool, width: f32) -> Flight {
        Flight {
            initial: 10.0,
            acceleration: 0.0,
            min: 10.0,
            top: 10.0,
            simulation: false,
            mass: 0.0,
            static_collisions,
            dynamic_collisions,
            length: 0.0,
            width,
        }
    }

    /// A world with an area, a receiver of the impact, a target creature at (20, 0, 0) and a launched projectile of
    /// `flight` at the origin flying at it, made by a placeable where `owned` (else none, a script's): (world, projectile,
    /// receiver, target).
    fn sweep_world(flight: Flight, owned: bool) -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let receiver = world.add(ObjectType::Creature, "r", "", area, Vec3::new(0.0, 50.0, 0.0));
        let at = Vec3::new(20.0, 0.0, 0.0);
        let target = world.add(ObjectType::Creature, "t", "", area, at);
        let owner = if owned {
            world.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.0, -50.0, 0.0))
        } else {
            OBJECT_INVALID
        };
        let id = Functions::new(&mut world).add_projectile(3, area, Vec3::ZERO, |p| {
            p.flight = Some(flight);
            p.point = at;
            p.target = target;
            p.event_target = receiver;
            p.owner = owner;
            p.launched = true;
        });
        (world, id, receiver, target)
    }

    /// One frame of 0.1 s flown with the host's `ray` and `objects`.
    fn frame(
        world: &mut World,
        ray: &mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>,
        objects: &mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
    ) {
        world.now += 0.1;
        fly_projectiles(world, ray, objects);
    }

    /// The launch frame (0x007E918A: nothing moves, nothing is swept).
    fn launch(world: &mut World) {
        frame(
            world,
            &mut |_, _, _| panic!("the launch sweeps nothing"),
            &mut |_, _, _, _| panic!("the launch sweeps nothing"),
        );
    }

    fn flown_projectile(world: &World, id: u32) -> (Vec3, Projectile) {
        let o = world.get(id).expect("the projectile");
        (o.position, o.projectile.clone().expect("a projectile"))
    }

    /// The attack impacts due, by (receiver, objects).
    fn impacts(world: &mut World) -> Vec<(u32, Vec<u32>)> {
        let mut found = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            if q.event.kind == ATTACK_IMPACT {
                found.push((to, q.event.objects));
            }
        }
        found
    }

    /// `CProjectile::SweepCollision` (0x007E8C10): a row without StaticCollisions (+0x38, the JZ at 0x007E8C6D) casts no
    /// static ray; it flies on.
    #[test]
    fn sweep_collision_0x007e8c10_a_row_without_static_collisions_casts_no_static_ray() {
        let (mut world, id, _, _) = sweep_world(sweeping(false, false, 0.0), false);
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| panic!("no static ray"), &mut |_, _, _, _| {
            panic!("no object ray")
        });
        let (at, p) = flown_projectile(&world, id);
        assert!(!p.landed);
        assert!(near(at, Vec3::new(1.0, 0.0, 0.0)), "{at:?}");
    }

    /// 0x007E8C10: a static hit on a wall (type 1, 0x007E8CB6) stops the flight at the hit point and returns before the
    /// dynamic part: no object ray that step.
    #[test]
    fn sweep_collision_0x007e8c10_a_wall_stops_it_at_the_hit_point_without_the_object_sweep() {
        let (mut world, id, _, _) = sweep_world(sweeping(true, true, 0.0), false);
        launch(&mut world);
        let mut masks = Vec::new();
        frame(
            &mut world,
            &mut |_, _, mask| {
                masks.push(mask);
                Some((Vec3::new(0.5, 0.0, 0.0), Struck::Wall { surface: None }))
            },
            &mut |_, _, _, _| panic!("a wall's step casts no object ray"),
        );
        assert_eq!(masks, [crate::game::combat::projectile::ARROW_MASK]);
        let (at, p) = flown_projectile(&world, id);
        assert!(p.landed);
        assert!(near(at, Vec3::new(0.5, 0.0, 0.0)), "{at:?}");
    }

    /// 0x007E8C10: a static hit on an object neither the target (+0x4C0) nor the caster (+0x4BC) stops the flight
    /// (0x007E8CF2..0x007E8D0D).
    #[test]
    fn sweep_collision_0x007e8c10_an_other_object_hit_stops_it() {
        let (mut world, id, _, _) = sweep_world(sweeping(true, false, 0.0), false);
        launch(&mut world);
        frame(
            &mut world,
            &mut |_, _, _| Some((Vec3::new(0.5, 0.0, 0.0), Struck::Object(77))),
            &mut |_, _, _, _| Vec::new(),
        );
        assert!(flown_projectile(&world, id).1.landed);
    }

    /// 0x007E8C10: a static hit on its own target or on its caster (the JZs at 0x007E8CFF and 0x007E8D07) does not stop it,
    /// and the dynamic part runs that step.
    #[test]
    fn sweep_collision_0x007e8c10_a_hit_on_the_target_or_caster_flies_on_into_the_object_sweep() {
        let (mut world, id, _, target) = sweep_world(sweeping(true, true, 0.0), true);
        let caster = flown_projectile(&world, id).1.owner;
        launch(&mut world);
        for hit in [target, caster] {
            let mut swept = 0;
            frame(
                &mut world,
                &mut |_, _, _| Some((Vec3::new(9.0, 0.0, 0.0), Struck::Object(hit))),
                &mut |_, _, _, _| {
                    swept += 1;
                    Vec::new()
                },
            );
            assert!(!flown_projectile(&world, id).1.landed, "a hit on {hit} stops it");
            assert_eq!(swept, 1, "the object sweep after a hit on {hit}");
        }
    }

    /// 0x007E8C10: a DynamicCollisions row (+0x39) with no static stop casts `RaycastObjectIds` under 0x20002 along the
    /// step, from the old position to the new (0x007E8D5A..0x007E8D71).
    #[test]
    fn sweep_collision_0x007e8c10_casts_the_object_ray_along_the_step() {
        let (mut world, _, _, _) = sweep_world(sweeping(false, true, 0.0), false);
        launch(&mut world);
        let mut asked = Vec::new();
        frame(&mut world, &mut |_, _, _| None, &mut |_, a, b, mask| {
            asked.push((a, b, mask));
            Vec::new()
        });
        assert_eq!(asked.len(), 1);
        let (a, b, mask) = asked[0];
        assert_eq!(mask, DYNAMIC_MASK);
        assert!(near(a, Vec3::ZERO) && near(b, Vec3::new(1.0, 0.0, 0.0)), "{a:?} {b:?}");
    }

    /// 0x007E8C10: a row without DynamicCollisions (the JZ at 0x007E8D3E) casts no object ray and raises no impact on its
    /// way.
    #[test]
    fn sweep_collision_0x007e8c10_a_row_without_dynamic_collisions_raises_nothing_on_its_way() {
        let (mut world, id, _, _) = sweep_world(sweeping(false, false, 0.0), false);
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| {
            panic!("no object ray")
        });
        assert!(flown_projectile(&world, id).1.hits.is_empty());
        assert!(impacts(&mut world).is_empty());
    }

    /// A world with an area, a receiver of the impact and a launched projectile at the origin, of no target or caster, with
    /// DynamicCollisions alone, flying at `point` at `speed` m/s with a model `width` wide: (world, projectile, receiver).
    fn aimed_world(point: Vec3, speed: f32, width: f32) -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let receiver = world.add(ObjectType::Creature, "r", "", area, Vec3::new(0.0, 50.0, 0.0));
        let flight = Flight {
            initial: speed,
            min: speed,
            top: speed,
            ..sweeping(false, true, width)
        };
        let id = Functions::new(&mut world).add_projectile(3, area, Vec3::ZERO, |p| {
            p.flight = Some(flight);
            p.point = point;
            p.event_target = receiver;
            p.launched = true;
        });
        (world, id, receiver)
    }

    /// The segments the first step of a flight from (0, 0, 0) toward `point` at `speed` m/s (0.1 s: `speed` / 10 long), its
    /// model `width` wide, asks the host's `RaycastObjectIds` for.
    fn rays_asked(point: Vec3, speed: f32, width: f32) -> Vec<(Vec3, Vec3)> {
        let (mut world, _, _) = aimed_world(point, speed, width);
        launch(&mut world);
        let mut asked = Vec::new();
        frame(&mut world, &mut |_, _, _| None, &mut |_, a, b, _| {
            asked.push((a, b));
            Vec::new()
        });
        asked
    }

    /// 0x007E8C10: a width above the double 0.1 (0x00AE7D70, compared with the f32 widened at 0x007E8D7C) casts two side
    /// rays; 0.1f32 is just above the double, so it casts them too. A width under it, 0 or a NaN casts the one ray.
    #[test]
    fn sweep_collision_0x007e8c10_side_rays_only_for_a_width_above_the_double_tenth() {
        let point = Vec3::new(20.0, 0.0, 0.0);
        assert_eq!(rays_asked(point, 10.0, 0.5).len(), 3);
        assert_eq!(rays_asked(point, 10.0, 0.1).len(), 3);
        assert_eq!(rays_asked(point, 10.0, 0.099).len(), 1);
        assert_eq!(rays_asked(point, 10.0, 0.0).len(), 1);
        assert_eq!(rays_asked(point, 10.0, f32::NAN).len(), 1);
    }

    /// 0x007E8C10: the side shift is normalize(normalize(step) x UnitZ) x width (0x007E8DA5..0x007E8DFB), added first and
    /// then taken off, the same to both ends: level and across the step.
    #[test]
    fn sweep_collision_0x007e8c10_side_rays_are_shifted_level_across_the_step() {
        let asked = rays_asked(Vec3::new(30.0, 40.0, 20.0), 10.0, 0.5);
        assert_eq!(asked.len(), 3);
        let (from, to) = asked[0];
        assert!(near(from, Vec3::ZERO), "{asked:?}");
        // The step runs along (3, 4, 2): (dy, -dx, 0) made unit is (0.8, -0.6, 0), times 0.5.
        let side = Vec3::new(0.4, -0.3, 0.0);
        assert!(near(asked[1].0, side) && near(asked[1].1, to + side), "{asked:?}");
        assert!(near(asked[2].0, -side) && near(asked[2].1, to - side), "{asked:?}");
    }

    /// 0x007E8C10: a step with no direction (`Vector3::Normalized` 0x00451A30 answers (1, 0, 0) at a squared length of
    /// 1e-6 or less), or one straight up, whose cross with UnitZ has none, is shifted along that (1, 0, 0) fallback.
    #[test]
    fn sweep_collision_0x007e8c10_a_step_without_a_level_direction_is_shifted_along_x() {
        // A vertical step: the cross is 0, normalized to (1, 0, 0).
        let asked = rays_asked(Vec3::new(0.0, 0.0, 20.0), 10.0, 0.5);
        assert_eq!(asked.len(), 3);
        assert!(near(asked[1].0, Vec3::new(0.5, 0.0, 0.0)), "{asked:?}");
        assert!(near(asked[2].0, Vec3::new(-0.5, 0.0, 0.0)), "{asked:?}");
        // A step of half a millimetre along y: normalized to (1, 0, 0), whose cross with UnitZ is (0, -1, 0).
        let asked = rays_asked(Vec3::new(0.0, 20.0, 0.0), 0.005, 0.5);
        assert_eq!(asked.len(), 3);
        assert!(near(asked[1].0, Vec3::new(0.0, -0.5, 0.0)), "{asked:?}");
        assert!(near(asked[2].0, Vec3::new(0.0, 0.5, 0.0)), "{asked:?}");
    }

    /// 0x007E8C10: the three rays' ids go into one list (`RaycastObjectIds` 0x00648FC0 appends one only where it is not
    /// held), in the order found.
    #[test]
    fn sweep_collision_0x007e8c10_merges_the_rays_ids_without_repeats_in_order() {
        let (mut world, _, receiver) = aimed_world(Vec3::new(20.0, 0.0, 0.0), 10.0, 0.5);
        launch(&mut world);
        let mut answers = vec![vec![905, 906], vec![906, 907], vec![908, 905]].into_iter();
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| {
            answers.next().expect("three rays")
        });
        assert_eq!(impacts(&mut world), [(receiver, vec![receiver, 905, 906, 907, 908])]);
    }

    /// 0x007E8C10: the hit list's ids (0x007E8F90..0x007E8FD7), the target +0x4C0 (0x007E8FE4) and the caster +0x4BC
    /// (0x007E8FF4) are taken out of the ids found.
    #[test]
    fn sweep_collision_0x007e8c10_drops_the_struck_the_target_and_the_caster() {
        let (mut world, id, receiver, target) = sweep_world(sweeping(false, true, 0.0), true);
        let caster = flown_projectile(&world, id).1.owner;
        world
            .get_mut(id)
            .and_then(|o| o.projectile.as_mut())
            .expect("a projectile")
            .hits = vec![902];
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| {
            vec![901, 902, target, caster, 903]
        });
        assert_eq!(impacts(&mut world), [(receiver, vec![receiver, 901, 903])]);
    }

    /// 0x007E8C10: ids left raise the impact with them as its hit list (`RaiseImpact` 0x007E89F0 at 0x007E900D).
    #[test]
    fn sweep_collision_0x007e8c10_raises_the_impact_with_the_ids_left() {
        let (mut world, _, receiver, target) = sweep_world(sweeping(false, true, 0.0), false);
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![target, 31, 32]);
        assert_eq!(impacts(&mut world), [(receiver, vec![receiver, 31, 32])]);
    }

    /// 0x007E8C10: with no ids left (the empty test at 0x007E8FFD, `JNZ` 0x007E9004) no impact is raised.
    #[test]
    fn sweep_collision_0x007e8c10_raises_no_impact_with_no_ids_left() {
        let (mut world, id, _, target) = sweep_world(sweeping(false, true, 0.0), false);
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![target]);
        assert!(impacts(&mut world).is_empty());
        assert!(flown_projectile(&world, id).1.hits.is_empty());
    }

    /// `CProjectile::RaiseAttackImpact` (0x007E87C0) queues its event with `AIMaster::AddEventDeltaTime(0, 0, ...)` (the CALLs
    /// at 0x007E8935 and 0x007E89A7): a queued event, which a delivery made while the world is held leaves on the queue.
    #[test]
    fn add_event_delta_time_0x0064ace0_queues_the_projectiles_impact() {
        let (mut world, id, receiver) = aimed_world(Vec3::new(20.0, 0.0, 0.0), 10.0, 0.0);
        while world.next_due_to().is_some() {}
        world.set_held(true);
        raise_impact(&mut world, id, &[31]);
        assert!(world.next_due_to().is_none(), "held: the impact waits");
        world.set_held(false);
        assert_eq!(
            world.next_due_to().map(|(to, q)| (to, q.event.kind)),
            Some((receiver, ATTACK_IMPACT))
        );
    }

    /// 0x007E8C10: the impact is raised inside the sweep (0x007E900D), before `UpdateFlying` moves the projectile
    /// (`SetPosition` 0x007E94BA) or turns its model (0x007E95E0): its place is the step's old position and its direction
    /// the heading the step began with.
    #[test]
    fn sweep_collision_0x007e8c10_raises_the_impact_from_where_the_step_began() {
        let (mut world, id, _) = aimed_world(Vec3::new(20.0, 0.0, 0.0), 10.0, 0.0);
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
        // Re-aimed across its path: this step runs from (1, 0, 0) to (1, 1, 0).
        world
            .get_mut(id)
            .and_then(|o| o.projectile.as_mut())
            .expect("a projectile")
            .point = Vec3::new(1.0, 20.0, 0.0);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![31]);
        assert!(near(flown_projectile(&world, id).0, Vec3::new(1.0, 1.0, 0.0)));
        let (_, q) = world.next_due_to().expect("the impact");
        assert_eq!(q.event.kind, ATTACK_IMPACT);
        let place = q.event.locations[0].position;
        let direction = q.event.locations[1].orientation.expect("a direction");
        assert!(near(place, Vec3::new(1.0, 0.0, 0.0)), "{place:?}");
        assert!(near(direction, Vec3::new(1.0, 0.0, 0.0)), "{direction:?}");
    }

    /// 0x007E8C10: the dynamic part never stops the flight (it answers 0 at 0x007E9092 whatever was struck): the projectile
    /// flies its whole step on.
    #[test]
    fn sweep_collision_0x007e8c10_objects_passed_do_not_stop_the_flight() {
        let (mut world, id, _, _) = sweep_world(sweeping(false, true, 0.0), false);
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![31, 32]);
        let (at, p) = flown_projectile(&world, id);
        assert!(!p.landed);
        assert!(near(at, Vec3::new(1.0, 0.0, 0.0)), "{at:?}");
    }

    /// 0x007E8C10: the ids left join the hit list (0x007E9012..0x007E9087), so an object is struck once over the flight: the
    /// next step that passes it raises nothing for it.
    #[test]
    fn sweep_collision_0x007e8c10_strikes_each_object_once_over_the_flight() {
        let (mut world, id, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
        launch(&mut world);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![31]);
        frame(&mut world, &mut |_, _, _| None, &mut |_, _, _, _| vec![31, 32]);
        assert_eq!(flown_projectile(&world, id).1.hits, [31, 32]);
        assert_eq!(
            impacts(&mut world),
            [(receiver, vec![receiver, 31]), (receiver, vec![receiver, 32])]
        );
    }

    /// 0x007E7B1D/0x007E7B28: without both nodes the arrow is put at the hook's origin, unturned, whatever the result.
    #[test]
    fn a_model_without_both_hooks_sticks_at_the_hooks_origin_unturned() {
        for blocked_or_missed in [false, true] {
            let (at, turn) = stick_in_target(
                quarter(),
                quarter(),
                None,
                blocked_or_missed,
                Vec3::new(3.0, 4.0, 5.0),
                Vec3::new(1.0, 1.0, 1.0),
            );
            assert_eq!(at, Vec3::ZERO);
            assert_eq!(turn, Quat::IDENTITY);
        }
    }

    /// 0x007E7B61..0x007E7C3B: a hit's offset is spawnhook less impacthook, turned back by the hook's turn; any result
    /// but 5 or 3 jumps past the position less the destination (the JNZ at 0x007E7C00), so neither changes it.
    #[test]
    fn a_hits_offset_is_spawnhook_less_impacthook_in_the_hooks_frame() {
        let (at, _) = stick_in_target(
            quarter(),
            Quat::IDENTITY,
            Some(HOOKS),
            false,
            Vec3::new(30.0, 0.0, 0.0),
            Vec3::ZERO,
        );
        // (1, 0, 0) undone by a quarter turn about z is (0, -1, 0).
        assert!(near(at, Vec3::new(0.0, -1.0, 0.0)), "{at:?}");
    }

    /// 0x007E7BF8..0x007E7C1E: result 5 or 3 takes the position less the destination instead of the nodes' difference,
    /// turned back by the hook's turn as well.
    #[test]
    fn a_blocked_or_missed_arrows_offset_is_its_position_less_its_destination() {
        let (at, _) = stick_in_target(
            Quat::IDENTITY,
            Quat::IDENTITY,
            Some(HOOKS),
            true,
            Vec3::new(3.0, 4.0, 5.0),
            Vec3::new(1.0, 1.0, 1.0),
        );
        assert!(near(at, Vec3::new(2.0, 3.0, 4.0)), "{at:?}");
        let (turned, _) = stick_in_target(
            quarter(),
            Quat::IDENTITY,
            Some(HOOKS),
            true,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::ZERO,
        );
        assert!(near(turned, Vec3::new(0.0, -2.0, 0.0)), "{turned:?}");
    }

    /// 0x007E7C6F: the turn is the hook's conjugate times the arrow's own, in that order.
    #[test]
    fn the_turn_in_the_hook_is_the_hooks_inverse_times_the_arrows_own() {
        let hook = quarter();
        let own = Quat::from_rotation_x(FRAC_PI_2);
        let (_, turn) = stick_in_target(hook, own, Some(HOOKS), false, Vec3::ZERO, Vec3::ZERO);
        assert!(near_turn(turn, hook.conjugate() * own), "{turn:?}");
        assert!(
            !near_turn(turn, own * hook.conjugate()),
            "the order matters for these two turns"
        );
        // Put back in the hook, the arrow keeps its own world turn.
        assert!(near_turn(hook * turn, own));
    }

    /// An unturned hook leaves the offset as the difference and the turn as the arrow's own.
    #[test]
    fn an_unturned_hook_keeps_the_offset_and_the_arrows_turn() {
        let own = Quat::from_rotation_y(FRAC_PI_2);
        let (at, turn) = stick_in_target(Quat::IDENTITY, own, Some(HOOKS), false, Vec3::ZERO, Vec3::ZERO);
        assert!(near(at, HOOKS.spawn - HOOKS.impact));
        assert!(near_turn(turn, own));
    }

    /// Only the hook's turn is undone (RotateVector by the conjugate, 0x007E7C3B): a +x offset under a quarter-turned hook
    /// is -y, of the same length.
    #[test]
    fn only_the_hooks_turn_is_undone() {
        let (at, _) = stick_in_target(
            quarter(),
            Quat::IDENTITY,
            Some(StickHooks {
                spawn: Vec3::new(2.0, 0.0, 0.0),
                impact: Vec3::ZERO,
            }),
            false,
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(near(at, Vec3::new(0.0, -2.0, 0.0)), "{at:?}");
        assert!((at.length() - 2.0).abs() < 1e-5);
    }

    /// A straight flight of 10 m/s, swept against nothing.
    const STRAIGHT: Flight = Flight {
        initial: 10.0,
        acceleration: 0.0,
        min: 10.0,
        top: 10.0,
        simulation: false,
        mass: 0.0,
        static_collisions: false,
        dynamic_collisions: false,
        length: 0.0,
        width: 0.0,
    };

    /// A script's projectile at the origin flying at `point`, its impact to the hero, `launched` or held; flown once at
    /// 0.1 s (a launched one is launched by it, nothing moving).
    fn fired(point: Vec3, launched: bool) -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.hero();
        let id = world.add(ObjectType::Projectile, "", "", area, Vec3::ZERO);
        world.get_mut(id).unwrap().projectile = Some(Projectile {
            kind: 1,
            point,
            target: OBJECT_INVALID,
            crust: 0,
            hook: 0,
            wide_angle: false,
            event_target: hero,
            owner: OBJECT_INVALID,
            base_item: 0,
            launched,
            impact: None,
            flight: Some(STRAIGHT),
            flying: Flying::new(Vec3::ZERO),
            hits: Vec::new(),
            last: 0.0,
            landed: false,
            marked_for_removal: false,
        });
        fly(&mut world, 0.1);
        (world, id, hero)
    }

    /// The projectiles flown to the game time `now`.
    fn fly(world: &mut World, now: f64) {
        world.now = now;
        fly_projectiles(world, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    }

    fn set_flown(world: &mut World, id: u32, flown: f32) {
        world.get_mut(id).unwrap().projectile.as_mut().unwrap().flying.flown = flown;
    }

    fn projectile(world: &World, id: u32) -> &Projectile {
        world
            .get(id)
            .and_then(|o| o.projectile.as_ref())
            .expect("the projectile")
    }

    /// The impact events queued to `to`, the landings taken first.
    fn impacts_to(world: &mut World, to: u32) -> usize {
        let mut n = 0;
        while let Some((at, q)) = world.next_due_to() {
            n += usize::from(at == to && q.event.kind == ATTACK_IMPACT);
        }
        n
    }

    /// `CProjectile::Update` (0x007E9630) tests the distance flown (+0x468) against 1000 m (the double at 0x00AEBC00) before
    /// its state's update, and over it begins the cessation (`BeginCessation` 0x007E6B40, state 4): the projectile flies no
    /// further and raises no impact.
    #[test]
    fn update_0x007e9630_ends_one_flown_over_1000_m_before_it_flies_with_no_impact() {
        let (mut world, id, hero) = fired(Vec3::new(0.6, 0.0, 0.0), true);
        set_flown(&mut world, id, LONGEST_FLIGHT + 0.5);
        // The step would reach the point and land it: it is not flown.
        fly(&mut world, 0.2);
        assert!(world.get(id).is_none(), "removed");
        assert_eq!(impacts_to(&mut world, hero), 0);
    }

    /// The compare is strict (`TEST AH,0x41 / JNZ` at 0x007E9641 skips on a tie): flown exactly 1000 m, it flies on, and
    /// lands with its impact.
    #[test]
    fn update_0x007e9630_flown_exactly_1000_m_flies_on() {
        let (mut world, id, _) = fired(Vec3::new(5.0, 0.0, 0.0), true);
        set_flown(&mut world, id, LONGEST_FLIGHT);
        fly(&mut world, 0.2);
        let p = projectile(&world, id);
        assert!(near(p.flying.at, Vec3::new(1.0, 0.0, 0.0)), "{:?}", p.flying.at);
        assert!(!p.landed);
        let (mut world, id, hero) = fired(Vec3::new(0.6, 0.0, 0.0), true);
        set_flown(&mut world, id, LONGEST_FLIGHT);
        fly(&mut world, 0.2);
        assert!(projectile(&world, id).landed);
        assert_eq!(impacts_to(&mut world, hero), 1);
    }

    /// `UpdateFlying` (0x007E9170) never tests the distance: the step that carries it past 1000 m is flown in full, and an
    /// arrival on it lands the projectile with its impact; one that flies on is ended at the next update (0x007E9630).
    #[test]
    fn update_0x007e9630_the_step_past_1000_m_is_flown_and_may_land() {
        let (mut world, id, hero) = fired(Vec3::new(0.6, 0.0, 0.0), true);
        set_flown(&mut world, id, LONGEST_FLIGHT - 0.1);
        fly(&mut world, 0.2);
        let p = projectile(&world, id);
        assert!(p.landed && p.flying.flown > LONGEST_FLIGHT, "{}", p.flying.flown);
        // Arrived (state 3), its impact is raised (`Arrive` 0x007E90B7): a later update's test does not take it back.
        fly(&mut world, 0.3);
        assert!(projectile(&world, id).landed);
        assert_eq!(impacts_to(&mut world, hero), 1);

        let (mut world, id, hero) = fired(Vec3::new(100.0, 0.0, 0.0), true);
        set_flown(&mut world, id, LONGEST_FLIGHT - 0.5);
        fly(&mut world, 0.2);
        let p = projectile(&world, id);
        assert!(!p.landed && p.flying.flown > LONGEST_FLIGHT);
        assert!(near(p.flying.at, Vec3::new(1.0, 0.0, 0.0)), "{:?}", p.flying.at);
        fly(&mut world, 0.3);
        assert!(world.get(id).is_none(), "ended at the next update");
        assert_eq!(impacts_to(&mut world, hero), 0);
    }

    /// Only state 2 is flown (the jump table at 0x007E9659: `UpdateFlying` for 2, nothing for the held state 1): a held
    /// projectile is not launched, moved nor landed by the updates.
    #[test]
    fn update_0x007e9630_flies_only_a_launched_projectile() {
        let (mut world, id, hero) = fired(Vec3::new(0.6, 0.0, 0.0), false);
        for now in [0.2, 0.3, 0.4] {
            fly(&mut world, now);
        }
        let p = projectile(&world, id);
        assert!(!p.flying.launched() && !p.landed);
        assert_eq!(p.flying.at, Vec3::ZERO);
        assert_eq!(world.get(id).unwrap().position, Vec3::ZERO);
        assert_eq!(impacts_to(&mut world, hero), 0);
    }
}
