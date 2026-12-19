//! Building, holding and releasing projectiles from scripts, attacks and abilities.

use super::{Phase, Projectile, caster_hold_node};
use crate::game::Game;
use crate::game::combat::ability::Flight;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::projectile::Flying;
use crate::game::combat::projectile_manager::start_hook_with_ability;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::abi_base;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The source position (+0x4D0..+0x4D8) the constructor (0x007E8410) leaves: 0.0 each, the stores at
/// 0x007E84A6..0x007E84B9.
pub(crate) const CONSTRUCTED_SOURCE: Vec3 = Vec3::ZERO;

/// The caster hook a load writes for an attack or an ammunition shot (`casterHook` = the ability's `Crust_ID` local,
/// left 0 for command type 1 and for a use whose column 0xD97C90C5 has bit 0, 0x006B6F60): its owner's `Prop01`.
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
    tables: &dyn Data,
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
    tables: &dyn Data,
    kind: i32,
    area: u32,
    source: Vec3,
    set: impl FnOnce(&mut Projectile),
) -> u32 {
    let flight = Flight::read(tables, kind);
    // `CProjectile::LoadModel` (0x007E7390, CALL from AddProjectile at 0x00679F7E): a row whose model does not load
    // marks the projectile for removal (the branch at 0x007E746D, MarkForRemoval at 0x007E7471).
    let removed = tables.projectile_model_loads(kind) == Some(false);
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
        // StartProjectile (0x00679B10) uses the target, ability cast-record hook, and attack record supplied by any maker.
        projectile.hook = start_hook_with_ability(
            projectile.target,
            projectile.ability.as_ref().map(|c| c.projectile_target),
            projectile.record.result,
            || world.random_mut().crt_rand(),
        );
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

/// `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60, CCCreature.cpp:9493-9619) at the "Projectile Load" event of a
/// shooter's attack (`ability` none) or use (its row): the projectile of prj_base row `row` made and held at the
/// shooter's hand, its owner the shooter (+0x4BC). An attack, and a use whose rules column 0xD97C90C5 has bit 0 (a bow
/// talent), fly the ammunition's ([`weapon_projectile`](crate::game::items::equipment::weapon_projectile)): the
/// ammunition's `ITEM_CRUST` its crust effect (+0x4AC, 0x006B7101) and its base item its own (+0x4B0), made from
/// ammunition (+0x4BA, so its launch spends one); any other use its own row from its `Crust_ID` hook (+0x4B4), with no
/// ammunition. Only an attack holds it the main hand's `ProjectileOffset` along the hold node (+0x4F0, 0x006B70DD).
/// The record moves into it: an attack's main hand's, the shooter's reset to {0, -1, -1} (0x006B7212..0x006B724E), so
/// a later impact event of the shooter's finds no attack and the arrow lands the blow the scripts answered, the
/// ammunition's on-hit events built into it (`CCItem::BuildOnHitEvents` 0x00757FC0 on the slot 2 item, the shooter
/// their creator, the record's target theirs); a use's cast record, the shooter's reset (0x0069EBF0, 0x00695420), its
/// attack record the constructor's. Its target and point are the command's object 0 and vector 0 ([`load_target`]):
/// the player's attack order (`Orders::Attack` 0x007F6410) writes the command's object 0 alone, so an attack's vector
/// 0 is the empty one, the constructor's ([`super::CONSTRUCTED_POINT`]). It is queued on the shooter (0x006B72A9) with
/// the
/// look-at's loaded set, and added in the shooter's area (0x006B7311); its load's end picks the target's hook it sticks
/// to by its attack record's result (`StartProjectile` 0x00679B10,
/// [`crate::game::combat::projectile_manager::start_hook`]). Its place until the launch is its hold node's, the host's:
/// the object stands at the shooter's hand height meanwhile. None where the shooter is gone, or for row 0: no
/// projectile is made and no record moves (the use's load then raises its impact).
pub(crate) fn load_projectile(
    world: &mut World,
    tables: &dyn Data,
    shooter: u32,
    target: u32,
    point: Vec3,
    ability: Option<i32>,
) -> Option<u32> {
    let place = world.place(shooter)?;
    let (area, source) = (place.area, crate::game::swing::launch_place(place));
    // The command was built earlier. At mark 9 the only ability gate is Flags bit 0
    // (0x006B6F60). Read the active weapon once, after any intervening equipment change.
    let (row, caster_hook, weapon) = match ability {
        Some(id) if abi_base::flags(tables, id) & 1 == 0 => {
            let row = abi_base::projectile(tables, id);
            if row == 0 {
                return None;
            }
            (row, abi_base::crust_id(tables, id), None)
        }
        _ => {
            let shot = crate::game::items::equipment::weapon_projectile(world, tables, shooter, ability.is_none())?;
            (shot.row, ATTACK_CASTER_HOOK, Some(shot))
        }
    };
    let (target, point) = load_target(world, target, point);
    let (record, on_hit, cast) = if ability.is_some() {
        let cast = crate::game::combat::ability::launch_record(world, shooter);
        (Hand::RESET, Vec::new(), Some(cast))
    } else {
        let ammo = weapon.as_ref()?.ammo;
        let record = world
            .creature_mut(shooter)
            .map_or(Hand::RESET, |o| std::mem::replace(&mut o.attack.hands[0], Hand::RESET));
        let on_hit = crate::game::items::item_props::build_on_hit_events(world, tables, ammo, shooter, record.target);
        (record, on_hit, None)
    };
    let id = add_projectile(world, tables, row, area, source, |p| {
        p.owner = shooter;
        p.caster_hook = caster_hook;
        p.target = target;
        p.point = point;
        if let Some(shot) = weapon {
            p.offset = shot.offset;
            p.crust = shot.crust;
            p.base_item = shot.base_item;
            p.from_ammunition = true;
        }
        p.record = record;
        p.on_hit = on_hit;
        p.ability = cast;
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
