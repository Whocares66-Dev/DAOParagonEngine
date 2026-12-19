use super::creature_of;
use super::item_tests::plain_item;
use crate::save::savegame;
use crate::save::test_support::party_area;
use paragon_core::game::party::membership;
use paragon_core::game::party::selection;
use paragon_core::math::Vec3;
use paragon_core::scripting::delivery::functions;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{SavedAppearance, SavedCreature};

/// CCObject::SaveToStruct (0x00697EE0) writes the loaded resource independently of the pool name.
#[test]
fn a_restored_creature_keeps_its_template_when_saved_again() {
    let (mut world, area) = party_area();
    let id = world.add(ObjectType::Creature, "wolf", "wolf", area, Vec3::ZERO);
    let saved = SavedCreature {
        template: Some("wolf.utc".into()),
        pool_name: Some("other.utc".into()),
        ..Default::default()
    };
    savegame::saved_objects::apply_creature(&mut functions(&mut world), id, &saved);
    let again = creature_of(&world, id, false, &|_, _| None).expect("captured");
    assert_eq!(again.template, saved.template);
    assert_eq!(again.pool_name, saved.pool_name);
}

/// A follower's locked flag, sub-state and follow flag come back from its record, after the follower state's
/// restore has cleared them.
#[test]
fn a_followers_locked_substate_and_follow_flags_come_back() {
    let (mut world, area) = party_area();
    let id = world.add(ObjectType::Creature, "sten", "sten", area, Vec3::new(1.0, 2.0, 0.0));
    membership::set_follower_state(&mut world, id, 1);
    let saved = SavedCreature {
        follower_state: Some(1),
        follower_locked: Some(true),
        follower_substate: Some(3),
        follower_follow: Some(false),
        ..Default::default()
    };
    {
        let mut f = functions(&mut world);
        savegame::saved_objects::apply_creature(&mut f, id, &saved);
    }
    let again = creature_of(&world, id, false, &|_, _| None).expect("captured");
    assert_eq!(again.follower_locked, Some(true));
    assert_eq!(again.follower_follow, Some(false));
    assert_eq!(again.follower_substate, Some(3));
}

/// A creature alone in an empty world, changed by `set`, as `creature_of` saves its appearance.
fn saved_appearance(set: impl FnOnce(&mut World, u32)) -> SavedAppearance {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
    set(&mut world, c);
    creature_of(&world, c, false, &|_, _| None)
        .expect("creature")
        .appearance
}

/// `CAppearance::SaveToStruct` (0x00748E90) writes each field of a creature's appearance, one row a field and a
/// state of it (the struct's field, the write's address, the appearance's offset).
#[test]
fn appearance_save_to_struct_0x00748e90_writes_each_field() {
    type Row = (&'static str, fn(&mut World, u32), fn(&SavedAppearance) -> bool);
    let rows: [Row; 14] = [
        (
            "the appearance type (0x3FC1) is the appearance's row (+0x58, 0x00748EAC)",
            |w, c| w.model_state_mut(c).unwrap().appearance = 27,
            |s| s.kind == Some(27),
        ),
        (
            "the original type (0x3FC7) is the appearance's original row (+0x5A, 0x00748ED5): the one kept when the type was changed",
            |w, c| {
                w.model_state_mut(c).unwrap().appearance = 40;
                w.creature_mut(c).unwrap().original_appearance = Some(27);
            },
            |s| (s.kind, s.original) == (Some(40), Some(27)),
        ),
        (
            "the original type (0x3FC7): else the row itself",
            |w, c| w.model_state_mut(c).unwrap().appearance = 27,
            |s| s.original == Some(27),
        ),
        (
            "the gender (0x3FC2) is the appearance's byte (+0x50, 0x00748EFE)",
            |w, c| w.creature_mut(c).unwrap().identity.gender = 2,
            |s| s.gender == Some(2),
        ),
        (
            "the gore (0x3FC4) is `GetCreatureGoreLevel`'s answer (0x00748F28): the creature's gore",
            |w, c| {
                w.interface_mut().show_gore = true;
                w.set_gore(c, 0.5);
            },
            |s| s.gore == Some(0.5),
        ),
        (
            "the gore (0x3FC4): 0 with the client's gore option off",
            |w, c| {
                w.interface_mut().show_gore = false;
                w.set_gore(c, 0.5);
            },
            |s| s.gore == Some(0.0),
        ),
        (
            "the decapitated byte (0x3FC5) is the appearance's (+0x5D, 0x00748F52): set",
            |w, c| w.creature_mut(c).unwrap().decapitated = true,
            |s| s.decapitated == Some(true),
        ),
        (
            "the decapitated byte (0x3FC5): unset",
            |_, _| (),
            |s| s.decapitated == Some(false),
        ),
        (
            "the heraldry list (0x3FC6) is resized to 7 (0x00748F99) and element `i` is slot `i`'s `GetSlotHeraldry` byte (0x00748FA6 to 0x00748FD2), a slot nothing wrote holding 0xFF",
            |w, c| {
                let looks = &mut w.creature_mut(c).unwrap().slot_looks;
                looks.set_slot_heraldry(0, 9);
                looks.set_slot_heraldry(6, 4);
            },
            |s| s.heraldry.as_deref() == Some(&[9, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 4][..]),
        ),
        (
            "the head-morph name (0x3FC8) is the appearance's (+0x1C8, 0x00749003) where it is not exactly \"Head_Morph\": an empty one",
            |w, c| w.creature_mut(c).unwrap().morph_name = String::new(),
            |s| s.morph_name.as_deref().unwrap_or("").is_empty(),
        ),
        (
            "the head-morph name (0x3FC8): a template's",
            |w, c| w.creature_mut(c).unwrap().morph_name = "dm_camp_bodahn".into(),
            |s| s.morph_name.as_deref() == Some("dm_camp_bodahn"),
        ),
        (
            "the head-morph name (0x3FC8): one that only begins with it",
            |w, c| w.creature_mut(c).unwrap().morph_name = "Head_Morph3".into(),
            |s| s.morph_name.as_deref() == Some("Head_Morph3"),
        ),
        (
            "the head-morph name (0x3FC8): one in another case",
            |w, c| w.creature_mut(c).unwrap().morph_name = "head_morph".into(),
            |s| s.morph_name.as_deref() == Some("head_morph"),
        ),
        (
            "a head-morph name of exactly \"Head_Morph\" is not written (0x00748FF2 to 0x00748FF9), so the field is the empty one the save was made with",
            |w, c| {
                w.creature_mut(c).unwrap().morph_name = "Head_Morph".to_owned();
            },
            |s| s.morph_name.as_deref().unwrap_or("").is_empty(),
        ),
    ];
    for (case, set, check) in rows {
        assert!(check(&saved_appearance(set)), "{case}");
    }
}

/// A world with the party in an area and one creature of it outside the party, which `set` changes; the creature's
/// record as `CCCreature::SaveToStruct` (0x006B2470) writes it.
fn written(set: impl FnOnce(&mut World, u32)) -> SavedCreature {
    let (mut world, area) = party_area();
    let c = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    set(&mut world, c);
    creature_of(&world, c, false, &|_, _| None).expect("creature")
}

/// Party capture uses creature_of in filter_map to skip missing members (CCParty::WriteToSave 0x006343A0).
#[test]
fn a_missing_party_member_produces_no_creature_record() {
    let world = World::default();
    assert!(creature_of(&world, 0x7FFF_0000, false, &|_, _| None).is_none());
}

/// 0x006B24A8: the object's own part (`CCObject::SaveToStruct` 0x00697EE0) is in the record: its id, tag and place.
#[test]
fn save_to_struct_0x006b2470_writes_the_objects_own_fields() {
    let mut id = 0;
    let saved = written(|w, c| {
        id = c;
        w.place_mut(c).unwrap().position = paragon_core::math::Vec3::new(1.0, 2.0, 3.0);
    });
    assert_eq!(
        (saved.id, saved.tag.as_deref(), saved.position),
        (Some(id), Some("c"), Some([1.0, 2.0, 3.0]))
    );
}

/// `CCCreature::SaveToStruct` (0x006B2470) writes each of a creature's own fields as it stands, one row a field and
/// a state of it (the write's address, the creature's offset).
#[test]
fn save_to_struct_0x006b2470_writes_each_field_as_it_stands() {
    type Row = (&'static str, fn(&mut World, u32), fn(&SavedCreature) -> bool);
    let rows: [Row; 18] = [
        (
            "0x006B24CB: the importance (+0xCF8) as it stands",
            |w, c| w.creature_mut(c).unwrap().profile.importance = 1,
            |s| s.importance == Some(1),
        ),
        (
            "0x006B24CB: an importance of 0 as 0",
            |_, _| (),
            |s| s.importance == Some(0),
        ),
        (
            "0x006B25CF: the non-party byte is `IsNonPartyFollower`'s answer: no",
            |_, _| (),
            |s| s.non_party == Some(false),
        ),
        (
            "0x006B25CF: the non-party byte is `IsNonPartyFollower`'s answer: yes",
            |w, c| assert!(membership::add_non_party_follower(&mut functions(w).game, c)),
            |s| s.non_party == Some(true),
        ),
        (
            "0x006B268C to 0x006B26BB: with no follower entry the sub-state is 0, locked 0 and follow 1",
            |_, _| (),
            |s| (s.follower_substate, s.follower_locked, s.follower_follow) == (Some(0), Some(false), Some(true)),
        ),
        (
            "0x006B275A, 0x006B276D: the group (+0x3C0) and team (+0x3C4) as they stand",
            |w, c| {
                let s = w.standing_mut(c).unwrap();
                (s.allegiance.group, s.allegiance.team) = (5, 9);
            },
            |s| (s.group, s.team) == (Some(5), Some(9)),
        ),
        (
            "0x006B2F23: NoPermDeath (+0xBD8) is the creature's own byte: unset",
            |_, _| (),
            |s| s.no_perm_death == Some(false),
        ),
        (
            "0x006B2F23: NoPermDeath (+0xBD8) is the creature's own byte: set",
            |w, c| w.creature_mut(c).unwrap().profile.no_permanent_death = true,
            |s| s.no_perm_death == Some(true),
        ),
        (
            "0x006B28BC: the controllable byte (+0x7F9): a creature never set is controllable",
            |_, _| (),
            |s| s.controllable == Some(true),
        ),
        (
            "0x006B28BC: the controllable byte (+0x7F9) as `ForScript_SetControllable` left it",
            |w, c| selection::for_script_set_controllable(w, c, false),
            |s| s.controllable == Some(false),
        ),
        (
            "0x006B2926 to 0x006B29CA: one element per class of the list, in its order, with its class and rank",
            |w, c| {
                paragon_core::world::creature::setters::set_class_rank(w, c, 4, 2);
                paragon_core::world::creature::setters::set_class_rank(w, c, 1, 7);
            },
            |s| s.class_ranks.as_deref() == Some(&[(4, 2), (1, 7)][..]),
        ),
        (
            "0x006B2A20, 0x006B2F46: the corpse's bag (+0x790) and its time since death (+0xC88)",
            |w, c| {
                let creature = w.creature_mut(c).unwrap();
                creature.corpse.body_bag = Some(42_u32);
                creature.decay.dead_ms = 1500.0;
            },
            |s| (s.body_bag_id, s.time_since_death) == (Some(42), Some(1500)),
        ),
        (
            "0x006B2E3C, 0x006B2E5F: the roam radius and centre",
            |w, c| {
                let o = w.creature_mut(c).unwrap();
                o.roam_radius = 6.0;
                o.roam = Some(paragon_core::game::commands::Location {
                    area: 0,
                    position: paragon_core::math::Vec3::new(4.0, 5.0, 0.0),
                    facing: 0.0,
                    orientation: None,
                });
            },
            |s| (s.roam_radius, s.roam_center) == (Some(6.0), Some([4.0, 5.0, 0.0])),
        ),
        (
            "the heartbeat's interval (+0xC98) as InitHeartbeat set it",
            |w, c| w.creature_mut(c).unwrap().heartbeat = Some(1.0),
            |s| s.heartbeat_interval == Some(1.0),
        ),
        (
            "the heartbeat's interval of a creature with none: the constructor's 0",
            |_, _| (),
            |s| s.heartbeat_interval == Some(0.0),
        ),
        (
            "0x006B2EB7, 0x006B2EF8: the pool reference's name and its available byte",
            |w, c| {
                w.ensure_pool_ref(c, "wolf.utc");
                w.set_pool_available(c, false);
            },
            |s| (s.pool_name.as_deref(), s.pool_available) == (Some("wolf.utc"), Some(false)),
        ),
        (
            "0x006B2ADC: the player sound set (+0x96C)",
            |w, c| paragon_core::world::creature::set_sound_set::set_sound_set(w, c, "ss_test", false),
            |s| s.sound_set.as_deref() == Some("ss_test"),
        ),
        (
            "0x006B285A, 0x006B283F: stealth (+0xB94) and ItemsScaled (+0xCC4)",
            |w, c| {
                let creature = w.creature_mut(c).unwrap();
                creature.concealment.stealth_mode = 1;
                creature.items_scaled = true;
            },
            |s| (s.stealth, s.items_scaled) == (Some(1), Some(true)),
        ),
    ];
    for (case, set, check) in rows {
        assert!(check(&written(set)), "{case}");
    }
}

/// `CCCreature::SaveToStruct` (0x006B2470) writes state zero outside the pool (0x006B25AE)
/// and saves the creature's own backpack only for that state (0x006B29F6).
#[test]
fn only_creatures_outside_the_pool_save_their_own_backpack() {
    for state in [0, 1, 2] {
        let (mut world, area) = party_area();
        let id = world.add(ObjectType::Creature, "sten", "sten", area, Vec3::ZERO);
        if state != 0 {
            membership::set_follower_state(&mut world, id, state);
        }
        let item = plain_item(&mut world);
        world.holdings_mut(id).unwrap().inventory = vec![item];
        let saved = creature_of(&world, id, false, &|_, _| None).expect("sten");
        assert_eq!(saved.follower_state, Some(state));
        let items: Vec<_> = saved.backpack.unwrap_or_default().iter().map(|i| i.id).collect();
        if state == 0 {
            assert_eq!(items, [Some(item)]);
        } else {
            assert!(items.is_empty(), "follower state {state}");
        }
    }
}

#[test]
fn audit_save_default_voice_survives_a_temporary_sound_set() {
    // CCCreature::SaveToStruct 0x006B2470 and LoadFromStruct 0x006BE980 transfer
    // SavegameDefaultSoundSet (16952) separately from SavegamePlayerSoundSet (16951).
    use paragon_core::world::creature::set_sound_set::set_sound_set;
    let (mut world, _) = party_area();
    let hero = world.hero();
    set_sound_set(&mut world, hero, "chosen", true);
    set_sound_set(&mut world, hero, "temporary", false);
    let record = creature_of(&world, hero, true, &|_, _| None).unwrap();
    let (mut loaded, _) = party_area();
    let id = loaded.hero();
    set_sound_set(&mut loaded, id, "template", true);
    savegame::saved_objects::apply_creature(&mut functions(&mut loaded), id, &record);
    let voice = &loaded.creature(id).unwrap().voice;
    assert_eq!(
        (voice.sound_set.as_str(), voice.default_sound_set.as_str()),
        ("temporary", "chosen")
    );
}

#[test]
fn audit_save_unchanged_template_script_is_not_an_override() {
    // CCObject::ReadFields 0x0069AAD0 clears eventScriptSet for the UTC script.
    // CCObject::SaveToStruct 0x00697EE0 emits the script only with that flag.
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let data = crate::install_data::InstallData::new(&install, None);
    let (mut world, _) = party_area();
    let hero = world.hero();
    assert!(crate::save::campaign::hero_template_script(
        &mut world,
        &install,
        hero,
        "default_player",
        &data
    ));
    let record = creature_of(&world, hero, true, &|_, _| None).unwrap();
    assert!(
        record.event_script.as_deref().unwrap_or_default().is_empty(),
        "{:?}",
        record.event_script
    );
}

#[test]
fn simple_stats_omit_modifier_so_new_game_saves_emit_smpl() {
    use paragon_core::world::properties::{PropertyValue, read_property_tables};

    /// The table's rows: ids 0 to 11, the last the simple property stored. A property's id is its row's index in
    /// properties.gda (`CreatureProperties::LoadDefinitions` 0x007964F0 makes one per row index, in the table's
    /// order), so the table has a row for each id up to the last stored, each row's id its index as the game's are.
    const ROWS: i32 = 12;
    struct PropTables;
    impl paragon_core::world::game::Data for PropTables {
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == paragon_core::tables::TABLE_PROPERTIES).then_some(ROWS)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == paragon_core::tables::TABLE_PROPERTIES && (0..ROWS).contains(&index)).then_some(index)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == paragon_core::tables::TABLE_PROPERTIES && column.eq_ignore_ascii_case("Type")).then(
                || match row {
                    1 => "ATTRIBUTE".into(),
                    7 => "DEPLETABLE".into(),
                    _ => "SIMPLE".into(),
                },
            )
        }
    }

    let (mut world, _) = party_area();
    read_property_tables(&mut world, &PropTables);
    let hero = world.hero();
    world.store_property(hero, 1, PropertyValue::Base, 15.0);
    world.store_property(hero, 7, PropertyValue::Base, 100.0);
    world.store_property(hero, 11, PropertyValue::Base, 3.0);

    let record = creature_of(&world, hero, true, &|_, _| None).unwrap();
    let find = |id: i32| record.stats.iter().find(|s| s.property == id).expect("stat");
    assert_eq!(find(1).modifier, Some(0.0), "ATTRIBUTE writes Modifier");
    assert_eq!(find(7).modifier, Some(0.0), "DEPLETABLE writes Modifier");
    assert_eq!(
        find(11).modifier,
        None,
        "SIMPLE omits Modifier so SMPL template is chosen"
    );

    // Verify new-game .das serialization preserves SMPL (modifier: None) without a base save.
    let mut save = crate::save::test_support::hero_save();
    save.hero = Some(record);
    let reloaded = crate::save::test_support::through_das(&save);
    let hero_stats = &reloaded.hero.unwrap().stats;
    assert_eq!(
        hero_stats.iter().find(|s| s.property == 11).unwrap().modifier,
        None,
        "SIMPLE stat round-trips as SMPL"
    );
    assert_eq!(
        hero_stats.iter().find(|s| s.property == 1).unwrap().modifier,
        Some(0.0),
        "ATTRIBUTE stat round-trips as ATTR"
    );
}
