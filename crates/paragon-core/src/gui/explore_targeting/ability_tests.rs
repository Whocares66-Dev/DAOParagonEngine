use super::*;
use crate::gui::explore_targeting::test_support::{PLACEABLE_AT, with_placeable};
use crate::{math::Vec3, scripting::value::OBJECT_INVALID};

/// 0x00711B50: the self bit alone is the caster; ForceSelfTarget held takes any target type with the self bit (here
/// self and friendly, 0x03) to the caster, and does nothing for one without it (hostile, 0x04); a mode on is the
/// caster's.
#[test]
fn force_self_target_takes_an_ability_with_the_self_bit_to_the_caster() {
    assert!(super::on_caster(0x01, false, false));
    assert!(!super::on_caster(0x03, false, false));
    assert!(super::on_caster(0x03, true, false));
    assert!(!super::on_caster(0x04, true, false));
    assert!(super::on_caster(0x04, false, true));
}

/// `GameModeExplore::ValidTarget` 0x0070D550, at 0x0070D63C: an area of effect object (type 0xC) is taken only by a
/// target type with the 0x10 bit.
#[test]
fn valid_target_takes_an_area_of_effect_object_only_by_the_0x10_bit() {
    let mut w = crate::world::World::default();
    let aoe = w.add(
        crate::world::state::object::ObjectType::AreaOfEffect,
        "a",
        "a",
        w.module(),
        Vec3::ZERO,
    );
    assert!(valid_target(&w, aoe, TARGET_AREA_OF_EFFECT));
    assert!(!valid_target(&w, aoe, TARGET_AREA_OF_EFFECT - 1));
    assert!(!valid_target(&w, aoe, EVERY_BIT & !TARGET_AREA_OF_EFFECT));
}

/// Every bit `ValidTarget` reads, and the ground bit it does not.
const EVERY_BIT: i32 = 0xFF;

/// A world whose controlled creature is the hero (alive, in group 0, in the party), with a living creature `other`
/// in group 1.
fn with_controlled() -> (World, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).map_or(0, |o| o.area);
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, hero, 1);
    w.party_state_mut().selection.put(&[hero]);
    crate::test_support::set_health(&mut w, hero, 10.0);
    crate::test_support::set_health(&mut w, other, 10.0);
    w.standing_mut(hero).unwrap().allegiance.group = 0;
    w.standing_mut(other).unwrap().allegiance.group = 1;
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
    (w, hero, other)
}

fn set_hostile_byte(w: &mut World, id: u32, hostile: bool) {
    w.creature_data_mut(id).hostility.is_hostile = hostile;
}

/// 0x0070D557: no object is refused, whatever the bits. `AimObjectValid` 0x0070F090: an id that finds no object
/// (`GetObjectById` null, 0x0070F0A3) is refused, whatever the target type, every bit set included.
#[test]
fn valid_target_0x0070d550_refuses_no_object() {
    let (w, _, other) = with_controlled();
    for t in [-1, 0, EVERY_BIT, TARGET_SELF, TARGET_HOSTILE, TARGET_PLACEABLE] {
        assert!(!valid_target(&w, OBJECT_INVALID, t), "{t:#x}");
        assert!(!valid_target(&w, other + 1000, t), "{t:#x}");
    }
}

/// 0x0070D571-0x0070D57A: the controlled creature needs the self bit alone, dead or flagged hostile too.
#[test]
fn valid_target_0x0070d550_the_controlled_creature_needs_the_self_bit() {
    let (mut w, hero, _) = with_controlled();
    assert!(valid_target(&w, hero, TARGET_SELF));
    assert!(!valid_target(&w, hero, EVERY_BIT & !TARGET_SELF));
    set_hostile_byte(&mut w, hero, true);
    assert!(valid_target(&w, hero, TARGET_SELF));
    assert!(!valid_target(&w, hero, TARGET_HOSTILE | TARGET_PARTY_HOSTILE));
    crate::test_support::set_health(&mut w, hero, 0.0);
    assert!(w.creature_dead(hero));
    assert!(valid_target(&w, hero, TARGET_SELF));
    assert!(!valid_target(&w, hero, TARGET_BODY));
}

/// 0x0070D599-0x0070D5A4: a dead creature not controlled needs the body bit alone, whatever its hostility or party.
#[test]
fn valid_target_0x0070d550_a_dead_creature_needs_the_body_bit() {
    let (mut w, _, other) = with_controlled();
    crate::test_support::set_health(&mut w, other, 0.0);
    for (hostile, member) in [(false, false), (true, false), (true, true)] {
        crate::game::party::membership::set_follower_state(&mut w, other, if member { 1 } else { 0 });
        set_hostile_byte(&mut w, other, hostile);
        assert!(valid_target(&w, other, TARGET_BODY), "{hostile} {member}");
        assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_BODY), "{hostile} {member}");
    }
}

/// 0x0070D5B9-0x0070D5CD: a living creature whose cached IsHostile byte is clear needs the friendly bit alone, even
/// where its group is hostile to the controlled creature's now.
#[test]
fn valid_target_0x0070d550_a_creature_not_flagged_hostile_needs_the_friendly_bit() {
    let (mut w, hero, other) = with_controlled();
    w.set_group_hostility(0, 1, 1);
    assert!(crate::game::combat::hostile_to(&w, hero, other));
    set_hostile_byte(&mut w, other, false);
    assert!(valid_target(&w, other, TARGET_FRIENDLY));
    assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_FRIENDLY));
}

/// 0x0070D5EE-0x0070D5F8: a living creature flagged hostile and in the party needs 0x80; the hostile bit does not
/// take it.
#[test]
fn valid_target_0x0070d550_a_hostile_party_member_needs_the_0x80_bit() {
    let (mut w, _, other) = with_controlled();
    crate::game::party::membership::set_follower_state(&mut w, other, 1);
    assert!(crate::game::party::membership::members(&w).contains(&other));
    set_hostile_byte(&mut w, other, true);
    assert!(valid_target(&w, other, TARGET_PARTY_HOSTILE));
    assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_PARTY_HOSTILE));
}

/// 0x0070D600-0x0070D61D: a living creature flagged hostile and not in the party needs the hostile bit alone, even
/// where the groups are not hostile now.
#[test]
fn valid_target_0x0070d550_a_hostile_stranger_needs_the_hostile_bit() {
    let (mut w, hero, other) = with_controlled();
    w.set_group_hostility(0, 1, 0);
    assert!(!crate::game::combat::hostile_to(&w, hero, other));
    set_hostile_byte(&mut w, other, true);
    assert!(valid_target(&w, other, TARGET_HOSTILE));
    assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_HOSTILE));
}

/// 0x0070D625-0x0070D62F: a placeable needs the placeable bit alone, taken alone or among others. `AimObjectValid`
/// 0x0070F090 judges the object it finds by `ValidTarget` with the target type passed through unchanged
/// (0x0070F09B-0x0070F0AB).
#[test]
fn valid_target_0x0070d550_a_placeable_needs_the_placeable_bit() {
    let (w, p) = with_placeable();
    assert!(valid_target(&w, p, TARGET_PLACEABLE));
    assert!(valid_target(&w, p, TARGET_PLACEABLE | TARGET_HOSTILE));
    assert!(!valid_target(&w, p, EVERY_BIT & !TARGET_PLACEABLE));
    assert!(!valid_target(&w, p, TARGET_HOSTILE));
    assert!(!valid_target(&w, p, 0));
    assert!(!valid_target(&w, p, !TARGET_PLACEABLE));
}

/// 0x0070D63A: an object neither creature, placeable nor area of effect is taken whatever the bits, none too.
#[test]
fn valid_target_0x0070d550_any_other_object_is_taken_by_any_bits() {
    let mut w = World::default();
    let area = w.module();
    for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
        let o = w.add(kind, "x", "x", area, Vec3::ZERO);
        for t in [0, EVERY_BIT, crate::game::combat::ability::TARGET_GROUND] {
            assert!(valid_target(&w, o, t), "{kind:?} {t:#x}");
        }
    }
}

/// Only the case's own bit counts: the ground bit (0x20) takes no creature, placeable or area of effect, and the
/// self bit takes no creature but the controlled one.
#[test]
fn valid_target_0x0070d550_only_the_cases_own_bit_counts() {
    let (mut w, _, other) = with_controlled();
    let ground = crate::game::combat::ability::TARGET_GROUND;
    let area = w.module();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
    for hostile in [false, true] {
        set_hostile_byte(&mut w, other, hostile);
        assert!(!valid_target(&w, other, ground));
        assert!(!valid_target(&w, other, TARGET_SELF));
    }
    assert!(!valid_target(&w, p, ground));
    assert!(!valid_target(&w, aoe, ground));
}

/// 0x00711B50 at 0x00711D3A: a selected target is used on when valid and begins the aim when not, without asking
/// AutoTarget; at 0x00711DAA a caster that is no creature does nothing when AutoTarget is set, and begins the aim
/// when it is not.
#[test]
fn perform_ability_message_0x00711b50_selected_target_and_missing_caster() {
    let mut w = crate::world::World::default();
    let module = w.module();
    let caster = w.add(
        crate::world::state::object::ObjectType::Creature,
        "c",
        "c",
        module,
        Vec3::ZERO,
    );
    let friend = w.add(
        crate::world::state::object::ObjectType::Creature,
        "f",
        "f",
        module,
        Vec3::new(1.0, 0.0, 0.0),
    );
    let placeable = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "p",
        "p",
        module,
        PLACEABLE_AT,
    );
    // The selection is taken: the placeable is valid for the placeable bit, and AutoTarget is not asked.
    assert!(matches!(
        order_off_caster(&w, caster, Some(placeable), true, TARGET_PLACEABLE),
        Order::Use(t) if t == placeable
    ));
    // The selection is not taken: the aim begins, though AutoTarget is set and the caster has a valid attack
    // target.
    w.creature_data_mut(caster).combat.set_attack_target(Some(friend));
    assert!(matches!(
        order_off_caster(&w, caster, Some(placeable), true, TARGET_SELF),
        Order::Begin
    ));
    // A selection that is no object is none.
    assert!(matches!(
        order_off_caster(&w, caster, Some(OBJECT_INVALID), true, TARGET_FRIENDLY),
        Order::Use(t) if t == friend
    ));
    // No AutoTarget: the aim begins; a caster that is no creature with AutoTarget: nothing.
    assert!(matches!(
        order_off_caster(&w, caster, None, false, TARGET_FRIENDLY),
        Order::Begin
    ));
    assert!(matches!(
        order_off_caster(&w, OBJECT_INVALID, None, true, TARGET_FRIENDLY),
        Order::Nothing
    ));
    assert!(matches!(
        order_off_caster(&w, OBJECT_INVALID, None, false, TARGET_FRIENDLY),
        Order::Begin
    ));
}

/// The ability the order tests use.
const ORDER_ABILITY: i32 = 200;

/// abi_base's row of [`ORDER_ABILITY`] for the order: its TargetType, UseType, AutoTarget and AbilityType.
fn order_row(target_type: i32, use_type: i32, auto_target: i32, ability_type: i32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .int(crate::TABLE_ABILITIES, "TargetType", ORDER_ABILITY, target_type)
        .int(crate::TABLE_ABILITIES, "UseType", ORDER_ABILITY, use_type)
        .int(crate::TABLE_ABILITIES, "AutoTarget", ORDER_ABILITY, auto_target)
        .int(crate::TABLE_ABILITIES, "AbilityType", ORDER_ABILITY, ability_type)
}

/// abi_base's AbilityType of a talent, and of an item ability (`CanUseAbility` 0x0071CEF9).
const TALENT: i32 = 1;
const ITEM_ABILITY: i32 = 4;

/// An area with a creature caster, a creature beside it and a placeable.
fn order_world() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let friend = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(1.0, 0.0, 0.0));
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, PLACEABLE_AT);
    (w, caster, friend, placeable)
}

/// The order by `caster` with the row's three columns.
fn order(w: &mut World, row: (i32, i32, i32), caster: u32, force_self: bool, selected: Option<u32>) -> PerformAbility {
    let data = order_row(row.0, row.1, row.2, TALENT);
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &data;
    handle_message_perform_ability_message(&mut f.game, ORDER_ABILITY, caster, OBJECT_INVALID, force_self, selected)
}

fn used_on(p: &PerformAbility) -> Option<u32> {
    match p {
        PerformAbility::Allowed {
            order: Order::Use(t), ..
        } => Some(*t),
        _ => None,
    }
}

fn begun(p: &PerformAbility) -> bool {
    matches!(
        p,
        PerformAbility::Allowed {
            order: Order::Begin,
            ..
        }
    )
}

/// A cooldown on [`ORDER_ABILITY`] for `who`, so `CanUseAbility` refuses it.
fn cool_down(w: &mut World, who: u32) {
    w.clock_mut().now = 1.0;
    w.abilities_mut(who)
        .unwrap()
        .cooldowns_mut()
        .running(ORDER_ABILITY, "", 5.0, 4.0);
}

/// 0x00711B86: TargetType 0 does nothing, CanUseAbility not asked (a cooled-down ability is not refused).
#[test]
fn perform_ability_message_0x00711b50_target_type_zero_does_nothing() {
    let (mut w, caster, _, placeable) = order_world();
    cool_down(&mut w, caster);
    assert!(matches!(
        order(&mut w, (0, 0, 1), caster, true, Some(placeable)),
        PerformAbility::NoTargetType
    ));
}

/// 0x00711C3F: a creature caster that CanUseAbility refuses does nothing, whatever the target.
#[test]
fn perform_ability_message_0x00711b50_a_refused_creature_does_nothing() {
    let (mut w, caster, _, placeable) = order_world();
    assert_eq!(
        used_on(&order(&mut w, (TARGET_SELF, 0, 0), caster, false, None)),
        Some(caster)
    );
    cool_down(&mut w, caster);
    assert!(matches!(
        order(&mut w, (TARGET_SELF, 0, 0), caster, false, None),
        PerformAbility::Refused(_)
    ));
    assert!(matches!(
        order(&mut w, (TARGET_PLACEABLE, 0, 1), caster, false, Some(placeable)),
        PerformAbility::Refused(_)
    ));
}

/// 0x00711BC4, 0x00711C1E: a caster that is no creature is not asked CanUseAbility, so its cooldown does not refuse
/// it.
#[test]
fn perform_ability_message_0x00711b50_a_caster_not_a_creature_is_not_asked_can_use_ability() {
    let (mut w, _, _, placeable) = order_world();
    cool_down(&mut w, placeable);
    assert_eq!(
        used_on(&order(&mut w, (TARGET_SELF, 0, 0), placeable, false, None)),
        Some(placeable)
    );
}

/// 0x00711C4A: TargetType the self bit alone is used on the caster, though a valid target is selected and
/// AutoTarget set.
#[test]
fn perform_ability_message_0x00711b50_self_alone_is_used_on_the_caster() {
    let (mut w, caster, friend, placeable) = order_world();
    w.creature_data_mut(caster).combat.set_attack_target(Some(friend));
    assert_eq!(
        used_on(&order(&mut w, (TARGET_SELF, 0, 1), caster, false, Some(placeable))),
        Some(caster)
    );
    // The self bit among others, without ForceSelfTarget, is not the caster's.
    assert_eq!(
        used_on(&order(
            &mut w,
            (TARGET_SELF | TARGET_PLACEABLE, 0, 0),
            caster,
            false,
            Some(placeable)
        )),
        Some(placeable)
    );
}

/// 0x00711C90-0x00711C9E: ForceSelfTarget held takes an ability with the self bit among others to the caster; held
/// without the self bit, the order goes on to the selected target.
#[test]
fn perform_ability_message_0x00711b50_force_self_target_needs_the_self_bit() {
    let (mut w, caster, _, placeable) = order_world();
    assert_eq!(
        used_on(&order(
            &mut w,
            (TARGET_SELF | TARGET_PLACEABLE, 0, 0),
            caster,
            true,
            Some(placeable)
        )),
        Some(caster)
    );
    assert_eq!(
        used_on(&order(&mut w, (TARGET_PLACEABLE, 0, 0), caster, true, Some(placeable))),
        Some(placeable)
    );
}

/// 0x00711CCC, 0x00711CD3: a mode (UseType 2) the caster has on (IsModeOn 1) is used on the caster; off, or on with
/// another UseType, the aim begins.
#[test]
fn perform_ability_message_0x00711b50_a_mode_on_is_used_on_the_caster() {
    let (mut w, caster, _, _) = order_world();
    w.interface_mut().quickbars.insert(caster, Default::default());
    w.abilities_mut(caster)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, ORDER_ABILITY);
    w.creature_data_mut(caster)
        .set_ability_gui_attribute(true, true, ORDER_ABILITY, 0);
    assert!(begun(&order(
        &mut w,
        (TARGET_HOSTILE, USE_TYPE_MODE, 0),
        caster,
        false,
        None
    )));
    w.creature_data_mut(caster)
        .set_ability_gui_attribute(true, true, ORDER_ABILITY, 1);
    assert_eq!(
        used_on(&order(&mut w, (TARGET_HOSTILE, USE_TYPE_MODE, 0), caster, false, None)),
        Some(caster)
    );
    assert!(begun(&order(&mut w, (TARGET_HOSTILE, 0, 0), caster, false, None)));
}

/// 0x00711D3A-0x00711D60: a selected target is used on when ValidTarget takes it and begins the aim when not,
/// AutoTarget not asked though the caster has a valid attack target.
#[test]
fn perform_ability_message_0x00711b50_a_selected_target_is_used_or_begins_the_aim() {
    let (mut w, caster, friend, placeable) = order_world();
    w.creature_data_mut(caster).combat.set_attack_target(Some(friend));
    assert_eq!(
        used_on(&order(
            &mut w,
            (TARGET_PLACEABLE | TARGET_FRIENDLY, 0, 1),
            caster,
            false,
            Some(placeable)
        )),
        Some(placeable)
    );
    assert!(begun(&order(
        &mut w,
        (TARGET_FRIENDLY, 0, 1),
        caster,
        false,
        Some(placeable)
    )));
}

/// 0x00711DB5-0x00711DD7: with AutoTarget and no selection, the caster's attack target is used on when ValidTarget
/// takes it; one not taken, or none, begins the aim. 0x00711D97: no selected target and AutoTarget 0 begins the
/// aim, though the caster has a valid attack target.
#[test]
fn perform_ability_message_0x00711b50_auto_target_uses_a_valid_attack_target() {
    let (mut w, caster, friend, _) = order_world();
    assert!(begun(&order(&mut w, (TARGET_FRIENDLY, 0, 1), caster, false, None)));
    w.creature_data_mut(caster).combat.set_attack_target(Some(friend));
    assert_eq!(
        used_on(&order(&mut w, (TARGET_FRIENDLY, 0, 1), caster, false, None)),
        Some(friend)
    );
    assert!(begun(&order(&mut w, (TARGET_HOSTILE, 0, 1), caster, false, None)));
    assert!(
        begun(&order(&mut w, (TARGET_FRIENDLY, 0, 0), caster, false, None)),
        "no AutoTarget"
    );
}

/// 0x00711DAA: with AutoTarget and no selection, a caster that is no creature has neither the use nor the aim.
#[test]
fn perform_ability_message_0x00711b50_auto_target_by_a_caster_not_a_creature_does_nothing() {
    let (mut w, _, _, placeable) = order_world();
    assert!(matches!(
        order(&mut w, (TARGET_FRIENDLY, 0, 1), placeable, false, None),
        PerformAbility::Allowed {
            order: Order::Nothing,
            ..
        }
    ));
}

/// 0x00711BF8-0x00711C18: CanUseAbility is asked with the order's item's tag, and with none where the item is no
/// object: an item ability cooling down under its item's tag is refused from that item and allowed from none.
#[test]
fn perform_ability_message_0x00711b50_can_use_ability_is_asked_with_the_items_tag() {
    let (mut w, caster, _, _) = order_world();
    let area = w.place(caster).unwrap().area;
    let item = w.add(ObjectType::Item, "potion", "potion", area, Vec3::ZERO);
    w.abilities_mut(caster)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, ORDER_ABILITY);
    w.clock_mut().now = 1.0;
    w.abilities_mut(caster)
        .unwrap()
        .cooldowns_mut()
        .running(ORDER_ABILITY, "potion", 5.0, 4.0);
    let mut from = |item: u32| {
        let data = order_row(TARGET_SELF, 0, 0, ITEM_ABILITY);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = &data;
        handle_message_perform_ability_message(&mut f.game, ORDER_ABILITY, caster, item, false, None)
    };
    assert!(matches!(from(item), PerformAbility::Refused(_)));
    assert_eq!(used_on(&from(OBJECT_INVALID)), Some(caster));
}

/// 0x00711E0D-0x00711E61: the shape set after the order is a circle where AOE_Idx is above 0, whatever AOE_Type;
/// else AOE_Type's: 1 a circle, 2 a cone, any other a creature's.
#[test]
fn perform_ability_message_0x00711b50_the_shape_is_a_circle_with_an_aoe_idx_else_the_aoe_type() {
    assert_eq!(ability_target_shape(3, 0), AimShape::Circle);
    assert_eq!(ability_target_shape(1, AOE_TYPE_CONE), AimShape::Circle);
    assert_eq!(ability_target_shape(0, AOE_TYPE_CIRCLE), AimShape::Circle);
    assert_eq!(ability_target_shape(0, AOE_TYPE_CONE), AimShape::Cone);
    assert_eq!(ability_target_shape(0, 0), AimShape::Creature);
    assert_eq!(ability_target_shape(-1, AOE_TYPE_CONE), AimShape::Cone);
}

/// Two creatures selected, the first controlled, and the event queue emptied.
fn gui_world() -> (World, u32, u32) {
    let (mut w, caster, friend, _) = order_world();
    assert!(crate::game::party::selection::set_selection_list(
        &mut w,
        &[caster, friend],
        true
    ));
    w.truncate_queue(0);
    w.take_raised_now();
    (w, caster, friend)
}

/// The ON_SELECT events given (`RunEventScript` delivers each at once).
fn on_selects(w: &World) -> Vec<(u32, u32)> {
    w.given_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == crate::game::party::selection::ON_SELECT)
        .map(|(_, q)| (q.event.creator, q.event.target))
        .collect()
}

fn gui_order(w: &mut World, in_targeting_mode: bool, selected_char: Option<u32>) -> bool {
    handle_message_perform_ability_message_gui(
        &mut crate::scripting::delivery::functions(w).game,
        in_targeting_mode,
        selected_char,
    )
}

/// 0x00718184: where the base mode does not aim after the order, nothing is selected and no hide is sent.
#[test]
fn perform_ability_message_gui_0x00718110_no_aim_selects_nothing_and_hides_nothing() {
    let (mut w, caster, friend) = gui_world();
    assert!(!gui_order(&mut w, false, Some(friend)));
    assert_eq!(crate::game::party::selection::selection(&w), [caster, friend]);
    assert!(!gui_order(&mut w, false, None));
    assert_eq!(crate::game::party::selection::selection(&w), [caster, friend]);
    assert!(on_selects(&w).is_empty());
}

/// 0x007181DD: where the base mode aims, a `HideFullScreenGUIMessage` goes to the controller.
#[test]
fn perform_ability_message_gui_0x00718110_an_aim_hides_the_screens() {
    let (mut w, _, friend) = gui_world();
    assert!(gui_order(&mut w, true, Some(friend)));
    let (mut w, _, _) = gui_world();
    assert!(gui_order(&mut w, true, None));
}

/// 0x0071819E-0x007181AD: the screens' character (`GUI.SelectedChar`) is selected as a click selects it
/// (`Select(id, 0)`): the sole selection, controlled, sent ON_SELECT with it the creator and the target. With no
/// follower picked the attribute is the controlled creature (`OnSelectionChanged`, 0x00637432): Select of it
/// narrows a selection of several to it alone, with ON_SELECT.
#[test]
fn perform_ability_message_gui_0x00718110_selects_the_screens_character() {
    for (case, picked_is_friend) in [("a character picked", true), ("none picked", false)] {
        let (mut w, caster, friend) = gui_world();
        let selected = if picked_is_friend { friend } else { caster };
        gui_order(&mut w, true, picked_is_friend.then_some(friend));
        assert_eq!(crate::game::party::selection::selection(&w), [selected], "{case}");
        assert_eq!(
            crate::game::party::selection::controlled(w.party_state()),
            selected,
            "{case}"
        );
        assert_eq!(on_selects(&w), [(selected, selected)], "{case}");
    }
}

/// 0x00639F09 under 0x007181AD: the character already the sole selection is not selected again (no ON_SELECT), and
/// the screens are still hidden.
#[test]
fn perform_ability_message_gui_0x00718110_the_selection_already_made_still_hides() {
    let (mut w, caster, _) = gui_world();
    assert!(crate::game::party::selection::set_selection_list(
        &mut w,
        &[caster],
        true
    ));
    w.truncate_queue(0);
    w.take_raised_now();
    assert!(gui_order(&mut w, true, Some(caster)));
    assert_eq!(crate::game::party::selection::selection(&w), [caster]);
    assert!(on_selects(&w).is_empty());
}

/// 0x00718160 then 0x0071817F: the order goes to the base mode first and its aim is asked after, so an aim the
/// order itself begins hides the screens; an order used at once begins none and hides nothing.
#[test]
fn perform_ability_message_gui_0x00718110_an_aim_the_order_begins_counts() {
    let (mut w, caster, friend) = gui_world();
    let performed = order(&mut w, (TARGET_HOSTILE | TARGET_PLACEABLE, 0, 0), caster, false, None);
    assert!(begun(&performed));
    assert!(gui_order(&mut w, begun(&performed), Some(friend)));
    assert_eq!(crate::game::party::selection::selection(&w), [friend]);
    let (mut w, caster, friend) = gui_world();
    let performed = order(&mut w, (TARGET_SELF, 0, 0), caster, false, None);
    assert_eq!(used_on(&performed), Some(caster));
    assert!(!gui_order(&mut w, begun(&performed), Some(friend)));
    assert_eq!(crate::game::party::selection::selection(&w), [caster, friend]);
}

/// Only `Explore`, `Combat`, and `Gui` over an `Explore`/`Combat` base mode register/forward `PerformAbilityMessage`.
#[test]
fn perform_ability_handled_in_accepts_only_explore_combat_and_gui_over_them() {
    use crate::gui::GameMode::{CharGen, Combat, Cutscene, Dead, Dialog, Explore, Gui, Loading, PartyPicker, Pregame};

    assert!(perform_ability_handled_in(Explore, Explore));
    assert!(perform_ability_handled_in(Combat, Combat));
    assert!(perform_ability_handled_in(Gui, Explore));
    assert!(perform_ability_handled_in(Gui, Combat));

    for mode in [Dialog, Cutscene, Dead, Loading, PartyPicker, CharGen, Pregame] {
        assert!(!perform_ability_handled_in(mode, Explore), "{mode:?}");
        assert!(!perform_ability_handled_in(Gui, mode), "Gui over {mode:?}");
    }
}
