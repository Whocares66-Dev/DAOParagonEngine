//! An area transition: a script's request (DoAreaTransition), the arrival's read (the loading the arrival's area asks
//! for, the waypoint it arrives at), the party placed about it, and the light loading's last steps.

use super::*;
use crate::gui::mode_effects::{LOAD_KIND_NO_ARRIVAL, LoadKind};

/// A row of DoAreaTransition: the areas the module has made and those an area list holds, the tag asked, and the
/// answer.
struct Requested {
    name: &'static str,
    made: &'static [&'static str],
    listed: &'static [&'static str],
    asked: &'static str,
    answer: i32,
}

/// When a script asks DoAreaTransition(area, waypoint), the module shall immediately answer 1 and request that load
/// where its area map or an area list holds the tag, else answer 0. [`CCModule::ForScript_DoAreaTransition` 0x00600A40:
/// the find at 0x00600A89 and compare 0x00600AA3, the lists' find 0x00600B2D and flag 0x00600B4D, `XOR AL, AL` at
/// 0x00600B66; the request 0x006C5640 at 0x00600B90, `SetGameMode(9, 1, ..)` at 0x00600BAC]
#[test]
fn do_area_transition_asks_for_an_area_the_module_or_a_list_holds() {
    #[rustfmt::skip]
    let rows = [
        Requested { name: "an area of the module", made: &["made"], listed: &[], asked: "made", answer: 1 },
        Requested { name: "an area of a list", made: &[], listed: &["one", "listed"], asked: "listed", answer: 1 },
        Requested { name: "a list's first", made: &[], listed: &["one", "listed"], asked: "one", answer: 1 },
        Requested { name: "an area nobody holds", made: &["made"], listed: &["listed"], asked: "nowhere", answer: 0 },
        Requested { name: "an empty tag nobody holds", made: &[], listed: &["listed"], asked: "", answer: 0 },
        Requested { name: "an empty tag a list holds", made: &[], listed: &[""], asked: "", answer: 1 },
        Requested { name: "the area the party is in: the load drops it later", made: &[], listed: &[], asked: "a", answer: 1 },
    ];
    for row in rows {
        let (mut w, _) = world();
        for &tag in row.made {
            area(&mut w, tag);
        }
        area_lists(&mut w, row.listed, "l");
        assert_eq!(
            do_area_transition(&mut w, row.asked, "wp_gate"),
            Value::Int(row.answer),
            "{}",
            row.name
        );
        let asked = (row.answer == 1).then(|| (row.asked.to_owned(), "wp_gate".to_owned()));
        assert_eq!(transition_asked(&w), asked, "{}", row.name);
    }
}

/// A row of the arrival's read: the area asked for, whether the module has a row for it, and the load's kind after.
struct Read {
    name: &'static str,
    target: &'static str,
    row: bool,
    kind: i32,
}

/// When the loading mode reads an arrival, the area transition shall immediately set the light loading (5) within the
/// list in memory, else the swap (4), and end the load for the party's area or no row.
/// [`GameModeLoading::ReadArrivalPoint` 0x006C7080: 0x006C71C3, 0x006C71DB, 0x006C7246, 0x006C7112, `PUSH 0x5`
/// 0x006C72AE, `PUSH 0x4` 0x006C732C; `UpdateAreaTransition` 0x006C7380, 0x006C73AE]
#[test]
fn the_arrival_sets_the_light_loading_within_the_list_and_the_swap_otherwise() {
    let light = LoadKind::LightLoading as i32;
    let swap = LoadKind::AreaListSwap as i32;
    #[rustfmt::skip]
    let rows = [
        Read { name: "another area of the list in memory", target: "b", row: true, kind: light },
        Read { name: "the same, its tag in another case", target: "B", row: true, kind: light },
        Read { name: "an area of another list", target: "d", row: true, kind: swap },
        Read { name: "the area the party is in, any case", target: "A", row: true, kind: LOAD_KIND_NO_ARRIVAL },
        Read { name: "an area with no row", target: "nowhere", row: false, kind: LOAD_KIND_NO_ARRIVAL },
    ];
    for row in rows {
        let (mut w, _) = in_list_l();
        let hero = w.hero();
        let a = area_named(&w, "a").expect("a is built");
        enter(&mut w, hero, a);
        assert_eq!(
            arrival_read(&mut w, row.target, row.row),
            (false, row.kind),
            "{}",
            row.name
        );
        let under_way = row.kind != LOAD_KIND_NO_ARRIVAL;
        assert_eq!(
            load_state(&w),
            (under_way, false, 0),
            "{}: under way or ended, no journey so its own screen (0x006C6092), no error",
            row.name
        );
        assert_eq!(
            LoadKind::ends_load(row.kind),
            row.kind == LOAD_KIND_NO_ARRIVAL,
            "{}",
            row.name
        );
    }
    let mut w = bare_world();
    area_lists(&mut w, &["b"], "l");
    assert_eq!(
        arrival_read(&mut w, "b", true),
        (false, swap),
        "no list in memory: the swap"
    );
}

/// When the arrival names a waypoint, the area transition shall immediately answer its place and turn, the tag found
/// without case among waypoints alone, and none for an empty tag or one no waypoint has.
/// [`GameModeLoading::ReadArrivalPoint` 0x006C7080: 0x006C7288, 0x006C7292..0x006C72A7, 0x006C7316;
/// `CCModule::GetWaypointIdByTag` 0x005FF890]
#[test]
fn the_arrival_waypoint_is_found_by_tag_among_the_waypoints() {
    let mut w = bare_world();
    let module = w.module();
    let at = Vec3::new(3.0, 4.0, 5.0);
    let turn = crate::math::Quat::from_rotation_z(1.0);
    let wp = object(&mut w, module, ObjectType::Waypoint, "wp_arrive", at);
    turned(&mut w, wp, turn);
    object(&mut w, module, ObjectType::Placeable, "wp_placeable", Vec3::ZERO);
    let rows = [
        ("the tag as given", "wp_arrive", Some((at, turn))),
        ("another case", "wp_Arrive", Some((at, turn))),
        ("a placeable's tag", "wp_placeable", None),
        ("a tag nothing has", "wp_c", None),
        ("an empty tag", "", None),
    ];
    for (name, tag, want) in rows {
        assert_eq!(arrival_waypoint(&w, tag), want, "{name}");
    }
}

/// A row of the party's placement: which creature is controlled, and where the hero and the ally end.
struct Placed {
    name: &'static str,
    ally_controlled: bool,
}

/// When the party is placed, the area transition shall immediately put the controlled creature at the arrival point and
/// each other active member at its slot, in the new area, facing the arrival's way. [`GameModeLoading::PlaceParty`
/// 0x006C73C0: 0x006C7476, 0x006C7588, 0x006C7599, 0x006C75BF; `GetFollowerSlot` 0x00631D90]
#[test]
fn the_controlled_creature_takes_the_arrival_point_and_each_other_member_its_slot() {
    #[rustfmt::skip]
    let rows = [
        Placed { name: "the hero controlled", ally_controlled: false },
        Placed { name: "the ally controlled", ally_controlled: true },
    ];
    for row in rows {
        let (mut w, hero, ally, new) = party_crossing();
        if row.ally_controlled {
            controlled(&mut w, ally);
        }
        let (lead, other) = if row.ally_controlled {
            (ally, hero)
        } else {
            (hero, ally)
        };
        assert_eq!(controlled_creature(&w), lead, "{}", row.name);
        let slot = slot_spot(&w, other, lead);
        assert_ne!(slot, arrival().at, "{}", row.name);
        place_party(&mut w, new, arrival_at(arrival().at, 90.0), |_, spot| Some(spot));
        for (who, at) in [(lead, arrival().at), (other, slot)] {
            assert_eq!(
                (area_of(&w, who), position_of(&w, who)),
                (new, at),
                "{}: {who}",
                row.name
            );
            assert!((facing_degrees(&w, who) - 90.0).abs() < 1e-3, "{}: {who}", row.name);
            assert!(placed_told(&w, who), "{}: the host moves {who}'s drawn body", row.name);
        }
    }
}

/// A row of the safe search: what it finds for each member asked, and where the ally ends.
struct Safe {
    name: &'static str,
    found: Option<Vec3>,
}

/// When the party is placed, the area transition shall immediately ask the safe search of each active pool member at
/// its spot and put it where the search finds, else at its spot. [`GameModeLoading::PlaceParty` 0x006C73C0: `IsActive`
/// 0x006C762F, `GetSafeLocation` 0x006C7664, 0x006C766B]
#[test]
fn each_active_member_takes_the_safe_place_found_or_keeps_its_spot() {
    #[rustfmt::skip]
    let rows = [
        Safe { name: "a place found", found: Some(Vec3::new(50.0, 60.0, 0.0)) },
        Safe { name: "none found", found: None },
    ];
    for row in rows {
        let (mut w, hero, ally, new) = party_crossing();
        let spot = slot_spot(&w, ally, hero);
        let (_, asked) = place_party(&mut w, new, arrival(), |member, _| row.found.filter(|_| member == ally));
        assert!(
            asked.contains(&(hero, arrival().at)),
            "{}: the controlled creature asked at the point",
            row.name
        );
        assert!(
            asked.contains(&(ally, spot)),
            "{}: the ally asked at its spot",
            row.name
        );
        assert_eq!(position_of(&w, ally), row.found.unwrap_or(spot), "{}", row.name);
    }
    let (mut w, hero, _, new) = party_crossing();
    let moved = Vec3::new(13.0, 20.0, 0.0);
    place_party(&mut w, new, arrival(), |member, _| (member == hero).then_some(moved));
    assert_eq!(
        position_of(&w, hero),
        moved,
        "a blocked arrival point moves the controlled creature"
    );
    let (mut w, _, ally, new) = party_crossing();
    active_byte(&mut w, ally, false);
    let (_, asked) = place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    assert!(
        !asked.iter().any(|&(m, _)| m == ally),
        "an inactive member is not asked"
    );
}

/// When the party is placed, the area transition shall immediately bring each pool member out of the active party into
/// the new area inactive at its own place, and leave a follower in no pool. [`GameModeLoading::PlaceParty` 0x006C73C0:
/// the pool walk 0x006C742A..0x006C76AE, 0x006C7608, 0x006C760A]
#[test]
fn a_pool_member_out_of_the_party_arrives_inactive_at_its_place_and_a_follower_in_no_pool_stays() {
    let (mut w, _, _, new) = party_crossing();
    let elsewhere = area(&mut w, "elsewhere");
    let away = object(
        &mut w,
        elsewhere,
        ObjectType::Creature,
        "away",
        Vec3::new(1.0, 2.0, 0.0),
    );
    follower_state(&mut w, away, 3);
    faces(&mut w, away, 45.0);
    let follower = object(&mut w, elsewhere, ObjectType::Creature, "f", Vec3::new(3.0, 4.0, 0.0));
    non_party_follower(&mut w, follower);
    let (_, asked) = place_party(&mut w, new, arrival(), |_, spot| {
        Some(spot + Vec3::new(100.0, 0.0, 0.0))
    });
    assert!(!is_active(&w, away));
    assert_eq!(
        (area_of(&w, away), position_of(&w, away)),
        (new, Vec3::new(1.0, 2.0, 0.0))
    );
    assert!((facing_degrees(&w, away) - 45.0).abs() < 1e-3);
    assert!(!asked.iter().any(|&(m, _)| m == away), "not asked: inactive");
    assert_eq!(
        (area_of(&w, follower), position_of(&w, follower)),
        (elsewhere, Vec3::new(3.0, 4.0, 0.0))
    );
}

/// When the party is placed, a pool member out of the active party shall be deactivated by its own SetActive(0), which
/// drops the commands it has waiting (not static), as a member put on the bench at camp has.
/// [`GameModeLoading::PlaceParty` 0x006C73C0: `creature->SetActive(0)`, `CCCreature::SetActive` 0x006B5D90 ->
/// `CCObject::SetActive` 0x00698CD0's `ClearAllCommands(1, 1)` 0x0073C930]
#[test]
fn a_pool_member_out_of_the_party_is_deactivated_by_its_own_set_active() {
    let (mut w, _, _, new) = party_crossing();
    let elsewhere = area(&mut w, "elsewhere");
    let away = object(
        &mut w,
        elsewhere,
        ObjectType::Creature,
        "away",
        Vec3::new(1.0, 2.0, 0.0),
    );
    follower_state(&mut w, away, 3);
    w.set_active(away, true);
    w.orders_mut(away)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData {
            kind: crate::game::commands::MOVE_TO_LOCATION,
            ..crate::game::commands::CommandData::default()
        });
    assert!(is_active(&w, away), "active before the arrival");
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    assert!(!is_active(&w, away));
    assert!(
        w.orders(away).unwrap().commands.is_empty(),
        "its waiting command dropped"
    );
}

/// When the party is placed, the area transition shall immediately bring each pool member over as the same object, with
/// the immortal and plot flags and locals it left with, in the active party or not. [`GameModeLoading:: PlaceParty`
/// 0x006C73C0: the area's add, slot +0xF8]
#[test]
fn a_pool_member_arrives_as_the_same_object_with_its_flags_and_locals() {
    let (mut w, _, ally, new) = party_crossing();
    let old = area_named(&w, "old").expect("old is built");
    let away = object(&mut w, old, ObjectType::Creature, "away", Vec3::new(5.0, 5.0, 0.0));
    follower_state(&mut w, away, 3);
    for c in [ally, away] {
        flagged(&mut w, c, &["protection.immortal", "protection.plot"], "MY_LOCAL", 7);
    }
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    for c in [ally, away] {
        assert_eq!(area_of(&w, c), new, "{c}");
        for key in ["protection.immortal", "protection.plot"] {
            assert_eq!(flag_and_local(&w, c, key, "MY_LOCAL"), (Some(1), Some(7)), "{c} {key}");
        }
    }
}

/// When the party is placed, the area transition shall immediately queue one SPAWN to each pool creature that has
/// entered no area before, in the active party or not, and none to one a save's load restored, to a follower in no
/// pool, or at a later placement. [`GameModeLoading::PlaceParty` 0x006C73C0: each pool creature's slot 0xF8,
/// `CCCreature::SetLocation` 0x006B6BC0 (+0xC54 at 0x006B6C0D, set at 0x006B6C87); `CCCreature::LoadFromStruct`
/// 0x006BE980 sets +0xC54]
#[test]
fn a_pool_creature_is_sent_spawn_at_its_first_placement_alone() {
    let (mut w, hero, ally, new) = party_crossing();
    // Made and in no area yet, as a recruit the scripts made is.
    let nowhere = crate::scripting::value::OBJECT_INVALID;
    let away = object(&mut w, nowhere, ObjectType::Creature, "away", Vec3::new(1.0, 1.0, 0.0));
    follower_state(&mut w, away, 3);
    let loaded = object(
        &mut w,
        nowhere,
        ObjectType::Creature,
        "loaded",
        Vec3::new(2.0, 1.0, 0.0),
    );
    follower_state(&mut w, loaded, 1);
    restored(&mut w, loaded);
    let follower = object(&mut w, nowhere, ObjectType::Creature, "f", Vec3::new(3.0, 4.0, 0.0));
    non_party_follower(&mut w, follower);
    spawns_queued(&mut w);
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    let mut spawned = spawns_queued(&mut w);
    spawned.sort_unstable();
    let mut first = vec![hero, ally, away];
    first.sort_unstable();
    assert_eq!(spawned, first);
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    assert_eq!(spawns_queued(&mut w), Vec::<u32>::new(), "a later placement");
}

/// PlaceParty (0x006C73C0) calls SetLocation even for an inactive pool member. At 0x006B6BC0
/// the area comparison precedes the first-entry flag, so an unset flag alone cannot cause SPAWN.
#[test]
fn same_area_pool_member_does_not_receive_spawn() {
    let (mut w, _, _, new) = party_crossing();
    let away = object(&mut w, new, ObjectType::Creature, "away", Vec3::new(1.0, 1.0, 0.0));
    follower_state(&mut w, away, 3);
    spawns_queued(&mut w);
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    assert!(!spawns_queued(&mut w).contains(&away));
}

/// When the party is placed, the area transition shall immediately stop every pool creature hard and clear its path,
/// and a follower in no pool neither. [`GameModeLoading::PlaceParty` 0x006C73C0: 0x006C74C9 `HardStop` 0x00A63AF0,
/// 0x006C74D7 `MovementPath::Clear` 0x00A62F30]
#[test]
fn every_pool_creature_is_stopped_hard_and_its_path_cleared() {
    let (mut w, hero, ally, new) = party_crossing();
    let away = object(&mut w, new, ObjectType::Creature, "away", Vec3::new(1.0, 1.0, 0.0));
    follower_state(&mut w, away, 3);
    let follower = object(&mut w, new, ObjectType::Creature, "f", Vec3::new(3.0, 4.0, 0.0));
    non_party_follower(&mut w, follower);
    forget_stops(&mut w);
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    for c in [hero, ally, away] {
        assert_eq!(stopped_and_cleared(&w, c), (true, true), "{c}");
    }
    assert_eq!(stopped_and_cleared(&w, follower), (false, false));
}

/// When the party is placed, the area transition shall immediately play the pause row on each pool creature of the
/// party, the controlled creature among them, and on none outside it. [`GameModeLoading::PlaceParty` 0x006C73C0:
/// `IsInParty` 0x006C74EF, `Play(1, ..)` 0x006C7511]
#[test]
fn the_pause_row_is_played_on_the_party_alone() {
    let (mut w, hero, ally, new) = party_crossing();
    let away = object(&mut w, new, ObjectType::Creature, "away", Vec3::new(1.0, 1.0, 0.0));
    follower_state(&mut w, away, 3);
    let (mut played, _) = place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    played.sort_unstable();
    let mut members = party_members(&w);
    members.sort_unstable();
    assert!(members.contains(&hero) && members.contains(&ally));
    assert_eq!(played, members);
    assert!(!played.contains(&away));
}

/// After the light loading has placed the party, the area transition shall immediately let the loading mode run its LOD
/// update, which it never runs before. [`GameModeLoading::UpdateLightLoading` 0x006C8420: +0x14B set at 0x006C8650; the
/// mode's enter clears it, 0x006C5953]
#[test]
fn the_loading_modes_lod_update_runs_only_after_the_party_is_placed() {
    let (mut w, hero, _, new) = party_crossing();
    loading_kind(&mut w, LoadKind::LightLoading as i32);
    assert!(!lod_updates(&w));
    place_party(&mut w, new, arrival_at(Vec3::new(4.0, 6.0, 1.0), 90.0), |_, spot| {
        Some(spot)
    });
    assert_eq!(
        (area_of(&w, hero), position_of(&w, hero)),
        (new, Vec3::new(4.0, 6.0, 1.0))
    );
    lod_gate_set(&mut w);
    assert!(lod_updates(&w));
}

/// When the light loading comes to its last step, the area transition shall immediately make the load's kind the area
/// load steps (6), keeping the world map as its screen, and change nothing with no load. [`GameModeLoading::
/// UpdateLightLoading` 0x006C8420: SetLoadKind 0x006C868D; SetLoadKind's cases 0x006C64AC, 0x006C64CF]
#[test]
fn the_light_loading_ends_in_the_area_load_steps_with_the_world_map_its_screen() {
    for kind in [LoadKind::LightLoading as i32, LoadKind::AreaTransition as i32] {
        let mut w = bare_world();
        // A journey under way with the map's scene up as the kind is set (`UseWorldMapAsScreen` 0x006C6060).
        w.interface_mut()
            .gui_shown
            .insert(crate::gui::full_screen::Screen::WorldMap.id());
        w.world_map_start_travelling("", "", None);
        loading_kind(&mut w, kind);
        assert!(load_state(&w).1, "kind {kind} shows the world map");
        assert!(to_area_load_steps(&mut w), "kind {kind}");
        assert_eq!(load_kind(&w), LoadKind::AreaLoadSteps as i32, "kind {kind}");
        assert!(load_state(&w).1, "kind {kind}: kind 6 keeps the screen");
    }
    let mut idle = bare_world();
    let before = load_kind(&idle);
    assert!(!to_area_load_steps(&mut idle));
    assert_eq!(load_kind(&idle), before);
}

/// When the party exits an area (`party_leaves_area` -> `SetEquippedItemsEffectsActive(false)`) and is then placed in
/// the arrival area (`place_party`), equipped item visual effects such as Flaming Weapons (vfx 1067) must be resumed
/// (`shown_row().is_some()`) so they survive the area transition.
#[test]
fn place_party_resumes_equipped_item_visual_effects_after_area_exit() {
    let (mut w, _hero, ally, new) = party_crossing();
    let old_area = area_of(&w, ally);
    let sword = object(&mut w, old_area, ObjectType::Item, "gen_im_wep_mel_lsw", Vec3::ZERO);
    let mut sword_data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
    sword_data.owner = ally;
    w.insert_part(sword, sword_data);
    w.holdings_mut(ally).unwrap().equipped.insert(0, sword);
    w.with_installed_tables(|f| {
        crate::game::effects::property_vfx::add_item_visual_effect(f, sword, 1067);
    });
    let shown_vfx = |w: &World| -> Vec<i32> {
        w.effects(sword)
            .unwrap()
            .valid()
            .filter_map(crate::game::effects::record::EffectData::shown_row)
            .collect()
    };
    assert_eq!(
        shown_vfx(&w),
        vec![1067],
        "fixture: Flaming Weapons visual active before area transition"
    );

    // Exiting the area suspends equipped item effects (`CCCreature::RemoveFromArea` 0x006B6F44).
    let mut no_scripts = crate::test_support::NoScript;
    crate::scripting::events::controlled_exits_area(&mut w, &mut no_scripts, &crate::game::NoTables);
    assert!(
        shown_vfx(&w).is_empty(),
        "equipped item visuals are suspended on area exit"
    );

    // Placing the party in the destination area resumes equipped item effects (`CCCreature::SetLocation` 0x006B6DEC).
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    assert_eq!(
        shown_vfx(&w),
        vec![1067],
        "Flaming Weapons visual must resume after place_party"
    );
}

/// When the party is placed, each member shall bring the areas of effect attached to it (a sustained aura) into the
/// area entered, at its own place. [`GameModeLoading::PlaceParty` 0x006C73C0 -> `CCCreature::SetLocation` 0x006B6BC0:
/// each owned area of effect's `SetLocation`, `ReattachAreasOfEffect` 0x006B3070]
#[test]
fn a_members_attached_aura_comes_along_into_the_area_entered() {
    let (mut w, _, ally, new) = party_crossing();
    w.set_dead_for_test(ally, false);
    w.activity_mut(ally).expect("the ally").active = true;
    let old = area_of(&w, ally);
    let aura = crate::game::combat::contract_support::sphere_at(&mut w, old, 5.0, 3.0);
    w.aoe_mut(aura).expect("the aura").owner = ally;
    place_party(&mut w, new, arrival(), |_, spot| Some(spot));
    assert_eq!(
        (area_of(&w, aura), position_of(&w, aura)),
        (new, position_of(&w, ally)),
        "the aura in the area entered, about its owner"
    );
}

/// When a saved game's party is placed, each creature's listed effects shall be applied again with the events off,
/// which gives back what a save does not keep: the upkeep its sustained abilities reserve. [`GameModeLoading::
/// PlaceParty` 0x006C73C0 -> `CCObject::SetLocation` 0x00696F90: `ApplyAllEffects(0)` at 0x00697057; the upkeep's sum
/// in `ApplyEffect` 0x007A1114]
#[test]
fn a_loaded_members_sustained_upkeep_is_reserved_again_at_its_placement() {
    let (mut w, _, ally, new) = party_crossing();
    let mut upkeep = crate::game::effects::EffectData {
        id: 1,
        kind: crate::game::effects::TYPE_UPKEEP,
        duration_type: crate::game::effects::DURATION_PERMANENT,
        creator: ally,
        ..Default::default()
    };
    upkeep.script.set_floats(vec![-30.0]);
    w.effects_mut(ally).expect("the ally").push(upkeep);
    assert_eq!(
        w.creature_data(ally).ability_upkeep_cost,
        0.0,
        "as a save's load leaves it"
    );
    crate::world::transition::place_party(&mut w, new, crate::world::transition::PartyPlacing::Loaded);
    assert_eq!(w.creature_data(ally).ability_upkeep_cost, -30.0);
}

/// When the party is placed, a creature placed inside a trigger shall have that trigger's ENTER queued, delivered
/// after the area's ENTER and before the area's PRELOADEXIT. [`GameModeLoading::PlaceParty` 0x006C73C0 ->
/// `CCCreature::SetLocation` 0x006B6BC0: `ReattachAreasOfEffect` 0x006B3070, `UpdateTriggerSet` 0x006AE100,
/// `RaiseEnterOrExitEvent` 0x00698850 with runNow 0; `AreaLoadSteps` 0x006C8EF0 step 4]
#[test]
fn a_creature_placed_inside_a_trigger_hears_its_enter_before_the_areas_load_events() {
    let (mut w, hero, _, new) = party_crossing();
    let trigger = crate::game::combat::contract_support::square_trigger(&mut w, new);
    due(&mut w);
    place_party(&mut w, new, arrival_at(Vec3::ZERO, 0.0), |_, spot| Some(spot));
    crate::world::area::area_load_steps(&mut w, false, &mut |_, _, _| {});
    let heard: Vec<(u32, i32)> = due(&mut w)
        .into_iter()
        .filter(|e| e.0 == new || e.0 == trigger)
        .map(|e| (e.0, e.1))
        .collect();
    assert_eq!(
        heard,
        [
            (new, crate::world::area_objects::ENTER),
            (trigger, crate::world::area_objects::ENTER),
            (new, crate::world::area::AREALOAD_PRELOADEXIT)
        ],
        "the hero {hero} placed on the trigger"
    );
}

/// When the party is placed, each member other than the controlled creature shall have its slot resolved by
/// `SlotLocation` (its path targeting the controlled creature) before the final safe-place search is asked of it.
/// [`GameModeLoading::PlaceParty` 0x006C73C0: `SlotLocation` 0x007605B0 at 0x006C75BF, then `GetSafeLocation` at
/// 0x006C7664]
#[test]
fn the_arrival_resolves_each_members_slot_before_the_final_search() {
    let (mut w, hero, ally, new) = party_crossing();
    let mut observed = None;
    let mut safe = |world: &World, member: u32, spot: Vec3| {
        if member == ally {
            observed = Some(world.path_target(ally));
        }
        Some(spot)
    };
    crate::world::transition::place_party(
        &mut w,
        new,
        crate::world::transition::PartyPlacing::Arrival(arrival(), &mut safe),
    );
    assert_eq!(observed, Some(Some(hero)));
}

/// PlaceParty (0x006C7664) casts IsLocationSafe's ray through the destination's
/// scene (0x0067CFA0) while the hero still belongs to the old area.
#[test]
fn an_arrival_checks_the_destination_occupants_before_the_member_changes_areas() {
    use crate::ai::pathfinding::{grid::WalkGrid, placement::GridAlone};
    use crate::world::transition::arrival_spot;
    let (mut w, hero, _, new) = party_crossing();
    let old = area_of(&w, hero);
    let at = arrival().at;
    let guard = creature(&mut w, new, "guard", at);
    crate::test_support::give_walk_grid(&mut w, guard, WalkGrid::test_grid(vec![0; 96 * 96], 96));
    let land = |w: &World| arrival_spot(w, &crate::game::NoTables, new, hero, at, &GridAlone).unwrap();
    assert_ne!(land(&w).xy(), at.xy(), "the destination guard occupies the waypoint");
    enter(&mut w, guard, old);
    assert_eq!(land(&w), at, "the old area's guard cannot block the waypoint");
}

/// SlotLocation tests the follower's own grid (0x007606A6) before seeking free
/// ground in the destination (0x00760703), even when that grid looks clear.
#[test]
fn an_arrival_with_no_departure_grid_still_seeks_free_ground_in_the_destination() {
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::game::party::follow::slot_location;
    let (mut w, hero, ally, new) = party_crossing();
    enter(&mut w, hero, new);
    crate::test_support::give_walk_grid(&mut w, hero, WalkGrid::test_grid(vec![0; 96 * 96], 96));
    let a = arrival();
    let free = Vec3::new(9.0, 19.0, 0.4);
    let ground = crate::test_support::Collision {
        safe: Some(Some(free)),
        walk_straight: Some(true),
        ..Default::default()
    };
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &ground;
    assert_eq!(
        slot_location(&mut f.game, hero, (a.at, a.ahead), 0, ally, new, true),
        free
    );
}
