//! Building, holding and releasing projectiles from scripts, attacks and abilities.

use super::{CONSTRUCTED_POINT, Phase, Projectile, caster_hold_node};
use crate::game::Game;
use crate::game::combat::ability::Flight;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::projectile::Flying;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The source position (+0x4D0..+0x4D8) the constructor (0x007E8410) leaves: 0.0 each, the stores at
/// 0x007E84A6..0x007E84B9.
pub(crate) const CONSTRUCTED_SOURCE: Vec3 = Vec3::ZERO;

/// The caster hook an attack's load writes (`casterHook` = the ability's `Crust_ID` local, 0 for command type 1,
/// 0x006B6F60): its owner's `Prop01`.
const ATTACK_CASTER_HOOK: i32 = 0;

/// A projectile a script fires (FireProjectile, FireHomingProjectile: the shared handler
/// 0x00661C70, DAOLib dev/script_commands/objects.md): none for nType 0 (OBJECT_INVALID);
/// else a `CProjectile` with the fields the handler writes, its owner none (-1, never set),
/// flying from its making. Its flight is prj_base's row nType, the one flight of every projectile ([`Flying`]): it
/// arrives when it has flown from its source to the target point, or to the homing target where it stands now (the exe
/// re-reads the destination each update, 0x007E7120), or is stopped by the level; a ballistic row flies its solved arc
/// (`launch_angle`, `wide_angle` the high one) and is clamped onto the target point, or removed at the launch when it
/// cannot reach it (DAOLib dev/EFFECTS.md, "Flight integration"). With no tables at hand it arrives at once. The
/// handler discards the area it looks up and the projectile manager's add (0x00679EA0) is given none (objects.md, "A
/// projectile is put in no area", read 2026-10-29 by lib-agent-2), so its start takes the controlled creature's
/// ([`add_projectile`]); its flight's wall sweep (0x007E8C10) meets the current area's scene, the host's.
pub(crate) fn fire_projectile(
    world: &mut World,
    tables: Option<&dyn Data>,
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
    add_projectile(world, tables, kind, OBJECT_INVALID, source, |p| {
        p.point = point;
        p.target = target;
        p.crust = crust;
        p.wide_angle = wide_angle;
        p.event_target = event_target;
        p.flying = Flying::new(source).with_wide_angle(wide_angle);
        // The handler's `+0x448 = 2` (0x00661E22): flying from its making.
        p.phase = Phase::Flying;
    })
}

/// A projectile of prj_base row `kind` made (`CProjectile::New` 0x00679670, the constructor 0x007E8410: owner, target
/// and event target -1 at 0x007E8574..0x007E8580; hook, crust and base item 0 at 0x007E8522..0x007E853A; not launched,
/// +0x448 0 at 0x007E8568), `set` writing what its maker writes, and added (`CProjectileManager::AddProjectile`
/// 0x00679EA0) at `source`. Its area is the one `CProjectile::Start` (0x007E8700, from `StartProjectile` 0x00679B10 at
/// its load's end) writes at +0x254 (0x007E8728): `area` where it is one, else the controlled creature's
/// (`GetControlledCreatureArea` 0x005D6B30 at 0x007E8717), else none, the constructor's. The start writes the id alone:
/// the projectile joins no area's object list ([`crate::world::World::objects_by_x`]).
///
/// Left of the start, with the reason. Its model's part is the host's: into the area's scene (`AddModelToArea`
/// 0x007E69B0 at 0x007E8731, [`super::drawn_projectile`]), HideLaunch's fade to 0 (0x007E875E..0x007E8799), the weapon trails
/// off (0x007E879F) and the hold node (`AttachToHoldNode` 0x007E6F70 at 0x007E87A6). The slot +0x64 call (0x007E87B2)
/// does nothing kept. The phase +0x444 = 1 (0x007E8747) has no state here, a projectile being made and started at once;
/// it also writes over the 2 a failed model load left (`MarkForRemoval` 0x007E6850 from `LoadModel`, which runs before
/// the start on both of `AddProjectile`'s paths), unless `CProjectileManager::Update` (0x00679D20) saw the 2 first and
/// took the id off the active list, when `StartProjectile` deletes it unstarted. On the threaded path that is a race of
/// the load's two tasks against the frame, which the code does not order: [`Phase::Removed`] keeps the removal.
pub(crate) fn add_projectile(
    world: &mut World,
    tables: Option<&dyn Data>,
    kind: i32,
    area: u32,
    source: Vec3,
    set: impl FnOnce(&mut Projectile),
) -> u32 {
    let flight = tables.and_then(|d| Flight::read(d, kind));
    // `CProjectile::LoadModel` (0x007E7390, CALL from AddProjectile at 0x00679F7E): a row whose model does not load
    // marks the projectile for removal (the branch at 0x007E746D, MarkForRemoval at 0x007E7471).
    let removed = tables.and_then(|d| d.projectile_model_loads(kind)) == Some(false);
    let last = world.clock().now;
    let is_area = |id: u32| world.get(id).is_some_and(|a| a.kind == ObjectType::Area);
    let controlled = crate::game::party::player::controlled_area(world);
    let area = if is_area(area) {
        area
    } else if is_area(controlled) {
        controlled
    } else {
        OBJECT_INVALID
    };
    let id = world.add(ObjectType::Projectile, "", "", area, source);
    if world.get(id).is_some() {
        let mut projectile = Projectile {
            kind,
            flight,
            flying: Flying::new(source),
            last,
            ..Projectile::default()
        };
        set(&mut projectile);
        if removed {
            projectile.phase = Phase::Removed;
        }
        world.insert_part(id, projectile);
    }
    id
}

/// The target and point a projectile is made with at its maker's load (`CCCreature::OnAnimEventProjectileLoad`
/// 0x006B6F60): the command's object 0 and vector 0 (`point`), unless that object is there and not active (the slot
/// +0x6C of its +0x70 called at 0x006B7161, `CCObject::IsActive` 0x00699FA0: switched off, or its deactivation
/// pending), when the target is none (-1) and the point is where the object stands. An id that names no object is kept
/// as the target (the test asks `GetObjectById`'s answer, the id is the command's).
pub(crate) fn load_target(world: &World, target: u32, point: Vec3) -> (u32, Vec3) {
    match (world.place(target), world.activity(target)) {
        (Some(at), Some(activity)) if !activity.is_active() => (OBJECT_INVALID, at.position),
        _ => (target, point),
    }
}

/// The attack's half of `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60), at the "Projectile Load" event of a
/// shooter's attack (command type 1): the arrow of prj_base row `row` (the ammunition's,
/// [`weapon_projectile`](crate::game::items::equipment::weapon_projectile)) made and held at the shooter's hand. The
/// shooter is its owner (+0x4BC); the main hand's `ProjectileOffset` is how far along the hold node it sits (+0x4F0,
/// 0x006B70DD), the ammunition's `ITEM_CRUST` its crust effect (+0x4AC, 0x006B7101) and the ammunition's base item its
/// own (+0x4B0); it was made from ammunition (+0x4BA, so its launch spends one). The main hand's record moves into it
/// and the shooter's is reset to {0, -1, -1} (0x006B7212..0x006B724E), so a later impact event of the shooter's finds
/// no attack and the arrow lands the blow the scripts answered; then the ammunition's on-hit events are built into it
/// (`CCItem::BuildOnHitEvents` 0x00757FC0 on the slot 2 item, the shooter their creator, the record's target theirs),
/// so the blow carries the ammunition the shot was loaded with. Its target and point are the attack's
/// ([`load_target`]): the player's attack order (`Orders::Attack` 0x007F6410) writes the command's object 0 alone, so
/// its vector 0 is the empty one, the constructor's (0, 0, 0). It is queued on the shooter (0x006B72A9) with the
/// look-at's loaded set, and added in the shooter's area (0x006B7311); its load's end picks the target's hook it sticks
/// to by the record's result (`StartProjectile` 0x00679B10, [`crate::game::combat::projectile_manager::start_hook`]).
/// Its place until the launch is its hold node's, the host's: the object stands at the shooter's hand height meanwhile.
/// None where the shooter is gone.
pub(crate) fn load_attack_projectile(
    world: &mut World,
    tables: Option<&dyn Data>,
    shooter: u32,
    target: u32,
    row: i32,
) -> Option<u32> {
    let place = world.place(shooter)?;
    let (area, source) = (place.area, crate::game::swing::launch_place(place));
    let offset = crate::game::items::equipment::weapon_projectile_offset(
        world,
        tables.unwrap_or(&crate::game::NoTables),
        shooter,
    );
    let crust = crate::game::items::equipment::weapon_projectile_crust(world, shooter);
    let base_item = crate::game::items::equipment::ammunition_base_item(world, shooter);
    let (target, point) = load_target(world, target, CONSTRUCTED_POINT);
    let record = world
        .creature_mut(shooter)
        .map_or(Hand::RESET, |o| std::mem::replace(&mut o.attack.hands[0], Hand::RESET));
    let on_hit = match (tables, crate::game::items::equipment::ammunition(world, shooter)) {
        (Some(tables), Some(ammo)) => {
            crate::game::items::item_props::build_on_hit_events(world, tables, ammo, shooter, record.target)
        }
        _ => Vec::new(),
    };
    let world = &mut *world;
    let hook =
        crate::game::combat::projectile_manager::start_hook(target, record.result, || world.random_mut().crt_rand());
    let id = add_projectile(world, tables, row, area, source, |p| {
        p.owner = shooter;
        p.caster_hook = ATTACK_CASTER_HOOK;
        p.target = target;
        p.point = point;
        p.offset = offset;
        p.crust = crust;
        p.base_item = base_item;
        p.from_ammunition = true;
        p.record = record;
        p.on_hit = on_hit;
        p.hook = hook;
    });
    if let Some(o) = world.loaded_shots_mut(shooter) {
        o.on_anim_event_projectile_load(id);
    }
    Some(id)
}

/// The launch of the oldest projectile `owner` has loaded, at its clip's "Projectile Fire"
/// (`CCObject::RaiseProjectileLaunched` 0x006985A0, after the look-at's byte and an ability's event, which
/// [`crate::game::combat::ability::projectile_launched`] does and which pops the id given here): it flies from now
/// (+0x448 = 2, 0x006985C6), and one made from ammunition spends one (the owner's slot 0xF4, a creature's
/// `ConsumeAmmunition`, [`crate::game::items::equipment::shot_fired`]). Then its first flying update's `Launch`
/// (0x007E80E0), done here at once: it leaves from the place it was held at (its hold node, [`caster_hold_node`], with
/// the hold's offset, and that node's turn, [`Flying::released_from`]; the owner's hand height where no node is posed),
/// and for an attack record of a miss (3) its aim is turned to a point past the target and its target cleared
/// (`ScatterMissAim` 0x007E76D0, called at 0x007E822A).
pub(crate) fn launch_projectile(game: &mut Game<'_>, id: u32) {
    let Some(p) = game.world.projectile(id).filter(|p| p.phase == Phase::Held) else {
        return;
    };
    let (owner, caster_hook, offset) = (p.owner, p.caster_hook, p.offset);
    let (mut point, mut target, mut hook) = (p.point, p.target, p.hook);
    let scatter = p.record.result == RESULT_MISS && p.ability.is_none();
    let flight = p.flight;
    if p.from_ammunition && game.world.get(owner).is_some_and(|o| o.kind == ObjectType::Creature) {
        crate::game::items::equipment::shot_fired(game, owner);
    }
    let (Some(_), Some(owner_place)) = (game.world.model_state(owner), game.world.place(owner)) else {
        if let Some(p) = game.world.projectile_mut(id) {
            p.phase = Phase::Flying;
        }
        return;
    };
    let mut flying = match caster_hold_node(game.world, owner, caster_hook) {
        Some((node, turn)) => Flying::released_from(node, turn, offset),
        None => Flying::new(crate::game::swing::launch_place(owner_place)),
    };
    if scatter {
        let aim = crate::game::cast::get_destination(game.world, target, &mut hook, point);
        point = crate::game::combat::projectile::scatter_miss_aim(
            game.world.random_mut(),
            &mut flying,
            flight.as_ref(),
            aim,
        );
        target = OBJECT_INVALID;
    }
    let now = game.world.clock().now;
    if let Some(o) = game.world.place_mut(id) {
        o.position = flying.at;
    }
    if let Some(p) = game.world.projectile_mut(id) {
        p.phase = Phase::Flying;
        p.flying = flying;
        p.point = point;
        p.target = target;
        p.hook = hook;
        p.last = now;
    }
}

/// An ability's projectile, made flying at its use's launch with the cast record the load handed on (+0x488,
/// `fromAbility` +0x4B8: the caster's record moved in at 0x006B724E's other branch): its caster the owner, the
/// ability's `Crust_ID` the caster's hook it leaves from (+0x4B4), its target and the point it was aimed at. It leaves
/// from its hold node with that node's turn ([`caster_hold_node`], as `Launch` 0x007E80E0 takes the held model's place
/// and turn), else from the use's start. The exe makes it at the load and holds it until the launch, as an arrow; the
/// use's steps start it at the launch (`crate::game::cast::use_ability`).
pub(crate) fn launch_ability_projectile(
    world: &mut World,
    tables: Option<&dyn Data>,
    launched: &crate::game::cast::use_ability::Launched,
) -> u32 {
    let area = world.place(launched.caster).map_or(OBJECT_INVALID, |o| o.area);
    let held = caster_hold_node(world, launched.caster, launched.crust);
    let start = held.map_or(launched.start, |(node, _)| node);
    add_projectile(world, tables, launched.row, area, start, |p| {
        p.owner = launched.caster;
        p.caster_hook = launched.crust;
        p.target = launched.target;
        p.point = launched.to;
        p.hook = launched.hook;
        p.ability = Some(launched.record);
        p.flight = Some(launched.flight);
        if let Some((node, turn)) = held {
            p.flying = Flying::new(node).held_in(turn);
        }
        p.phase = Phase::Flying;
    })
}
