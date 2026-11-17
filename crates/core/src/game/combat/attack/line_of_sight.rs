//! `Combat::LineOfSight` and `CCArea::LineOfSight`: the attack's sight ray and what blocks it.

use crate::math::Vec3;
use crate::scripting::commands::Functions;

/// A creature's head height where it has no model or no `head` node (0x00B0F44C).
pub const DEFAULT_HEAD: f32 = 1.75;

/// The mask of `Combat::LineOfSight`'s ray at a creature (0x0067C896 `PUSH 0x24`): placeables and static geometry.
pub const CREATURE_SIGHT_MASK: u32 = 0x24;
/// The mask of its ray at anything else (0x0067C750 at 0x0067C8D9, `MOV dword ptr [ESP + 0x18], 0x4`): placeables alone, unless the target
/// is a door [`has_los_mask`] holds for (0x0067C8EE, [`CREATURE_SIGHT_MASK`]).
pub const PLACEABLE_SIGHT_MASK: u32 = 4;

/// The well-known variable 12 (`ScriptVariableNames::RegisterWellKnown` 0x004E85C0, at 0x004E86EB the name at 0x00AF1220):
/// an area transition's destination area.
pub const PLC_AT_DEST_AREA_TAG: &str = "PLC_AT_DEST_AREA_TAG";

/// `CCPlaceable::HasLosMask` (0x0074D250): a door (BaseType +0x638 is 1, 0x0074D28E) whose local string 12
/// ([`PLC_AT_DEST_AREA_TAG`], `ForScript_GetLocalString` 0x00702EF0 with the key {0, 12}; empty where it has none) is not empty
/// (0x0074D2C5) and is not "none" in any case (`EqualsNoCase`, 0x0074D2F7; the answer at 0x0074D32A): an area transition. The ray of
/// `Combat::LineOfSight` at it then takes static geometry too (0x0067C8EC), and its use spot's door extra is 0.25
/// (`GetPatchUseSpot` 0x0074E3AC). The test of the embedded variable table at 0x0074D29C (this + 0x2E0 null, only for a null
/// placeable) has no case in an object that exists. The door is the object's `base_type` state, where the host gives one.
pub fn has_los_mask(o: &crate::world::state::object::Object) -> bool {
    o.kind == crate::world::state::object::ObjectType::Placeable
        && o.state.get("base_type").copied() == Some(1)
        && o.locals
            .strings
            .get(PLC_AT_DEST_AREA_TAG)
            .is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
}

/// The ray `Combat::LineOfSight` (0x0067C750) casts: from `from` to `to` under `mask`, through `CCArea::LineOfSightRaised`
/// (0x0067C610), which lets a blocking hit within 0.1 m of `end` (the unraised end) through. The object it ignores is the
/// target (its argument 3, which every caller passes as the target's id).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightRay {
    pub from: Vec3,
    pub to: Vec3,
    pub end: Vec3,
    pub mask: u32,
}

/// `Combat::LineOfSight`'s ray from `attacker` to `target` (0x0067C750; DAOLib dev/COMBAT.md, the attack's sight test), with the
/// sideways shift `shift` (`CCCombatData::RangedSightOffset` 0x007C3680 of the attacker's, [`ranged_sight_offset`]).
/// - The start: `start` where the caller gives one (0x0067C789, a use spot's ground, `CCPlaceable::MeleeRingSpot` 0x0074F240),
///   as given. Else the attacker's place; for a creature (0x0067C7B1) moved along its right by `shift`: the right is
///   normalize(normalize(dir) x (0, 0, 1)) (0x0067C7D7, the cross, 0x0067C827), each `Vector3::Normalized` (0x00451A30,
///   [`crate::math::angle::normalized`]) giving (1, 0, 0) for a vector of squared length 1e-6 or less, so a target straight above
///   or below shifts it along +x and one at the same place along -y.
/// - A creature target (0x0067C88C not taken): to its place raised by its own `GetHeight(1)` (0x0067C89A), the start raised by
///   the attacker's (0x0067C8AC), mask 0x24; the end is the target's unraised place.
/// - Anything else (0x0067C8D0): to its slot 29 strike point from the start (0x0067C928, a placeable's
///   [`placeable_strike_point`]), unraised, the start raised by the attacker's `GetHeight(1)` (0x0067C90D); mask 4, or 0x24
///   for a placeable (0x0067C8E1) that [`has_los_mask`] holds for.
///
/// The heights are `GetHeight(1)` (`CCCreature::GetHeight` 0x006A1A30, [`head_height`]).
pub fn sight_ray(
    attacker: &crate::world::state::object::Object,
    target: &crate::world::state::object::Object,
    start: Option<Vec3>,
    shift: f32,
) -> SightRay {
    use crate::world::state::object::ObjectType;
    let from = start.unwrap_or_else(|| {
        let a = attacker.position;
        if attacker.kind != ObjectType::Creature {
            return a;
        }
        let d = (target.position - a).normalized();
        // d x (0, 0, 1) = (d.y, -d.x, 0).
        let right = Vec3::new(d.y, -d.x, 0.0).normalized();
        a + right * shift
    });
    let (Vec3 { x, y, z }, head) = (from, head_height(attacker));
    sight_ray_from(Vec3::new(x, y, z + head), target)
}

/// [`sight_ray`] from a start already raised by the attacker's `GetHeight(1)`: the target's end, its unraised end and the
/// mask, by what the target is (0x0067C88C, 0x0067C8E1, 0x0067C8EC).
pub fn sight_ray_from(from: Vec3, target: &crate::world::state::object::Object) -> SightRay {
    use crate::world::state::object::ObjectType;
    if target.kind == ObjectType::Creature {
        let Vec3 { x, y, z } = target.position;
        return SightRay {
            from,
            to: Vec3::new(x, y, z + head_height(target)),
            end: target.position,
            mask: CREATURE_SIGHT_MASK,
        };
    }
    let point = if target.kind == ObjectType::Placeable {
        placeable_strike_point(target)
    } else {
        target.position
    };
    SightRay {
        from,
        to: point,
        end: point,
        mask: if has_los_mask(target) {
            CREATURE_SIGHT_MASK
        } else {
            PLACEABLE_SIGHT_MASK
        },
    }
}

/// `CCCreature::GetHeight(1)` (0x006A1A30, slot 0x1B0, the argument 1 at 0x006A1A69 sending it past the appearance's height):
/// the `head` node's height above the model's place as the host last posed it (`CreatureData::head`, 0x006A1AF6 found), else
/// [`DEFAULT_HEAD`] (no model, no animation base, no such node: 0x006A1A8F, 0x006A1A9D, 0x006A1AAE, 0x006A1AF6). An object that
/// is no creature has no head (its own `GetHeight` ignores the argument; [`crate::world::objects::get_height`]): 0 here, as no
/// caller asks it of one.
pub fn head_height(o: &crate::world::state::object::Object) -> f32 {
    if o.kind != crate::world::state::object::ObjectType::Creature {
        return 0.0;
    }
    o.creature.head.unwrap_or(DEFAULT_HEAD)
}

/// A placeable's slot 29 point (`CCPlaceable::GetStrikePoint` 0x0074D580): its place, unless its model has a node for crust
/// hook 1 (`Object::FindCrustHookNode(1)`, slot 0x7C at 0x0074D5C2: the first node of the hook), whose world place then
/// replaces it ([`crate::world::doors::aim_point`]). The nodes are the host's (`CreatureData::crust_nodes`, as it last posed
/// the model, by hook id in the model's order); with no model there are none (0x0074D5AF, 0x0074D5B9).
pub fn placeable_strike_point(o: &crate::world::state::object::Object) -> Vec3 {
    let node = o
        .creature
        .crust_nodes
        .iter()
        .find(|(hook, _)| *hook == 1)
        .map(|&(_, Vec3 { x, y, z })| [x, y, z, 1.0]);
    crate::world::doors::aim_point(o.position, node)
}

/// `CCCombatData::RangedSightOffset` (0x007C3680) of a creature: 0.35 m for a main hand of bitm `Type` 6 (a bow or crossbow),
/// 0.5 m for 5 (a staff), else 0, and 0 unless its weapons are drawn (the gate 0x007C34C0, `weapons_drawn`).
pub fn ranged_sight_offset(f: &Functions<'_>, creature: u32) -> f32 {
    let drawn = f
        .world
        .get(creature)
        .is_some_and(crate::world::creature::drawn_weapons::weapons_drawn);
    match f.main_hand_type(creature) {
        // 0x007C3680: Type 6.
        Some(6) if drawn => 0.35,
        // 0x007C3680: Type 5.
        Some(5) if drawn => 0.5,
        _ => 0.0,
    }
}

/// A placeable's BaseType (`placeable_types.BaseType`, the byte +0x638) of a door, which blocks sight (the compare at 0x0067A676).
pub const SIGHT_BLOCKING_DOOR: i32 = 1;

/// The other placeable BaseType that blocks sight (the compare at 0x0067A67A).
pub const SIGHT_BLOCKING_BASE_TYPE: i32 = 8;

/// `CCPlaceable::BlocksSight` (0x0067A670): whether a placeable of BaseType `base_type` (the byte +0x638; None where its
/// appearance has no `placeable_types` row) blocks sight: a door ([`SIGHT_BLOCKING_DOOR`]) or [`SIGHT_BLOCKING_BASE_TYPE`],
/// nothing else.
pub fn placeable_blocks_sight(base_type: Option<i32>) -> bool {
    matches!(base_type, Some(SIGHT_BLOCKING_DOOR | SIGHT_BLOCKING_BASE_TYPE))
}

/// What the closest hit of `CCArea::LineOfSight`'s ray (0x0067C3F0) does to the sight, true where it lets it through: a hit
/// whose shape is not a placeable's (its group bits lack 4, 0x0067C4B2), the level's included, blocks; a placeable's lets it
/// through when it is the object ignored (0x0067C4BB) or does not block sight (`CCPlaceable::BlocksSight` 0x0067A670, a door
/// or base type 8; 0x0067C4D6), and blocks when no placeable is found for it (`GetPlaceableById` null, 0x0067C4CB). `owner` is
/// the placeable found, with whether it blocks sight.
pub fn line_of_sight_passes(placeable_shape: bool, owner: Option<(u32, bool)>, ignore: u32) -> bool {
    placeable_shape && owner.is_some_and(|(id, blocks)| id == ignore || !blocks)
}

/// How near the unraised end a blocking hit lets the sight through anyway (the double 0.1 at 0x00AE7D70, `FCOMP` at
/// 0x0067C6CC), metres.
pub const RAISED_END_REACH: f64 = 0.1;

/// `CCArea::LineOfSightRaised` (0x0067C610): the sight `CCArea::LineOfSight` (0x0067C3F0) answers along the raised ray
/// (`passes`), or seen anyway where the point that ray hit (`hit`) is strictly within [`RAISED_END_REACH`] of `end`, the
/// unraised end (the distance stored as a float at 0x0067C6C4 and compared with the double; a NaN is not within, the `JP`
/// at 0x0067C6D7). The result is the two ORed (0x0067C6DE, 0x0067C6EB). `CCArea::LineOfSight` writes the hit only where it
/// blocks (0x0067C4DD); the zero the point starts as (0x0067C619) is measured only where `passes` already decides.
pub fn line_of_sight_raised(passes: bool, hit: Vec3, end: Vec3) -> bool {
    f64::from(hit.distance(end)) < RAISED_END_REACH || passes
}

/// [`sight_ray`] from `attacker` to `target` with no start given, the shift its own; none where either is gone or the attacker
/// is in no area (`Combat::LineOfSight` answers false at 0x0067C77D: its slot 0xA0, the area, null).
pub fn attack_sight_ray(f: &Functions<'_>, attacker: u32, target: u32) -> Option<SightRay> {
    let (a, t) = (f.world.get(attacker)?, f.world.get(target)?);
    f.world.get(a.area)?;
    Some(sight_ray(a, t, None, ranged_sight_offset(f, attacker)))
}

/// `Combat::LineOfSightToPoint` (0x0067C700, cdecl: creature, point, ignore id): the ray from the creature's place to a point,
/// both ends raised by 1.8 (the float at 0x00AFEBA0, passed twice to `CCArea::LineOfSightRaised` 0x0067C610 at 0x0067C73A),
/// under mask 0x24, the point the unraised end a hit near which is let through. None where the creature is gone or in no area
/// (its slot 0xA0 null, 0x0067C713: false). The ignore id is the caller's; [`NO_IGNORE`] is the -1 of AimWait (0x007A252D).
pub fn point_sight_ray(world: &crate::world::World, creature: u32, point: Vec3) -> Option<SightRay> {
    let a = world.get(creature)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::attack::tests_support::fight;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The attack's sight ray starts 0.35 m to a bow's right only with its weapons drawn (0x007C34C0 on the combat
    /// block), and the right is horizontal and of unit length whatever the target's height (0x0067C7B7-0x0067C827).
    #[test]
    fn the_sight_offset_needs_drawn_weapons_and_is_horizontal() {
        struct Bow;
        impl crate::world::game::Data for Bow {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == 6 && column == "Type" && row == 9).then_some(6)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().position = Vec3::new(3.0, 0.0, 4.0);
        let bow = world.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(bow).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 9,
            stack: 1,
            ..Default::default()
        }));
        world
            .get_mut(attacker)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, bow);
        let start = |world: &mut World| {
            let mut f = Functions::new(world);
            f.data = Some(&Bow);
            attack_sight_ray(&f, attacker, target).unwrap().from
        };
        let sheathed = start(&mut world);
        assert_eq!([sheathed.x, sheathed.y], [0.0, 0.0]);
        crate::world::creature::drawn_weapons::set_weapons_drawn(
            world.get_mut(attacker).unwrap(),
            true,
            crate::world::creature::drawn_weapons::DrawnHand::Both,
        );
        let drawn = start(&mut world);
        // Along +x the right is -y, a whole 0.35 m though the target is 4 m up.
        assert!(drawn.x.abs() < 1e-6 && (drawn.y + 0.35).abs() < 1e-6, "{drawn:?}");
    }

    /// A placeable at (5, 6, 7) whose model's crust nodes are `nodes`, in the model's order.
    fn placeable_with(nodes: Vec<(i32, Vec3)>) -> crate::world::state::object::Object {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let lever = world.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(5.0, 6.0, 7.0));
        let mut o = world.get(lever).unwrap().clone();
        o.creature.crust_nodes = nodes;
        o
    }

    /// `Object::FindCrustHookNode` (0x00547D20) answers the first node of the hook's array (`At(0)`, 0x00547D4B): with two
    /// nodes of hook 1, the first in the model's order is the one found.
    #[test]
    fn find_crust_hook_node_answers_the_first_node_of_the_hook() {
        let o = placeable_with(vec![(1, Vec3::new(1.0, 2.0, 3.0)), (1, Vec3::new(9.0, 9.0, 9.0))]);
        assert_eq!(placeable_strike_point(&o), Vec3::new(1.0, 2.0, 3.0));
    }

    /// `Object::FindCrustHookNode` (0x00547D20) answers null where the hook has no node (0x00547D57): with no crust nodes at
    /// all (the map null, 0x00547D28) the strike point is the placeable's place.
    #[test]
    fn find_crust_hook_node_answers_nothing_without_a_node_of_the_hook() {
        let o = placeable_with(Vec::new());
        assert_eq!(placeable_strike_point(&o), Vec3::new(5.0, 6.0, 7.0));
    }

    /// `Object::FindCrustHookNode` (0x00547D20) reads only the asked hook's slot (`FindSlot` 0x00562E00): nodes of other hooks,
    /// even ahead of it in the model's order, are never answered, and with only those the answer is none.
    #[test]
    fn find_crust_hook_node_never_answers_another_hooks_node() {
        let o = placeable_with(vec![(4, Vec3::new(9.0, 9.0, 9.0)), (1, Vec3::new(1.0, 2.0, 3.0))]);
        assert_eq!(placeable_strike_point(&o), Vec3::new(1.0, 2.0, 3.0));
        let o = placeable_with(vec![(4, Vec3::new(9.0, 9.0, 9.0)), (2, Vec3::new(8.0, 8.0, 8.0))]);
        assert_eq!(placeable_strike_point(&o), Vec3::new(5.0, 6.0, 7.0));
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use crate::game::combat::attack::FAILED;
    use crate::game::combat::attack::tests_support::PLAIN;
    use crate::game::combat::attack::tests_support::armed;
    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::game::swing::aim_wait_failure;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::creature;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `ranged_sight_offset` of `c` over the plain tables.
    fn sight_offset(w: &mut World, c: u32) -> f32 {
        let mut f = Functions::new(w);
        f.data = Some(&PLAIN);
        super::ranged_sight_offset(&f, c)
    }

    /// `c`'s weapons drawn in both hands (`CCCombatData::SetWeaponsDrawn` 0x007C33D0).
    fn draw(w: &mut World, c: u32) {
        crate::world::creature::drawn_weapons::set_weapons_drawn(
            w.get_mut(c).unwrap(),
            true,
            crate::world::creature::drawn_weapons::DrawnHand::Both,
        );
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn and a main-hand item of base type 6 (a bow) give 0.35,
    /// the float at 0x00B225D8 (0x007C36AD-0x007C36BF).
    #[test]
    fn ranged_sight_offset_0x007c3680_a_drawn_bow_gives_0_35() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(10));
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.35);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn and a main-hand item of base type 5 (a staff) give 0.5,
    /// the float at 0x00AE7104 (0x007C36C2-0x007C36CD).
    #[test]
    fn ranged_sight_offset_0x007c3680_a_drawn_staff_gives_0_5() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(12));
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.5);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons not drawn (`WeaponsDrawn` 0x007C34C0 false, 0x007C368D taken)
    /// give the 0 stored at 0x007C3683, a bow or a staff in the main hand too.
    #[test]
    fn ranged_sight_offset_0x007c3680_sheathed_gives_0() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        let staff = armed(&mut w, area, 1, Some(12));
        assert_eq!(sight_offset(&mut w, bow), 0.0);
        assert_eq!(sight_offset(&mut w, staff), 0.0);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn with an empty main hand give 0 (0x007C36A4).
    #[test]
    fn ranged_sight_offset_0x007c3680_an_empty_main_hand_gives_0() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, None);
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.0);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn with a main-hand item of another base type (a sword's 2)
    /// give 0 (0x007C36C5).
    #[test]
    fn ranged_sight_offset_0x007c3680_another_type_gives_0() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(13));
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.0);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680) reads the main hand of the active weapon set (`ItemIn(0)` at 0x007C369D,
    /// set -1, which `Equipment::GetItemAt` 0x00797C00 makes the active one): a bow in the inactive set's main hand gives 0,
    /// and the active set's sword is the one read.
    #[test]
    fn ranged_sight_offset_0x007c3680_reads_the_active_set() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(13));
        let bow = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
        w.get_mut(bow).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item: 10,
            stack: 1,
            ..Default::default()
        }));
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_MAIN), bow);
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.0);
    }

    /// `CSSubActionHandler::AimWait` (0x007A2410) with no object to aim at: the aim goes on at the sub-action's point only where
    /// `Combat::LineOfSightToPoint` (0x0067C700, called at 0x007A252D) sees it, else -1 (0x007A2537), whatever the facing. The ray
    /// it casts has both ends raised by 1.8 (0x0067C73A) and ignores no object; a shooter in no area (0x0067C713) never sees.
    #[test]
    fn aim_wait_0x007a2410_fails_an_unseen_point() {
        let (mut w, area) = world();
        let shooter = creature(&mut w, area, 0, Vec3::ZERO);
        let point = Vec3::new(0.0, 5.0, 0.0);
        let run = |w: &World, sees: bool| {
            aim_wait_failure(
                w,
                shooter,
                OBJECT_INVALID,
                Some(point),
                Vec3::Y,
                || true,
                |ray| {
                    assert_eq!(ray.from, Vec3::new(0.0, 0.0, 1.8));
                    assert_eq!(ray.to, Vec3::new(0.0, 5.0, 1.8));
                    sees
                },
            )
        };
        assert_eq!(run(&w, true), None, "a point seen, within the cone");
        assert_eq!(run(&w, false), Some(FAILED), "a point not seen");
        // Out of any area the sight is false without a ray cast.
        w.get_mut(shooter).unwrap().area = OBJECT_INVALID;
        let unseen = aim_wait_failure(
            &w,
            shooter,
            OBJECT_INVALID,
            Some(point),
            Vec3::Y,
            || true,
            |_| panic!("no ray"),
        );
        assert_eq!(unseen, Some(FAILED));
    }

    /// `CSSubActionHandler::AimWait` (0x007A2410) with no object and no point kept: `CDataArrays::GetVector` answers
    /// the zero vector, which `ShotPending` (0x007A6490) gives an attack's aim, so the line of sight is asked of the origin (not
    /// skipped), from the shooter, both ends raised 1.8.
    #[test]
    fn aim_wait_0x007a2410_tests_the_origin_where_no_point_is_kept() {
        let (mut w, area) = world();
        let shooter = creature(&mut w, area, 0, Vec3::new(0.0, 5.0, 0.0));
        let got = aim_wait_failure(
            &w,
            shooter,
            OBJECT_INVALID,
            None,
            -Vec3::Y,
            || true,
            |ray| {
                assert_eq!(ray.to, Vec3::new(0.0, 0.0, 1.8));
                false
            },
        );
        assert_eq!(got, Some(FAILED));
    }
}

#[cfg(test)]
mod sight_tests {
    use super::*;
    use crate::scripting::commands::names::CHECK_LINE_OF_SIGHT_OBJECT;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::doors;
    use crate::world::state::object::ObjectType;

    /// What `CCArea::LineOfSight`'s closest hit does to the sight (0x0067C3F0): a shape that is not a placeable's, the level's,
    /// blocks (0x0067C4B2); a placeable's lets it through when it is the one ignored (0x0067C4BB) or does not block sight
    /// (0x0067C4D6), and blocks when no placeable is found for it (0x0067C4CB), so a script's line of sight through a shape
    /// whose owner is gone is blocked. A block copies the hit out only where the caller gave a buffer (0x0067C4E2), none here.
    #[test]
    fn line_of_sight_0x0067c3f0_blocks_on_a_hit_with_no_placeable() {
        assert!(!line_of_sight_passes(false, None, OBJECT_INVALID), "the level's shape");
        assert!(
            !line_of_sight_passes(true, None, OBJECT_INVALID),
            "a placeable's shape with its owner not found"
        );
        assert!(
            line_of_sight_passes(true, Some((7, false)), OBJECT_INVALID),
            "a see-through placeable"
        );
        assert!(!line_of_sight_passes(true, Some((7, true)), OBJECT_INVALID), "a door");
        assert!(line_of_sight_passes(true, Some((7, true)), 7), "the door ignored");
    }

    /// `CCArea::LineOfSight` (0x0067C3F0): a hit whose group bits lack 4 (0x0067C4B2 falls to the block at 0x0067C4D8) blocks
    /// whatever it is, the placeable lookup and the ignored object never asked.
    #[test]
    fn line_of_sight_0x0067c3f0_a_shape_without_bit_4_blocks() {
        assert!(!line_of_sight_passes(false, None, OBJECT_INVALID));
        assert!(
            !line_of_sight_passes(false, Some((7, false)), OBJECT_INVALID),
            "a see-through owner"
        );
        assert!(!line_of_sight_passes(false, Some((7, false)), 7), "the owner ignored");
        assert!(!line_of_sight_passes(false, Some((7, true)), 7));
    }

    /// `CCArea::LineOfSight` (0x0067C3F0): a placeable's hit whose id is the one ignored (the compare at 0x0067C4B8) lets the
    /// sight through even where that placeable blocks sight; another id does not.
    #[test]
    fn line_of_sight_0x0067c3f0_the_ignored_placeable_lets_sight_through() {
        assert!(line_of_sight_passes(true, Some((7, true)), 7));
        assert!(line_of_sight_passes(true, Some((7, false)), 7));
        assert!(!line_of_sight_passes(true, Some((7, true)), 8));
        assert!(!line_of_sight_passes(true, Some((7, true)), OBJECT_INVALID));
    }

    /// `CCArea::LineOfSight` (0x0067C3F0): a placeable's hit with no placeable found for its id (`GetPlaceableById` null,
    /// the `JZ` at 0x0067C4CB to the block) blocks, whatever object is ignored.
    #[test]
    fn line_of_sight_0x0067c3f0_a_placeable_shape_with_no_placeable_blocks() {
        assert!(!line_of_sight_passes(true, None, OBJECT_INVALID));
        assert!(!line_of_sight_passes(true, None, 7));
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): a creature in no area (slot 0xA0 null, 0x0067C713), or gone, casts no ray
    /// and does not see the point.
    #[test]
    fn line_of_sight_to_point_0x0067c700_no_area_sees_nothing() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let point = Vec3::new(3.0, 4.0, 0.0);
        assert!(point_sight_ray(&w, a, point).is_some(), "in an area");
        w.get_mut(a).unwrap().area = OBJECT_INVALID;
        assert!(point_sight_ray(&w, a, point).is_none(), "in no area");
        assert!(point_sight_ray(&w, 9999, point).is_none(), "no such object");
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): the ray runs from the creature's place to the point, each raised by 1.8
    /// (the float at 0x00AFEBA0, both raises of 0x0067C610).
    #[test]
    fn line_of_sight_to_point_0x0067c700_raises_both_ends_by_1_8() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        let ray = point_sight_ray(&w, a, Vec3::new(5.0, 6.0, -1.0)).unwrap();
        assert_eq!(
            ray.from,
            Vec3::new(1.0, 2.0, 3.0 + crate::game::combat::perception::EYE_HEIGHT)
        );
        assert_eq!(
            ray.to,
            Vec3::new(5.0, 6.0, -1.0 + crate::game::combat::perception::EYE_HEIGHT)
        );
        assert_eq!(crate::game::combat::perception::EYE_HEIGHT, 1.8);
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): the ray's mask is 0x24 (0x0067C723), and every caller ignores nothing (-1).
    #[test]
    fn line_of_sight_to_point_0x0067c700_casts_under_0x24_ignoring_nothing() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let ray = point_sight_ray(&w, a, Vec3::new(0.0, 5.0, 0.0)).unwrap();
        assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
        assert_eq!(ray.mask, 0x24);
        assert_eq!(NO_IGNORE, u32::MAX, "the -1 of 0x007A252D");
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): the unraised point is the end `LineOfSightRaised` (0x0067C610) lets a hit
    /// near through.
    #[test]
    fn line_of_sight_to_point_0x0067c700_measures_from_the_unraised_point() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let point = Vec3::new(2.0, 0.0, 0.5);
        let ray = point_sight_ray(&w, a, point).unwrap();
        assert_eq!(ray.end, point);
        assert_ne!(ray.end, ray.to);
    }

    /// `CCArea::LineOfSightRaised` (0x0067C610): only z is raised (the FADDs at 0x0067C64E and 0x0067C67D on from[2] and
    /// to[2]); x and y go to `CCArea::LineOfSight` as given, and the unraised point is kept for the near-end test.
    #[test]
    fn line_of_sight_raised_0x0067c610_raises_z_alone_at_each_end() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(3.0, -4.0, 2.0));
        let point = Vec3::new(-7.0, 9.0, 1.0);
        let ray = point_sight_ray(&w, a, point).unwrap();
        assert_eq!((ray.from.x, ray.from.y), (3.0, -4.0));
        assert_eq!((ray.to.x, ray.to.y), (-7.0, 9.0));
        assert_eq!(ray.from.z, 2.0 + crate::game::combat::perception::EYE_HEIGHT);
        assert_eq!(ray.to.z, 1.0 + crate::game::combat::perception::EYE_HEIGHT);
        assert_eq!(ray.end, point);
    }

    /// 0x0067C6DE / 0x0067C6EB: the line of sight's own answer is ORed in, so a sight that passes is seen wherever its hit
    /// lies, near the end or far from it.
    #[test]
    fn line_of_sight_raised_0x0067c610_is_seen_where_the_line_of_sight_passes() {
        let end = Vec3::new(1.0, 2.0, 3.0);
        assert!(line_of_sight_raised(true, end, end));
        assert!(line_of_sight_raised(true, Vec3::new(50.0, -20.0, 7.0), end));
        assert!(line_of_sight_raised(true, Vec3::ZERO, end));
    }

    /// 0x0067C6CC-0x0067C6D9: a blocking hit strictly within `RAISED_END_REACH` of the unraised end lets the sight through.
    #[test]
    fn line_of_sight_raised_0x0067c610_lets_a_hit_just_short_of_the_end_through() {
        let end = Vec3::new(1.0, 2.0, 3.0);
        assert!(line_of_sight_raised(false, end, end));
        assert!(line_of_sight_raised(false, Vec3::new(1.05, 2.0, 3.0), end));
        assert!(line_of_sight_raised(false, Vec3::new(1.0, 2.0, 2.91), end));
        assert!(
            line_of_sight_raised(false, Vec3::new(1.05, 2.05, 3.05), end),
            "√0.0075 ≈ 0.087"
        );
        let short = f32::from_bits((RAISED_END_REACH as f32).to_bits() - 1);
        assert!(
            line_of_sight_raised(false, Vec3::new(short, 0.0, 0.0), Vec3::ZERO),
            "the float next below the reach"
        );
    }

    /// The blocking answer of `CCArea::LineOfSight` (0x0067C3F0) is what the near-end test overrides (BL at 0x0067C6A1):
    /// a door far from the end blocks unless it is the object ignored, and a door at the end is seen through either way.
    #[test]
    fn line_of_sight_raised_0x0067c610_overrides_only_a_block_of_line_of_sight() {
        let end = Vec3::new(4.0, 0.0, 0.0);
        let far = Vec3::new(2.0, 0.0, 1.8);
        let door = Some((7, true));
        assert!(!line_of_sight_raised(line_of_sight_passes(true, door, 9), far, end));
        assert!(line_of_sight_raised(line_of_sight_passes(true, door, 7), far, end));
        assert!(line_of_sight_raised(line_of_sight_passes(true, door, 9), end, end));
        assert!(!line_of_sight_raised(line_of_sight_passes(false, None, 9), far, end));
    }

    /// The `JP` to 0x0067C6E8 for equal or greater: a blocking hit at `RAISED_END_REACH` or farther from the end blocks.
    #[test]
    fn line_of_sight_raised_0x0067c610_blocks_a_hit_at_or_past_the_reach() {
        let reach = RAISED_END_REACH as f32;
        let end = Vec3::ZERO;
        assert!(
            !line_of_sight_raised(false, Vec3::new(reach, 0.0, 0.0), end),
            "exactly the reach"
        );
        assert!(!line_of_sight_raised(false, Vec3::new(0.0, 0.2, 0.0), end));
        assert!(
            !line_of_sight_raised(false, Vec3::new(0.06, 0.06, 0.06), end),
            "√0.0108 ≈ 0.104"
        );
        assert!(!line_of_sight_raised(false, Vec3::new(10.0, 0.0, 0.0), end));
    }

    /// The SUBPS at 0x0067C691 is of the unraised `to` and the length takes all three axes: a hit at the raised end,
    /// `EYE_HEIGHT` above the point, is far from it and blocks; a hit 0.15 off in x alone blocks too.
    #[test]
    fn line_of_sight_raised_0x0067c610_measures_in_three_axes_from_the_unraised_end() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let ray = point_sight_ray(&w, a, Vec3::new(4.0, 0.0, 0.0)).unwrap();
        assert!(!line_of_sight_raised(false, ray.to, ray.end));
        assert!(line_of_sight_raised(false, ray.end, ray.end));
        assert!(!line_of_sight_raised(
            false,
            ray.end + Vec3::new(0.15, 0.0, 0.0),
            ray.end
        ));
        assert!(!line_of_sight_raised(
            false,
            ray.end + Vec3::new(0.0, 0.0, 0.15),
            ray.end
        ));
    }

    /// The unordered compare of a NaN sets C0, C2 and C3 and the `JP` at 0x0067C6D7 is taken: a NaN distance is not within
    /// reach, and the line of sight's own answer stands.
    #[test]
    fn line_of_sight_raised_0x0067c610_takes_a_nan_distance_as_out_of_reach() {
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);
        assert!(!line_of_sight_raised(false, nan, Vec3::ZERO));
        assert!(line_of_sight_raised(true, nan, Vec3::ZERO));
    }

    /// `CCPlaceable::BlocksSight` (0x0067A670): a door, BaseType 1, blocks sight (0x0067A676).
    #[test]
    fn blocks_sight_0x0067a670_a_door_blocks() {
        assert!(placeable_blocks_sight(Some(SIGHT_BLOCKING_DOOR)));
        assert!(placeable_blocks_sight(Some(1)));
    }

    /// `CCPlaceable::BlocksSight` (0x0067A670): BaseType 8 blocks sight (0x0067A67A).
    #[test]
    fn blocks_sight_0x0067a670_base_type_8_blocks() {
        assert!(placeable_blocks_sight(Some(SIGHT_BLOCKING_BASE_TYPE)));
        assert!(placeable_blocks_sight(Some(8)));
    }

    /// `CCPlaceable::BlocksSight` (0x0067A670): any other BaseType lets sight through (0x0067A67E), as does a placeable whose
    /// appearance has no row (no base type).
    #[test]
    fn blocks_sight_0x0067a670_other_base_types_do_not_block() {
        for t in [0, 2, 3, 4, 5, 6, 7, 9, 10, 255] {
            assert!(!placeable_blocks_sight(Some(t)), "base type {t}");
        }
        assert!(!placeable_blocks_sight(None));
    }

    /// `CCArea::LineOfSight` (0x0067C3F0) asks `BlocksSight` of the placeable it hits (0x0067C4D6): a door's shape blocks, one
    /// of BaseType 8 blocks, any other placeable's lets sight through, and an ignored door does not block.
    #[test]
    fn blocks_sight_0x0067a670_decides_line_of_sight_through_a_placeable() {
        let hit = |t: i32, ignore: u32| line_of_sight_passes(true, Some((7, placeable_blocks_sight(Some(t)))), ignore);
        assert!(!hit(1, OBJECT_INVALID), "a door");
        assert!(!hit(8, OBJECT_INVALID), "base type 8");
        assert!(hit(5, OBJECT_INVALID), "a placeable of base type 5");
        assert!(hit(1, 7), "the door ignored");
    }

    /// With no scene to cast in (0x0067C428 no scene instance, 0x0067C436 no physics scene) or no hit (0x0067C4AB), the ray is
    /// clear: CheckLineOfSightObject (46) between two creatures of one area, with no level loaded, answers TRUE.
    #[test]
    fn line_of_sight_0x0067c3f0_is_clear_with_no_scene() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(call(&mut w, a, CHECK_LINE_OF_SIGHT_OBJECT, &[O(a), O(b)]), [I(1)]);
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    /// A door at `at` (BaseType 1, the `base_type` state), its local `PLC_AT_DEST_AREA_TAG` set to `tag` where given.
    fn door(w: &mut World, area: u32, at: Vec3, tag: Option<&str>) -> u32 {
        let d = w.add(ObjectType::Placeable, "door", "door", area, at);
        let o = w.get_mut(d).unwrap();
        o.state.insert("base_type", 1);
        if let Some(tag) = tag {
            o.locals.strings.insert(PLC_AT_DEST_AREA_TAG.into(), tag.into());
        }
        d
    }

    /// `Combat::LineOfSight` at a placeable (0x0067C88C taken, the branch at 0x0067C8D0): the ray runs from the attacker's place
    /// raised by its own head height to the placeable's strike point unraised (0x0067C928), that point the end a hit near which
    /// is let through, under mask 4 (0x0067C8E1, 0x0067C8EC not taken: a plain door). At a creature (0x0067C88C not taken) both
    /// ends are raised by their own heads and the mask is 0x24. So a swing at a door is not stopped by the door's own shape.
    #[test]
    fn line_of_sight_rays_to_a_placeables_strike_point_unraised() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 1.0));
        w.get_mut(me).unwrap().creature.head = Some(1.6);
        let plain = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), None);
        let ray = attack_sight_ray(&Functions::new(&mut w), me, plain).unwrap();
        assert!(close(ray.from, Vec3::new(0.0, 0.0, 2.6)), "{ray:?}");
        assert!(close(ray.to, Vec3::new(3.0, 0.0, 0.0)) && ray.end == ray.to, "{ray:?}");
        assert_eq!(ray.mask, PLACEABLE_SIGHT_MASK);
        let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
        let ray = attack_sight_ray(&Functions::new(&mut w), me, foe).unwrap();
        assert!(
            close(ray.to, Vec3::new(3.0, 0.0, DEFAULT_HEAD)) && close(ray.end, Vec3::new(3.0, 0.0, 0.0)),
            "{ray:?}"
        );
        assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
    }

    /// `Combat::LineOfSight` answers false with no area (0x0067C77D): an attacker in none has no ray.
    #[test]
    fn line_of_sight_needs_the_attackers_area() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(me).unwrap().area = OBJECT_INVALID;
        assert!(attack_sight_ray(&Functions::new(&mut w), me, foe).is_none());
    }

    /// The start's sideways shift (0x0067C7B1 not taken, a creature; 0x0067C7D7 to 0x0067C827): along the attacker's right,
    /// normalize(normalize(dir) x up), each `Vector3::Normalized` (0x00451A30) giving (1, 0, 0) for a vector too short. So with a
    /// target straight above, the shift is along +x; with the target at the same place, along -y. A start given (0x0067C789, a
    /// use spot's) is taken as it is, raised by the head alone.
    #[test]
    fn line_of_sight_shifts_a_degenerate_start_as_the_exe_normalizes() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let above = creature(&mut w, area, 1, Vec3::new(0.0, 0.0, 5.0));
        let here = creature(&mut w, area, 1, Vec3::ZERO);
        let ahead = creature(&mut w, area, 1, Vec3::new(0.0, 4.0, 0.0));
        let (a, up, same, front) = (
            w.get(me).unwrap(),
            w.get(above).unwrap(),
            w.get(here).unwrap(),
            w.get(ahead).unwrap(),
        );
        assert!(close(
            sight_ray(a, up, None, 0.5).from,
            Vec3::new(0.5, 0.0, DEFAULT_HEAD)
        ));
        assert!(close(
            sight_ray(a, same, None, 0.5).from,
            Vec3::new(0.0, -0.5, DEFAULT_HEAD)
        ));
        // Facing +y the right is +x.
        assert!(close(
            sight_ray(a, front, None, 0.35).from,
            Vec3::new(0.35, 0.0, DEFAULT_HEAD)
        ));
        let given = sight_ray(a, front, Some(Vec3::new(7.0, 8.0, 0.5)), 0.35);
        assert!(close(given.from, Vec3::new(7.0, 8.0, 0.5 + DEFAULT_HEAD)), "{given:?}");
    }

    /// `Combat::LineOfSight` (0x0067C750): a start the caller gives (0x0067C789, MeleeRingSpot's) is the ray's start as given,
    /// jumping past the sideways shift (to 0x0067C87F) whatever the shift and wherever the target, then raised by the head.
    #[test]
    fn line_of_sight_0x0067c750_takes_a_given_start_unshifted() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(me).unwrap().creature.head = Some(1.5);
        let foe = creature(&mut w, area, 1, Vec3::new(4.0, 0.0, 0.0));
        let (a, t) = (w.get(me).unwrap(), w.get(foe).unwrap());
        for shift in [0.0, 0.35, 0.5] {
            let ray = sight_ray(a, t, Some(Vec3::new(1.0, 2.0, 3.0)), shift);
            assert!(close(ray.from, Vec3::new(1.0, 2.0, 4.5)), "{shift}: {ray:?}");
        }
    }

    /// `Combat::LineOfSight` (0x0067C750) with no start: a creature attacker (slot 0x10, 0x0067C7B1 not taken) starts from its
    /// place moved by its ranged sight offset along normalize(normalize(dir) x UnitZ), the target due +x putting the shift on -y;
    /// an attacker that is no creature (0x0067C7B1 taken) starts from its place unshifted.
    #[test]
    fn line_of_sight_0x0067c750_shifts_only_a_creature_attackers_start() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::new(1.0, 1.0, 0.0));
        let foe = creature(&mut w, area, 1, Vec3::new(5.0, 1.0, 0.0));
        let trap = w.add(ObjectType::Placeable, "trap", "trap", area, Vec3::new(1.0, 1.0, 0.0));
        let (a, t, p) = (w.get(me).unwrap(), w.get(foe).unwrap(), w.get(trap).unwrap());
        let shifted = sight_ray(a, t, None, 0.5).from;
        assert!(close(shifted, Vec3::new(1.0, 0.5, DEFAULT_HEAD)), "{shifted:?}");
        let plain = sight_ray(p, t, None, 0.5).from;
        assert!(
            (plain.x - 1.0).abs() < 1e-5 && (plain.y - 1.0).abs() < 1e-5,
            "{plain:?}"
        );
    }

    /// `Combat::LineOfSight` (0x0067C750): the start is raised by the attacker's own `GetHeight(1)` (slot 0x1B0: 0x0067C8AC at a
    /// creature, 0x0067C90D at anything else), its head node's height, at either kind of target.
    #[test]
    fn line_of_sight_0x0067c750_raises_the_start_by_the_attackers_head() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 2.0));
        w.get_mut(me).unwrap().creature.head = Some(2.4);
        let foe = creature(&mut w, area, 1, Vec3::new(0.0, 3.0, 0.0));
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(0.0, 3.0, 0.0));
        let f = Functions::new(&mut w);
        for target in [foe, chest] {
            let ray = attack_sight_ray(&f, me, target).unwrap();
            assert!((ray.from.z - 4.4).abs() < 1e-5, "{ray:?}");
        }
    }

    /// `Combat::LineOfSight` at a creature (0x0067C88C not taken): the ray goes to its place raised by its own `GetHeight(1)`
    /// (0x0067C89A, not the attacker's), under mask 0x24 (0x0067C896), the unraised place the end a hit near which is let through.
    #[test]
    fn line_of_sight_0x0067c750_sees_a_creature_eye_to_eye_under_0x24() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let ogre = creature(&mut w, area, 1, Vec3::new(0.0, 4.0, 1.0));
        w.get_mut(ogre).unwrap().creature.head = Some(3.0);
        let ray = attack_sight_ray(&Functions::new(&mut w), me, ogre).unwrap();
        assert!(close(ray.to, Vec3::new(0.0, 4.0, 4.0)), "{ray:?}");
        assert_eq!(ray.end, Vec3::new(0.0, 4.0, 1.0));
        assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
        assert_eq!(CREATURE_SIGHT_MASK, 0x24);
    }

    /// `Combat::LineOfSight` (0x0067C750): the ray ignores the id its caller passes, which every caller gives as the target's
    /// (0x0053CC40 of the target before each call): QueueAimFireIfSeen (0x007A4DF3) asks the sight with the target ignored.
    #[test]
    fn line_of_sight_0x0067c750_ignores_the_target() {
        struct IgnoresOnly(u32);
        impl crate::world::game::Data for IgnoresOnly {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn attack_line_of_sight(&self, _: Vec3, _: Vec3, ignore: u32, _: Vec3, _: u32) -> Option<bool> {
                Some(ignore == self.0)
            }
        }
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
        let (data, other) = (IgnoresOnly(foe), IgnoresOnly(me));
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(crate::game::combat::ability::queue_aim_fire_if_seen(
            &f,
            me,
            foe,
            Vec3::ZERO
        ));
        f.data = Some(&other);
        assert!(!crate::game::combat::ability::queue_aim_fire_if_seen(
            &f,
            me,
            foe,
            Vec3::ZERO
        ));
    }

    /// `CCCreature::GetHeight(1)` (0x006A1A30): the argument 1 (0x006A1A69 taken) passes the appearance's height (0x006A1A63) by
    /// for the head node's height above the model's place (0x006A1AF6 found); with no model, animation base or node (0x006A1A8F,
    /// 0x006A1A9D, 0x006A1AAE, 0x006A1AF6 taken) 1.75 (0x00B0F44C). A tall creature's eye is its own, not perception's 1.8.
    #[test]
    fn get_height_one_is_the_head_node_else_one_seventy_five() {
        let (mut w, area) = world();
        let ogre = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(head_height(w.get(ogre).unwrap()), 1.75);
        w.get_mut(ogre).unwrap().creature.head = Some(2.9);
        assert_eq!(head_height(w.get(ogre).unwrap()), 2.9);
    }

    /// `CCPlaceable::HasLosMask` (0x0074D250): a placeable whose BaseType is not 1 answers false whatever its local string 12
    /// holds (0x0074D28E to 0x0074D330).
    #[test]
    fn has_los_mask_0x0074d250_is_false_for_a_placeable_not_a_door() {
        let (mut w, area) = world();
        let chest = door(&mut w, area, Vec3::ZERO, Some("lak100ar"));
        w.get_mut(chest).unwrap().state.insert("base_type", 2);
        assert!(!has_los_mask(w.get(chest).unwrap()));
        let untyped = door(&mut w, area, Vec3::ZERO, Some("lak100ar"));
        w.get_mut(untyped).unwrap().state.remove("base_type");
        assert!(!has_los_mask(w.get(untyped).unwrap()));
    }

    /// A door whose local string 12, `PLC_AT_DEST_AREA_TAG`, names an area is an area transition (0x0074D32C).
    #[test]
    fn has_los_mask_0x0074d250_is_true_for_a_door_naming_an_area() {
        let (mut w, area) = world();
        let transition = door(&mut w, area, Vec3::ZERO, Some("lak100ar"));
        assert!(has_los_mask(w.get(transition).unwrap()));
    }

    /// A door whose local string 12 is empty, or not set (GetLocalString answers empty), answers false (0x0074D2C5).
    #[test]
    fn has_los_mask_0x0074d250_is_false_for_an_empty_or_unset_tag() {
        let (mut w, area) = world();
        let empty = door(&mut w, area, Vec3::ZERO, Some(""));
        let unset = door(&mut w, area, Vec3::ZERO, None);
        assert!(!has_los_mask(w.get(empty).unwrap()));
        assert!(!has_los_mask(w.get(unset).unwrap()));
    }

    /// A door whose local string 12 is "none" in any case answers false (`EqualsNoCase` 0x0074D2EC, 0x0074D2F7); a name that
    /// only starts with it is an area.
    #[test]
    fn has_los_mask_0x0074d250_is_false_for_none_in_any_case() {
        let (mut w, area) = world();
        for tag in ["none", "NONE", "NoNe"] {
            let d = door(&mut w, area, Vec3::ZERO, Some(tag));
            assert!(!has_los_mask(w.get(d).unwrap()), "{tag}");
        }
        let d = door(&mut w, area, Vec3::ZERO, Some("nonesuch"));
        assert!(has_los_mask(w.get(d).unwrap()));
    }

    /// `Combat::LineOfSight` (0x0067C8EC) takes `HasLosMask`'s answer: the ray at an area-transition door has the creature sight
    /// mask, the ray at a door whose tag is "none" does not.
    #[test]
    fn has_los_mask_0x0074d250_widens_the_sight_ray_at_a_transition() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let transition = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), Some("lak100ar"));
        let plain = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), Some("none"));
        let f = Functions::new(&mut w);
        assert_eq!(attack_sight_ray(&f, me, transition).unwrap().mask, CREATURE_SIGHT_MASK);
        assert_ne!(attack_sight_ray(&f, me, plain).unwrap().mask, CREATURE_SIGHT_MASK);
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): a model whose crust hook 1 has a node (0x0074D5C2, 0x0074D5C6 not taken) is aimed
    /// at that node's world place, which replaces the placeable's; with none (0x0074D5AF, 0x0074D5B9, 0x0074D5C6 taken), its place.
    /// `Vector4f::NormalizedW` (called at 0x0074D5F1; `NormalizeW` 0x004D4650 against the 0.0 at 0x00B190A4) divides by any w but
    /// 0, which leaves the point.
    #[test]
    fn get_strike_point_is_crust_hook_one() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, 0.0, 0.0));
        assert!(close(
            attack_sight_ray(&Functions::new(&mut w), me, lever).unwrap().to,
            Vec3::new(3.0, 0.0, 0.0)
        ));
        w.get_mut(lever).unwrap().creature.crust_nodes =
            vec![(4, Vec3::new(9.0, 9.0, 9.0)), (1, Vec3::new(3.0, 0.5, 1.2))];
        let ray = attack_sight_ray(&Functions::new(&mut w), me, lever).unwrap();
        assert!(close(ray.to, Vec3::new(3.0, 0.5, 1.2)) && ray.end == ray.to, "{ray:?}");
        assert_eq!(
            doors::aim_point(Vec3::new(1.0, 1.0, 1.0), Some([2.0, 4.0, 6.0, 2.0])),
            Vec3::new(1.0, 2.0, 3.0)
        );
        assert_eq!(
            doors::aim_point(Vec3::new(1.0, 1.0, 1.0), Some([2.0, 4.0, 6.0, 0.0])),
            Vec3::new(2.0, 4.0, 6.0)
        );
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): with no model (0x0074D5AF, 0x0074D5B9) the host has no nodes for the
    /// placeable, and its position (+0x120..+0x128, copied at 0x0074D586..0x0074D5A4) is the point.
    #[test]
    fn get_strike_point_0x0074d580_without_a_model_is_the_position() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(3.0, -2.0, 0.5));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): a model with nodes but none for crust hook 1 (slot 0x7C with 1 at 0x0074D5C2
    /// returns null, the `JZ` at 0x0074D5C6 taken) keeps the placeable's position.
    #[test]
    fn get_strike_point_0x0074d580_without_a_hook_one_node_is_the_position() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        w.get_mut(lever).unwrap().creature.crust_nodes =
            vec![(0, Vec3::new(9.0, 9.0, 9.0)), (2, Vec3::new(7.0, 7.0, 7.0))];
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(3.0, -2.0, 0.5));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): a node for crust hook 1 puts the point at its world place (slot 0x10 of
    /// (0,0,0,1), 0x0074D5C8..0x0074D5E8), written over the position by `NormalizedW` at 0x0074D5F1: it replaces the position, it
    /// is not added to it.
    #[test]
    fn get_strike_point_0x0074d580_is_the_hook_one_node_in_place_of_the_position() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        w.get_mut(lever).unwrap().creature.crust_nodes = vec![(1, Vec3::new(4.0, 1.0, 2.0))];
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(4.0, 1.0, 2.0));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): `FindCrustHookNode(1)` (slot 0x7C at 0x0074D5C2) answers the first node of hook
    /// 1 in the model's order; another hook's nodes, before or after it, and a later hook 1 node, are not taken.
    #[test]
    fn get_strike_point_0x0074d580_takes_the_first_hook_one_node() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        w.get_mut(lever).unwrap().creature.crust_nodes = vec![
            (4, Vec3::new(9.0, 9.0, 9.0)),
            (1, Vec3::new(4.0, 1.0, 2.0)),
            (1, Vec3::new(5.0, 5.0, 5.0)),
            (0, Vec3::new(6.0, 6.0, 6.0)),
        ];
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(4.0, 1.0, 2.0));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580) → `Vector4f::NormalizedW` (0x00452EF0, `NormalizeW` 0x004D4650): the node's
    /// place is divided through by its w; a w of 0 (the 0.0 at 0x00B190A4) is taken as 1, leaving the point as it is.
    #[test]
    fn get_strike_point_0x0074d580_divides_the_node_by_its_w() {
        let at = Vec3::new(1.0, 1.0, 1.0);
        assert_eq!(
            doors::aim_point(at, Some([2.0, 4.0, 6.0, 2.0])),
            Vec3::new(1.0, 2.0, 3.0)
        );
        assert_eq!(
            doors::aim_point(at, Some([2.0, 4.0, 6.0, 1.0])),
            Vec3::new(2.0, 4.0, 6.0)
        );
        assert_eq!(
            doors::aim_point(at, Some([2.0, 4.0, 6.0, 0.0])),
            Vec3::new(2.0, 4.0, 6.0)
        );
        assert_eq!(doors::aim_point(at, None), at);
    }
}
