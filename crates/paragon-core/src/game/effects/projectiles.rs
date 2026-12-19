//! A projectile (`CProjectile`, constructed at 0x007E8410): an arrow, a bolt, a spell's missile, a trap's or a script's
//! shot, its own object in the world from its making to its arrival, whatever becomes of what made it. It carries the
//! blow it lands: an attack record for a shot (the shooter's main hand moved into it), an ability's cast record for a
//! spell, and a script's prepared event.
//!
//! What happens to one, in order:
//! 1. It is made. A script's flies at once ([`fire_projectile`]). A shooter's is made at its clip's "Projectile Load"
//!    and held at its hand ([`load_projectile`], an attack's and an ability's use's alike), as a shooting placeable's
//!    is ([`placeable_on_anim_event_projectile_load`](crate::world::objects::placeables::placeable_on_anim_event_projectile_load));
//!    either is queued on its maker until the launch.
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

mod flight;
mod launch;

#[cfg(test)]
pub(crate) use flight::fly_projectiles;
pub use flight::{Arrived, NoLevel, ProjectileHost, arrive, update_projectile};
pub(crate) use launch::{CONSTRUCTED_SOURCE, add_projectile, fire_projectile, launch_projectile, load_projectile};

use crate::game::combat::CastRecord;
use crate::game::combat::ability::Flight;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::projectile::{Flying, RESULT_BLOCKED};
use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::prj_base;
use crate::world::World;
use crate::world::game::Data;

/// The mask of the dynamic sweep's `RaycastObjectIds` (the push at 0x007E8D5A and 0x007E8E14).
pub(crate) const DYNAMIC_MASK: u32 = 0x20002;

/// The owner's crust hook a projectile is held at (+0x4B4) as the constructor (0x007E8410) leaves it: 2 (the store at
/// 0x007E8540). An attack's load writes 0 over it (its `Prop01`) and an ability's its `Crust_ID` (0x006B6F60); a
/// shooting placeable's load (`CCPlaceable::OnAnimEventProjectileLoad` 0x00751410) writes none, so a placeable holds
/// and launches its projectile at its model's crust hook 2 (a ballista's `CrustHook2`).
pub(crate) const CONSTRUCTED_CASTER_HOOK: i32 = 2;

/// The target point (+0x4E0..+0x4E8) the constructor (0x007E8410) leaves: 0.0 each, the stores at
/// 0x007E84C4..0x007E84D0.
pub(crate) const CONSTRUCTED_POINT: Vec3 = Vec3::ZERO;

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

/// `CProjectile::GetCasterHoldNode` (0x007E6DA0): the node of its owner's model a projectile is held at and leaves
/// from, as the host last posed it (its world place and turn): the owner's crust hook `caster_hook` where that is not 0
/// (`FindCrustHookNode`), else the owner's `Prop01`. None where the owner is gone, has no model, or has no such node.
pub(crate) fn caster_hold_node(world: &World, owner: u32, caster_hook: i32) -> Option<(Vec3, crate::math::Quat)> {
    world.get(owner)?;
    let posed = &world.model_state(owner)?.posed;
    if caster_hook == 0 {
        return posed.prop01;
    }
    let (index, &(_, node)) = posed
        .crust_nodes
        .iter()
        .enumerate()
        .find(|(_, (id, _))| *id == caster_hook)?;
    let turn = posed
        .crust_turns
        .get(index)
        .copied()
        .unwrap_or(crate::math::Quat::IDENTITY);
    Some((node, turn))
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
/// (`crate::game::items::equipment::weapon_projectile`) and 0 for every other projectile (the constructor's, which an ability's load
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
    /// The last update on the world clock, retaining sub-frame precision in long sessions.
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

/// Whether a projectile's model is drawn on its own (`Fired`) while the area `shown` is: one in flight
/// ([`Projectile::in_flight`]: its model is the one `LoadModel` 0x007E7390 loads and the launch 0x007E80E0 plays), in
/// the area shown (`area`, its object's), whose owner has no drawn entity (`owner_drawn`: any projectile whose owner
/// has a drawn model — creature or placeable — is held and flown by `draw_arrows` via `AttachToHoldNode` 0x007E6F70,
/// leaving `Fired` for ownerless script shots and undrawn owners). Its start puts the model in the scene (+0x62C) of
/// the area it takes (`CProjectile::AddModelToArea` 0x007E69B0, CALL at 0x007E8731: a placeable's own, else the
/// controlled creature's, which is a script's). One in no area is drawn too, for a host with no areas: the exe puts
/// that model in no scene (the `JZ` at 0x007E69D9), a case play does not reach, a script firing only while a creature
/// is controlled in an area.
pub fn drawn_projectile(projectile: &Projectile, area: u32, shown: Option<u32>, owner_drawn: bool) -> bool {
    projectile.in_flight() && (area == OBJECT_INVALID || area == shown.unwrap_or(OBJECT_INVALID)) && !owner_drawn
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
    let stick = prj_base::impact_timeout(data, row) > 0.0;
    let impact_sound = prj_base::sound_mat_type(data, row)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_projectile_keeps_only_undrawn_owner_and_ownerless_shots_in_flight() {
        let flying = Projectile {
            phase: Phase::Flying,
            ..Projectile::default()
        };
        let held = Projectile {
            phase: Phase::Held,
            ..Projectile::default()
        };
        assert!(drawn_projectile(&flying, 10, Some(10), false));
        assert!(drawn_projectile(&flying, OBJECT_INVALID, Some(10), false));
        assert!(!drawn_projectile(&flying, 10, Some(10), true));
        assert!(!drawn_projectile(&flying, 10, Some(20), false));
        assert!(!drawn_projectile(&held, 10, Some(10), false));
    }
}
