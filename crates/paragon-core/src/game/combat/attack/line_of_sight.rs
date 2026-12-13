//! `Combat::LineOfSight` and `CCArea::LineOfSight`: the attack's sight ray and what blocks it.

use crate::game::Game;
use crate::math::Vec3;
use crate::world::World;
use crate::world::doors;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;

/// A creature's head height where it has no model or no `head` node (0x00B0F44C).
pub const DEFAULT_HEAD: f32 = 1.75;

/// The mask of `Combat::LineOfSight`'s ray at a creature (0x0067C896 `PUSH 0x24`): placeables and static geometry.
pub const CREATURE_SIGHT_MASK: u32 = 0x24;
/// The mask of its ray at anything else (0x0067C750 at 0x0067C8D9, `MOV dword ptr [ESP + 0x18], 0x4`): placeables
/// alone, unless the target is a door [`has_los_mask`] holds for (0x0067C8EE, [`CREATURE_SIGHT_MASK`]).
pub const PLACEABLE_SIGHT_MASK: u32 = 4;

/// The well-known variable 12 (`ScriptVariableNames::RegisterWellKnown` 0x004E85C0, at 0x004E86EB the name at
/// 0x00AF1220): an area transition's destination area.
pub const PLC_AT_DEST_AREA_TAG: &str = "PLC_AT_DEST_AREA_TAG";

/// `CCPlaceable::HasLosMask` (0x0074D250): a door (BaseType +0x638 is 1, 0x0074D28E) whose local string 12
/// ([`PLC_AT_DEST_AREA_TAG`], `ForScript_GetLocalString` 0x00702EF0 with the key {0, 12}; empty where it has none) is
/// not empty (0x0074D2C5) and is not "none" in any case (`EqualsNoCase`, 0x0074D2F7; the answer at 0x0074D32A): an area
/// transition. The ray of `Combat::LineOfSight` at it then takes static geometry too (0x0067C8EC), and its use spot's
/// door extra is 0.25 (`GetPatchUseSpot` 0x0074E3AC). The test of the embedded variable table at 0x0074D29C (this +
/// 0x2E0 null, only for a null placeable) has no case in an object that exists. The door is the placeable's `base_type`
/// state, where the host gives one; the locals are the object's own. False for an id naming no object.
pub fn has_los_mask(world: &World, o: u32) -> bool {
    crate::world::objects::door::is_door(world, &crate::game::NO_TABLES, o)
        && world.script_state(o).is_some_and(|s| {
            s.locals
                .strings
                .get(PLC_AT_DEST_AREA_TAG)
                .is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
        })
}

/// The ray `Combat::LineOfSight` (0x0067C750) casts: from `from` to `to` under `mask`, through
/// `CCArea::LineOfSightRaised` (0x0067C610), which lets a blocking hit within 0.1 m of `end` (the unraised end)
/// through. The object it ignores is the target (its argument 3, which every caller passes as the target's id).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightRay {
    pub from: Vec3,
    pub to: Vec3,
    pub end: Vec3,
    pub mask: u32,
}

impl SightRay {
    /// Whether `Data::attack_line_of_sight` lets this ray through (defaulting to true without host collision).
    pub fn is_clear(self, tables: &dyn crate::world::game::Data, ignore: u32) -> bool {
        tables
            .attack_line_of_sight(self.from, self.to, ignore, self.end, self.mask)
            .unwrap_or(true)
    }
}

/// `Combat::LineOfSight`'s ray from `attacker` to `target` (0x0067C750; DAOLib dev/COMBAT.md, the attack's sight test),
/// with the sideways shift `shift` (`CCCombatData::RangedSightOffset` 0x007C3680 of the attacker's,
/// [`ranged_sight_offset`]).
/// - The start: `start` where the caller gives one (0x0067C789, a use spot's ground, `CCPlaceable::MeleeRingSpot`
///   0x0074F240), as given. Else the attacker's place; for a creature (0x0067C7B1) moved along its right by `shift`:
///   the right is normalize(normalize(dir) x (0, 0, 1)) (0x0067C7D7, the cross, 0x0067C827), each `Vector3::Normalized`
///   (0x00451A30, [`crate::math::angle::normalized`](crate::math::Vec3::normalized)) giving (1, 0, 0) for a vector of
///   squared length 1e-6 or less, so a target straight above or below shifts it along +x and one at the same place
///   along -y.
/// - A creature target (0x0067C88C not taken): to its place raised by its own `GetHeight(1)` (0x0067C89A), the start
///   raised by the attacker's (0x0067C8AC), mask 0x24; the end is the target's unraised place.
/// - Anything else (0x0067C8D0): to its slot 29 strike point from the start (0x0067C928, a placeable's
///   [`placeable_strike_point`]), unraised, the start raised by the attacker's `GetHeight(1)` (0x0067C90D); mask 4, or
///   0x24 for a placeable (0x0067C8E1) that [`has_los_mask`] holds for.
///
/// The heights are `GetHeight(1)` (`CCCreature::GetHeight` 0x006A1A30, [`head_height`]). The target's local variables
/// give an area transition's tag ([`has_los_mask`]). None where either end is no object with a place and a model.
pub fn sight_ray(world: &World, attacker: u32, target: u32, start: Option<Vec3>, shift: f32) -> Option<SightRay> {
    use crate::world::state::object::ObjectType;
    let (a_kind, attacker_place) = (world.get(attacker)?.kind, world.place(attacker)?);
    world.model_state(attacker)?;
    let target_place = world.place(target)?;
    let from = start.unwrap_or_else(|| {
        let a = attacker_place.position;
        if a_kind != ObjectType::Creature {
            return a;
        }
        let d = (target_place.position - a).normalized();
        // d x (0, 0, 1) = (d.y, -d.x, 0).
        let right = Vec3::new(d.y, -d.x, 0.0).normalized();
        a + right * shift
    });
    let (Vec3 { x, y, z }, head) = (from, head_height(world, attacker));
    sight_ray_from(world, Vec3::new(x, y, z + head), target)
}

/// [`sight_ray`] from a start already raised by the attacker's `GetHeight(1)`: the target's end, its unraised end and
/// the mask, by what the target is (0x0067C88C, 0x0067C8E1, 0x0067C8EC). None where the target is no object with a
/// place, a model and its script state.
pub fn sight_ray_from(world: &World, from: Vec3, target: u32) -> Option<SightRay> {
    use crate::world::state::object::ObjectType;
    let kind = world.get(target)?.kind;
    let (target_place, target_model) = (world.place(target)?, world.model_state(target)?);
    world.script_state(target)?;
    if kind == ObjectType::Creature {
        let Vec3 { x, y, z } = target_place.position;
        return Some(SightRay {
            from,
            to: Vec3::new(x, y, z + head_height(world, target)),
            end: target_place.position,
            mask: CREATURE_SIGHT_MASK,
        });
    }
    let point = if kind == ObjectType::Placeable {
        placeable_strike_point(target_model, target_place)
    } else {
        target_place.position
    };
    Some(SightRay {
        from,
        to: point,
        end: point,
        mask: if has_los_mask(world, target) {
            CREATURE_SIGHT_MASK
        } else {
            PLACEABLE_SIGHT_MASK
        },
    })
}

/// `CCCreature::GetHeight(1)` (0x006A1A30, slot 0x1B0, the argument 1 at 0x006A1A69 sending it past the appearance's
/// height): the `head` node's height above the model's place as the host last posed it (`Posed::head`, 0x006A1AF6
/// found), else [`DEFAULT_HEAD`] (no model, no animation base, no such node: 0x006A1A8F, 0x006A1A9D, 0x006A1AAE,
/// 0x006A1AF6). An object that is no creature has no head (its own `GetHeight` ignores the argument;
/// [`crate::world::objects::get_height`]): 0 here, as no caller asks it of one, nor for an id naming no object with a
/// model.
pub fn head_height(world: &World, o: u32) -> f32 {
    world
        .creature(o)
        .and(world.model_state(o))
        .map_or(0.0, |model| model.posed.head.unwrap_or(DEFAULT_HEAD))
}

/// A placeable's slot 29 point (`CCPlaceable::GetStrikePoint` 0x0074D580): its place, unless its model has a node for
/// crust hook 1 (`Object::FindCrustHookNode(1)`, slot 0x7C at 0x0074D5C2: the first node of the hook), whose world
/// place then replaces it ([`crate::world::doors::aim_point`]). The nodes are the app's (`Posed::crust_nodes`, as it
/// last posed the model, by hook id in the model's order); with no model there are none (0x0074D5AF, 0x0074D5B9).
pub fn placeable_strike_point(model: &ModelState, place: &Place) -> Vec3 {
    let node = model
        .posed
        .crust_nodes
        .iter()
        .find(|(hook, _)| *hook == 1)
        .map(|&(_, Vec3 { x, y, z })| [x, y, z, 1.0]);
    doors::aim_point(place.position, node)
}

/// `CCCombatData::RangedSightOffset` (0x007C3680) of a creature: 0.35 m for a main hand of bitm `Type` 6 (a bow or
/// crossbow), 0.5 m for 5 (a staff), else 0, and 0 unless its weapons are drawn (the gate 0x007C34C0, `weapons_drawn`).
pub fn ranged_sight_offset(game: &mut Game<'_>, creature: u32) -> f32 {
    if !game.world.creature(creature).is_some_and(|o| o.combat.weapons_drawn()) {
        return 0.0;
    }
    match crate::game::items::equipment::main_hand_type(game.world, game.tables, creature) {
        // 0x007C3680: Type 6.
        Some(6) => 0.35,
        // 0x007C3680: Type 5.
        Some(5) => 0.5,
        _ => 0.0,
    }
}

/// A placeable's BaseType (`placeable_types.BaseType`, the byte +0x638) of a door, which blocks sight (the compare at
/// 0x0067A676).
pub const SIGHT_BLOCKING_DOOR: i32 = 1;

/// The other placeable BaseType that blocks sight (the compare at 0x0067A67A).
pub const SIGHT_BLOCKING_BASE_TYPE: i32 = 8;

/// `CCPlaceable::BlocksSight` (0x0067A670): whether a placeable of BaseType `base_type` (the byte +0x638; None where
/// its appearance has no `placeable_types` row) blocks sight: a door ([`SIGHT_BLOCKING_DOOR`]) or
/// [`SIGHT_BLOCKING_BASE_TYPE`], nothing else.
pub fn placeable_blocks_sight(base_type: Option<i32>) -> bool {
    matches!(base_type, Some(SIGHT_BLOCKING_DOOR | SIGHT_BLOCKING_BASE_TYPE))
}

/// What the closest hit of `CCArea::LineOfSight`'s ray (0x0067C3F0) does to the sight, true where it lets it through: a
/// hit whose shape is not a placeable's (its group bits lack 4, 0x0067C4B2), the level's included, blocks; a
/// placeable's lets it through when it is the object ignored (0x0067C4BB) or does not block sight
/// (`CCPlaceable::BlocksSight` 0x0067A670, a door or base type 8; 0x0067C4D6), and blocks when no placeable is found
/// for it (`GetPlaceableById` null, 0x0067C4CB). `owner` is the placeable found, with whether it blocks sight.
pub fn line_of_sight_passes(placeable_shape: bool, owner: Option<(u32, bool)>, ignore: u32) -> bool {
    placeable_shape && owner.is_some_and(|(id, blocks)| id == ignore || !blocks)
}

/// How near the unraised end a blocking hit lets the sight through anyway (the double 0.1 at 0x00AE7D70, `FCOMP` at
/// 0x0067C6CC), metres.
pub const RAISED_END_REACH: f64 = 0.1;

/// `CCArea::LineOfSightRaised` (0x0067C610): the sight `CCArea::LineOfSight` (0x0067C3F0) answers along the raised ray
/// (`passes`), or seen anyway where the point that ray hit (`hit`) is strictly within [`RAISED_END_REACH`] of `end`,
/// the unraised end (the distance stored as a float at 0x0067C6C4 and compared with the double; a NaN is not within,
/// the `JP` at 0x0067C6D7). The result is the two ORed (0x0067C6DE, 0x0067C6EB). `CCArea::LineOfSight` writes the hit
/// only where it blocks (0x0067C4DD); the zero the point starts as (0x0067C619) is measured only where `passes` already
/// decides.
pub fn line_of_sight_raised(passes: bool, hit: Vec3, end: Vec3) -> bool {
    f64::from(hit.distance(end)) < RAISED_END_REACH || passes
}

/// [`sight_ray`] from `attacker` to `target` with no start given, the shift its own; none where either is gone or the
/// attacker is in no area (`Combat::LineOfSight` answers false at 0x0067C77D: its slot 0xA0, the area, null).
pub fn attack_sight_ray(game: &mut Game<'_>, attacker: u32, target: u32) -> Option<SightRay> {
    let offset = ranged_sight_offset(game, attacker);
    game.world.get(game.world.place(attacker)?.area)?;
    sight_ray(game.world, attacker, target, None, offset)
}

/// After reaching a transition, the authored door origin can be buried in a ramp. With no
/// strike hook the last part of the use ray then passes through the floor. Retry at the
/// surface on the user's level, keeping the same occlusion test and the original attack ray.
pub(crate) fn use_sight(game: &mut Game<'_>, user: u32, target: u32, sees: impl Fn(SightRay) -> bool) -> bool {
    use crate::ai::movement::controller::STEP_OFFSET;

    let Some(ray) = attack_sight_ray(game, user, target) else {
        return false;
    };
    if sees(ray) {
        return true;
    }
    if !has_los_mask(game.world, target)
        || game
            .world
            .model_state(target)
            .is_some_and(|m| m.posed.crust_nodes.iter().any(|(hook, _)| *hook == 1))
    {
        return false;
    }
    let Some(feet) = game.world.place(user).map(|p| p.position) else {
        return false;
    };
    let Some(z) = game.tables.ground_height(ray.end.xy().extend(feet.z)) else {
        return false;
    };
    if z <= ray.end.z || z - ray.end.z > 2.0 * STEP_OFFSET || (z - feet.z).abs() > STEP_OFFSET {
        return false;
    }
    let surface = ray.end.xy().extend(z);
    sees(SightRay {
        to: surface,
        end: surface,
        ..ray
    })
}

/// `Combat::LineOfSightToPoint` (0x0067C700, cdecl: creature, point, ignore id): the ray from the creature's place to a
/// point, both ends raised by 1.8 (the float at 0x00AFEBA0, passed twice to `CCArea::LineOfSightRaised` 0x0067C610 at
/// 0x0067C73A), under mask 0x24, the point the unraised end a hit near which is let through. None where the creature is
/// gone or in no area (its slot 0xA0 null, 0x0067C713: false). The ignore id is the caller's; [`NO_IGNORE`] is the -1
/// of AimWait (0x007A252D).
pub fn point_sight_ray(world: &World, creature: u32, point: Vec3) -> Option<SightRay> {
    let a = world.place(creature)?;
    world.get(a.area)?;
    let raised = |Vec3 { x, y, z }: Vec3| Vec3::new(x, y, z + crate::game::combat::perception::EYE_HEIGHT);
    Some(SightRay {
        from: raised(a.position),
        to: raised(point),
        end: point,
        mask: CREATURE_SIGHT_MASK,
    })
}

/// The ignore id AimWait passes `Combat::LineOfSightToPoint` (-1, 0x007A252D): no object is ignored.
pub const NO_IGNORE: u32 = u32::MAX;
