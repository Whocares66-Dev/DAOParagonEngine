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
    world.save_marks_mut().mark_loaded_from_save();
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

/// CCCreature::LoadFromStruct (0x006BE980) restores ItemsScaled (0x006BEDE5) and TimeSinceDeath
/// (0x006BF6D8), including a cleared flag over a previously scaled creature.
#[test]
fn saved_item_scaling_and_corpse_time_replace_the_previous_values() {
    let (mut world, id, _) = creature_in_area();
    for (scaled, elapsed) in [(true, 1500), (false, 0)] {
        let saved = SavedCreature {
            items_scaled: Some(scaled),
            time_since_death: Some(elapsed),
            ..Default::default()
        };
        apply_creature(&mut functions(&mut world), id, &saved);
        let creature = world.creature(id).unwrap();
        assert_eq!(
            (creature.items_scaled, creature.decay.dead_ms),
            (scaled, f64::from(elapsed))
        );
    }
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

struct DeathClip(i32);

impl paragon_core::world::game::Data for DeathClip {
    fn animation_step_length(&self, _: &World, _: u32, _: i32) -> i32 {
        self.0
    }
}

fn unfinished_death_save() -> SavedCreature {
    use paragon_core::game::carry_out::step_object_commands;
    use paragon_core::game::effects::death::{SPAWN_DEAD, spawn_dead};

    let (mut world, id, _) = creature_in_area();
    world
        .script_state_mut(id)
        .unwrap()
        .locals
        .ints
        .insert(SPAWN_DEAD.into(), 1);
    {
        let mut f = functions(&mut world);
        f.game.tables = &DeathClip(2000);
        assert!(spawn_dead(&mut f.game, id));
        // The first grant starts the clip. Only subsequent grants count against it.
        step_object_commands(&mut f.game, id, 1.0);
        step_object_commands(&mut f.game, id, 750.0);
    }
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
    let saved = unfinished_death_save();
    let step = &saved.current_subactions.as_ref().unwrap()[0];
    assert_eq!((step.length_ms, step.elapsed_ms), (2000, 750));
    let killer = saved.id.unwrap();
    let (mut loaded, corpse) = creature_loaded(saved);
    assert_eq!(loaded.health_of(corpse), 0);
    assert!(loaded.mod_core_events_mut().take_creature_died().is_empty());
    assert!(update_saved_death(&mut loaded, corpse, 1000.0).is_empty());
    let (_, _, steps) =
        crate::save::savecommand::commands_of(&loaded, corpse, &crate::save::savecommand::live_of(loaded.ecs()));
    let step = &steps.unwrap()[0];
    assert_eq!((step.length_ms, step.elapsed_ms), (2000, 1750));
    assert_eq!(
        update_saved_death(&mut loaded, corpse, 250.0),
        [paragon_core::modding::CreatureDiedRecord {
            creature: corpse,
            killer
        }]
    );
    assert!(update_saved_death(&mut loaded, corpse, 10_000.0).is_empty());
    assert!(paragon_core::game::effects::animation::executing_effect(
        &loaded, corpse
    ));
}

/// SubAction::Write (0x00743C70) keeps the actor's elapsed milliseconds. ExecuteEffect
/// (0x007AB40A) checks RemainingMs on that same step, even with no drawing.
#[test]
fn a_saved_death_step_counts_only_the_actors_granted_milliseconds() {
    use crate::save::savecommand::{commands_of, live_of};

    let mut saved = unfinished_death_save();
    let killer = saved.id.unwrap();
    let (mut loaded, corpse) = creature_loaded(saved.clone());
    // Advance the actor independently of the world clock.
    assert!(update_saved_death(&mut loaded, corpse, 250.0).is_empty());
    (saved.commands, saved.current_command, saved.current_subactions) =
        commands_of(&loaded, corpse, &live_of(loaded.ecs()));
    let step = &saved.current_subactions.as_ref().unwrap()[0];
    assert_eq!((step.length_ms, step.elapsed_ms), (2000, 1000));

    let (mut loaded, corpse) = creature_loaded(saved);
    let mut grant = |ms| update_saved_death(&mut loaded, corpse, ms);
    assert!(grant(999.0).is_empty());
    assert_eq!(
        grant(1.0),
        [paragon_core::modding::CreatureDiedRecord {
            creature: corpse,
            killer
        }]
    );
    assert!(grant(1000.0).is_empty());
}

#[test]
fn a_legacy_untimed_death_runs_at_the_first_eligible_update() {
    // Older Paragon saves synthesized the same step with no timing fields.
    let mut saved = unfinished_death_save();
    let step = &mut saved.current_subactions.as_mut().unwrap()[0];
    step.length_ms = 0;
    step.elapsed_ms = 0;
    let (mut loaded, corpse) = creature_loaded(saved);
    loaded.set_loaded_active(corpse, false);
    assert!(update_saved_death(&mut loaded, corpse, 100.0).is_empty());
    loaded.set_loaded_active(corpse, true);
    assert_eq!(update_saved_death(&mut loaded, corpse, 100.0).len(), 1);
}

#[test]
fn a_saved_death_with_a_queued_command_waits_for_it_to_start() {
    let mut saved = unfinished_death_save();
    saved.commands = saved.current_command.take().into_iter().collect();
    saved.current_subactions = None;
    // Before the first grant the victim can still have health. Loading a top
    // death effect clears it immediately without replacing the original killer.
    saved.stats[0].current = Some(10.0);
    saved.effects[0].creator = 77;
    let (mut loaded, corpse) = creature_loaded(saved);
    assert!(loaded.creature_dead(corpse));
    assert!(update_saved_death(&mut loaded, corpse, 10_000.0).is_empty());
    assert!(update_saved_death(&mut loaded, corpse, 499.0).is_empty());
    assert_eq!(
        update_saved_death(&mut loaded, corpse, 1.0),
        [paragon_core::modding::CreatureDiedRecord {
            creature: corpse,
            killer: 77
        }]
    );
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
        assert!(update_saved_death(&mut loaded, corpse, 10_000.0).is_empty());
        assert_eq!(loaded.creature(corpse).unwrap().corpse.body_bag, Some(77));
        let effect = loaded.effects(corpse).unwrap().valid().next().unwrap();
        assert_eq!(effect.engine.flags()[3], 1);
        assert!(paragon_core::game::effects::animation::executing_effect(
            &loaded, corpse
        ));
    }
}

fn update_saved_death(world: &mut World, id: u32, grant_ms: f32) -> Vec<paragon_core::modding::CreatureDiedRecord> {
    // A queued death starts a fresh 500 ms clip. A running death keeps its saved length.
    let mut f = functions(world);
    f.game.tables = &DeathClip(500);
    paragon_core::game::carry_out::step_object_commands(&mut f.game, id, grant_ms);
    world.mod_core_events_mut().take_creature_died()
}

/// CCCreature::LoadFromStruct (0x006BE980) restores the sub-state, lock and follow flag after the
/// follower state. The setters (0x00632880, 0x00632950, 0x00632A20) require a follower-map entry.
#[test]
fn only_pool_members_keep_saved_follower_settings() {
    for (in_pool, expected) in [(true, Some((4, true, false))), (false, None)] {
        let (world, id) = creature_loaded_over(
            |world, id| {
                if in_pool {
                    membership::set_follower_state(world, id, 2); // AVAILABLE
                }
            },
            SavedCreature {
                follower_substate: Some(4),
                follower_locked: Some(true),
                follower_follow: Some(false),
                ..Default::default()
            },
        );
        let settings = follower_info::record(&world, id).map(|r| (r.sub_state, r.locked, r.follows_leader));
        assert_eq!(settings, expected, "in pool: {in_pool}");
    }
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

/// CAppearance::LoadFromStruct (0x0074A890) keeps the saved form and, without a race table entry,
/// falls back to it for the original appearance unless a nonzero original was saved.
#[test]
fn the_saved_form_and_original_appearance_are_restored_separately() {
    for (original, expected) in [(Some(3), 3), (None, 9)] {
        let (world, id) = appearance_loaded(&SavedCreature {
            appearance: SavedAppearance {
                kind: Some(9),
                original,
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(world.model_state(id).unwrap().appearance, 9);
        assert_eq!(world.creature(id).unwrap().original_appearance, Some(expected));
    }
}

/// CAppearance::LoadFromStruct (0x0074A890) calls SetGender (0x00747B50) only with a field present.
/// An absent field leaves the template value alone, including the constructor's gender 0.
#[test]
fn saved_gender_is_validated_only_when_present() {
    for (before, gender, expected) in [
        (0, Some(1), 1),
        (0, Some(2), 2),
        (0, Some(3), 3),
        (0, Some(0), 1),
        (0, Some(4), 1),
        (0, None, 0),
        (2, None, 2),
    ] {
        let (mut world, id) = creature_alone();
        world.creature_mut(id).unwrap().identity.gender = before;
        let saved = SavedCreature {
            appearance: SavedAppearance {
                gender,
                ..Default::default()
            },
            ..Default::default()
        };
        apply_creature(&mut functions(&mut world), id, &saved);
        assert_eq!(world.creature(id).unwrap().identity.gender, expected, "{gender:?}");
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

/// CAppearance::LoadFromStruct (0x0074A890) passes a nonempty morph name to SetMorphName (0x00747BA0).
/// Empty and absent names leave the template morph in place.
#[test]
fn a_nonempty_saved_morph_replaces_the_template_without_its_extension() {
    for (written, kept) in [
        (Some("dm_saved"), "dm_saved"),
        (Some("dm_saved.mor"), "dm_saved"),
        (Some(""), "dm_template"),
        (None, "dm_template"),
    ] {
        let (mut world, id) = creature_alone();
        world.creature_mut(id).unwrap().morph_name = "dm_template".into();
        let saved = SavedCreature {
            appearance: SavedAppearance {
                morph_name: written.map(str::to_owned),
                ..Default::default()
            },
            ..Default::default()
        };
        apply_creature(&mut functions(&mut world), id, &saved);
        assert_eq!(world.creature(id).unwrap().morph_name, kept, "{written:?}");
    }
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
    assert_eq!(usable, Err(Some(244_342)));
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

/// #303. LoadFromStruct restores the saved modifiers before OnItemEquipped
/// (0x006C16E0) reapplies the passive for the active pair of weapons.
#[test]
fn a_saved_dual_wielder_has_its_conditional_passives() {
    use crate::save::test_support::{hero_save, through_das};
    use paragon_core::game::items::{ItemTemplate, SLOT_MAIN, SLOT_OFFHAND};
    use paragon_core::tables::{abi_base, bitm_base, passive_abilities};
    use paragon_core::world::properties::PropertyValue;
    use paragon_formats::save::Stat;

    const FINESSE: i32 = 11;
    const ATTACK: i32 = 9;
    const DEFENSE: i32 = 10;

    struct Tables;
    impl paragon_core::world::game::Data for Tables {
        fn item_template(&self, name: &str) -> Option<ItemTemplate> {
            (name == "sword").then(|| ItemTemplate {
                base_item: 1,
                stack: 1,
                ability: -1,
                ..Default::default()
            })
        }

        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (abi_base::ID, "AbilityType" | "Passive_ID", FINESSE) => Some(1),
                (bitm_base::ID, "Type", 1) => Some(2),
                (passive_abilities::ID, "Conditional", 1) => Some(8),
                (passive_abilities::ID, "Prop1", 1) => Some(ATTACK),
                (passive_abilities::ID, "Prop2", 1) => Some(DEFENSE),
                _ => None,
            }
        }

        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            matches!(
                (table, column, row),
                (passive_abilities::ID, "Modifier1" | "Modifier2", 1)
            )
            .then_some(5.0)
        }
    }

    let sword = |slot: i32, set: i32| SavedItem {
        template: Some("sword".into()),
        position: Some([slot as f32, set as f32, 0.0]),
        stack: Some(1),
        ..Default::default()
    };
    for (offhand_set, bonus) in [(1, 0.0), (0, 5.0)] {
        let mut save = hero_save();
        let hero = save.hero.as_mut().unwrap();
        hero.has_stats = true;
        hero.talents.push(FINESSE);
        hero.equipment_set = Some(0);
        hero.equipment = Some(vec![sword(SLOT_MAIN, 0), sword(SLOT_OFFHAND, offhand_set)]);
        let modifiers = [(ATTACK, 6.5), (DEFENSE, 4.0)];
        for (property, value) in modifiers {
            hero.stats.push(Stat {
                property,
                modifier: Some(value),
                ..Default::default()
            });
        }
        let record = through_das(&save).hero.unwrap();
        let mut world = World::default();
        let id = world.hero();
        let mut f = functions(&mut world);
        f.game.tables = &Tables;
        apply_creature(&mut f, id, &record);
        for (property, value) in modifiers {
            assert_eq!(
                world.property(id, property, PropertyValue::Modifier),
                value + bonus,
                "property {property}, off-hand set {offhand_set}"
            );
        }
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

    // Legacy links remain explicit zeroes on disk. Restore and write_original
    // each need to heal them, including the placeable loaded directly from its raw struct.
    let (parsed, raw_file) =
        crate::savegame::parse_with_file(std::sync::Arc::from(bytes.as_slice())).expect("savegame parse");
    let area_rec = parsed.area("test_area").expect("area");
    assert_eq!(parsed.hero.as_ref().unwrap().body_bag_id, Some(0));
    assert_eq!(area_rec.creatures[0].body_bag_id, Some(0));
    assert_eq!(area_rec.placeables[0].lootable_object, Some(0));
    assert_eq!(area_rec.aoe_objects[0].creator, Some(0));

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
        // Deliberately disagree with the typed fallback. Only reading the original
        // struct can now clear the chest's link.
        let mut placeable = area_rec.placeables[0].clone();
        placeable.lootable_object = Some(444);
        apply_placeable(&mut f, chest, &placeable, Some(&raw_file));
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

#[test]
fn area_list_swap_without_loaded_from_save_skips_commands_but_keeps_heartbeat() {
    use paragon_core::game::commands::WAIT;
    use paragon_formats::save::{SavedCommand, SavedSubaction, SavedTrigger};

    let wait_cmd = SavedCommand {
        kind: WAIT as u8,
        ..Default::default()
    };
    let step = SavedSubaction {
        kind: 5,
        length_ms: 1000,
        ..Default::default()
    };
    let saved_creature = SavedCreature {
        heartbeat_interval: Some(3.5),
        commands: vec![wait_cmd.clone()],
        current_command: Some(wait_cmd.clone()),
        current_subactions: Some(vec![step.clone()]),
        ..Default::default()
    };
    let saved_placeable = SavedPlaceable {
        active: Some(true),
        commands: vec![wait_cmd.clone()],
        current_command: Some(wait_cmd.clone()),
        current_subactions: Some(vec![step.clone()]),
        ..Default::default()
    };
    let saved_trigger = SavedTrigger {
        active: Some(true),
        commands: vec![wait_cmd.clone()],
        current_command: Some(wait_cmd),
        current_subactions: Some(vec![step]),
        ..Default::default()
    };

    for loaded_from_save in [false, true] {
        let (mut world, creature, area) = creature_in_area();
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, paragon_core::math::Vec3::ZERO);
        let trigger = world.add(ObjectType::Trigger, "t", "t", area, paragon_core::math::Vec3::ZERO);
        if loaded_from_save {
            world.save_marks_mut().mark_loaded_from_save();
        }
        {
            let mut f = functions(&mut world);
            apply_creature(&mut f, creature, &saved_creature);
            apply_placeable(&mut f, placeable, &saved_placeable, None);
            apply_saved(
                &mut f,
                trigger,
                &SavedObject::Trigger(Box::new(saved_trigger.clone())),
                None,
            );
        }
        assert_eq!(
            world.creature(creature).unwrap().heartbeat,
            Some(3.5),
            "heartbeat restores regardless of loaded_from_save"
        );
        for id in [creature, placeable, trigger] {
            let (queue, current, steps) = crate::save::savecommand::commands_of(&world, id, &|_, _| None);
            if loaded_from_save {
                assert_eq!(queue.len(), 1, "id {id} restores queued commands on save load");
                assert!(current.is_some(), "id {id} restores current command on save load");
                assert!(steps.is_some(), "id {id} restores sub-actions on save load");
            } else {
                assert!(queue.is_empty(), "id {id} skips queued commands on area-list swap");
                assert!(current.is_none(), "id {id} skips current command on area-list swap");
                assert!(steps.is_none(), "id {id} skips sub-actions on area-list swap");
            }
        }
    }
}

#[test]
fn absent_active_field_preserves_existing_active_state() {
    for initial in [true, false] {
        let (mut world, creature, area) = creature_in_area();
        let trigger = world.add(ObjectType::Trigger, "t", "t", area, paragon_core::math::Vec3::ZERO);
        let waypoint = world.add(ObjectType::Waypoint, "w", "w", area, paragon_core::math::Vec3::ZERO);
        for id in [creature, trigger, waypoint] {
            world.activity_mut(id).unwrap().active = initial;
        }
        {
            let mut f = functions(&mut world);
            apply_creature(&mut f, creature, &SavedCreature::default());
            apply_saved(&mut f, trigger, &SavedObject::Trigger(Box::default()), None);
            apply_saved(&mut f, waypoint, &SavedObject::Waypoint(SavedWaypoint::default()), None);
        }
        for id in [creature, trigger, waypoint] {
            assert_eq!(
                world.activity(id).unwrap().active,
                initial,
                "absent active keeps {initial} on id {id}"
            );
        }
    }
}

#[test]
fn roam_center_restores_even_when_roam_radius_is_zero_or_negative() {
    for radius in [0.0_f32, -2.0_f32, 5.0_f32] {
        let (mut world, id, area) = creature_in_area();
        let saved = SavedCreature {
            roam_radius: Some(radius),
            roam_center: Some([12.0, -4.5, 1.25]),
            ..Default::default()
        };
        apply_creature(&mut functions(&mut world), id, &saved);
        let cd = world.creature(id).unwrap();
        assert_eq!(cd.roam_radius, radius);
        let roam = cd.roam.expect("roam center restored");
        assert_eq!(roam.area, area);
        assert_eq!(roam.position, paragon_core::math::Vec3::new(12.0, -4.5, 1.25));
    }
}

#[test]
fn missing_stat_base_or_modifier_preserves_existing_values() {
    use paragon_core::world::properties::PropertyValue;
    use paragon_formats::save::Stat;

    let (world, id) = creature_loaded_over(
        |w, c| {
            w.store_property(c, 1, PropertyValue::Base, 14.0);
            w.store_property(c, 1, PropertyValue::Modifier, 3.0);
            w.store_property(c, 2, PropertyValue::Base, 12.0);
            w.store_property(c, 2, PropertyValue::Modifier, 5.0);
        },
        SavedCreature {
            has_stats: true,
            stats: vec![
                Stat {
                    property: 1,
                    base: Some(18.0),
                    modifier: None,
                    ..Default::default()
                },
                Stat {
                    property: 2,
                    base: None,
                    modifier: Some(9.0),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    );
    assert_eq!(world.property(id, 1, PropertyValue::Base), 18.0);
    assert_eq!(world.property(id, 1, PropertyValue::Modifier), 3.0);
    assert_eq!(world.property(id, 2, PropertyValue::Base), 12.0);
    assert_eq!(world.property(id, 2, PropertyValue::Modifier), 9.0);
}

#[test]
fn partial_saved_item_preserves_uti_template_defaults() {
    struct CustomItem;
    impl paragon_core::world::game::Data for CustomItem {
        fn item_template(&self, resref: &str) -> Option<paragon_core::game::items::ItemTemplate> {
            resref
                .eq_ignore_ascii_case("relic_amulet")
                .then(|| paragon_core::game::items::ItemTemplate {
                    tag: "relic_amulet".into(),
                    stack: 5,
                    cost: 750,
                    droppable: true,
                    stealable: true,
                    plot: true,
                    ability: 4200,
                    crafting_recipe: 77,
                    ..Default::default()
                })
        }
    }

    let (mut world, owner, _) = creature_in_area();
    let partial = SavedItem {
        id: Some(9001),
        template: Some("relic_amulet".into()),
        ..Default::default()
    };
    {
        let mut f = functions(&mut world);
        f.game.tables = &CustomItem;
        restore_item(
            &mut f.game,
            owner,
            &partial,
            paragon_core::game::items::saved::Holding::Pack,
        );
    }
    let item = world.item(9001).expect("restored item");
    assert_eq!(item.stack, 5);
    assert_eq!(item.value, 750);
    assert!(item.droppable);
    assert!(item.stealable);
    assert!(item.plot);
    assert_eq!(item.ability, 4200);
    assert_eq!(item.props.crafting_recipe, 77);
}
