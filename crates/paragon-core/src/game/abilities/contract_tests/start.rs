//! The use-ability command's requirements: what the command's start builds (`Commands::UseAbilityStart` 0x00743F50):
//! its checks, the target's validity (`IsValidAbilityTarget` 0x00742E00), the stance (`GetAbilityAutoDraw`
//! 0x00742F20), the approach, the turn and the conjure's length.

use super::*;
use crate::game::combat::ability::{
    AbilityRow, MAX_RANGE, TARGET_AREA_OF_EFFECT, TARGET_BODY, TARGET_FOLLOWER_VS_FOLLOWER, TARGET_FRIENDLY,
    TARGET_GROUND, TARGET_HOSTILE, TARGET_PLACEABLE, TARGET_SELF, UseMoves, ability_stance, approach_kind,
    check_use_why, conjure_effect_ms, conjure_seconds, conjure_speed, disabled_mask, target_valid, turn_kind,
    use_moves, use_target,
};
use crate::game::commands::{
    SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT, SUBACTION_TURN_OBJECT,
    SUBACTION_TURN_POINT,
};
use crate::game::effects::{FLAG_DISABLE_COMBAT, FLAG_DISABLE_SPELLS};
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::game::party::membership::{ACTIVE, AVAILABLE, set_follower_state};
use crate::test_support::{ANY, Tables};

// The file's own situations.

/// What a use targets, made in [`aimed_at`]'s world.
#[derive(Clone, Copy, Debug)]
enum Target {
    /// No object (-1).
    Nothing,
    Caster,
    DeadCaster,
    /// A living creature of another group.
    Foe,
    /// A creature of another group at this health.
    FoeAt(f32),
    /// A creature of the caster's group at health 0.
    FriendAtZero,
    Ally,
    /// A creature of a group the caster's is neutral to.
    Neutral,
    /// An active member turned on the hero (another group, reaction override 1).
    TurnedMember,
    /// An active member of the hero's group.
    MemberAlly,
    /// A follower in the pool out of the active party, turned on the hero.
    TurnedReserve,
    Placeable,
    AreaOfEffect,
    Item,
    Waypoint,
    Trigger,
    Area,
    Module,
    /// An id no object has.
    NoObject,
}

/// The hero (group 0, alive) with two active followers, and `target` made for it.
fn aimed_at(target: Target) -> (World, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    w.set_dead_for_test(hero, false);
    in_group(&mut w, hero, 0, None);
    let followers: Vec<u32> = (0..2)
        .map(|i| {
            let f = w.add(ObjectType::Creature, &format!("f{i}"), "", w.module(), Vec3::ZERO);
            set_follower_state(&mut w, f, ACTIVE);
            w.set_dead_for_test(f, false);
            in_group(&mut w, f, 0, None);
            f
        })
        .collect();
    let module = w.module();
    let creature_of = |w: &mut World, group: i32, health: Option<f32>| {
        let o = w.add(ObjectType::Creature, "t", "t", module, Vec3::ZERO);
        w.set_dead_for_test(o, false);
        in_group(w, o, group, None);
        if let Some(health) = health {
            crate::test_support::set_health(w, o, health);
        }
        o
    };
    let object = |w: &mut World, kind| w.add(kind, "o", "o", module, Vec3::ZERO);
    let t = match target {
        Target::Nothing => OBJECT_INVALID,
        Target::Caster => hero,
        Target::DeadCaster => {
            w.set_dead_for_test(hero, true);
            hero
        }
        Target::Foe => creature_of(&mut w, 1, None),
        Target::FoeAt(health) => creature_of(&mut w, 1, Some(health)),
        Target::FriendAtZero => creature_of(&mut w, 0, Some(0.0)),
        Target::Ally => creature_of(&mut w, 0, None),
        Target::Neutral => creature_of(&mut w, 3, None),
        Target::TurnedMember => {
            in_group(&mut w, followers[0], 1, Some(1));
            followers[0]
        }
        Target::MemberAlly => followers[1],
        Target::TurnedReserve => {
            set_follower_state(&mut w, followers[0], AVAILABLE);
            in_group(&mut w, followers[0], 1, Some(1));
            followers[0]
        }
        Target::Placeable => object(&mut w, ObjectType::Placeable),
        Target::AreaOfEffect => object(&mut w, ObjectType::AreaOfEffect),
        Target::Item => object(&mut w, ObjectType::Item),
        Target::Waypoint => object(&mut w, ObjectType::Waypoint),
        Target::Trigger => object(&mut w, ObjectType::Trigger),
        Target::Area => object(&mut w, ObjectType::Area),
        Target::Module => module,
        Target::NoObject => 9999,
    };
    (w, hero, t)
}

/// Every TargetType bit but the ground's.
const ALL_BUT_GROUND: i32 = 0xFF & !TARGET_GROUND;

/// abi_base with each of `columns` present (value `value`) for every row.
fn columns(columns: &[&str], value: i32) -> TableRows {
    columns
        .iter()
        .fold(TableRows::default(), |rows, column| rows.int(ANY, column, ANY, value))
}

/// When a use's target is judged, the use-ability command shall immediately count it valid exactly when TargetType has
/// its kind's bit (ground, self, body, friendly, hostile, 0x80 party, placeable, AoE). [IsValidAbilityTarget
/// 0x00742E00: 0x00742E05..0x00742F18; GetObjectById 0x005D5BE0]
#[test]
fn a_target_is_valid_exactly_when_target_type_has_its_kinds_bit() {
    struct Row {
        case: &'static str,
        target: Target,
        bits: i32,
        valid: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "no target, the ground bit", target: Target::Nothing, bits: TARGET_GROUND, valid: true },
        Row { case: "no target, the ground bit among others", target: Target::Nothing, bits: TARGET_GROUND | TARGET_HOSTILE, valid: true },
        Row { case: "no target without the ground bit", target: Target::Nothing, bits: ALL_BUT_GROUND, valid: false },
        Row { case: "an area: no object, every bit", target: Target::Area, bits: 0xFF, valid: false },
        Row { case: "the module: no object", target: Target::Module, bits: 0xFF, valid: false },
        Row { case: "an id no object has", target: Target::NoObject, bits: 0xFF, valid: false },
        Row { case: "itself: the self bit", target: Target::Caster, bits: TARGET_SELF, valid: true },
        Row { case: "itself without the self bit", target: Target::Caster, bits: ALL_BUT_GROUND & !TARGET_SELF, valid: false },
        Row { case: "itself dead: still the self bit", target: Target::DeadCaster, bits: TARGET_SELF, valid: true },
        Row { case: "itself dead: not a body", target: Target::DeadCaster, bits: TARGET_BODY, valid: false },
        Row { case: "a foe at 0: the body bit", target: Target::FoeAt(0.0), bits: TARGET_BODY, valid: true },
        Row { case: "a foe at 0 without the body bit", target: Target::FoeAt(0.0), bits: ALL_BUT_GROUND & !TARGET_BODY, valid: false },
        Row { case: "a friend at 0: the body bit", target: Target::FriendAtZero, bits: TARGET_BODY, valid: true },
        Row { case: "a friend at 0 without it", target: Target::FriendAtZero, bits: ALL_BUT_GROUND & !TARGET_BODY, valid: false },
        Row { case: "0.4 truncates to 0: a body", target: Target::FoeAt(0.4), bits: TARGET_BODY, valid: true },
        Row { case: "0.4: not a living hostile", target: Target::FoeAt(0.4), bits: TARGET_HOSTILE, valid: false },
        Row { case: "below 0: living, hostile", target: Target::FoeAt(-3.0), bits: TARGET_HOSTILE, valid: true },
        Row { case: "below 0: not a body", target: Target::FoeAt(-3.0), bits: TARGET_BODY, valid: false },
        Row { case: "an ally: the friendly bit", target: Target::Ally, bits: TARGET_FRIENDLY, valid: true },
        Row { case: "an ally without it", target: Target::Ally, bits: ALL_BUT_GROUND & !TARGET_FRIENDLY, valid: false },
        Row { case: "a neutral: the friendly bit", target: Target::Neutral, bits: TARGET_FRIENDLY, valid: true },
        Row { case: "a neutral without it", target: Target::Neutral, bits: ALL_BUT_GROUND & !TARGET_FRIENDLY, valid: false },
        Row { case: "a foe: the hostile bit", target: Target::Foe, bits: TARGET_HOSTILE, valid: true },
        Row { case: "a foe without it", target: Target::Foe, bits: ALL_BUT_GROUND & !TARGET_HOSTILE, valid: false },
        Row { case: "a foe: not 0x80", target: Target::Foe, bits: TARGET_FOLLOWER_VS_FOLLOWER, valid: false },
        Row { case: "a member turned on the hero: 0x80", target: Target::TurnedMember, bits: TARGET_FOLLOWER_VS_FOLLOWER, valid: true },
        Row { case: "a member turned: not the hostile bit", target: Target::TurnedMember, bits: TARGET_HOSTILE, valid: false },
        Row { case: "a member turned: nothing without 0x80", target: Target::TurnedMember, bits: ALL_BUT_GROUND & !TARGET_FOLLOWER_VS_FOLLOWER, valid: false },
        Row { case: "a member ally: friendly", target: Target::MemberAlly, bits: TARGET_FRIENDLY, valid: true },
        Row { case: "a member ally: not 0x80", target: Target::MemberAlly, bits: TARGET_FOLLOWER_VS_FOLLOWER, valid: false },
        Row { case: "a turned reserve out of the party: the hostile bit", target: Target::TurnedReserve, bits: TARGET_HOSTILE, valid: true },
        Row { case: "a turned reserve: not 0x80", target: Target::TurnedReserve, bits: TARGET_FOLLOWER_VS_FOLLOWER, valid: false },
        Row { case: "a placeable: its bit", target: Target::Placeable, bits: TARGET_PLACEABLE, valid: true },
        Row { case: "a placeable without it", target: Target::Placeable, bits: ALL_BUT_GROUND & !TARGET_PLACEABLE, valid: false },
        Row { case: "an area of effect: its bit", target: Target::AreaOfEffect, bits: TARGET_AREA_OF_EFFECT, valid: true },
        Row { case: "an area of effect without it", target: Target::AreaOfEffect, bits: ALL_BUT_GROUND & !TARGET_AREA_OF_EFFECT, valid: false },
        Row { case: "an item: no bit at all", target: Target::Item, bits: 0, valid: true },
        Row { case: "a waypoint: no bit at all", target: Target::Waypoint, bits: 0, valid: true },
        Row { case: "a trigger: no bit at all", target: Target::Trigger, bits: 0, valid: true },
    ];
    for row in rows {
        let (w, hero, t) = aimed_at(row.target);
        assert_eq!(target_valid(&w, hero, t, row.bits), row.valid, "{}", row.case);
    }
}

/// If a use's target id no longer resolves to an object (gone, an area, the module), then the use-ability command shall
/// immediately make it a ground use, judged by the ground bit. [UseAbilityStart 0x00743F50: 0x007441AC, 0x007441B0,
/// 0x007441F2; GetObjectById 0x005D5BE0: 0x005D5C11]
#[test]
fn a_target_that_does_not_resolve_makes_a_ground_use() {
    struct Row {
        case: &'static str,
        target: fn(&mut World, u32) -> u32,
        ground: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a living creature: itself", target: |w, area| living(w, area), ground: false },
        Row { case: "a creature destroyed", target: |w, area| { let t = living(w, area); w.destroy(t); t }, ground: true },
        Row { case: "an area", target: |_, area| area, ground: true },
        Row { case: "the module", target: |w, _| w.module(), ground: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        let t = (row.target)(&mut w, area);
        let used = use_target(&w, t);
        assert_eq!(used == OBJECT_INVALID, row.ground, "{}", row.case);
        if row.ground {
            assert!(
                target_valid(&w, c, used, TARGET_GROUND | TARGET_HOSTILE),
                "{}: the ground bit",
                row.case
            );
            assert!(
                !target_valid(&w, c, used, TARGET_HOSTILE),
                "{}: no ground bit: nothing queued",
                row.case
            );
        }
    }
}

/// When a use's command starts, the use-ability command shall immediately ask the weapons drawn for a spell under a
/// main-hand staff, nothing for another type, else the row's AutoDraw (1 draw, 2 sheathe). [GetAbilityAutoDraw
/// 0x00742F20: 0x00742F2D, 0x00742F34, ItemIn(0) 0x00742F41..0x00742F46, 0x00742F6E..0x00742FC6]
#[test]
fn the_stance_is_a_staffs_for_a_spell_else_the_rows_auto_draw() {
    use crate::game::abilities::held;
    const SPELL_SHEATHES: i32 = 10_003;
    const TALENT_DRAWS: i32 = 3;
    const TALENT_ASKS_NOTHING: i32 = 5;
    /// An ability abi_base has no AutoDraw for.
    const NO_AUTO_DRAW: i32 = 999;
    const STAFF: i32 = 16;
    const SWORD: i32 = 2;
    /// Fireball's row (a spell, AutoDraw 2), Critical Strike's (a talent, AutoDraw 1) and a talent with AutoDraw 0;
    /// base item 16 a staff (bitm_base Type 5), 2 a sword.
    const STANCE_ROWS: Tables = Tables {
        ints: &[
            (abi_base::ID, "AbilityType", SPELL_SHEATHES, held::SPELL),
            (abi_base::ID, "AutoDraw", SPELL_SHEATHES, 2),
            (abi_base::ID, "AbilityType", TALENT_DRAWS, held::TALENT),
            (abi_base::ID, "AutoDraw", TALENT_DRAWS, 1),
            (abi_base::ID, "AbilityType", TALENT_ASKS_NOTHING, held::TALENT),
            (abi_base::ID, "AutoDraw", TALENT_ASKS_NOTHING, 0),
            (bitm_base::ID, "Type", STAFF, 5),
            (bitm_base::ID, "Type", SWORD, 2),
        ],
        ..Tables::NONE
    };
    struct Row {
        case: &'static str,
        held: Option<(i32, i32)>,
        ability: i32,
        drawn: Option<bool>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a staff, a spell: drawn whatever its row", held: Some((SLOT_MAIN, STAFF)), ability: SPELL_SHEATHES, drawn: Some(true) },
        Row { case: "a staff, a talent that draws: nothing", held: Some((SLOT_MAIN, STAFF)), ability: TALENT_DRAWS, drawn: None },
        Row { case: "a staff, a talent of AutoDraw 0: nothing", held: Some((SLOT_MAIN, STAFF)), ability: TALENT_ASKS_NOTHING, drawn: None },
        Row { case: "a sword, AutoDraw 1: drawn", held: Some((SLOT_MAIN, SWORD)), ability: TALENT_DRAWS, drawn: Some(true) },
        Row { case: "a sword, AutoDraw 2: sheathed", held: Some((SLOT_MAIN, SWORD)), ability: SPELL_SHEATHES, drawn: Some(false) },
        Row { case: "a sword, AutoDraw 0: nothing", held: Some((SLOT_MAIN, SWORD)), ability: TALENT_ASKS_NOTHING, drawn: None },
        Row { case: "a sword, no AutoDraw: nothing", held: Some((SLOT_MAIN, SWORD)), ability: NO_AUTO_DRAW, drawn: None },
        Row { case: "an empty hand, a spell: its row", held: None, ability: SPELL_SHEATHES, drawn: Some(false) },
        Row { case: "an empty hand, a talent: its row", held: None, ability: TALENT_DRAWS, drawn: Some(true) },
        Row { case: "a staff in the off hand, a spell: the row", held: Some((SLOT_OFFHAND, STAFF)), ability: SPELL_SHEATHES, drawn: Some(false) },
        Row { case: "a staff in the off hand, a talent: the row", held: Some((SLOT_OFFHAND, STAFF)), ability: TALENT_DRAWS, drawn: Some(true) },
    ];
    for row in rows {
        let (mut w, c) = scene();
        if let Some((slot, base)) = row.held {
            in_hand(&mut w, c, slot, base);
        }
        assert_eq!(
            ability_stance(&w, &STANCE_ROWS, c, row.ability),
            row.drawn,
            "{}",
            row.case
        );
    }
}

/// When a use's command starts, the use-ability command shall immediately refuse in this order: no living creature, a
/// row without its three columns, an item ability without its item, the gate. [UseAbilityStart 0x00743F50:
/// 0x00743FA4..0x00743FCD, IsDead 0x00695300 at 0x00743FBC, 0x0074401F..0x0074405F, 0x007440BB, 0x0074413A, 0x0074416D]
#[test]
fn the_start_refuses_a_bad_caster_row_item_or_gate_in_order() {
    /// What stands in the use's way.
    #[derive(Clone, Copy, Debug)]
    enum Case {
        Nothing,
        PlaceableCaster,
        DeadCaster,
        ObjectOneACreature,
        ObjectOneGone,
        OnlyWorn,
        GateCooldown,
    }
    struct Row {
        case: &'static str,
        what: Case,
        ability: i32,
        refused: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a living caster, a spell", what: Case::Nothing, ability: USE_SPELL, refused: false },
        Row { case: "a placeable caster", what: Case::PlaceableCaster, ability: USE_SPELL, refused: true },
        Row { case: "a dead caster", what: Case::DeadCaster, ability: USE_SPELL, refused: true },
        Row { case: "no row, whatever the gate would say", what: Case::Nothing, ability: 999, refused: true },
        Row { case: "an item ability, none in the backpack", what: Case::Nothing, ability: ITEM_ABILITY, refused: true },
        Row { case: "an item ability, object 1 a creature", what: Case::ObjectOneACreature, ability: ITEM_ABILITY, refused: true },
        Row { case: "an item ability, object 1 gone", what: Case::ObjectOneGone, ability: ITEM_ABILITY, refused: true },
        Row { case: "an item ability worn alone: never found", what: Case::OnlyWorn, ability: ITEM_ABILITY, refused: true },
        Row { case: "the gate's cooldown last", what: Case::GateCooldown, ability: USE_SPELL, refused: true },
    ];
    let rows_used = use_rows();
    for row in rows {
        let (mut w, area) = world();
        let mut c = living(&mut w, area);
        listed(&mut w, c, AbilityType::Talent, ITEM_ABILITY);
        let mut object_1 = OBJECT_INVALID;
        match row.what {
            Case::Nothing => {}
            Case::PlaceableCaster => c = placeable(&mut w, area),
            Case::DeadCaster => crate::test_support::set_health(&mut w, c, 0.0),
            Case::ObjectOneACreature => object_1 = living(&mut w, area),
            Case::ObjectOneGone => {
                object_1 = owned_item(&mut w, c, 1, ITEM_ABILITY, "gen_im_potion", None);
                w.destroy(object_1);
            }
            Case::OnlyWorn => {
                owned_item(&mut w, c, 1, ITEM_ABILITY, "worn_only", Some(SLOT_MAIN));
            }
            Case::GateCooldown => running(&mut w, c, USE_SPELL, "", 5.0, 4.0),
        }
        let checked = rule_with(&mut w, &rows_used, |f| {
            check_use_why(&mut f.game, c, row.ability, "", object_1)
        });
        assert_eq!(checked.is_err(), row.refused, "{}", row.case);
    }
    let all = ["AbilityType", "TargetType", "Range"];
    assert!(
        AbilityRow::read(&columns(&all, 1), 1).is_some(),
        "the three columns: a row"
    );
    for missing in all {
        let some: Vec<&str> = all.iter().copied().filter(|c| *c != missing).collect();
        assert!(
            AbilityRow::read(&columns(&some, 1), 1).is_none(),
            "without {missing}: no row"
        );
    }
}

#[test]
fn a_refused_spell_finishes_successfully_without_retargeting_or_conjuring() {
    use crate::game::carrier::recorded::Recorded;
    use crate::game::carry_out::SubActionList;
    use crate::game::cast::use_ability::Casting;

    let (mut w, area) = world();
    let caster = living(&mut w, area);
    let prior = living(&mut w, area);
    let friendly = living(&mut w, area);
    w.creature_data_mut(caster)
        .combat
        .ability_target_chosen(caster, Some(prior));
    using(&mut w, caster, USE_SPELL, friendly);
    // A pending step makes the release by complete(SUCCESSFUL) observable.
    w.orders_mut(caster).unwrap().sub_actions = SubActionList::under_way(false);
    let command = w.under_way(caster).unwrap().clone();
    let mut host = Recorded::default();
    let rows = use_rows();
    let cast = rule_with(&mut w, &rows, |f| {
        Casting::begin(&mut f.game, &mut host, caster, &command)
    });
    assert!(cast.is_none());
    assert_eq!(
        host.lines,
        [
            format!(
                "0.00 s: object {caster} begins command {USE_ABILITY} [{USE_SPELL}] [-1.0]: ability {USE_SPELL} at {friendly}"
            ),
            format!(
                "0.00 s: object {caster} may not use ability {USE_SPELL}: -1 (the target is not valid for the ability's target type)"
            ),
        ]
    );
    assert!(w.finished(caster));
    assert_eq!(attack_target(&w, caster), Some(prior));
    assert!(!w.effects(caster).unwrap().iter().any(|e| e.ability == USE_SPELL));
    crate::scripting::events::end_finished_command(&mut w, &rows, caster);
    assert_eq!(
        told_of(&mut w, crate::game::commands::COMMAND_COMPLETE),
        [(caster, vec![USE_ABILITY, SUCCESSFUL, USE_SPELL])]
    );
}

#[test]
fn a_use_replaced_inside_the_callback_leaves_the_new_commands_steps_alone() {
    use crate::game::carry_out::SubAction;
    use crate::game::carry_out::tests::{Bare, step_with_tables};

    let (mut w, area) = world();
    let caster = living(&mut w, area);
    queue_use(&mut w, caster, USE_SPELL);
    queue_wait(&mut w, caster);
    let mut host = Bare {
        replace_use: Some(caster),
        ..Default::default()
    };
    step_with_tables(&mut w, &mut host, caster, 0.0, Some(&use_rows()));
    let spells = w.mod_core_events_mut().take_spell_cast();
    assert_eq!(spells.len(), 1);
    assert_eq!(
        (spells[0].caster, spells[0].ability, spells[0].target),
        (caster, USE_SPELL, None)
    );
    assert_eq!(host.carrier.lines.len(), 1, "the use passed validation");
    let orders = w.orders(caster).unwrap();
    assert_eq!(orders.current.as_ref().unwrap().kind, crate::game::commands::WAIT);
    let steps = orders.sub_actions.entries();
    assert_eq!(steps.len(), 1);
    assert!(matches!(steps[0].action, SubAction::Wait { ms: 1000 }));
}

/// When an item ability's use starts, the use-ability command shall immediately use the item object 1 names, any
/// creature's, else the backpack's item of the tag, else its first of the ability; never a worn one. [UseAbilityStart
/// 0x00743F50: GetItemById at 0x0074413A; FindAbilityItem 0x006A6400 with its flag clear at 0x007440A9: 0x006A6487,
/// 0x006A6489]
#[test]
fn an_item_abilitys_use_takes_the_item_given_else_the_backpacks() {
    struct Row {
        case: &'static str,
        tag: &'static str,
        object_1: u32,
        used: u32,
    }

    let (mut w, area) = world();
    let c = living(&mut w, area);
    listed(&mut w, c, AbilityType::Talent, ITEM_ABILITY);
    let potion = owned_item(&mut w, c, 1, ITEM_ABILITY, "gen_im_potion", None);
    in_backpack(&mut w, c, potion);
    let other = living(&mut w, area);
    let theirs = owned_item(&mut w, other, 1, ITEM_ABILITY, "gen_im_potion", None);
    owned_item(&mut w, c, 1, ITEM_ABILITY, "worn", Some(SLOT_MAIN));
    #[rustfmt::skip]
    let rows = [
        Row { case: "none given: the backpack's", tag: "", object_1: OBJECT_INVALID, used: potion },
        Row { case: "its own given", tag: "", object_1: potion, used: potion },
        Row { case: "another's given: by its id alone", tag: "", object_1: theirs, used: theirs },
        Row { case: "no item of the tag: the first of the ability, not the worn", tag: "other", object_1: OBJECT_INVALID, used: potion },
    ];
    let rows_used = use_rows();
    for row in rows {
        let used = rule_with(&mut w, &rows_used, |f| {
            check_use_why(&mut f.game, c, ITEM_ABILITY, row.tag, row.object_1)
        });
        assert_eq!(used.map(|(_, item)| item), Ok(row.used), "{}", row.case);
    }
}

/// When a use's command starts, the use-ability command shall immediately ask the gate under the item's own tag for an
/// item ability and the empty tag for another, a refusal queueing nothing. [UseAbilityStart 0x00743F50: 0x0074414B,
/// 0x0074415F, 0x0074416D]
#[test]
fn the_start_asks_the_gate_under_the_items_tag() {
    struct Row {
        case: &'static str,
        ability: i32,
        command_tag: &'static str,
        cooling_tag: &'static str,
        refused: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an item ability, the empty tag cooling: not the item's", ability: ITEM_ABILITY, command_tag: "", cooling_tag: "", refused: false },
        Row { case: "an item ability, its item's tag cooling", ability: ITEM_ABILITY, command_tag: "", cooling_tag: "gen_im_potion", refused: true },
        Row { case: "a spell, the command's tag cooling: not asked", ability: USE_SPELL, command_tag: "x", cooling_tag: "x", refused: false },
        Row { case: "a spell, the empty tag cooling", ability: USE_SPELL, command_tag: "x", cooling_tag: "", refused: true },
    ];
    let rows_used = use_rows();
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        listed(&mut w, c, AbilityType::Talent, ITEM_ABILITY);
        let potion = owned_item(&mut w, c, 1, ITEM_ABILITY, "gen_im_potion", None);
        in_backpack(&mut w, c, potion);
        running(&mut w, c, row.ability, row.cooling_tag, 5.0, 4.0);
        let checked = rule_with(&mut w, &rows_used, |f| {
            check_use_why(&mut f.game, c, row.ability, row.command_tag, OBJECT_INVALID)
        });
        assert_eq!(checked.is_err(), row.refused, "{}", row.case);
    }
}

/// When a use's command starts, the use-ability command shall immediately queue the approach unless on itself or the
/// caster's appearance's own flags hold bit 1, and the turn unless on itself or they hold bit 2; the flags of the
/// effects the caster is under shall not be read, so a caster an effect holds still is given both.
/// [UseAbilityStart 0x00743F50: 0x0074424A; the holder's slot 3 (0x006A9000) called at 0x00744259 and 0x0074447F, TEST
/// AL,1 0x0074425B, TEST AL,2 0x00744481]
#[test]
fn the_approach_and_the_turn_follow_the_target_and_the_flags() {
    /// apr_base rows of USE_ROWS whose DefaultEffectFlags are 1 (may not move) and 2 (may not turn), and one of none.
    const STILL: i32 = 5;
    const UNTURNING: i32 = 6;
    const FREE: i32 = 0;
    struct Row {
        case: &'static str,
        appearance: i32,
        on_self: bool,
        /// The flags of an effect the caster is under.
        held: i32,
        approach: bool,
        turn: bool,
    }
    /// An effect's flags that forbid moving and turning both (bits 1 and 2).
    const HELD_STILL: i32 = 3;
    #[rustfmt::skip]
    let rows = [
        Row { case: "free, another target: both", appearance: FREE, on_self: false, held: 0, approach: true, turn: true },
        Row { case: "on itself: neither", appearance: FREE, on_self: true, held: 0, approach: false, turn: false },
        Row { case: "on itself, may not move: neither", appearance: STILL, on_self: true, held: 0, approach: false, turn: false },
        Row { case: "may not move: it still turns", appearance: STILL, on_self: false, held: 0, approach: false, turn: true },
        Row { case: "may not turn: it still approaches", appearance: UNTURNING, on_self: false, held: 0, approach: true, turn: false },
        Row { case: "held still by an effect: both all the same", appearance: FREE, on_self: false, held: HELD_STILL, approach: true, turn: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        let t = living(&mut w, area);
        of_appearance(&mut w, c, row.appearance);
        if row.held != 0 {
            let effect = crate::game::effects::EffectData {
                flags: row.held,
                ..Default::default()
            };
            give_effect(&mut w, c, effect);
        }
        let target = if row.on_self { c } else { t };
        let expected = UseMoves {
            approach: row.approach,
            turn: row.turn,
        };
        assert_eq!(use_moves(&w, &USE_ROWS, c, target), expected, "{}", row.case);
    }
}

/// When a use's command starts, the use-ability command shall immediately queue approach 4 (the ring) for Range 0, 15
/// to an object, 14 to a point, and turn 39 to an object or 40 to a point. [UseAbilityStart 0x00743F50: 0x0074427B,
/// 0x007442E1, 0x00744431, 0x0074449C]
#[test]
fn the_approach_and_the_turn_are_of_the_range_and_the_ground() {
    struct Row {
        case: &'static str,
        range: i32,
        ground: bool,
        approach: u32,
        turn: u32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "Range 0 at an object: the melee ring", range: 0, ground: false, approach: SUBACTION_APPROACH_MELEE, turn: SUBACTION_TURN_OBJECT },
        Row { case: "Range 2 at an object", range: 2, ground: false, approach: SUBACTION_APPROACH_OBJECT, turn: SUBACTION_TURN_OBJECT },
        Row { case: "Range 0 at a point", range: 0, ground: true, approach: SUBACTION_APPROACH_POINT, turn: SUBACTION_TURN_POINT },
        Row { case: "Range 2 at a point", range: 2, ground: true, approach: SUBACTION_APPROACH_POINT, turn: SUBACTION_TURN_POINT },
    ];
    for row in rows {
        assert_eq!(approach_kind(row.range, row.ground), row.approach, "{}", row.case);
        assert_eq!(turn_kind(row.ground), row.turn, "{}", row.case);
    }
}

/// When a use's Range is not 0, the use-ability command shall immediately give its approach the row's PrimaryRange, 0
/// where none, capped at 60 for 60 and over or NaN. [UseAbilityStart 0x00743F50: 0x00744338; ClampReach60 0x0069F330]
#[test]
fn the_reach_is_the_primary_range_capped_at_60() {
    /// abi_ranges (134)'s PrimaryRange by Range.
    const RANGES: Tables = Tables {
        floats: &[
            (134, "PrimaryRange", 2, 5.0),
            (134, "PrimaryRange", 3, 70.0),
            (134, "PrimaryRange", 4, f32::NAN),
        ],
        ..Tables::NONE
    };
    struct Row {
        case: &'static str,
        range: i32,
        reach: Option<f32>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "Range 0: no reach (the ring)", range: 0, reach: None },
        Row { case: "a PrimaryRange", range: 2, reach: Some(5.0) },
        Row { case: "70: capped", range: 3, reach: Some(MAX_RANGE) },
        Row { case: "NaN: capped", range: 4, reach: Some(MAX_RANGE) },
        Row { case: "no row: 0", range: 5, reach: Some(0.0) },
    ];
    for row in rows {
        let reach = AbilityRow {
            range: row.range,
            ..Default::default()
        }
        .reach(&RANGES);
        assert_eq!(reach, row.reach, "{}", row.case);
    }
}

/// When a use's row has a ConjureAnim, the use-ability command shall immediately make the conjure the start clip plus
/// the loop clip's loops where it loops, else plus the command's time T above 0, else none. [UseAbilityStart
/// 0x00743F50: 0x0074462A, 0x00744659, 0x00744693, 0x007446BC]
#[test]
fn the_conjure_is_the_start_clip_and_its_loops_or_the_commands_time() {
    struct Row {
        case: &'static str,
        start: f32,
        loop_clip: Option<f32>,
        loops: i32,
        time: f32,
        seconds: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "no loop clip, no time: none", start: 1.2, loop_clip: None, loops: 2, time: -1.0, seconds: 0.0 },
        Row { case: "a loop clip looped twice", start: 1.2, loop_clip: Some(0.8), loops: 2, time: -1.0, seconds: 2.8 },
        Row { case: "a loop clip looped no times: none", start: 1.2, loop_clip: Some(0.8), loops: 0, time: -1.0, seconds: 0.0 },
        Row { case: "no loop clip, the command's time", start: 1.2, loop_clip: None, loops: 2, time: 0.5, seconds: 1.7 },
    ];
    for row in rows {
        let seconds = conjure_seconds(row.start, row.loop_clip, row.loops, row.time);
        assert!((seconds - row.seconds).abs() < 1e-4, "{}: {seconds}", row.case);
    }
}

/// When a use's start clip is longer than its conjure above 0 and it has no loop clip of a length, the use-ability
/// command shall immediately play it at the start's length over the conjure's, else at 1. [UseAbilityStart 0x00743F50:
/// 0x007446AE..0x007446D1]
#[test]
fn the_conjure_clip_plays_faster_only_to_fit_a_shorter_conjure() {
    /// The start clip's length in every row.
    const START: f32 = 1.2;
    struct Row {
        case: &'static str,
        loop_clip: Option<f32>,
        conjure: f32,
        speed: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "1.2 s into 0.6: twice as fast", loop_clip: None, conjure: 0.6, speed: 2.0 },
        Row { case: "1.2 s into 0.5", loop_clip: None, conjure: 0.5, speed: 2.4 },
        Row { case: "a loop clip of no length counts as none", loop_clip: Some(0.0), conjure: 0.6, speed: 2.0 },
        Row { case: "a loop clip with a length: 1", loop_clip: Some(0.5), conjure: 0.6, speed: 1.0 },
        Row { case: "a loop clip of 0.8: 1", loop_clip: Some(0.8), conjure: 0.5, speed: 1.0 },
        Row { case: "not longer: 1", loop_clip: None, conjure: 1.2, speed: 1.0 },
        Row { case: "a longer conjure: 1", loop_clip: None, conjure: 2.0, speed: 1.0 },
        Row { case: "no conjure: 1", loop_clip: None, conjure: 0.0, speed: 1.0 },
    ];
    for row in rows {
        let speed = conjure_speed(START, row.loop_clip, row.conjure);
        assert!((speed - row.speed).abs() < 1e-4, "{}: {speed}", row.case);
    }
}

/// When a use's command starts with a ConjureVFX above 0, the use-ability command shall immediately add a held visual
/// effect of the ability lasting the conjure over its speed, not drawn until the conjure starts it.
/// [UseAbilityStart 0x00743F50: 0x007446DA, 0x00744775, 0x00744780, AddEffect at 0x0074479A]
#[test]
fn the_start_adds_the_held_conjure_effect_at_once() {
    use crate::game::effects::engine_adds::add_conjure_effect;
    for (conjure, speed, ms) in [(0.5, 2.4, 208), (2.8, 1.0, 2800)] {
        assert_eq!(conjure_effect_ms(conjure, speed), ms, "{conjure} s at {speed}");
    }
    let rows_used = use_rows();
    let (mut w, area) = world();
    let c = living(&mut w, area);
    let none = rule_with(&mut w, &rows_used, |f| {
        add_conjure_effect(&mut f.game, c, 0, USE_SPELL, 1000)
    });
    assert_eq!(none, 0, "ConjureVFX 0: no effect");
    let id = rule_with(&mut w, &rows_used, |f| {
        add_conjure_effect(&mut f.game, c, 12, USE_SPELL, 1500)
    });
    let visual = crate::game::effects::TYPE_VISUAL_EFFECT;
    assert_eq!(
        conjure_effect(&w, c, id),
        Some((visual, USE_SPELL, 1500, true, None)),
        "held, not drawn"
    );
    crate::game::effects::start_held_visual_effect(&mut w, c, id);
    assert_eq!(
        conjure_effect(&w, c, id),
        Some((visual, USE_SPELL, 1500, false, Some(12))),
        "started: drawn"
    );
}

/// When a use's command starts at a target other than the caster, the use-ability command shall immediately write it as
/// the caster's attack target; a use on itself or at the ground (e.g. a directional/AoE cast) keeps the previous attack
/// target so follow-up auto-targeted abilities retain it.
#[test]
fn the_start_writes_the_attack_target_unless_on_itself_or_ground() {
    struct Row {
        case: &'static str,
        target: Option<u32>,
        attack_target: Option<u32>,
    }

    let (mut w, area) = world();
    let c = living(&mut w, area);
    let t = living(&mut w, area);
    // In this order, on one caster.
    #[rustfmt::skip]
    let rows = [
        Row { case: "ground with no prior target: stays none", target: None, attack_target: None },
        Row { case: "another creature: written", target: Some(t), attack_target: Some(t) },
        Row { case: "itself: the last kept", target: Some(c), attack_target: Some(t) },
        Row { case: "the ground: the last kept", target: None, attack_target: Some(t) },
    ];
    for row in rows {
        w.creature_data_mut(c).combat.ability_target_chosen(c, row.target);
        assert_eq!(attack_target(&w, c), row.attack_target, "{}", row.case);
    }
}

/// When a use's command starts, the use-ability command shall immediately give its use step int 2 the disable mask 4 <<
/// AbilityType. [UseAbilityStart 0x00743F50: 0x007447F8..0x00744804]
#[test]
fn the_use_carries_the_types_disable_mask() {
    for (kind, mask) in [
        (0, FLAG_DISABLE_COMBAT),
        (1, 4 << 1),
        (2, FLAG_DISABLE_SPELLS),
        (4, 4 << 4),
    ] {
        assert_eq!(disabled_mask(kind), mask, "type {kind}");
    }
}

/// If a row's ConjureAnim, Speed or ConjureVFX cannot be read, then the use-ability command shall immediately build no
/// use step. [UseAbilityStart 0x00743F50: 0x00744576, 0x00744596, 0x007445B6]
#[test]
fn a_row_with_an_unreadable_conjure_column_has_no_use_step() {
    let conjure = ["ConjureAnim", "Speed", "ConjureVFX"];
    let with = |present: &[&str]| {
        let all: Vec<&str> = ["AbilityType", "TargetType", "Range"]
            .iter()
            .chain(present)
            .copied()
            .collect();
        AbilityRow::read(&columns(&all, 0), 1).unwrap().conjure_unread
    };
    assert!(!with(&conjure), "all three: a use step");
    for missing in conjure {
        let some: Vec<&str> = conjure.iter().copied().filter(|c| *c != missing).collect();
        assert!(with(&some), "without {missing}: none");
    }
}

/// When a use's ranged approach has its target within reach unseen, the use-ability command shall immediately walk on
/// for a sight exactly when the row's own Projectile cell is read and not 0. [UseAbilityStart 0x00743F50: 0x0074437F,
/// 0x00744387..0x00744406]
#[test]
fn the_ranged_approach_walks_on_for_a_sight_by_the_rows_projectile() {
    struct Walk {
        case: &'static str,
        approach_sight: bool,
        projectile: i32,
        unseen: bool,
        walks: bool,
    }

    struct Row {
        case: &'static str,
        projectile: Option<i32>,
        sight: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a projectile row", projectile: Some(7), sight: true },
        Row { case: "any value but 0", projectile: Some(-1), sight: true },
        Row { case: "0", projectile: Some(0), sight: false },
        Row { case: "no cell: the 0 stored first stands", projectile: None, sight: false },
    ];
    for row in rows {
        let mut rows = columns(&["AbilityType", "TargetType", "Range"], 1);
        if let Some(value) = row.projectile {
            rows = rows.int(ANY, "Projectile", ANY, value);
        }
        assert_eq!(
            AbilityRow::read(&rows, 1).unwrap().approach_sight,
            row.sight,
            "{}",
            row.case
        );
    }
    #[rustfmt::skip]
    let walks = [
        Walk { case: "the flag, unseen: it walks on", approach_sight: true, projectile: 0, unseen: true, walks: true },
        Walk { case: "no flag, a projectile: arrived unseen", approach_sight: false, projectile: 9, unseen: true, walks: false },
        Walk { case: "seen within reach: arrived", approach_sight: true, projectile: 0, unseen: false, walks: false },
    ];
    for walk in walks {
        let row = AbilityRow {
            range: 1,
            approach_sight: walk.approach_sight,
            projectile: walk.projectile,
            ..Default::default()
        };
        let (_, asked) = ranged_approach(row, 5.0, false, walk.unseen);
        assert_eq!(asked.contains(&"walk"), walk.walks, "{}", walk.case);
    }
}

/// When a use's ranged approach (15) meets a dead target, the use-ability command shall immediately walk on exactly
/// when TargetType has bit 6 (a body), where any other ends; the melee approach (4) asks no such flag.
/// [UseAbilityStart 0x00743F50: 0x00744433..0x00744440; ApproachTargetValid 0x007A59C0]
#[test]
fn the_ranged_approach_goes_on_to_a_dead_target_only_for_a_body_ability() {
    struct Walk {
        case: &'static str,
        target_type: i32,
        dead: bool,
        goes_on: bool,
    }

    struct Row {
        case: &'static str,
        range: i32,
        target_type: i32,
        allows_dead: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "Range 1, a body ability", range: 1, target_type: TARGET_BODY, allows_dead: true },
        Row { case: "Range 3, body and friendly", range: 3, target_type: TARGET_BODY | TARGET_FRIENDLY, allows_dead: true },
        Row { case: "every bit but the body's", range: 1, target_type: 0xFF & !TARGET_BODY, allows_dead: false },
        Row { case: "Range 0: the melee approach", range: 0, target_type: TARGET_BODY, allows_dead: false },
    ];
    for row in rows {
        let ability = AbilityRow {
            range: row.range,
            target_type: row.target_type,
            ..Default::default()
        };
        assert_eq!(ability.approach_allows_dead(), row.allows_dead, "{}", row.case);
    }
    #[rustfmt::skip]
    let walks = [
        Walk { case: "a body ability, a dead target: walks on", target_type: TARGET_BODY, dead: true, goes_on: true },
        Walk { case: "a hostile ability, a dead target: ends", target_type: TARGET_HOSTILE, dead: true, goes_on: false },
        Walk { case: "a hostile ability, a living target: walks on", target_type: TARGET_HOSTILE, dead: false, goes_on: true },
    ];
    for walk in walks {
        let row = AbilityRow {
            range: 1,
            target_type: walk.target_type,
            ..Default::default()
        };
        let (goes_on, asked) = ranged_approach(row, 0.5, walk.dead, false);
        assert_eq!(goes_on, walk.goes_on, "{}", walk.case);
        if walk.dead {
            assert_eq!(asked.contains(&"walk"), walk.goes_on, "{}", walk.case);
        }
    }
}

/// When a ground-targeted ability has Range != 0 and a Projectile (flag 7 set in `UseAbilityStart` 0x00743F50), its
/// approach (`MoveToLocation` 0x007A99B0 -> `MoveUpdate` 0x007A9130) shall test `Combat::LineOfSightToPoint`
/// (0x0067C700) to the grounded point: arriving at once only when visible, walking and shortening the band when
/// occluded, failing `-9` on a barred search before sight-band give-up, and leaving Range 0 and non-projectile ground
/// abilities without the sight gate (#227).
#[test]
fn a_ground_approach_checks_line_of_sight_to_the_grounded_point_when_flag_7_is_set() {
    use crate::game::Game;
    use crate::game::approach::Band;
    use crate::game::combat::perception::EYE_HEIGHT;

    fn ground_state(world: &mut World, row: AbilityRow, reach: f32, point: Vec3) -> (u32, Casting) {
        let (caster, _, mut state) = casting(world, CastPhase::Approach);
        state.target = OBJECT_INVALID;
        state.point = point;
        state.seen = point;
        state.vector = point;
        state.row = row;
        state.reach = Some(reach);
        state.moves.approach = true;
        (caster, state)
    }

    let proj_row = AbilityRow {
        range: 2,
        target_type: TARGET_GROUND,
        approach_sight: true,
        projectile: 7,
        ..Default::default()
    };

    // Visible point within reach: arrives at once without walking.
    {
        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, proj_row, 8.0, Vec3::new(4.0, 0.0, 0.0));
        let mut host = Recorded {
            blind: false,
            ..Recorded::default()
        };
        let mut game = Game::bare(&mut world);
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::Done);
        assert!(!host.asked.contains(&"walk"), "visible point in range arrives at once");
    }

    // Occluded point within reach: walks on, cuts float 2 by 1 m per run, then gives up at caster's personal space.
    {
        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, proj_row, 2.0, Vec3::new(0.5, 0.0, 0.0));
        let mut host = Recorded {
            blind: true,
            ..Recorded::default()
        };
        let mut game = Game::bare(&mut world);
        // Run 1: band starts at 2.0, cut by 1.0 to 1.0 (> 0.6 personal space) -> keeps walking.
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::GoingOn);
        assert!(host.asked.contains(&"walk"), "occluded point in range walks on");
        assert_eq!(
            state.approach.band,
            Some(Band {
                goal: crate::math::Vec2::new(0.5, 0.0),
                float2: 1.0,
            })
        );
        // Run 2: 1.0 - 1.0 = 0.0 <= 0.6 personal space -> MoveUpdate turns -6 into arrival (Done).
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::Done);
    }

    // Barred search (-9) ends the approach BEFORE MoveUpdate's sight-band give-up, even when reach <= spaces + 1.0.
    {
        const BARRED: i32 = -9;
        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, proj_row, 1.0, Vec3::new(0.5, 0.0, 0.0));
        let mut host = Recorded {
            blind: true,
            walk_ends: Some(BARRED),
            ..Recorded::default()
        };
        let mut game = Game::bare(&mut world);
        assert_eq!(
            state.approach_run(&mut game, &mut host, caster),
            Answer::Failed(BARRED),
            "RequestPath Barred (-9) takes precedence over sight-band give-up"
        );
    }

    // Non-projectile ground ability (e.g. Cone of Cold, flag 7 clear): occluded point in range arrives at once;
    // out-of-range barred search fails -9.
    {
        let cone_row = AbilityRow {
            range: 2,
            target_type: TARGET_GROUND,
            approach_sight: false,
            projectile: 0,
            ..Default::default()
        };
        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, cone_row, 8.0, Vec3::new(4.0, 0.0, 0.0));
        let mut host = Recorded {
            blind: true,
            ..Recorded::default()
        };
        let mut game = Game::bare(&mut world);
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::Done);
        assert!(!host.asked.contains(&"walk"));

        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, cone_row, 8.0, Vec3::new(12.0, 0.0, 0.0));
        let mut host = Recorded {
            blind: true,
            walk_ends: Some(-9),
            ..Recorded::default()
        };
        let mut game = Game::bare(&mut world);
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::Failed(-9));
    }

    // Range 0 ground ability never sets flag 7 (UseAbilityStart 0x00743F50): arrives within 0.05 m even when occluded,
    // and walks when farther.
    {
        let range0_row = AbilityRow {
            range: 0,
            target_type: TARGET_GROUND,
            approach_sight: true,
            projectile: 7,
            ..Default::default()
        };
        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, range0_row, 0.0, Vec3::new(0.03, 0.0, 0.0));
        let mut host = Recorded {
            blind: true,
            ..Recorded::default()
        };
        let mut game = Game::bare(&mut world);
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::Done);
        assert!(!host.asked.contains(&"walk"));

        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, range0_row, 0.0, Vec3::new(1.0, 0.0, 0.0));
        let mut host = Recorded {
            blind: true,
            ..Recorded::default()
        };
        let mut game = Game::bare(&mut world);
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::GoingOn);
        assert!(host.asked.contains(&"walk"));
    }

    // MoveToLocation grounds the point via Data::ground_height before building point_sight_ray.
    {
        struct GroundAt(f32);
        impl Data for GroundAt {
            fn ground_height(&self, _: Vec3) -> Option<f32> {
                Some(self.0)
            }
        }
        let mut world = World::default();
        let (caster, mut state) = ground_state(&mut world, proj_row, 8.0, Vec3::new(4.0, 0.0, 9.0));
        let ground = GroundAt(2.5);
        let mut host = Recorded::default();
        let mut game = Game::new(&mut world, &ground, None);
        assert_eq!(state.approach_run(&mut game, &mut host, caster), Answer::Done);
        let ray = host.last_point_ray.get().expect("point_sight called");
        assert_eq!(ray.end, Vec3::new(4.0, 0.0, 2.5));
        assert!((ray.to.z - (2.5 + EYE_HEIGHT)).abs() < 1e-4, "{ray:?}");
    }
}
