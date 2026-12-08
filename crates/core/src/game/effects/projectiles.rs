//! A projectile (`CProjectile`, constructed at 0x007E8410): an arrow, a bolt, a spell's missile, a trap's or a script's
//! shot, its own object in the world from its making to its arrival, whatever becomes of what made it. It carries the
//! blow it lands: an attack record for a shot (the shooter's main hand moved into it), an ability's cast record for a
//! spell, and a script's prepared event.
//!
//! What happens to one, in order:
//! 1. It is made. A script's flies at once ([`fire_projectile`]). A shooter's is made at its clip's "Projectile Load"
//!    and held at its hand ([`load_attack_projectile`]), as a shooting placeable's is
//!    ([`Functions::placeable_on_anim_event_projectile_load`](crate::scripting::commands::Functions::placeable_on_anim_event_projectile_load));
//!    either is queued on its maker until the launch. An ability's is made flying at its launch
//!    ([`launch_ability_projectile`]).
//! 2. A held one is launched at the clip's "Projectile Fire" ([`launch_projectile`]): it leaves the hand, the
//!    ammunition is spent, and a miss is turned to a point past its target.
//! 3. The projectile manager's update flies every flying projectile each frame of game time
//!    ([`crate::game::combat::projectile_manager::update_projectiles`], [`update_projectile`]): its destination is read
//!    again, it steps toward it, and the step is swept; a wall or an object in its way stops it and blocks its blow,
//!    and the objects its sweep passes through are struck on its way. One flown past 1000 m ends with no impact.
//! 4. At the end of its flight it arrives ([`arrive`]): its impact is raised to its event target, it sticks in what it
//!    ended on where its row stays, and the object goes. The stay and the fade that follow are its drawing's.
//!
//! The host answers the level's rays and is told what to sound and draw ([`ProjectileHost`]).

use crate::game::Game;
use crate::game::combat::CastRecord;
use crate::game::combat::ability::{Flight, TABLE_PROJECTILES};
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::projectile::{Flying, RESULT_BLOCKED, Struck};
use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The source position (+0x4D0..+0x4D8) the constructor (0x007E8410) leaves: 0.0 each, the stores at
/// 0x007E84A6..0x007E84B9.
pub(crate) const CONSTRUCTED_SOURCE: Vec3 = Vec3::ZERO;

/// The owner's crust hook a projectile is held at (+0x4B4) as the constructor (0x007E8410) leaves it: 2 (the store at
/// 0x007E8540). An attack's load writes 0 over it (its `Prop01`) and an ability's its `Crust_ID` (0x006B6F60); a
/// shooting placeable's load (`CCPlaceable::OnAnimEventProjectileLoad` 0x00751410) writes none, so a placeable holds
/// and launches its projectile at its model's crust hook 2 (a ballista's `CrustHook2`).
pub(crate) const CONSTRUCTED_CASTER_HOOK: i32 = 2;

/// The caster hook an attack's load writes (`casterHook` = the ability's `Crust_ID` local, 0 for command type 1,
/// 0x006B6F60): its owner's `Prop01`.
const ATTACK_CASTER_HOOK: i32 = 0;

/// The target point (+0x4E0..+0x4E8) the constructor (0x007E8410) leaves: 0.0 each, the stores at
/// 0x007E84C4..0x007E84D0.
const CONSTRUCTED_POINT: Vec3 = Vec3::ZERO;

/// Where a projectile is in its life (`CProjectile`'s state +0x448 and its removal mark +0x444). Its arrival ends it:
/// the stay (+0x448 3) and the cessation (4) are its drawing's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Made at its maker's "Projectile Load" and held at the maker's hold node until it is launched: the constructor's
    /// 0 (0x007E8568), 1 once `AttachToHoldNode` (0x007E6F70) hangs it on the node.
    Held,
    /// Flying (+0x448 2), the one state `CProjectile::Update` (0x007E9630) moves: a script's from its making
    /// (0x00661E22), a held one from its launch (`CCObject::RaiseProjectileLaunched` 0x006985A0, the store at
    /// 0x006985C6).
    Flying,
    /// Marked for removal (+0x444 2, `CProjectile::MarkForRemoval` 0x007E6850): its model did not load, so the manager
    /// takes it away at its next update, with no flight and no impact.
    Removed,
}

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
/// 0x007E69B0 at 0x007E8731, [`drawn_projectile`]), HideLaunch's fade to 0 (0x007E875E..0x007E8799), the weapon trails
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

/// `CProjectile::GetCasterHoldNode` (0x007E6DA0): the node of its owner's model a projectile is held at and leaves
/// from, as the host last posed it (its world place and turn): the owner's crust hook `caster_hook` where that is not 0
/// (`FindCrustHookNode`), else the owner's `Prop01`. None where the owner is gone, has no model, or has no such node.
pub(crate) fn caster_hold_node(world: &World, owner: u32, caster_hook: i32) -> Option<(Vec3, crate::math::Quat)> {
    world.get(owner)?;
    let posed = &world.model_state(owner)?.posed;
    if caster_hook == 0 {
        return posed.prop01;
    }
    let index = posed.crust_nodes.iter().position(|(id, _)| *id == caster_hook)?;
    let turn = posed
        .crust_turns
        .get(index)
        .copied()
        .unwrap_or(crate::math::Quat::IDENTITY);
    Some((posed.crust_nodes[index].1, turn))
}

/// Whether a projectile's weapon trails are on, as `CProjectile::SetWeaponTrailsActive` (0x007E7FC0) is called on it:
/// off from its start (`Start` 0x007E8700 pushes 0, 0x007E879B), on from its launch (`Launch` 0x007E80E0 pushes 1) and
/// off at its arrival (`Arrive` 0x007E90B0); and the call does nothing at all for a projectile whose crust effect was
/// placed (its handle +0x484 not -1, the test at 0x007E7FE2; `AttachToHoldNode` 0x007E6F70 places it at the start where
/// +0x4AC is not 0), so such a one never trails.
pub fn weapon_trails_on(launched: bool, arrived: bool, crust: i32) -> bool {
    launched && !arrived && crust == 0
}

/// `CProjectile::AttachToHoldNode` (0x007E6F70), where a held projectile's model is put. With its owner (+0x4BC), the
/// owner's model and its hold node (`GetCasterHoldNode` 0x007E6DA0: the owner's crust hook +0x4B4 where that is not 0,
/// else its `Prop01`) it is made that node's child at this place in the node's frame: the unit z
/// (`Math::Vector4f::UnitZW` 0x0053DD30) scaled by the projectile's offset +0x4F0 (`ScaledXYZ` 0x00462010 at
/// 0x007E701B), so (0, 0, `offset`). The offset is an attack's main hand's `ProjectileOffset`
/// (`Functions::weapon_projectile_offset`) and 0 for every other projectile (the constructor's, which an ability's load
/// and a placeable's leave).
///
/// The rest of the function is where its state is kept. With no owner, model or node the projectile is put at its
/// source instead (+0x4D0, `SetPosition` at 0x007E705D): a script's, which has no owner and is made at its source
/// (`Functions::add_projectile`). Its crust effect +0x4AC, where not 0, is then placed on it at scale 1 and kept at
/// +0x480 (0x007E7062..0x007E70A7): the host's, from [`Projectile::crust`]. Last, the state +0x448 goes from 0 to 1,
/// held (0x007E70BA..0x007E70C2): [`Phase::Held`], and a script's projectile, made at 2, keeps its 2.
pub fn attach_to_hold_node(offset: f32) -> Vec3 {
    Vec3::Z * offset
}

/// A projectile, as the `CProjectile` (0x007E8410) keeps it: its prj_base row (+0x4A4), the target point (+0x4E0) and
/// object (+0x4C0), the crust effect (+0x4AC, the effect the start 0x007E7062 makes and keeps at +0x480), the wide
/// angle (+0x4B9), the event target (+0x4C4), the blow it carries (the attack record and the cast record), the custom
/// impact event (+0x4F4, SetProjectileImpactEvent's), its flight and where it is in its life.
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
pub struct Projectile {
    pub kind: i32,
    pub point: Vec3,
    pub target: u32,
    pub crust: i32,
    /// The crust hook it sticks to (+0x4A8): 0 as the constructor leaves it (0x007E8522, EBX zeroed at 0x007E847C),
    /// written when its load ends with a target (`projectile_manager::start_hook`, 0x00679B10), and made 1 by a read of
    /// its destination that finds the target's model without it (`cast::get_destination`, 0x007E6F4A); the look-at
    /// tries it first (0x006CAD18).
    pub hook: u32,
    /// The owner's crust hook it is held at and leaves from (+0x4B4, read only by the hold-node function 0x007E6DA0,
    /// [`caster_hold_node`]): 2 as constructed ([`CONSTRUCTED_CASTER_HOOK`], a placeable's), an ability's `Crust_ID`, 0
    /// for an attack's (its owner's `Prop01`).
    pub caster_hook: i32,
    /// How far along its hold node's z it is held (+0x4F0, [`attach_to_hold_node`]): an attack's main hand's
    /// `ProjectileOffset`.
    pub offset: f32,
    pub wide_angle: bool,
    pub event_target: u32,
    /// The object that made it (+0x4BC): -1 as constructed and for a script's (`FireProjectile` writes none); a
    /// shooter, a caster, or a shooting placeable (`CCPlaceable::OnAnimEventProjectileLoad` 0x00751410, the store at
    /// 0x00751536).
    pub owner: u32,
    /// The base item of the item it was made from (+0x4B0): 0 as constructed; the ammunition's or a shooting
    /// placeable's item's (0x00751540); ATTACK_IMPACT's int 2.
    pub base_item: i32,
    /// Made from its owner's ammunition (+0x4BA, set at 0x006B7064): its launch spends one.
    pub from_ammunition: bool,
    /// The on-hit events its blow sends (+0x4F8): a shot's ammunition's, built at its load (`CCItem::BuildOnHitEvents`
    /// 0x00757FC0 from 0x006B6F60), none for any other; its first attack impact with a result other than 0, 3 and 5
    /// queues them and empties the list (`RaiseAttackImpact` 0x007E87C0).
    pub on_hit: Vec<EventData>,
    pub phase: Phase,
    /// Its attack record (`CProjectile::GetAttackRecord` 0x007E68A0): a shot's main hand moved in at the load, {0, -1,
    /// -1} for every other as made (0x00697254). A stop on its way makes its result BLOCKED unless it is a miss
    /// (0x007E94A6).
    pub record: Hand,
    /// An ability's cast record (+0x488, `fromAbility` +0x4B8): its arrival raises ABILITY_CAST_IMPACT from it.
    pub ability: Option<CastRecord>,
    pub impact: Option<EventData>,
    /// The row's flight, none where no tables were at hand (the projectile then arrives on its first update).
    pub flight: Option<Flight>,
    pub flying: Flying,
    /// The objects it has struck on its way (the hit list, +0x498): each is struck once.
    pub hits: Vec<u32>,
    /// The game time of its last update.
    pub last: f64,
}

impl Default for Projectile {
    /// The constructor's fields (0x007E8410): row 0, point (0, 0, 0), target, event target and owner -1, hook, crust,
    /// offset and base item 0, caster hook 2, not launched, records as made.
    fn default() -> Self {
        Self {
            kind: 0,
            point: CONSTRUCTED_POINT,
            target: OBJECT_INVALID,
            crust: 0,
            hook: 0,
            caster_hook: CONSTRUCTED_CASTER_HOOK,
            offset: 0.0,
            wide_angle: false,
            event_target: OBJECT_INVALID,
            owner: OBJECT_INVALID,
            base_item: 0,
            from_ammunition: false,
            on_hit: Vec::new(),
            phase: Phase::Held,
            record: Hand::RESET,
            ability: None,
            impact: None,
            flight: None,
            flying: Flying::new(CONSTRUCTED_SOURCE),
            hits: Vec::new(),
            last: 0.0,
        }
    }
}

impl Projectile {
    /// Flying: the one state `CProjectile::Update` (0x007E9630) moves.
    pub fn in_flight(&self) -> bool {
        self.phase == Phase::Flying
    }

    /// Its blow was stopped or missed (an attack record's result 5 or 3): it stays where it stopped rather than at the
    /// hook of what it ended on (`StickInTarget` 0x007E79D0, the tests at 0x007E7BF8..0x007E7C00).
    pub fn blocked_or_missed(&self) -> bool {
        matches!(self.record.result, RESULT_BLOCKED | RESULT_MISS)
    }
}

/// The projectile of `o` whose model is drawn on its own while the area `shown` is: one in flight
/// ([`Projectile::in_flight`]: its model is the one `LoadModel` 0x007E7390 loads and the launch 0x007E80E0 plays), in
/// the area shown, with no creature owning it (a creature's are drawn from its hand, the host's arrows): its start puts
/// the model in the scene (+0x62C) of the area it takes (`CProjectile::AddModelToArea` 0x007E69B0, CALL at 0x007E8731:
/// a placeable's own, else the controlled creature's, which is a script's). One in no area is drawn too, for a host
/// with no areas: the exe puts that model in no scene (the `JZ` at 0x007E69D9), a case play does not reach, a script
/// firing only while a creature is controlled in an area. None for any other object.
pub fn drawn_projectile(world: &World, o: u32, shown: Option<u32>) -> Option<&Projectile> {
    let shown = shown.unwrap_or(OBJECT_INVALID);
    let area = world.place(o).map_or(OBJECT_INVALID, |at| at.area);
    world.projectile(o).filter(|p| {
        p.in_flight()
            && (area == OBJECT_INVALID || area == shown)
            && !world.get(p.owner).is_some_and(|w| w.kind == ObjectType::Creature)
    })
}

/// What `CProjectile::Arrive` (0x007E90B0) does with the object a projectile ends on ([`arrival_on`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectileArrival {
    /// It is made a child of the object's hook node (`StickInTarget` 0x007E79D0, [`stick_in_target`]).
    pub stick: bool,
    /// The event the object plays for it (its slot +0xD8), at the projectile's place; none where it plays nothing.
    pub impact_sound: Option<String>,
}

/// What the projectile of prj_base row `row` does with the object it ends on, `ended_on`, its +0x4C0 as `Arrive`
/// (0x007E90B0) reads it: its target, which a miss has cleared (`ScatterMissAim` 0x007E79C1), or the object whose shape
/// stopped it (0x007E949B; a wall leaves no object's id there). None where no such object is (`GetObjectById` at
/// 0x007E90D9, the `JZ` 0x007E90E2, [`World::object`]: a miss's flight, a wall, a target gone; an object with no model
/// is found all the same, the stick then finding no hook node to hang from). With the object, it sticks in it only
/// where the row's `ImpactTimeout` (the cache entry's +0x34) is above 0 (`FLDZ / FCOMP / TEST AH,0x5 / JP` at
/// 0x007E90F5..0x007E90FF: 0, a negative and a NaN do not stick), so a bolt that does not stay is not attached; then
/// the row's `SoundMatType` (column 0x35DB27AA of table 4, prj_base, read as an int at 0x007E912A) is handed to the
/// object's slot +0xD8 with the projectile's new place (0x007E9147), which plays its impact
/// ([`crate::audio::materials::play_impact_sound`]) whatever the blow's result was; a row without the cell plays
/// nothing (`JZ` 0x007E9131).
pub fn arrival_on(data: &dyn Data, world: &World, row: i32, ended_on: u32) -> Option<ProjectileArrival> {
    world.object(ended_on)?;
    let stick = data
        .m2da_float(TABLE_PROJECTILES, "ImpactTimeout", row, "")
        .is_some_and(|timeout| timeout > 0.0);
    let impact_sound = data
        .m2da_int(TABLE_PROJECTILES, "SoundMatType", row, "")
        .and_then(|material| crate::audio::materials::play_impact_sound(data, world, ended_on, material));
    Some(ProjectileArrival { stick, impact_sound })
}

/// The two nodes of a projectile's model that `StickInTarget` measures, as world places (each node's transform of the
/// origin, the slot +8 calls at 0x007E7B61 and 0x007E7B71): `spawnhook` and `impacthook` (the names at 0x00C11830 and
/// 0x00C11834).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickHooks {
    pub spawn: Vec3,
    pub impact: Vec3,
}

/// `CProjectile::StickInTarget` (0x007E79D0, from `CProjectile::Arrive` 0x007E90B0): the place and turn a projectile is
/// given in its target's hook node (`GetTargetHookNode` 0x007E6F00) as it is made that node's child (the model's slot
/// +0xF0 at 0x007E7CC4, whose answer is the stuck byte +0x441). `hook_turn` is the hook node's world turn (its slot
/// +0x14, 0x007E7B97) and `turn` the projectile's own (`AnimBase::GetOrientation` 0x00A5CD00).
///
/// A model lacking either node is put at the hook's origin unturned, the (0, 0, 0) and identity the code starts from
/// (0x007E7A54..0x007E7A82, the branch at 0x007E7B1D). With both, the offset is the spawnhook's place less the
/// impacthook's (`SubHomogeneous` 0x004D4750), or, for an attack result of 5 (blocked) or 3 (miss) (`GetAttackRecord`
/// 0x007E68A0, the tests at 0x007E7BF8..0x007E7C00: [`Projectile::blocked_or_missed`]), the projectile's position
/// (+0x120) less its destination (`GetDestination` 0x007E7120, `destination`); the offset is turned by the hook's
/// inverse turn (the conjugate, 0x007E7BAA..0x007E7BD6, `RotateVector` 0x004CB6D0) and the turn is that inverse times
/// its own (`Quaternion::Multiply` 0x004CB640).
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

/// What a projectile's update asks of its host, and tells it.
pub trait ProjectileHost {
    /// The level's ray from `from` to `to` under `mask` (the world's ray, 0x00648C60): where it met a shape and what it
    /// struck.
    fn ray(&mut self, from: Vec3, to: Vec3, mask: u32) -> Option<(Vec3, Struck)>;
    /// `World::RaycastObjectIds` (0x00648FC0): the ids of the objects whose shapes the mask meets along the segment, in
    /// the order the scene reports them, given the world as it stands.
    fn objects(&mut self, world: &World, from: Vec3, to: Vec3, mask: u32) -> Vec<u32>;
    /// It met a wall at `at` whose surface has a sound row, which plays there (0x007E67F0).
    fn met_wall(&mut self, projectile: &Projectile, at: Vec3, surface: i32);
    /// Its flight is over and its object goes (`Arrive` 0x007E90B0, the flight sound stopped at 0x007E9155), as it ends
    /// on `arrival`'s object, or with none: past 1000 m (0x007E9630) or with no arc to fly (0x007E6850), where it
    /// raised nothing.
    fn ended(&mut self, world: &World, id: u32, projectile: &Projectile, arrival: Option<Arrived>);
}

/// A level with no shapes and a host that sounds and draws nothing: what a host with no scene answers.
pub struct NoLevel;

impl ProjectileHost for NoLevel {
    fn ray(&mut self, _: Vec3, _: Vec3, _: u32) -> Option<(Vec3, Struck)> {
        None
    }

    fn objects(&mut self, _: &World, _: Vec3, _: Vec3, _: u32) -> Vec<u32> {
        Vec::new()
    }

    fn met_wall(&mut self, _: &Projectile, _: Vec3, _: i32) {}

    fn ended(&mut self, _: &World, _: u32, _: &Projectile, _: Option<Arrived>) {}
}

/// The manager's update over a level of `ray` and `objects` that sounds and draws nothing: what the tests run. Answers
/// the flights it ended, with how each ended.
#[cfg(test)]
pub(crate) fn fly_projectiles(
    world: &mut World,
    ray: &mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>,
    objects: &mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
) -> Vec<(u32, Option<Arrived>)> {
    struct Level<'a> {
        ray: &'a mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>,
        objects: &'a mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
        ended: Vec<(u32, Option<Arrived>)>,
    }
    impl ProjectileHost for Level<'_> {
        fn ray(&mut self, from: Vec3, to: Vec3, mask: u32) -> Option<(Vec3, Struck)> {
            (self.ray)(from, to, mask)
        }
        fn objects(&mut self, world: &World, from: Vec3, to: Vec3, mask: u32) -> Vec<u32> {
            (self.objects)(world, from, to, mask)
        }
        fn met_wall(&mut self, _: &Projectile, _: Vec3, _: i32) {}
        fn ended(&mut self, _: &World, id: u32, _: &Projectile, arrival: Option<Arrived>) {
            self.ended.push((id, arrival));
        }
    }
    let mut level = Level {
        ray,
        objects,
        ended: Vec::new(),
    };
    crate::game::combat::projectile_manager::update_projectiles(
        &mut crate::scripting::delivery::functions(world).game,
        &mut level,
    );
    level.ended
}

/// How a projectile's flight ended, for its sound and its drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrived {
    /// What it ended on (its +0x4C0: its target, or what stopped it; none for a wall or a miss's flight), with what it
    /// does there ([`arrival_on`]).
    pub on: Option<(u32, ProjectileArrival)>,
    /// Where it is.
    pub at: Vec3,
}

/// One projectile's update (`CProjectile::Update` 0x007E9630), run by the manager's
/// ([`crate::game::combat::projectile_manager::update_projectiles`]): one marked for removal goes; a held one waits for
/// its launch; one flown past 1000 m begins its cessation, with no impact; a flying one is flown ([`fly`]).
pub fn update_projectile(game: &mut Game<'_>, host: &mut dyn ProjectileHost, id: u32) {
    let Some(p) = game.world.projectile(id) else {
        return;
    };
    match p.phase {
        Phase::Removed => {
            game.world.destroy(id);
        }
        Phase::Held => {}
        Phase::Flying if p.flying.flown_too_far() => {
            host.ended(game.world, id, p, None);
            game.world.destroy(id);
        }
        Phase::Flying => fly(game, host, id),
    }
}

/// One update of a flying projectile (`CProjectile::UpdateFlying` 0x007E9170), in its order: the destination read again
/// (the target's hook node, else where the target stands, else the point: `GetDestination` 0x007E7120), the step toward
/// it, and the step swept (`SweepCollision` 0x007E8C10). The sweep's first part is the level's static ray, which a
/// wall, or an object that is neither its target (+0x4C0) nor its caster (+0x4BC), stops (0x007E8CF9..0x007E8D07): it
/// is left where it stopped, what stopped it becomes its target (0x007E949B), and its attack record's result becomes
/// BLOCKED unless it is a miss (0x007E94A6..0x007E94AB). The second part, for a row with DynamicCollisions and where
/// nothing stopped it, strikes the objects its step passed through, each once over its flight, with one impact naming
/// them, raised from where the step began (0x007E900D, before `SetPosition` 0x007E94BA); only an update that flew a
/// step sweeps (the launch's returns first, 0x007E918A). A flight that ends, on a stop or at its destination, arrives
/// ([`arrive`]); a launch that finds no arc ends with no impact (0x007E6850). A frame of no time moves nothing.
fn fly(game: &mut Game<'_>, host: &mut dyn ProjectileHost, id: u32) {
    let Some(p) = game.world.projectile(id) else { return };
    let (owner, target, mut hook) = (p.owner, p.target, p.hook);
    let flight = p.flight;
    let now = game.world.clock().now;
    let aim = crate::game::cast::get_destination(game.world, target, &mut hook, p.point);
    let from = game.world.place(id).map_or(p.flying.at, |o| o.position);
    let dt = (now - p.last).max(0.0) as f32;
    // The distance flown before the static test runs, from the caster's space as it is now (`IsInsideCasterSpace`
    // 0x007E6A10): none for a projectile with no creature owner.
    let skip = crate::game::combat::projectile::arrow_sweep_skip(game.world, game.tables(), owner);
    let step_began = p.flying;
    let mut flying = step_began;
    let (stop, arrived) = {
        let world = &mut *game.world;
        let mut roll = || world.random_mut().crt_rand();
        let mut ray = |a: Vec3, b: Vec3, m: u32| host.ray(a, b, m);
        match &flight {
            Some(flight) => flying.update(flight, dt, aim, skip, owner, target, &mut roll, &mut ray),
            None => flying.finish(aim, None, 0.0, owner, target, &mut roll, &mut ray),
        }
    };
    let Some(p) = game.world.projectile(id) else { return };
    if arrived && stop.is_none() && flying.unreachable() {
        let mut ended = p.clone();
        ended.flying = flying;
        ended.hook = hook;
        host.ended(game.world, id, &ended, None);
        game.world.destroy(id);
        return;
    }
    let passed = match flight {
        Some(flight) if flight.dynamic_collisions && stop.is_none() && step_began.launched() && dt > 0.0 => {
            raycast_object_ids(host, game.world, from, flying.at, flight.width, p)
        }
        _ => Vec::new(),
    };
    if !arrived && stop.is_none() && passed.is_empty() {
        if let Some(place) = game.world.place_mut(id) {
            place.position = flying.at;
        }
        if let Some(p) = game.world.projectile_mut(id) {
            p.flying = flying;
            p.hook = hook;
            p.last = now;
        }
        return;
    }
    // The end callback sees both the old component in the world and the updated flight. A continuing impact can
    // move the component's payload out while it queues events, after the last host callback.
    let mut p = if arrived || stop.is_some() {
        p.clone()
    } else {
        let Some(p) = game.world.projectile_mut(id) else { return };
        std::mem::take(p)
    };
    p.flying = flying;
    p.hook = hook;
    if !passed.is_empty() {
        // Raised as the step began: its heading then (the model is turned after, 0x007E95E0), and where it was (the
        // object is moved after, `SetPosition` 0x007E94BA).
        p.flying = step_began;
        raise_impact(game, id, &mut p, Some(&passed));
        p.flying = flying;
        // The ids struck join the hit list after the impact (0x007E9012..0x007E9087).
        if p.hits.is_empty() && p.hits.capacity() < passed.len() {
            p.hits = passed;
        } else {
            p.hits.extend(passed);
        }
    }
    if let Some(stop) = stop {
        if let Some(surface) = stop.surface {
            host.met_wall(&p, stop.point, surface);
        }
        p.target = stop.object.unwrap_or(OBJECT_INVALID);
        if p.record.result != RESULT_MISS {
            p.record.result = RESULT_BLOCKED;
        }
    }
    p.last = now;
    if let Some(o) = game.world.place_mut(id) {
        o.position = p.flying.at;
    }
    if stop.is_some() || arrived {
        arrive(game, host, id, p);
    } else if let Some(stored) = game.world.projectile_mut(id) {
        *stored = p;
    }
}

/// `CProjectile::Arrive` (0x007E90B0), as a flight ends, in its order: the impact raised with no hit list
/// (`RaiseImpact` 0x007E89F0 at 0x007E90B7, [`raise_impact`]); its weapon trails off and its crust effect stopped, the
/// host's drawing; with the object it ended on (+0x4C0), the stick and the impact's sound ([`arrival_on`]); its flight
/// sound stopped and the stay begun (+0x448 3), which with the cessation after it is its drawing's: the object goes
/// now.
pub fn arrive(game: &mut Game<'_>, host: &mut dyn ProjectileHost, id: u32, mut p: Projectile) {
    raise_impact(game, id, &mut p, None);
    let on = game
        .tables
        .and_then(|data| arrival_on(data, game.world, p.kind, p.target).map(|arrival| (p.target, arrival)));
    let at = p.flying.at;
    host.ended(game.world, id, &p, Some(Arrived { on, at }));
    game.world.destroy(id);
}

/// `CProjectile::RaiseImpact` (0x007E89F0): to its event target, which is its owner where none was given (the store at
/// 0x007E8A02), and only where that object is (`GetObjectById`): a script's prepared event (SetProjectileImpactEvent's,
/// of a type not 0) is sent in place of the rest, its creator the projectile, and used up (0x007E8A72); else an
/// ability's projectile raises ABILITY_CAST_IMPACT from its cast record
/// ([`crate::game::combat::ability::queue_ability_cast_impact`], 0x007E71C0); else ATTACK_IMPACT from its attack record
/// ([`raise_attack_impact`]). `hits` is a sweep's list (none at the arrival). Each is queued due now
/// (`AIMaster::AddEventDeltaTime(0, 0, ...)`).
fn raise_impact(game: &mut Game<'_>, id: u32, p: &mut Projectile, hits: Option<&[u32]>) {
    if p.event_target == OBJECT_INVALID {
        p.event_target = p.owner;
    }
    let receiver = p.event_target;
    if game.world.object(receiver).is_none() {
        return;
    }
    if p.impact.as_ref().is_some_and(|e| e.kind != 0)
        && let Some(mut event) = p.impact.take()
    {
        event.creator = id;
        game.world.add_event_now(receiver, event);
        return;
    }
    if let Some(record) = p.ability {
        crate::game::combat::ability::queue_ability_cast_impact(
            game.world,
            game.tables(),
            id,
            receiver,
            &record,
            &p.flying,
            hits,
        );
        return;
    }
    raise_attack_impact(game, id, p, receiver, hits);
}

/// `CProjectile::RaiseAttackImpact` (0x007E87C0): `EVENT_TYPE_ATTACK_IMPACT` (29) to `receiver`, creator the
/// projectile; object 0 the event target, objects 1 and up the ids struck, or with no hit list (an arrival) the attack
/// record's target (0x007E88AA); ints 0 and 1 the record's result and damage effect (born 0 and -1, 0x00697254) and int
/// 2 the projectile's base item (+0x4B0, 0x007E8861); vector 0 where it is (+0x120) and vector 1 its model's Y axis,
/// the flight's direction (`GetModelRotation` 0x007E6D80, `GetYAxis` 0x004CBD30, `SetVector(1, ..)`), each a location's
/// position here, the one part of an event's location `GetEventLocation` (0x00658470) reads. Then, for a result other
/// than 0, 3 and 5, the on-hit events its load built ([`Projectile::on_hit`]), each queued to the same receiver, due
/// now, and the list emptied (0x007E8942..0x007E895B): a later impact of the same projectile (a sweep's, then the
/// arrival's) sends none.
fn raise_attack_impact(game: &mut Game<'_>, id: u32, p: &mut Projectile, receiver: u32, hits: Option<&[u32]>) {
    let at = game.world.place(id).map_or(p.flying.at, |o| o.position);
    let struck = hits.unwrap_or_else(|| std::slice::from_ref(&p.record.target));
    let e =
        crate::scripting::event_types::attack_impact::projectile(crate::scripting::event_types::attack_impact::Shot {
            projectile: id,
            receiver,
            struck,
            result: p.record.result,
            effect: p.record.effect,
            base_item: p.base_item,
            at,
            heading: p.flying.heading(),
        });
    game.world.add_event_now(receiver, e);
    if !matches!(p.record.result, 0 | RESULT_MISS | RESULT_BLOCKED) {
        for event in std::mem::take(&mut p.on_hit) {
            game.world.add_event_now(receiver, event);
        }
    }
}

/// The objects a step from `from` to `to` passes through that the hit list does not hold yet
/// (`CProjectile::SweepCollision` 0x007E8C10, part 2): `World::RaycastObjectIds` (0x00648FC0, called with the mask
/// pushed at 0x007E8D5A and the segment at 0x007E8D5F) under [`DYNAMIC_MASK`] along the step (0x007E8D71), and, for a
/// model wider than [`SIDE_RAYS_OVER`] (0x007E8D87), along two more, each shifted `width` to either side of the step
/// across its direction (`normalize(normalize(direction).cross(UnitZ))`, 0x007E8DA5 and 0x007E8DFB), the ids merged
/// without repeats (0x00648FC0 appends one only where `VectorIndexOf` does not find it). Then the ids in `p`'s hit list
/// (+0x498), its target (+0x4C0) and its caster (+0x4BC) are taken out (`VectorRemoveValue`, 0x007E8FB6..0x007E8FF4).
fn raycast_object_ids(
    host: &mut dyn ProjectileHost,
    world: &World,
    from: Vec3,
    to: Vec3,
    width: f32,
    p: &Projectile,
) -> Vec<u32> {
    let eligible = |id: u32| id != p.target && id != p.owner && !p.hits.contains(&id);
    let mut found = host.objects(world, from, to, DYNAMIC_MASK);
    let mut kept = 0;
    for i in 0..found.len() {
        let id = found[i];
        if eligible(id) && !found[..kept].contains(&id) {
            found[kept] = id;
            kept += 1;
        }
    }
    found.truncate(kept);
    // The f32 width against the double (`FLD float` / `FCOMP double` at 0x007E8D76..0x007E8D7C; not above it, or a NaN,
    // casts no side rays: `TEST AH,0x41` / `JNZ` at 0x007E8D84).
    if f64::from(width) > SIDE_RAYS_OVER {
        // `Vector3::Normalized` (0x00451A30) of the step (0x007E8DA5), crossed with `UnitZ` (0x007E8DAA..0x007E8DF7)
        // and normalized again (0x007E8DFB): across the step, level; (1, 0, 0) where either is too short to have a
        // direction.
        let side = (to - from).normalized().cross(Vec3::Z).normalized() * width;
        for shift in [side, -side] {
            for id in host.objects(world, from + shift, to + shift, DYNAMIC_MASK) {
                if eligible(id) && !found.contains(&id) {
                    found.push(id);
                }
            }
        }
    }
    found
}

/// The mask of the dynamic sweep's `RaycastObjectIds` (the push at 0x007E8D5A and 0x007E8E14).
pub(crate) const DYNAMIC_MASK: u32 = 0x20002;

/// A model's width at most this casts no side rays (the double at 0x00AE7D70, compared at 0x007E8D7C with the f32 width
/// widened: a width of 0.1f32, just above the double, casts them).
const SIDE_RAYS_OVER: f64 = 0.1;

impl World {
    /// A projectile's own values (`CCProjectile`'s), the part of the object of id `id`: none for an id naming no object
    /// and for an object of another kind.
    pub fn projectile(&self, id: u32) -> Option<&Projectile> {
        self.part(id)
    }

    /// [`World::projectile`], to change it: the part is marked changed, not the object.
    pub fn projectile_mut(&mut self, id: u32) -> Option<&mut Projectile> {
        self.part_mut(id)
    }
}
