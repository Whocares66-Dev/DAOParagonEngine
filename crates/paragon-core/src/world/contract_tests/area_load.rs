//! An area's load: what the area's script hears and in what order, an area list's areas built and their objects
//! entering, and a list left and come back to.

use super::*;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, AREALOAD_SPECIAL, SAVED_LOAD_STEP};
use crate::world::area_objects::{ENTER, EXIT};

/// When an area loads, the area shall hear in this order: AREALOAD_SPECIAL at once, then from step 4's drain the
/// controlled creature's ENTER (queued by its placement) and PRELOADEXIT, each from the controlled creature; the
/// POSTLOADEXIT is not made by then. [`GameModeLoading::AreaLoadSteps` 0x006C8EF0, `CCArea::RaiseAreaLoadSpecialEvent`
/// 0x0067F1C0, `GameModeLoading::PlaceParty` 0x006C73C0 -> `CCArea::AddObject` 0x0068BF90; step 8 at 0x006C9250]
#[test]
fn an_areas_load_runs_its_special_at_once_then_enter_and_its_load_exits_from_the_drain() {
    for saved in [false, true] {
        let (mut w, hero, a, _) = two_areas();
        w.put_in_area(hero, OBJECT_INVALID);
        let mut heard: Vec<(i32, u32)> = Vec::new();
        crate::world::transition::place_party(&mut w, a, crate::world::transition::PartyPlacing::Loaded);
        crate::world::area::area_load_steps(&mut w, saved, &mut |_, area, e| {
            assert_eq!(area, a);
            heard.push((e.kind, e.creator));
        });
        heard.extend(due(&mut w).into_iter().filter(|e| e.0 == a).map(|e| (e.1, e.2)));
        let step = SAVED_LOAD_STEP * i32::from(saved);
        let want = [
            (AREALOAD_SPECIAL + i32::from(saved), hero),
            (ENTER, hero),
            (AREALOAD_PRELOADEXIT + step, hero),
        ];
        assert_eq!(heard, want, "saved {saved}");
    }
}

/// When an area's load comes to its steps, the area shall raise each once in this order: the world map's POSTTRANSITION
/// to the module (step 2), AREALOAD_SPECIAL (3), PRELOADEXIT (4), POSTLOADEXIT (8). [`GameModeLoading:: AreaLoadSteps`
/// 0x006C8EF0: 0x0067F1C0 at 0x006C9030, 0x006C90B8..0x006C9110, 0x006C92C4..0x006C9320]
#[test]
fn the_load_steps_raise_their_events_in_the_steps_order_once_each() {
    /// script.ldf's `EVENT_TYPE_WORLDMAP_POSTTRANSITION`.
    const POST_TRANSITION: i32 = 103;
    let (mut w, _, _, area) = at_the_load_steps();
    with_script(&mut w, area, "rec");
    // The journey under way, the map's scene up, as the transition's kind is set (`UseWorldMapAsScreen` 0x006C6060).
    w.interface_mut()
        .gui_shown
        .insert(crate::gui::full_screen::Screen::WorldMap.id());
    w.world_map_start_travelling("no_such_area", "start", None);
    w.set_load_kind(7);
    w.world_map_pre_transition();
    w.take_raised_now();
    area_load_steps(&mut w, false);
    let module = w.module();
    let mut given: Vec<(u32, i32)> = w.take_raised_now().into_iter().map(|(to, e)| (to, e.kind)).collect();
    let done = crate::test_support::load_frames(&mut w, &mut Every(returning("rec")), &crate::game::NO_TABLES);
    given.extend(done.ran.iter().filter(|r| r.1 == area).map(|r| (r.1, r.2)));
    let want = [
        (module, POST_TRANSITION),
        (area, AREALOAD_SPECIAL),
        (area, AREALOAD_PRELOADEXIT),
        (area, AREALOAD_POSTLOADEXIT),
    ];
    assert_eq!(given, want);
}

/// When an area's load comes to its steps, the area's scripts shall run in this order: AREALOAD_SPECIAL, PRELOADEXIT, a
/// new list's add-in script (step 5's world update), POSTLOADEXIT. [`GameModeLoading::AreaLoadSteps` 0x006C8EF0:
/// `AIMaster::Update` at 0x006C9122, the world update at 0x006C915E; `CSAreaList::UpdateStep` 0x006FA700]
#[test]
fn a_new_lists_scripts_run_between_the_load_exits() {
    let mut w = bare_world();
    let hero = w.hero();
    let area = area(&mut w, "a");
    w.get_mut(area).expect("the area").list = "list_one".into();
    with_script(&mut w, area, "area_script");
    crate::game::party::membership::join_new_game(&mut w);
    crate::world::area::enter_area(&mut w, area);
    w.put_in_area(hero, area);
    let mut scripts = Every(returning("rec"));
    let ran: Vec<(u32, i32)> = crate::test_support::area_load(&mut w, false, &mut scripts, &OneListScript)
        .ran
        .into_iter()
        .map(|r| (r.1, r.2))
        .filter(|r| matches!(r.1, AREALOAD_PRELOADEXIT..=AREALOAD_SPECIAL | LIST_SCRIPT_EVENT))
        .collect();
    let want = [
        (area, AREALOAD_SPECIAL),
        (area, AREALOAD_PRELOADEXIT),
        (hero, LIST_SCRIPT_EVENT),
        (area, AREALOAD_POSTLOADEXIT),
    ];
    assert_eq!(ran, want);
}

/// A row of who is controlled as an area loads, and who its load events come from.
struct Controlled {
    name: &'static str,
    /// The selection: 0 the hero, 1 the other creature, 2 an id of nothing.
    selection: &'static [usize],
    creator: Option<usize>,
}

/// When an area's load raises its load events, the area shall give each the controlled creature as its creator, no
/// target field and no argument. Step 8's POSTLOADEXIT, made frames later, is made by step 4's code
/// (`queue_load_step_event`). [`CCArea::RaiseAreaLoadSpecialEvent` 0x0067F1C0: `GetControlledCreature` 0x0069D2E0,
/// +0x24 at 0x0067F25F, the `JZ` at 0x0067F255; `AreaLoadSteps` 0x006C8EF0: 0x006C90DC, 0x006C92EB, 0x006C90F6,
/// 0x006C931A; `CScriptEvent` 0x0069BB03]
#[test]
fn the_load_events_come_from_the_controlled_creature() {
    #[rustfmt::skip]
    let rows = [
        Controlled { name: "the hero", selection: &[0], creator: Some(0) },
        Controlled { name: "a member controlled, not the hero", selection: &[1, 0], creator: Some(1) },
        Controlled { name: "an id of nothing", selection: &[2], creator: None },
        Controlled { name: "nobody selected", selection: &[], creator: None },
    ];
    for row in rows {
        for saved in [false, true] {
            let (mut w, hero, other, area) = at_the_load_steps();
            let who = [hero, other, gone(&mut w, area)];
            let ids: Vec<u32> = row.selection.iter().map(|&i| who[i]).collect();
            w.party_state_mut().selection.put(&ids);
            // With nobody controlled the steps have no area to queue the load exits to: the special alone is raised.
            if row.creator.is_some() {
                area_load_steps(&mut w, saved);
            } else {
                area_load_special(&mut w, area, saved);
            }
            let creator = row.creator.map_or(OBJECT_INVALID, |i| who[i]);
            let step = SAVED_LOAD_STEP * i32::from(saved);
            let mut events = Vec::new();
            while let Some((to, q)) = w.next_due_to() {
                let args = q.event.data.ints().len() + q.event.data.strings().len() + q.event.data.objects().len();
                events.push((to, q.event.kind, q.event.creator, q.event.target, args));
            }
            let kinds = [AREALOAD_SPECIAL + i32::from(saved), AREALOAD_PRELOADEXIT + step];
            let raised = if row.creator.is_some() { &kinds[..] } else { &kinds[..1] };
            let want: Vec<_> = raised
                .iter()
                .map(|&kind| (area, kind, creator, OBJECT_INVALID, 0))
                .collect();
            assert_eq!(events, want, "{}, saved {saved}", row.name);
        }
    }
}

/// A row of who is controlled as an area's load comes to its steps, with nobody controlled in an area.
struct NoneControlled {
    name: &'static str,
    /// The selection: 0 the hero, 1 an id of nothing.
    selection: &'static [usize],
    /// Whether the hero is taken out of its area first.
    hero_left: bool,
}

/// If nobody is controlled, or the controlled creature is in no area, when an area's load comes to its steps, then the
/// area shall never raise AREALOAD_SPECIAL, PRELOADEXIT or POSTLOADEXIT. [`GameModeLoading::AreaLoadSteps` 0x006C8EF0:
/// step 3 asks `CCPlayer::GetControlledCreature` and `CCObject::Area` before `RaiseAreaLoadSpecialEvent` (0x006C9008),
/// steps 4 and 8 the creature and its slot +0xA0 before each `AddEventDeltaTime` (0x006C9086, 0x006C9294)]
#[test]
fn with_nobody_controlled_in_an_area_the_load_steps_raise_nothing() {
    #[rustfmt::skip]
    let rows = [
        NoneControlled { name: "nobody selected", selection: &[], hero_left: false },
        NoneControlled { name: "an id of nothing", selection: &[1], hero_left: false },
        NoneControlled { name: "the hero controlled in no area", selection: &[0], hero_left: true },
    ];
    for row in rows {
        for saved in [false, true] {
            let (mut w, hero, _, area) = at_the_load_steps();
            let who = [hero, gone(&mut w, area)];
            let ids: Vec<u32> = row.selection.iter().map(|&i| who[i]).collect();
            w.party_state_mut().selection.put(&ids);
            if row.hero_left {
                leave(&mut w, hero);
                due(&mut w); // the area's EXIT the leaving queued
            }
            area_load_steps(&mut w, saved);
            assert!(due_with_targets(&mut w).is_empty(), "{}, saved {saved}", row.name);
        }
    }
}

/// When an area's AREALOAD_SPECIAL is handed to it, the area shall run its own script though the event is switched off
/// on it, and no other object's. [`CCArea::RaiseAreaLoadSpecialEvent` 0x0067F1C0 handing 10 to `CCArea::EventHandler`
/// at 0x0067F275, `RunAreaEventScript` 0x0067D6D0 asking no switched-off set]
#[test]
fn the_special_runs_the_areas_script_though_switched_off() {
    let (mut w, hero, other, area) = at_the_load_steps();
    for o in [area, other, hero] {
        with_script(&mut w, o, "rec");
    }
    switch_event(&mut w, area, AREALOAD_SPECIAL, true);
    area_load_special(&mut w, area, false);
    assert_eq!(
        ran(&mut w, &mut Every(returning("rec")), None),
        [(area, AREALOAD_SPECIAL)]
    );
}

/// When an area's object is made from its file and the party enters it, the area shall immediately hold the file's
/// script and its declared variables, and the hero shall stand in it once the party is placed. [`CCArea::Load`
/// 0x0068B1B0, `ReadFromSave` 0x006882C0, `GameModeLoading::PlaceParty` 0x006C73C0]
#[test]
fn the_area_object_keeps_what_the_file_declared() {
    let mut w = bare_world();
    let declared = crate::world::area::declared_locals(&[("X".into(), 7)], &[], &[], Some(1));
    let id = crate::world::area::add_area_object(&mut w, None, "area", "script", declared, None);
    crate::world::area::enter_area(&mut w, id);
    assert_eq!(script_of(&w, id), "script");
    assert_eq!(w.declared_vars(id).unwrap().ints["X"], 7);
    crate::world::transition::place_party(&mut w, id, crate::world::transition::PartyPlacing::Loaded);
    assert_eq!(area_of(&w, w.hero()), id);
}

/// When an area list is loaded, the area list shall build its areas in the list's order and, all read, enter each
/// area's placeables then its creatures, each hearing SPAWN at its first entry. [`CSAreaList::LoadAreas` 0x006FABB0,
/// `CCArea::ReadFromSave` 0x006882C0, `CCArea::AddWaitingObjects` 0x0067F420 from `GameModeLoading::
/// IsAnyObjectLoading` 0x006C6EE0; the add-to-areas 0x006B6BC0, 0x00750B10, 0x0079B6B0]
#[test]
fn a_lists_load_builds_every_area_and_its_placeables_then_creatures_enter_after_the_whole_list_is_read() {
    let mut w = list_of_two();
    assert_eq!(
        crate::world::transition::areas_to_build(&w, "b"),
        ["a", "b"],
        "the arrival in its turn"
    );
    let (a, [wp_a, t_a, p_a, c_a]) = read_area(&mut w, "a", false);
    let (b, [_, t_b, p_b, c_b]) = read_area(&mut w, "b", false);
    assert!(
        !statics(&w, a).contains(&p_a) && mobiles(&w, a).is_empty(),
        "made, waiting"
    );
    waiting_enter(&mut w, &[a, b]);
    assert_eq!(statics(&w, a), [wp_a, t_a, p_a], "read order, then the waiting");
    assert_eq!(mobiles(&w, b), [c_b]);
    assert_eq!(spawns(&mut w), [t_a, t_b, p_a, c_a, p_b, c_b]);
    let mut w = list_of_two();
    let (a, _) = read_area(&mut w, "a", true);
    waiting_enter(&mut w, &[a]);
    assert!(spawns(&mut w).is_empty(), "restored from a save: no SPAWN");
}

/// When an area list is left for another, the area list shall remove every projectile with no impact, one held by a
/// travelling member too, as each area's destruction clears the projectile manager. [`CCArea::DestroyContents`
/// 0x00684760: `ClearProjectiles` 0x00442940 before `DeleteListedObjects`]
#[test]
fn a_list_left_takes_every_projectile() {
    let (mut w, hero, a, _) = two_areas();
    let arrow = w.add(ObjectType::Projectile, "", "", a, Vec3::ZERO);
    w.insert_part(
        arrow,
        crate::game::effects::projectiles::Projectile {
            owner: hero,
            ..Default::default()
        },
    );
    crate::world::transition::drop_area_list(&mut w, &[a]);
    assert!(!exists(&w, arrow));
}

/// When an area list is left for another, the area list shall destroy its areas' objects but the travelling party with
/// no event, keeping the events queued for their ids. [`CCModule::DropAreaList` 0x005FE140, `CSAreaList::~CSAreaList`
/// 0x006FBEE0, `CCArea:: DestroyContents` 0x00684760, `CSAreaList::LoadAreas` 0x006FABB0 with the save tree's id
/// 0x006FACD1]
#[test]
fn a_list_left_is_destroyed_without_events_and_comes_back_under_its_ids() {
    let (mut w, hero, a, _) = two_areas();
    let other = object(&mut w, a, ObjectType::Creature, "o", Vec3::ZERO);
    let mut held = crate::scripting::events::EventData::new(1001);
    held.target = other;
    w.add_event_now(held.target, held);
    let before = w.queue_len();
    let gone = crate::world::transition::drop_area_list(&mut w, &[a]);
    assert!(gone.contains(&other) && !gone.contains(&hero), "the party travels on");
    assert!(!exists(&w, other) && !exists(&w, a));
    assert_eq!(w.queue_len(), before, "no event raised, the waiting one kept");
    let back = crate::world::area::add_area_object(&mut w, Some(a), "a", "", Default::default(), None);
    assert_eq!(back, a, "the area under the id the save tree kept");
    assert_eq!(
        w.add_waiting(Some(other), ObjectType::Creature, "o", "o", back, Vec3::ZERO),
        other
    );
    waiting_enter(&mut w, &[back]);
    assert!(
        waiting(&w).contains(&(other, 1001)),
        "the queued event reaches the object of that id"
    );
}

/// When the party travels within the list, its placement shall take the controlled companion out of the area left
/// (its EXIT queued to it) and put it in the area entered (its ENTER queued there), out of every list of the first
/// and into those of the second, nothing delivered before the load's steps. [`GameModeLoading::PlaceParty`
/// 0x006C73C0, `CCCreature::SetLocation` 0x006B6BC0 -> `CCObject::SetLocation` 0x00696F90: `RemoveFromArea`
/// 0x00697060, `CCArea::AddObject` 0x0068BF90; `UpdateLightLoading` 0x006C8420 has no `RemovePartyFromArea`]
#[test]
fn controlled_companion_leaves_old_indexes_on_same_list_travel() {
    let (mut w, a) = campaign();
    let b = area(&mut w, "b");
    let hero = w.hero();
    let ally = creature(&mut w, a, "ally", Vec3::ZERO);
    w.set_dead_for_test(ally, false);
    follower_state(&mut w, ally, 1);
    controlled(&mut w, ally);
    set_team(&mut w, ally, 7);
    with_script(&mut w, a, "departure");
    assert!(crate::world::transition::areas_to_let_go(&w, "b").is_empty());
    assert!(team_list(&w, a, 7).contains(&ally));
    due(&mut w);
    crate::world::area::enter_area(&mut w, b);
    w.place_party_after_load(b, |w| {
        place_party(w, b, arrival(), |_, spot| Some(spot));
    });
    assert_eq!(
        due(&mut w)
            .into_iter()
            .filter(|e| matches!(e.1, 8 | 9))
            .collect::<Vec<_>>(),
        [(a, EXIT, ally), (b, ENTER, ally)]
    );
    for (id, count) in [(a, 0), (b, 1)] {
        for list in [
            objects_in_area(&mut w, hero, id, None),
            objects_in_area(&mut w, hero, id, Some("ally")),
            mobiles(&w, id),
            team_list(&w, id, 7),
        ] {
            assert_eq!(
                list.iter().filter(|&&o| o == ally).count(),
                count,
                "area {id}, objects {list:?}"
            );
        }
    }
}

/// When the party comes back within the list to an area holding a visual effect put at a place in it, the area's load
/// shall end by applying the area's effects again with the events off: the visual the world's reset stopped as the
/// party left is made again. [`GameModeLoading::ResetWorldForLoad` 0x006C5E40: `RemoveAllEffects` 0x007A1710;
/// `AreaLoadSteps` 0x006C8EF0 step 8: `CCArea::ApplyEffectsAfterLoad` 0x0067AA80]
#[test]
fn an_areas_located_visual_stopped_by_the_reset_is_made_again_at_its_loads_end() {
    /// A visual effect's row.
    const ROW: i32 = 77;
    let (mut w, _, _, area) = at_the_load_steps();
    let mut vfx = crate::game::effects::EffectData {
        id: 1,
        kind: crate::game::effects::TYPE_VISUAL_EFFECT,
        duration_type: crate::game::effects::DURATION_PERMANENT,
        creator: area,
        ..Default::default()
    };
    vfx.script.set_ints(vec![ROW]);
    w.with_installed_tables(|f| crate::game::effects::life::hold_effect(f, area, vfx));
    let shown = |w: &World| -> Vec<i32> {
        w.effects(area)
            .expect("the area")
            .valid()
            .filter_map(crate::game::effects::record::EffectData::shown_row)
            .collect()
    };
    assert_eq!(shown(&w), [ROW], "fixture: shown");
    w.with_installed_tables(crate::game_modes::game_mode_loading::reset_world_for_load);
    assert!(shown(&w).is_empty(), "stopped by the reset");
    area_load_steps(&mut w, false);
    crate::test_support::load_frames(&mut w, &mut NoScripts, &crate::game::NO_TABLES);
    assert_eq!(shown(&w), [ROW], "made again at the load's end");
}
