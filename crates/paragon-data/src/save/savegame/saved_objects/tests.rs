use super::*;

use crate::save::test_support::saved_effect;
use paragon_core::game::effects::{DURATION_INNATE, DURATION_TEMPORARY, Visual};
use paragon_core::game::party::follower_info;
use paragon_core::game::party::membership;
use paragon_core::game::party::selection;
use paragon_core::scripting::delivery::functions;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World;
use paragon_core::world::creature::set_sound_set;
use paragon_core::world::doors::BODY_BAG_APPEARANCE;
use paragon_core::world::objects::placeables;
use paragon_core::world::objects::scene;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{
    SavedAppearance, SavedCreature, SavedEffect, SavedItem, SavedPlaceable, SavedWaypoint, Var, VarValue,
};

#[path = "effect_tests.rs"]
mod effect_tests;
#[path = "placeable_tests.rs"]
mod placeable_tests;
#[path = "waypoint_tests.rs"]
mod waypoint_tests;

/// abi_base's row 200203 as an item ability (AbilityType 4).
struct ItemAbility;
impl paragon_core::world::game::Data for ItemAbility {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 1 && row == 200203).then_some(if column.eq_ignore_ascii_case("AbilityType") {
            4
        } else {
            0
        })
    }
}

/// Minimal `gen_ip_bodybag.utp` template for `SpawnBodyBag` tests.
struct BodyBagTemplate;
impl paragon_core::world::game::Data for BodyBagTemplate {
    fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
        resref
            .eq_ignore_ascii_case("gen_ip_bodybag.utp")
            .then(|| paragon_core::world::game::ObjectTemplate {
                tag: "gen_ip_bodybag".to_owned(),
                ..Default::default()
            })
    }
}

/// ItemsScaled (+0xCC4) comes back with the creature, as the engine's load 0x006BEDE5 restores it, so a later
/// ScaleEquippedItems at level 0 leaves its items alone.
#[test]
fn items_scaled_comes_back() {
    let (mut world, id) = creature_alone();
    for scaled in [true, false] {
        let saved = SavedCreature {
            items_scaled: Some(scaled),
            ..Default::default()
        };
        apply_creature(&mut functions(&mut world), id, &saved);
        assert_eq!(world.creature(id).unwrap().items_scaled, scaled);
    }
}

/// A world with an area and one creature in it, the object a save's creature record is restored onto.
fn creature_in_area() -> (World, u32, u32) {
    let mut world = World::default();
    let module = world.module();
    let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
    let id = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    (world, id, area)
}

/// The creature of [`creature_in_area`] with `saved` restored onto it: (world, creature).
fn creature_loaded(saved: SavedCreature) -> (World, u32) {
    creature_loaded_over(|_, _| (), saved)
}

/// The creature of [`creature_in_area`] with `saved` restored onto it after `before` has set it as its template or
/// the caller would: (world, creature).
fn creature_loaded_over(before: impl FnOnce(&mut World, u32), saved: SavedCreature) -> (World, u32) {
    let (mut world, id, _) = creature_in_area();
    before(&mut world, id);
    apply_creature(&mut functions(&mut world), id, &saved);
    (world, id)
}

/// `CCCreature::LoadFromStruct` (0x006BE980) runs the common object read first (CALL 0x00698ED0 at 0x006BE9FB): the
/// creature comes back where it was saved, with its saved Plot, team and variables.
#[test]
fn load_from_struct_0x006be980_reads_the_common_fields_first() {
    let (world, id) = creature_loaded(SavedCreature {
        position: Some([1.0, 2.0, 3.0]),
        plot: Some(true),
        team: Some(5),
        vars: vec![Var {
            name: "SAVED".into(),
            value: VarValue::Int(4),
        }],
        ..Default::default()
    });
    let place = world.place(id).unwrap();
    assert_eq!(place.position, paragon_core::math::Vec3::new(1.0, 2.0, 3.0));
    let standing = world.standing(id).unwrap();
    assert_eq!((standing.protection.plot, standing.allegiance.team), (true, 5));
    assert_eq!(world.script_state(id).unwrap().locals.ints.get("SAVED"), Some(&4));
}

/// 0x006BEA6D: a creature saved ACTIVE (1) or LOCKED_ACTIVE (7) comes back active though saved inactive; saved
/// AVAILABLE (2), or with no state (0), it keeps the Active it was saved with.
#[test]
fn load_from_struct_0x006be980_an_active_follower_comes_back_active() {
    for (state, active) in [(1, true), (7, true), (2, false), (0, false)] {
        let (world, id) = creature_loaded(SavedCreature {
            active: Some(false),
            follower_state: Some(state),
            ..Default::default()
        });
        assert_eq!(world.activity(id).unwrap().active, active, "state {state}");
    }
    let (world, id) = creature_loaded(SavedCreature {
        active: Some(true),
        ..Default::default()
    });
    assert!(world.activity(id).unwrap().active, "a saved Active stays");
}

/// 0x006BEB09: a set non-party byte (0x3F97) makes the creature a non-party follower (AddNonPartyFollower).
#[test]
fn load_from_struct_0x006be980_a_non_party_byte_lists_the_creature() {
    let (world, id) = creature_loaded(SavedCreature {
        active: Some(true),
        non_party: Some(true),
        ..Default::default()
    });
    assert!(membership::is_non_party_follower(&world, id));
}

/// 0x006BEEF3 to 0x006BEF54: each saved class and rank goes through SetClassRank in the list's order, so a later 0
/// takes out the class an earlier entry gave.
#[test]
fn load_from_struct_0x006be980_class_ranks_go_through_set_class_rank_in_order() {
    let (world, id) = creature_loaded(SavedCreature {
        class_ranks: Some(vec![(1, 3), (2, 4), (1, 0)]),
        ..Default::default()
    });
    assert_eq!(world.creature(id).unwrap().class_ranks, [(2, 4)]);
}

/// 0x006BF60E and 0x006BF644: a saved pool name makes the creature's pool reference, and the saved available byte
/// sets it.
#[test]
fn load_from_struct_0x006be980_a_pool_name_makes_the_reference_and_its_byte_sets_it() {
    let (world, id) = creature_loaded(SavedCreature {
        pool_name: Some("pool_a".into()),
        pool_available: Some(false),
        ..Default::default()
    });
    let pool = world.creature(id).unwrap().pool.as_ref().expect("a pool reference");
    assert_eq!(pool.name, "pool_a");
    assert!(!world.get_pool_available(id));
}

/// 0x006BEDE5 and 0x006BF6D8: ItemsScaled (+0xCC4) and TimeSinceDeath (+0xC88) come back as saved.
#[test]
fn load_from_struct_0x006be980_items_scaled_and_time_since_death_come_back() {
    let (world, id) = creature_loaded(SavedCreature {
        items_scaled: Some(true),
        time_since_death: Some(1500),
        ..Default::default()
    });
    assert!(world.creature(id).unwrap().items_scaled);
    assert_eq!(world.creature(id).unwrap().decay.dead_ms, 1500.0);
}

/// The head of 0x006BE980: a loaded creature's first-entry flag (+0xC54) is set, so the party's placement in an area
/// (`paragon_core::world::transition::place_party`) sends it no SPAWN again.
#[test]
fn load_from_struct_0x006be980_marks_the_creature_spawned() {
    let (world, id) = creature_loaded(SavedCreature::default());
    assert_eq!(world.lifecycle(id).map(|l| l.spawned), Some(true));
}

/// 0x006BF4E5 to 0x006BF508: the heartbeat's interval (+0xC98) comes back as saved, so the creature's update raises
/// HEARTBEAT2 again after a load (player_core's combat regeneration rule and its trap detection run on it); a struct
/// without the field (0x006BF4F3) leaves the interval the creature has.
#[test]
fn load_from_struct_0x006be980_the_heartbeat_interval_comes_back() {
    let (world, id) = creature_loaded(SavedCreature {
        heartbeat_interval: Some(1.0),
        ..Default::default()
    });
    assert_eq!(world.creature(id).unwrap().heartbeat, Some(1.0));
    let (mut world, id) = creature_alone();
    world.creature_mut(id).unwrap().heartbeat = Some(2.0);
    apply_creature(&mut functions(&mut world), id, &SavedCreature::default());
    assert_eq!(world.creature(id).unwrap().heartbeat, Some(2.0), "no field: kept");
}

/// 0x006BF0A9: SavegamePlayerSoundSet goes through SetSoundSet without the default flag: the set is the saved one,
/// and the default stays the template's.
#[test]
fn load_from_struct_0x006be980_the_saved_sound_set_is_set_without_the_default() {
    let (world, id) = creature_loaded_over(
        |world, id| {
            set_sound_set::load_sound_set(world, id, "template_set");
        },
        SavedCreature {
            sound_set: Some("saved_set".into()),
            ..Default::default()
        },
    );
    assert_eq!(set_sound_set::sound_set(&world, id), "saved_set");
    assert_eq!(world.creature(id).unwrap().voice.default_sound_set, "template_set");
}

/// 0x006BEB97 then 0x006BEB9E: the saved stats are loaded, then UpdateCanLevelUp runs over them: saved attribute
/// points (property 34) leave the creature able to level up.
#[test]
fn load_from_struct_0x006be980_the_stats_load_then_update_can_level_up() {
    let (world, id) = creature_loaded(SavedCreature {
        has_stats: true,
        stats: vec![paragon_formats::save::Stat {
            property: 34,
            base: Some(2.0),
            ..Default::default()
        }],
        ..Default::default()
    });
    assert!(world.interface().can_level_up.contains(&id));
}

/// 0x006BEE41 and 0x006BEE79: the saved racial type and Interactive are the creature's after the load.
#[test]
fn load_from_struct_0x006be980_race_and_interactive_come_back() {
    let (world, id) = creature_loaded(SavedCreature {
        race: Some(3),
        interactive: Some(true),
        ..Default::default()
    });
    assert_eq!(
        (
            world.creature(id).unwrap().identity.race,
            world.standing(id).unwrap().interaction.interactive
        ),
        (3, true)
    );
}

/// 0x006BEBA9 to 0x006BEBCF: with a death effect among the restored effects and health above 0, SetCurrentHealth(0)
/// runs: the creature comes back dead. Without one it lives.
#[test]
fn load_from_struct_0x006be980_a_death_effect_leaves_the_creature_dead() {
    let (mut world, id, _) = creature_in_area();
    apply_creature(&mut functions(&mut world), id, &SavedCreature::default());
    assert!(!world.creature_dead(id));
    let saved = SavedCreature {
        effects: vec![SavedEffect {
            duration_type: paragon_core::game::effects::DURATION_DEATH,
            ..Default::default()
        }],
        ..Default::default()
    };
    apply_creature(&mut functions(&mut world), id, &saved);
    assert!(world.creature_dead(id));
}

fn unfinished_death_save() -> SavedCreature {
    use paragon_core::game::effects::death::{SPAWN_DEAD, play_death, spawn_dead};

    let (mut world, id, _) = creature_in_area();
    world
        .script_state_mut(id)
        .unwrap()
        .locals
        .ints
        .insert(SPAWN_DEAD.into(), 1);
    assert!(spawn_dead(&mut functions(&mut world).game, id));
    assert!(paragon_core::game::effects::animation::begin_execute_effect(
        &mut world, id
    ));
    play_death(&mut world, id, 2.0);
    world.clock_mut().now = 0.75;
    let live = crate::save::savecommand::live_of(world.ecs());
    let (commands, current_command, current_subactions) = crate::save::savecommand::commands_of(&world, id, &live);
    SavedCreature {
        id: Some(id),
        active: Some(true),
        has_stats: true,
        stats: vec![paragon_formats::save::Stat {
            property: paragon_core::game::combat::HEALTH,
            base: Some(10.0),
            current: Some(0.0),
            ..Default::default()
        }],
        effects: crate::saved_effects::saved_effects(world.effects(id).unwrap()),
        commands,
        current_command,
        current_subactions,
        ..Default::default()
    }
}

#[test]
fn a_saved_death_step_resumes_with_its_remaining_time_and_creator() {
    use paragon_core::game::effects::death::resumes_death_step;

    let mut saved = unfinished_death_save();
    assert_eq!(saved.current_subactions.as_ref().unwrap()[0].length_ms, 1250);
    // Vanilla uses duration minus elapsed. Preserve the same remaining time with both fields set.
    let step = &mut saved.current_subactions.as_mut().unwrap()[0];
    step.length_ms = 2000;
    step.elapsed_ms = 750;
    let killer = saved.id.unwrap();
    let (mut loaded, corpse) = creature_loaded(saved);
    assert_eq!(loaded.health_of(corpse), 0);
    assert!(loaded.mod_core_events_mut().take_creature_died().is_empty());
    assert!(resumes_death_step(&loaded, corpse));
    assert!(update_saved_death(&mut loaded, corpse, 1.0).is_empty());
    let (_, _, steps) =
        crate::save::savecommand::commands_of(&loaded, corpse, &crate::save::savecommand::live_of(loaded.ecs()));
    let step = &steps.unwrap()[0];
    assert_eq!(step.length_ms - step.elapsed_ms, 250);
    assert_eq!(
        update_saved_death(&mut loaded, corpse, 1.25),
        [paragon_core::modding::CreatureDiedRecord {
            creature: corpse,
            killer
        }]
    );
    assert!(update_saved_death(&mut loaded, corpse, 10.0).is_empty());
    assert!(paragon_core::game::effects::animation::executing_effect(
        &loaded, corpse
    ));
}

#[test]
fn a_legacy_untimed_death_runs_at_the_first_eligible_update() {
    // Older Paragon saves synthesized the same step with no timing fields.
    let mut saved = unfinished_death_save();
    saved.current_subactions.as_mut().unwrap()[0].length_ms = 0;
    let (mut loaded, corpse) = creature_loaded(saved);
    loaded.set_loaded_active(corpse, false);
    assert!(update_saved_death(&mut loaded, corpse, 0.1).is_empty());
    loaded.set_loaded_active(corpse, true);
    assert_eq!(update_saved_death(&mut loaded, corpse, 0.2).len(), 1);
}

#[test]
fn a_saved_death_with_a_queued_command_waits_for_it_to_start() {
    let mut saved = unfinished_death_save();
    saved.commands = saved.current_command.take().into_iter().collect();
    saved.current_subactions = None;
    let (mut loaded, corpse) = creature_loaded(saved);
    assert!(update_saved_death(&mut loaded, corpse, 10.0).is_empty());
    assert!(paragon_core::game::effects::animation::begin_execute_effect(
        &mut loaded,
        corpse
    ));
    paragon_core::game::effects::death::play_death(&mut loaded, corpse, 0.5);
    assert_eq!(update_saved_death(&mut loaded, corpse, 10.5).len(), 1);
}

#[test]
fn a_saved_corpse_with_a_bag_and_a_death_mark_does_not_raise_death_again() {
    // Vanilla mirrors the DEATH mark between the effect and the matching sub-action.
    // Each mark on its own suppresses another DEATH when the corpse already has a bag.
    let mut saved = unfinished_death_save();
    saved.body_bag_id = Some(77);
    for (effect_marked, step_marked) in [(true, false), (false, true)] {
        saved.effects[0].engine.bools = vec![0, 0, 0, i32::from(effect_marked)];
        saved.current_subactions.as_mut().unwrap()[0].data.bools[1] = i32::from(step_marked);
        let (mut loaded, corpse) = creature_loaded(saved.clone());
        assert!(update_saved_death(&mut loaded, corpse, 10.0).is_empty());
        assert_eq!(loaded.creature(corpse).unwrap().corpse.body_bag, Some(77));
        let effect = loaded.effects(corpse).unwrap().valid().next().unwrap();
        assert_eq!(effect.engine.flags()[3], 1);
        assert!(paragon_core::game::effects::animation::executing_effect(
            &loaded, corpse
        ));
    }
}

fn update_saved_death(world: &mut World, id: u32, now: f64) -> Vec<paragon_core::modding::CreatureDiedRecord> {
    use paragon_core::frame::{OpenHost, update_creatures};
    if paragon_core::ai::ai_level::ai_level(world, id) < 0 {
        paragon_core::ai::ai_level::set_ai_level(world, id, 0);
    }
    // The frame's head advances the world clock by the frame (`EC::WorldTimer::Advance` 0x00A35A10, which
    // `update_creatures` stands for), so the frame is the time from the clock to `now`, in the whole milliseconds the
    // test's times are given in (the clock's float steps leave it a hair off them).
    let frame_ms = ((now - world.clock().now) * 1000.0).round() as f32;
    update_creatures(&mut functions(world).game, frame_ms, false, &OpenHost, &mut |_, _| {});
    world.mod_core_events_mut().take_creature_died()
}

/// 0x006BEC1B, 0x006BEC55 and 0x006BEC89: the saved sub-state, locked flag and follow-leader flag are the
/// follower's, a creature its restored follower state (0x006BEAA1) put in the pool, whose follower-map entry
/// ForScript_SetFollowerSubState (0x00632880) writes.
#[test]
fn load_from_struct_0x006be980_the_follower_sub_state_locked_and_follow_come_back() {
    let (world, id) = creature_loaded_over(
        |world, id| {
            membership::set_follower_state(world, id, 2); // AVAILABLE, as the caller restores it first
        },
        SavedCreature {
            follower_substate: Some(4),
            follower_locked: Some(true),
            follower_follow: Some(false), // a fresh entry's is 1 (0x0063A0D5): the saved 0 is what shows the write
            ..Default::default()
        },
    );
    let r = follower_info::record(&world, id).unwrap();
    assert_eq!((r.sub_state, r.locked, r.follows_leader), (4, true, false));
}

/// 0x006BEC1B, 0x006BEC55 and 0x006BEC89: a creature outside the pool has no follower-map entry, so
/// ForScript_SetFollowerSubState (0x00632880), ForScript_SetFollowerLocked (0x00632950) and
/// ForScript_SetFollowPartyLeader (0x00632A20) keep none of its saved sub-state, locked flag and follow flag
/// (0x006328C3, 0x00632993, 0x00632A63).
#[test]
fn load_from_struct_0x006be980_a_creature_outside_the_pool_keeps_no_sub_state() {
    let (world, id) = creature_loaded(SavedCreature {
        follower_substate: Some(4),
        follower_locked: Some(true),
        follower_follow: Some(false),
        ..Default::default()
    });
    assert_eq!(follower_info::record(&world, id), None);
}

/// 0x006BEEA1: the saved Controllable byte goes through ForScript_SetControllable (0x006A5F40): the flag is stored
/// as saved, and the selected creature saved uncontrollable is deselected, control going to a living controllable
/// member.
#[test]
fn load_from_struct_0x006be980_controllable_goes_through_set_controllable() {
    let (mut world, id, area) = creature_in_area();
    for (saved, state) in [(true, 1), (false, 0)] {
        let saved = SavedCreature {
            controllable: Some(saved),
            ..Default::default()
        };
        apply_creature(&mut functions(&mut world), id, &saved);
        assert_eq!(world.creature(id).unwrap().control.controllable, state != 0);
    }
    let hero = world.hero();
    let member = world.add(ObjectType::Creature, "m", "m", area, paragon_core::math::Vec3::ZERO);
    membership::set_follower_state(&mut world, member, 1);
    selection::set_selection(&mut world, hero, false);
    assert_eq!(selection::controlled(world.party_state()), hero);
    apply_creature(
        &mut functions(&mut world),
        hero,
        &SavedCreature {
            controllable: Some(false),
            ..Default::default()
        },
    );
    assert_eq!(selection::controlled(world.party_state()), member);
}

/// When a creature is loaded from a save, the engine shall store the save's NoPermDeath where the creature's struct
/// has the field, and leave the creature's own (its template's) where the struct lacks it; the corpse's clock
/// likewise. [CCCreature::LoadFromStruct 0x006BE980: the tests of 0x4060 and 0x4061 before the store at 0x006BF699]
#[test]
fn a_loaded_creature_keeps_its_templates_no_perm_death_where_the_save_has_none() {
    let no_perm = |world: &paragon_core::world::World, id: u32| world.creature(id).unwrap().profile.no_permanent_death;
    for saved in [true, false] {
        let (mut world, id, _) = creature_in_area();
        let record = SavedCreature {
            no_perm_death: Some(saved),
            ..Default::default()
        };
        apply_creature(&mut functions(&mut world), id, &record);
        assert_eq!(no_perm(&world, id), saved, "the save has the field: it is stored");
    }
    let (mut world, id, _) = creature_in_area();
    let with_template = SavedCreature {
        no_perm_death: Some(true),
        time_since_death: Some(1500),
        ..Default::default()
    };
    apply_creature(&mut functions(&mut world), id, &with_template);
    let absent = SavedCreature {
        no_perm_death: None,
        time_since_death: None,
        ..Default::default()
    };
    apply_creature(&mut functions(&mut world), id, &absent);
    assert!(
        no_perm(&world, id),
        "the save lacks the field: the creature's own stands"
    );
    assert_eq!(
        world.creature(id).unwrap().decay.dead_ms,
        1500.0,
        "and its corpse's clock"
    );
}

/// A creature saved shapechanged (the bear's row 9, its own 3 as SavegameAppearanceOriginalType) comes back as the
/// bear, with its own row kept for SetAppearanceType(-1).
#[test]
fn the_original_appearance_comes_back() {
    let (world, id) = appearance_loaded(&SavedCreature {
        appearance: SavedAppearance {
            kind: Some(9),
            original: Some(3),
            ..Default::default()
        },
        ..Default::default()
    });
    assert_eq!(
        (
            world.model_state(id).unwrap().appearance,
            world.creature(id).unwrap().original_appearance
        ),
        (9, Some(3))
    );
}

/// A creature in no area: (world, creature).
fn creature_alone() -> (World, u32) {
    let mut world = World::default();
    let id = world.add(
        ObjectType::Creature,
        "c",
        "c",
        OBJECT_INVALID,
        paragon_core::math::Vec3::ZERO,
    );
    (world, id)
}

/// A creature made in an empty world and given `saved` by `apply_creature`.
fn appearance_loaded(saved: &SavedCreature) -> (World, u32) {
    let (mut world, id) = creature_alone();
    let mut f = functions(&mut world);
    f.game.tables = &crate::save::test_support::AnyItem;
    apply_creature(&mut f, id, saved);
    (world, id)
}

/// `CAppearance::LoadFromStruct` (0x0074A890): with the type in the save and no races table to read, the original
/// type is the type itself (`GetInt` leaves 0, `JNZ` at 0x0074A925 not taken).
#[test]
fn load_from_struct_0x0074a890_original_is_the_type_where_the_race_gives_0() {
    let (world, id) = appearance_loaded(&SavedCreature {
        appearance: SavedAppearance {
            kind: Some(9),
            ..Default::default()
        },
        ..Default::default()
    });
    assert_eq!(world.model_state(id).unwrap().appearance, 9);
    assert_eq!(world.creature(id).unwrap().original_appearance, Some(9));
}

/// `CAppearance::LoadFromStruct` (0x0074A890): the gender goes through `SetGender` (0x0074A99A): 1 to 3 kept, any
/// other 1.
#[test]
fn load_from_struct_0x0074a890_gender_goes_through_set_gender() {
    for (saved_gender, kept) in [(1, 1), (2, 2), (3, 3), (0, 1), (4, 1)] {
        let (world, id) = appearance_loaded(&SavedCreature {
            appearance: SavedAppearance {
                gender: Some(saved_gender),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(
            Some(world.creature(id).unwrap().identity.gender),
            Some(kept),
            "{saved_gender}"
        );
    }
}

/// `CAppearance::LoadFromStruct` (0x0074A890): the saved type is sized (`SizeFromAprBase` 0x00748A40 at 0x0074A8F7)
/// before the saved gender is set (0x0074A99A), so the appearance keeps the height of the gender the creature had
/// before the load.
#[test]
fn load_from_struct_0x0074a890_sizes_before_the_gender() {
    /// Fixture: an apr_base row of the elves' heights.
    const ROW: i32 = 1;
    const MAN: f32 = 1.6;
    const WOMAN: f32 = 1.55;
    struct Heights;
    impl paragon_core::world::game::Data for Heights {
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (paragon_core::tables::apr_base::ID, "Height", ROW) => Some(MAN),
                (paragon_core::tables::apr_base::ID, "Height_F", ROW) => Some(WOMAN),
                _ => None,
            }
        }
    }
    let (mut world, id) = creature_alone();
    world.creature_mut(id).unwrap().identity.gender = 1;
    let saved = SavedCreature {
        appearance: paragon_formats::save::SavedAppearance {
            kind: Some(ROW),
            gender: Some(2),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut f = functions(&mut world);
    f.game.tables = &Heights;
    apply_creature(&mut f, id, &saved);
    assert_eq!(world.creature(id).unwrap().identity.gender, 2);
    assert_eq!(
        paragon_core::world::objects::get_height(&world, &Heights, id, true),
        MAN
    );
}

/// `CAppearance::LoadFromStruct` (0x0074A890): a save without the gender leaves the creature's as it was
/// (`HasField`, 0x0074A97D).
#[test]
fn load_from_struct_0x0074a890_no_gender_leaves_it() {
    let (world, id) = appearance_loaded(&SavedCreature::default());
    assert_eq!(world.creature(id).unwrap().identity.gender, 0);
}

/// `CAppearance::LoadFromStruct` (0x0074A890): the gore goes through `SetGore` (0x0074A9D1): kept within 0 and 1,
/// NaN 1.
#[test]
fn load_from_struct_0x0074a890_gore_goes_through_set_gore() {
    for (saved_gore, kept) in [(0.5, 0.5), (2.0, 1.0), (-1.0, 0.0), (f32::NAN, 1.0)] {
        let (world, id) = appearance_loaded(&SavedCreature {
            appearance: SavedAppearance {
                gore: Some(saved_gore),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(world.model_state(id).unwrap().gore, kept, "{saved_gore}");
    }
}

/// `CAppearance::LoadFromStruct` (0x0074A890): the decapitated byte is kept as a bool (`SETNZ` at 0x0074AA00).
#[test]
fn load_from_struct_0x0074a890_keeps_the_decapitated_byte() {
    for decapitated in [false, true] {
        let (world, id) = appearance_loaded(&SavedCreature {
            appearance: SavedAppearance {
                decapitated: Some(decapitated),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(world.creature(id).unwrap().decapitated, decapitated);
    }
}

/// The name `CAppearance::SaveToStruct` (0x00748E90) writes at 0x3FC8 is read back by `LoadFromStruct` (0x0074A890)
/// through `SetMorphName` (0x0074AAF6): a saved name is the creature's, cut before its first '.'.
#[test]
fn appearance_save_to_struct_0x00748e90_a_saved_head_morph_name_is_the_creatures_after_a_load() {
    for (written, kept) in [("dm_saved", "dm_saved"), ("dm_saved.mor", "dm_saved")] {
        let (world, id) = appearance_loaded(&SavedCreature {
            appearance: SavedAppearance {
                morph_name: Some(written.into()),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(world.creature(id).unwrap().morph_name, kept);
    }
}

/// The empty name `CAppearance::SaveToStruct` (0x00748E90) leaves for a head named "Head_Morph", or writes for a
/// head with no name, changes nothing at the load (`LoadFromStruct` 0x0074A890, the length test at 0x0074AAC8): the
/// creature keeps the name its template gave it.
#[test]
fn appearance_save_to_struct_0x00748e90_an_empty_saved_name_leaves_the_templates() {
    let (mut world, id) = creature_alone();
    world.creature_mut(id).unwrap().morph_name = "dm_template".into();
    let mut f = functions(&mut world);
    apply_creature(&mut f, id, &SavedCreature::default());
    assert_eq!(world.creature(id).unwrap().morph_name, "dm_template");
}

/// `CAppearance::LoadFromStruct` (0x0074A890): the saved heraldry list gives each of the seven slots its byte, slot
/// `i` element `i` (0x0074AA50 to 0x0074AA74).
#[test]
fn load_from_struct_0x0074a890_restores_the_heraldry_list() {
    let (world, id) = appearance_loaded(&SavedCreature {
        appearance: SavedAppearance {
            heraldry: Some(vec![1, 2, 3, 4, 5, 6, 7]),
            ..Default::default()
        },
        ..Default::default()
    });
    assert_eq!(
        world.creature(id).unwrap().slot_looks.saved_heraldry(),
        [1, 2, 3, 4, 5, 6, 7]
    );
}

/// The creature's load reaches `CAppearance::LoadFromStruct` (0x006BF007) after its equipment (0x006BEF69): the
/// saved heraldry list wins over the byte the chest's equip wrote in its appearance slot (inventory slot 4,
/// appearance slot 0).
#[test]
fn load_from_struct_0x0074a890_heraldry_list_comes_after_the_equips() {
    let chest = SavedItem {
        template: Some("chest".into()),
        position: Some([4.0, 0.0, 0.0]),
        heraldry: Some(9),
        stack: Some(1),
        ..Default::default()
    };
    let without_list = SavedCreature {
        equipment: Some(vec![chest.clone()]),
        ..Default::default()
    };
    let (world, id) = appearance_loaded(&without_list);
    assert_eq!(
        world.creature(id).unwrap().slot_looks.heraldry[0],
        Some(9),
        "the equip writes the slot"
    );
    let with_list = SavedCreature {
        equipment: Some(vec![chest]),
        appearance: paragon_formats::save::SavedAppearance {
            heraldry: Some(vec![1, 2, 3, 4, 5, 6, 7]),
            ..Default::default()
        },
        ..Default::default()
    };
    let (world, id) = appearance_loaded(&with_list);
    assert_eq!(world.creature(id).unwrap().slot_looks.heraldry[0], Some(1));
}

/// The quick bars come back as the stats' load puts them (0x0062C3D0, #196): each list its bar, each slot at its
/// number, the bar shown and the lock; an item slot whose item is not held is kept with its copies and no item,
/// greyed with 244342 (DAOLib dev/GUI.md, "The quickbar: ... a slot's item"), and written back with them; a
/// creature saved without the party's data has none.
#[test]
fn the_quick_bars_come_back_by_bar_and_number() {
    let mut world = World::default();
    let hero = world.add_as(
        Some(7),
        ObjectType::Creature,
        "player",
        "player",
        OBJECT_INVALID,
        paragon_core::math::Vec3::ZERO,
    );
    let slot = |bar, number, ability, tag: &str| paragon_formats::save::Quickslot {
        ability,
        item_tag: tag.into(),
        template: String::new(),
        number: Some(number),
        bar,
    };
    let saved = SavedCreature {
        has_quickbar: true,
        current_quickbar: Some(1),
        quickbar_locked: Some(true),
        quickslots: vec![
            slot(0, 4, 11, ""),
            slot(0, 4, 12, ""),
            slot(1, 9, 100071, ""),
            slot(0, 6, 200203, "gen_im_missing"),
            slot(1, 7, 200203, "gen_im_missing"),
        ],
        ..Default::default()
    };
    restore_quickbars(&mut world, hero, &saved);
    let bar = &world.interface().quickbars[&hero];
    assert_eq!(bar.current, 1);
    assert!(bar.locked);
    let of = |k| bar.slots.get(&k).map(|s| (s.ability, s.item(&world, hero)));
    assert_eq!(of((0, 4)), Some((11, OBJECT_INVALID)), "the first of a key is kept");
    assert_eq!(of((1, 9)).map(|s| s.0), Some(100071));
    assert_eq!(of((0, 6)), Some((200203, OBJECT_INVALID)), "an item not held: kept");
    assert_eq!(bar.slots[&(0, 6)].tag, "gen_im_missing", "with its copies");
    assert!(!bar.slots[&(0, 4)].is_item(), "an ability's slot has no copies");
    assert!(
        !bar.slots.contains_key(&(0, 0)),
        "slots keep their numbers, not their order"
    );
    // Greyed on the current bar (1): the has-item test, first of CanUseAbility's, whatever the tables.
    let usable = {
        let mut f = functions(&mut world);
        f.game.tables = &ItemAbility;
        paragon_core::gui::quickbar::quickslot_usable(&mut f.game, hero, 7)
    };
    assert_eq!(usable, Err(Some(paragon_core::game::abilities::gate::REASON_NO_ITEM)));
    // Written back with its copies (the writer 0x0062B1E0), the slot number always.
    let written = crate::save::capture::object_records::quickslots_of(&world, hero);
    let gone = written.iter().find(|q| (q.bar, q.number) == (0, Some(6))).unwrap();
    assert_eq!((gone.ability, gone.item_tag.as_str()), (200203, "gen_im_missing"));
    let other = world.add_as(
        Some(8),
        ObjectType::Creature,
        "c",
        "c",
        OBJECT_INVALID,
        paragon_core::math::Vec3::ZERO,
    );
    restore_quickbars(&mut world, other, &SavedCreature::default());
    assert!(!world.interface().quickbars.contains_key(&other));
}

/// #303: a dual-wielding hero restored from a save takes Dual-Weapon Finesse's attack and defense +5 back from its
/// restored weapons, as the equipment loader's on-equip does in the game (`restore_passives`). Over the player's
/// `PARAGON_LOAD_TEST=<character>/<slot>` with `PARAGON_ADDINS` (Lyna/Slot_10: the game's own reading after the
/// load, attack 90.5 and defense 89, in `PARAGON_LOAD_TEST_EXPECT="90.5,89"`).
#[test]
#[ignore = "reads the install and the player's save"]
fn a_saved_dual_wielder_has_its_conditional_passives() {
    let Ok(name) = std::env::var("PARAGON_LOAD_TEST") else {
        return;
    };
    let path = paragon_assets::save::find_save(&name).expect("no such save");
    let save = crate::savegame::open(&path).expect("save");
    let game = paragon_assets::game_install();
    // The add-ins' plain copies (PARAGON_ADDINS) and the player's AddIns.xml, as main.rs builds the index: the
    // hero's weapons are an add-in's.
    let copies = std::env::var_os("PARAGON_ADDINS").map(std::path::PathBuf::from);
    let documents = paragon_assets::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
    let cache = std::env::temp_dir().join("paragon-index");
    let install =
        paragon_assets::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), copies.as_deref())
            .expect("index");
    let mut world = World::default();
    let hero_rec = save.hero.as_ref().expect("hero");
    let hero = world.add_as(
        hero_rec.id,
        ObjectType::Creature,
        "player",
        hero_rec.template.as_deref().unwrap_or(""),
        OBJECT_INVALID,
        paragon_core::math::Vec3::from_array(hero_rec.position.unwrap_or([0.0; 3])),
    );
    crate::save::test_support::with_install_data(&mut world, &install, |f| {
        apply_creature(f, hero, hero_rec);
    });
    let (attack, defense) = (
        world.property(hero, 9, paragon_core::world::properties::PropertyValue::Total),
        world.property(hero, 10, paragon_core::world::properties::PropertyValue::Total),
    );
    println!(
        "attack {attack} defense {defense}, condition {:?}",
        world.abilities(hero).unwrap().weapon_style()
    );
    if let Ok(expect) = std::env::var("PARAGON_LOAD_TEST_EXPECT") {
        let v: Vec<f32> = expect.split(',').filter_map(|t| t.parse().ok()).collect();
        assert_eq!((attack, defense), (v[0], v[1]));
    }
}

/// Legacy Paragon saves wrote `0` instead of `NO_OBJECT` (`0xFFFF_FFFF`) into unlinked `BODYBAG_ID` (16600),
/// `LOOTABLE_OBJECT` (16602), and `AOE_CREATOR` (16608) slots. Loading such a `.das` heals all three to unlinked
/// (`None` / `OBJECT_INVALID`), including placeables loaded directly from their raw GFF4 struct, and killing the
/// healed creature spawns its body bag normally.
#[test]
fn legacy_zero_object_links_heal_on_load_and_allow_body_bag_spawning() {
    use paragon_core::scripting::commands::names::SPAWN_BODY_BAG;
    use paragon_core::scripting::machine::{Host, Machine};
    use paragon_core::scripting::value::Value;
    use paragon_core::world::properties::PropertyValue;
    use paragon_formats::save as fmt;

    // Build a legacy .das with explicit 0 values in BODYBAG_ID, LOOTABLE_OBJECT, and AOE_CREATOR.
    let legacy = fmt::Save {
        hero: Some(fmt::creature::SavedCreature {
            id: Some(100),
            template: Some("player".to_owned()),
            tag: Some("player".to_owned()),
            body_bag_id: Some(0),
            ..Default::default()
        }),
        areas: vec![fmt::area::SavedArea {
            tag: "test_area".to_owned(),
            id: 200,
            creatures: vec![fmt::creature::SavedCreature {
                id: Some(201),
                template: Some("enemy".to_owned()),
                tag: Some("enemy".to_owned()),
                active: Some(true),
                body_bag_id: Some(0),
                ..Default::default()
            }],
            placeables: vec![fmt::placeable::SavedPlaceable {
                id: Some(202),
                template: Some("plc_chest".to_owned()),
                tag: Some("chest".to_owned()),
                active: Some(true),
                lootable_object: Some(0),
                ..Default::default()
            }],
            aoe_objects: vec![fmt::area::SavedAoe {
                id: Some(203),
                tag: Some("aoe_fire".to_owned()),
                creator: Some(0),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let bytes = fmt::write::write_save(&legacy);

    // Confirm the raw GFF4 bytes really contain 0 in all three fields (simulating legacy Paragon saves on disk).
    let raw = fmt::Save::parse(&bytes).expect("raw parse");
    assert_eq!(raw.hero.as_ref().unwrap().body_bag_id, Some(0));
    assert_eq!(raw.areas[0].creatures[0].body_bag_id, Some(0));
    assert_eq!(raw.areas[0].placeables[0].lootable_object, Some(0));
    assert_eq!(raw.areas[0].aoe_objects[0].creator, Some(0));

    // Parsing through savegame keeps raw 0 in fields; restore and write_original heal 0 -> None / OBJECT_INVALID / NO_OBJECT.
    let (parsed, _, raw_file) =
        crate::savegame::parse_with_file(std::sync::Arc::from(bytes.as_slice())).expect("savegame parse");
    let area_rec = parsed.area("test_area").expect("area");
    assert_ne!(
        area_rec.placeables[0].source.offset, 0,
        "placeable keeps raw GFF4 struct offset"
    );

    // Restoring into the world leaves all links unlinked, even through raw GFF4 placeable loading.
    let mut world = World::default();
    let module = world.module();
    let area = world.add_as(
        Some(200),
        ObjectType::Area,
        "test_area",
        "test_area",
        module,
        paragon_core::math::Vec3::ZERO,
    );
    let enemy = world.add_as(
        Some(201),
        ObjectType::Creature,
        "enemy",
        "enemy",
        area,
        paragon_core::math::Vec3::new(2.0, 3.0, 0.0),
    );
    let chest = world.add_as(
        Some(202),
        ObjectType::Placeable,
        "chest",
        "plc_chest",
        area,
        paragon_core::math::Vec3::ZERO,
    );
    // Pre-populate lootable_object to prove raw GFF4 0 overwrites/heals it to None rather than storing Some(0).
    world.placeable_mut(chest).unwrap().container.lootable_object = Some(999);
    {
        let mut f = functions(&mut world);
        apply_creature(&mut f, enemy, &area_rec.creatures[0]);
        apply_placeable(&mut f, chest, &area_rec.placeables[0], Some(&raw_file));
        crate::save::savegame::area_overlay::restore_aoe(&mut f, area, &area_rec.aoe_objects[0]);
    }
    assert_eq!(world.creature(enemy).unwrap().corpse.body_bag, None);
    assert_eq!(world.placeable(chest).unwrap().container.lootable_object, None);
    assert_eq!(world.aoe(203).unwrap().creator, OBJECT_INVALID);

    // Give the enemy loot, kill it (health = 0), and spawn its body bag — must succeed instead of bailing on id 0.
    world.holdings_mut(enemy).unwrap().purse.money = 50;
    world.store_property(enemy, 7, PropertyValue::Base, 50.0);
    world.store_property(enemy, 7, PropertyValue::Current, 0.0);
    assert!(world.creature_dead(enemy));
    let mut machine = Machine::default();
    machine.caller = enemy;
    machine.push(Value::Int(0));
    machine.push(Value::Object(enemy));
    {
        let mut f = functions(&mut world);
        f.game.tables = &BodyBagTemplate;
        f.call(&mut machine, SPAWN_BODY_BAG, 2).expect("SpawnBodyBag succeeds");
    }
    let bag = world
        .creature(enemy)
        .unwrap()
        .corpse
        .body_bag
        .expect("body bag spawned");
    assert_ne!(bag, 0);
    assert_ne!(bag, OBJECT_INVALID);
    assert_eq!(world.placeable(bag).unwrap().container.lootable_object, Some(enemy));

    // Re-saving over the legacy bytes heals the file on disk from 0 to NO_OBJECT.
    let healed = parsed.write_original(&bytes).expect("healed write");
    let raw_healed = fmt::Save::parse(&healed.bytes).expect("raw healed parse");
    assert_eq!(raw_healed.hero.as_ref().unwrap().body_bag_id, Some(fmt::NO_OBJECT));
    assert_eq!(raw_healed.areas[0].creatures[0].body_bag_id, Some(fmt::NO_OBJECT));
    assert_eq!(raw_healed.areas[0].placeables[0].lootable_object, Some(fmt::NO_OBJECT));
    assert_eq!(raw_healed.areas[0].aoe_objects[0].creator, Some(fmt::NO_OBJECT));
}

#[path = "round_trip_tests.rs"]
mod round_trip_tests;

#[test]
fn audit_save_sparse_appearance_keeps_gore_and_decapitation() {
    // CAppearance::LoadFromStruct 0x0074A890 tests HasField separately for each value.
    let (world, id) = creature_loaded_over(
        |world, id| {
            world.set_gore(id, 0.75);
            world.creature_mut(id).unwrap().decapitated = true;
        },
        SavedCreature {
            appearance: SavedAppearance {
                kind: Some(3),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    assert_eq!(
        (
            world.model_state(id).unwrap().gore,
            world.creature(id).unwrap().decapitated
        ),
        (0.75, true)
    );
}

#[test]
fn audit_save_missing_creature_fields_keep_template_values() {
    // CCCreature::LoadFromStruct 0x006BE980 reads race, items scaled, interactive and roam radius
    // only if present. CCObject::LoadFromStruct 0x00698ED0 similarly guards Plot.
    let (world, id) = creature_loaded_over(
        |world, id| {
            let c = world.creature_mut(id).unwrap();
            c.identity.race = 3;
            c.items_scaled = true;
            c.roam_radius = 4.0;
            let standing = world.standing_mut(id).unwrap();
            standing.interaction.interactive = true;
            standing.protection.plot = true;
        },
        SavedCreature::default(),
    );
    let c = world.creature(id).unwrap();
    let standing = world.standing(id).unwrap();
    assert_eq!(
        (
            c.identity.race,
            c.items_scaled,
            c.roam_radius,
            standing.interaction.interactive,
            standing.protection.plot
        ),
        (3, true, 4.0, true, true)
    );
}

#[test]
fn audit_save_follower_state_precedes_nonparty_registration() {
    // CCCreature::LoadFromStruct 0x006BE980 sets a nonzero saved follower state itself
    // before trying AddNonPartyFollower. An area creature need not already be in the pool.
    let (mut world, area) = crate::save::test_support::party_area();
    let id = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    let saved = SavedCreature {
        follower_state: Some(membership::ACTIVE),
        non_party: Some(true),
        ..Default::default()
    };
    apply_creature(&mut functions(&mut world), id, &saved);
    assert_eq!(
        (
            membership::follower_state(&world, id),
            membership::is_non_party_follower(&world, id)
        ),
        (membership::ACTIVE, false)
    );
}

/// When a trap trigger is loaded, its saved detection and disarm difficulties shall not replace the ones it has.
/// [`CCTriggerTrap::LoadFromStruct` 0x0079A9B0 reads only the base trigger's struct (0x0079A7E0)]
#[test]
fn a_trap_load_leaves_its_difficulties() {
    use paragon_core::world::objects::trigger::TriggerClass;
    let (mut world, _, area) = creature_in_area();
    let id = world.add(ObjectType::Trigger, "t", "t", area, paragon_core::math::Vec3::ZERO);
    let mut class = TriggerClass::made(2);
    let TriggerClass::Trap(trap) = &mut class else {
        unreachable!()
    };
    trap.checks.detection = 12;
    trap.checks.disarm = 18;
    world.trigger_mut(id).unwrap().class = class;
    let record = paragon_formats::save::SavedTrigger {
        trigger_type: Some(2),
        detect_check: Some(30),
        disarm_check: Some(45),
        ..Default::default()
    };
    apply_saved(
        &mut functions(&mut world),
        id,
        &SavedObject::Trigger(Box::new(record)),
        None,
    );
    let TriggerClass::Trap(trap) = &world.trigger(id).unwrap().class else {
        unreachable!()
    };
    assert_eq!((trap.checks.detection, trap.checks.disarm), (12, 18));
}

#[test]
fn audit_save_item_adapter_distinguishes_absent_material_and_zero_cost() {
    // CCItem::LoadFromStruct 0x00758340 guards material and base cost by presence, not value.
    let saved = item_of(&SavedItem {
        base_cost: Some(0),
        material: None,
        ..Default::default()
    });
    assert_eq!((saved.material, saved.base_cost), (None, Some(0)));
}
