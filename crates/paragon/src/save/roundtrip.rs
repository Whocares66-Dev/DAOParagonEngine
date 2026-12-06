//! The round trip of a save of the original through Paragon's side with no game started (#373): a save read, its world
//! restored the way a load restores it (`world_from_save`, the area's objects put back from the file), captured again,
//! and the two models compared field by field. A field the reader drops or the capture rewrites shows as a difference.
//!
//! What this cannot cover is the host's own area load (the `.are`, Bevy's systems placing the objects): the objects here
//! are made straight from the saved structs, so a creature the file keeps and the area does not place is not tested.
//! The whole of it, including that, is the script over a running game's `paragon/save` (`tools/savediff.py`).
//!
//! PARAGON_TEST_SAVE names the save (`<character>/<slot>`, found as the game finds them: PARAGON_DOCUMENTS), PARAGON_GAME the
//! install; skipped where either is missing. Nothing of a game is in the repository.

use crate::save::capture::game_record::capture;
use crate::save::savegame;
use daolib_sys::save::{Save, SavedArea};
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The fields at which two models differ, by path with the list indexes taken out, counted. A list of objects with an id
/// (or a tag, a name, a resref) is matched by it: a reordering is not a difference.
pub(crate) fn model_diff(
    a: &serde_json::Value,
    b: &serde_json::Value,
    path: &str,
    out: &mut BTreeMap<String, (usize, String)>,
) {
    use serde_json::Value;
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => model_diff(v, w, &format!("{path}.{k}"), out),
                    None => out.entry(format!("{path}.{k} (gone)")).or_default().0 += 1,
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            let key = |v: &Value| {
                let o = v.as_object()?;
                ["id", "name", "tag", "guid", "resref"]
                    .iter()
                    .find_map(|k| o.get(*k).filter(|v| !v.is_null() && v.as_u64() != Some(0)))
                    .map(Value::to_string)
            };
            let keys: Vec<Option<String>> = x.iter().map(key).collect();
            let unique = keys.iter().all(Option::is_some) && {
                let mut k: Vec<_> = keys.iter().flatten().collect();
                k.sort();
                k.dedup();
                k.len() == keys.len()
            };
            if unique {
                for (v, k) in x.iter().zip(&keys) {
                    match y.iter().find(|w| key(w) == *k) {
                        Some(w) => model_diff(v, w, &format!("{path}[]"), out),
                        None => out.entry(format!("{path}[] only in the first")).or_default().0 += 1,
                    }
                }
                let new = y.iter().filter(|w| !keys.contains(&key(w))).count();
                if new > 0 {
                    let e = out.entry(format!("{path}[] only in the second")).or_default();
                    e.0 += new;
                    if e.1.is_empty() {
                        let w = y.iter().find(|w| !keys.contains(&key(w))).unwrap();
                        e.1 = w.to_string().chars().take(300).collect();
                    }
                }
                return;
            }
            if x.len() != y.len() {
                let e = out
                    .entry(format!("{path}[] length {} -> {}", x.len().min(9), y.len().min(9)))
                    .or_default();
                e.0 += 1;
                if e.1.is_empty() {
                    e.1 = format!(
                        "{} / {}",
                        a.to_string().chars().take(160).collect::<String>(),
                        b.to_string().chars().take(160).collect::<String>()
                    );
                }
            }
            for (v, w) in x.iter().zip(y) {
                model_diff(v, w, &format!("{path}[]"), out);
            }
        }
        _ if a != b => {
            let e = out.entry(path.to_owned()).or_default();
            e.0 += 1;
            if e.1.is_empty() {
                e.1 = format!("{a} -> {b}");
            }
        }
        _ => {}
    }
}

/// The objects of a saved area made in the script world under their ids and restored from their structs, as the area load
/// makes them from the `.are` and lays the save over them (`apply_saved`, `restore_aoe`, `apply_area_state`).
fn put_area(world: &mut World, saved: &SavedArea, install: &daolib_sys::Index) -> u32 {
    let area = world.add_as(
        Some(saved.id),
        ObjectType::Area,
        &saved.tag,
        &saved.tag,
        2,
        paragon_core::math::Vec3::ZERO,
    );
    // The area's own variables from its `.are`, the file's over them, as the host's spawn_area does.
    let declared = crate::world::area::Area::read(install, &saved.tag)
        .map(|a| a.declared_locals())
        .unwrap_or_default();
    if let Some(a) = world.script_state_mut(area) {
        a.locals = declared.clone();
    }
    savegame::area_overlay::apply_area_state(world, area, &saved.vars, &saved.effects);
    world.insert_declared_vars(area, declared);
    world
        .interface_mut()
        .explored
        .insert(saved.tag.to_ascii_lowercase(), saved.explored.clone());
    for c in &saved.creatures {
        if world.get(c.id).is_some() {
            continue;
        }
        let id = world.add_as(
            Some(c.id),
            ObjectType::Creature,
            &c.tag,
            &c.template,
            area,
            paragon_core::math::Vec3::from_array(c.position),
        );
        savegame::saved_objects::apply_creature(&mut paragon_core::scripting::delivery::functions(world), id, c);
    }
    for p in &saved.placeables {
        let id = world.add_as(
            Some(p.id),
            ObjectType::Placeable,
            &p.tag,
            &p.template,
            area,
            paragon_core::math::Vec3::from_array(p.position),
        );
        // Its template's Appearance, which names its state table (the area's load reads the template first).
        let appearance = paragon_data::templates::template_script(install, &format!("{}.utp", p.template))
            .and_then(|t| t.appearance);
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(paragon_core::math::Quat::from_array(p.orientation));
        }
        if let Some(m) = world.model_state_mut(id) {
            m.appearance = appearance.unwrap_or(0);
        }
        // With the install's tables, as the area's load restores one (area_contents.rs): the marker its state shows.
        crate::scripting::install_data::with_install_data(world, install, |f| {
            savegame::saved_objects::apply_placeable(f, id, p)
        });
    }
    for s in &saved.stores {
        let id = world.add_as(
            Some(s.id),
            ObjectType::Store,
            &s.tag,
            &s.template,
            area,
            paragon_core::math::Vec3::from_array(s.position),
        );
        let template = paragon_data::templates::store_template(install, &s.template);
        savegame::saved_objects::apply_store(
            &mut paragon_core::scripting::delivery::functions(world),
            id,
            template.as_ref(),
            s,
        );
    }
    for t in &saved.triggers {
        let id = world.add_as(
            Some(t.id),
            ObjectType::Trigger,
            &t.tag,
            &t.template,
            area,
            paragon_core::math::Vec3::from_array(t.position),
        );
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(paragon_core::math::Quat::from_array(t.orientation));
        }
        savegame::saved_objects::apply_saved(
            &mut paragon_core::scripting::delivery::functions(world),
            id,
            &savegame::SavedObject::Trigger(Box::new(t.clone())),
        );
    }
    for w in &saved.waypoints {
        let id = world.add_as(
            Some(w.id),
            ObjectType::Waypoint,
            &w.tag,
            &w.tag,
            area,
            paragon_core::math::Vec3::from_array(w.position),
        );
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(paragon_core::math::Quat::from_array(w.orientation));
        }
        savegame::saved_objects::apply_saved(
            &mut paragon_core::scripting::delivery::functions(world),
            id,
            &savegame::SavedObject::Waypoint(w.clone()),
        );
    }
    for a in &saved.aoe_objects {
        crate::scripting::install_data::with_install_data(world, install, |f| {
            savegame::area_overlay::restore_aoe(f, area, a)
        });
    }
    area
}

fn install() -> Option<(std::path::PathBuf, Arc<daolib_sys::Index>)> {
    let game = std::env::var_os("PARAGON_GAME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    game.join("bin_ship").exists().then_some(())?;
    let index = daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).ok()?;
    Some((game, Arc::new(index)))
}

/// A save of the original restored into the script world and captured again (the campaign, the hero, the party and the
/// area the party is in), with the world it was captured from.
fn captured(name: &str) -> Option<(Save, Vec<u8>, World)> {
    let (game, install) = install()?;
    let loaded = savegame::open(name).ok()?;
    let save = loaded.save.clone();
    let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
    let mut world = loaded.world(&game, &install, &talks, 0.0, None);
    let saved_area = save.area(&save.campaign.entry_area).expect("the entry area");
    let area = put_area(&mut world, &saved_area, &install);
    paragon_core::game::party::membership::adopt_party(&mut world, area);
    // The load's later steps: the saved events taken back, the saved selection applied (core's `save::game_load`).
    world.place_party_after_load(area, |_| {});
    let known = |id: u32| if world.get(id).is_some() { id } else { world.hero() };
    let (selected, leader) = (known(save.party.selected), known(save.party.leader));
    paragon_core::game::party::selection::restore_selected(&mut world, selected, leader);
    let mut again = capture(
        &world,
        Some(&save),
        &savegame::SaveTree::of(save.clone()),
        &Default::default(),
        &|_, _| None,
    )
    .expect("capture");
    // Laid over a file as a write over a base is (savewrite.rs: the areas held, the engine's quirks).
    crate::save::savewrite::with_areas(&mut again);
    crate::save::savewrite::quirks(&mut again, &|_| false);
    let original = std::fs::read(daolib_sys::save::find_save(name)?).expect("read");
    Some((again, original, world))
}

/// The capture written over `base` as a save's write writes it (savewrite.rs's `write_slot`): DAOLib's typed writer, then
/// each placeable's own struct by its class, then the world's story so far.
fn written(again: &Save, world: &World, base: &[u8]) -> Vec<u8> {
    let typed = again.write_original(base).expect("written");
    let placed = paragon_data::fields::write_placeables(&typed.bytes, world).expect("the placeables written");
    paragon_data::savegame::write_story_so_far(&placed, &world.interface().story_so_far).expect("the story written")
}

fn report(before: &Save, after: &Save) -> BTreeMap<String, (usize, String)> {
    let mut out = BTreeMap::new();
    model_diff(&whole(before), &whole(after), "", &mut out);
    eprintln!("{} differing fields", out.len());
    for (path, (n, example)) in &out {
        eprintln!("  {n:6} {path}   {example}");
    }
    out
}

fn keep(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("PARAGON_TEST_OUT") {
        // For tools/savediff.py: Paragon's write, beside the base.
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join(name), bytes).expect("write");
    }
}

/// The saves PARAGON_TEST_SAVE names (comma separated).
fn names() -> Vec<String> {
    std::env::var("PARAGON_TEST_SAVE")
        .map(|v| {
            v.split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Written over the file it was read from, with no play: nothing differs.
#[test]
fn a_save_restored_and_captured_is_the_save() {
    let mut wrong = Vec::new();
    for name in names() {
        let Some((again, original, world)) = captured(&name) else {
            continue;
        };
        let written = written(&again, &world, &original);
        keep("paragon.das", &written);
        eprintln!("{name}");
        // The story so far a load read (`SaveGame::ParseData` 0x006488A0 keeps the file's tree) is what the save writes.
        let story = |bytes: &[u8]| paragon_data::savegame::parse_with_story(bytes).expect("reads").1;
        if story(&written) != story(&original) {
            wrong.push(format!("{name}: the story so far"));
        }
        let out = report(
            &paragon_data::savegame::parse(&original).expect("base"),
            &paragon_data::savegame::parse(&written).expect("reads"),
        );
        wrong.extend(
            out.keys()
                .filter(|p| !KNOWN.iter().any(|k| p.starts_with(k)))
                .map(|p| format!("{name}: {p}")),
        );
    }
    assert!(wrong.is_empty(), "not written as read: {wrong:#?}");
}

/// Written over core's blank save, what a load needs of the file and the model holds is there: listed, not asserted yet
/// (the gaps are the ones #373 names).
#[test]
fn a_save_written_over_the_blank_is_listed_against_the_save() {
    for name in names() {
        let Some((again, original, world)) = captured(&name) else {
            continue;
        };
        let written = written(&again, &world, &daolib_sys::save::blank().expect("blank"));
        keep("blank.das", &written);
        eprintln!("{name}");
        report(
            &paragon_data::savegame::parse(&original).expect("base"),
            &paragon_data::savegame::parse(&written).expect("reads"),
        );
    }
}

/// The lists #373 asks of the switch to `.das`: a save written over core's blank and read again keeps, of what the JSON
/// writer keeps (the same capture through serde, read again), the journal, the plot actions, the world map's lists, the
/// explored map, the command lists and the AOEs. Every difference is printed; one under these prefixes fails the test.
#[test]
fn a_das_reloads_with_what_the_json_keeps() {
    // The lists the switch must not lose. (The story so far is `journal_conversations`.)
    const LISTS: &[&str] = &[
        ".campaign.journal_",
        ".campaign.plot_actions",
        ".campaign.world_map",
        ".campaign.plot_destinations",
        ".areas[].explored",
        ".areas[].aoe_objects",
        ".hero.commands",
        ".hero.current_command",
        ".party.pool[].commands",
        ".party.pool[].current_command",
        ".areas[].creatures[].commands",
        ".areas[].creatures[].current_command",
    ];
    // Left out: an area's `aoes`, the count of its AOE objects, which the file derives; and `current_subactions`, none in the
    // JSON where the file has an empty list, which both say as no command under way.
    let mut lost = Vec::new();
    for name in names() {
        let Some((again, _, world)) = captured(&name) else {
            continue;
        };
        // The JSON writer's file, read as a load reads it.
        let json = serde_json::to_vec(&again).expect("json");
        let from_json: Save = serde_json::from_slice(&json).expect("json reads");
        let written = written(&again, &world, &daolib_sys::save::blank().expect("blank"));
        eprintln!("{name}");
        let out = report(&from_json, &paragon_data::savegame::parse(&written).expect("reads"));
        lost.extend(
            out.keys()
                .filter(|p| LISTS.iter().any(|l| p.starts_with(l)) && !KNOWN.iter().any(|k| p.starts_with(k)))
                .map(|p| format!("{name}: {p}")),
        );
    }
    assert!(lost.is_empty(), "the .das loses what the JSON keeps: {lost:#?}");
}

/// What a capture is known to give differently from the file, by path prefix, with the reason (each a gap, listed on #373).
const KNOWN: &[&str] = &[
    // A map whose player pin names an area no pin of the game's data has is saved with none (the pin is looked up by its area
    // in the data, `World::read_world_map_from_save`).
    ".campaign.world_map_maps[].player",
    // A write adds the current module to the hero's list (GetModuleListWithCurrent 0x0062A3B0), as every save of the engine
    // does: a file that lacks it gains it.
    ".hero.module_names",
];

fn whole(save: &Save) -> serde_json::Value {
    let areas: Vec<_> = save.area_tags.iter().filter_map(|t| save.area(t)).collect();
    serde_json::json!({
        "campaign": save.campaign, "hero": save.hero, "party": save.party, "areas": areas,
        "events": save.events, "seconds": save.seconds_played, "timer": save.world_timer,
        "effect": save.next_effect_id,
    })
}
