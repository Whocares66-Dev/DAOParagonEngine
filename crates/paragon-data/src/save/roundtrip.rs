//! The round trip of a save of the original through Paragon's side with no game started (#373): a save read, its world
//! restored the way a load restores it (`world_from_save`, the area's objects put back from the file), captured again,
//! and the two models compared field by field. A field the reader drops or the capture rewrites shows as a difference.
//!
//! What this cannot cover is the host's own area load (the `.are`, Bevy's systems placing the objects): the objects
//! here are made straight from the saved structs, so a creature the file keeps and the area does not place is not
//! tested. The whole of it, including that, is the script over a running game's `paragon/save` (`tools/savediff.py`).
//!
//! PARAGON_TEST_SAVE names the save (`<character>/<slot>`, found as the game finds them: PARAGON_DOCUMENTS),
//! PARAGON_GAME the install; skipped where either is missing. Nothing of a game is in the repository.

use crate::save::capture::game_record::capture;
use crate::save::savegame;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{Save, SavedArea};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Select one key shared by both lists. A save may give maps and pins tags
/// but no IDs until registration. Compare the new IDs as fields in that case.
fn shared_key(a: &[serde_json::Value], b: &[serde_json::Value]) -> Option<&'static str> {
    ["id", "property", "tag", "guid", "resref", "name"]
        .into_iter()
        .find(|&field| {
            a.iter().chain(b).all(|v| {
                v.get(field)
                    .is_some_and(|k| k.is_string() || (k.is_number() && (field != "id" || k.as_u64() != Some(0))))
            })
        })
}

/// Repeated IDs must remain visible even when some other field is unique.
fn by_key<'a>(values: &'a [serde_json::Value], field: &str) -> Option<BTreeMap<String, &'a serde_json::Value>> {
    let mut keyed = BTreeMap::new();
    for value in values {
        let key = &value[field];
        if keyed.insert(key.to_string(), value).is_some() {
            return None;
        }
    }
    Some(keyed)
}

#[test]
fn reordered_stats_match_by_property_and_duplicate_objects_are_visible() {
    use serde_json::json;
    let before = json!([{"property": 51, "base": 1}]);
    let mut changes = BTreeMap::new();
    model_diff(
        &before,
        &json!([{"property": 49, "base": -97}, {"property": 51, "base": 1}]),
        ".stats",
        &mut changes,
    );
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[".stats[] only in the second"].0, 1);
    changes.clear();
    model_diff(
        &json!([{"id": 3}]),
        &json!([{"id": 3}, {"id": 3}]),
        ".items",
        &mut changes,
    );
    assert!(changes.contains_key(".items[] length 1 -> 2"));
}

#[test]
fn newly_assigned_map_ids_do_not_hide_pin_changes() {
    use serde_json::json;
    let mut changes = BTreeMap::new();
    model_diff(
        &json!([{"tag":"m","id":null,"pins":[{"id":null,"tag":"p","status":1}]}]),
        &json!([{"tag":"m","id":17,"pins":[{"id":18,"tag":"p","status":2}]}]),
        ".maps",
        &mut changes,
    );
    assert_eq!(changes[".maps[].id"].0, 1);
    assert_eq!(changes[".maps[].pins[].id"].0, 1);
    assert_eq!(changes[".maps[].pins[].status"].0, 1);
}

/// The fields at which two models differ, by path with the list indexes taken out, counted. A list of objects with an
/// id (or a tag, a name, a resref) is matched by it: a reordering is not a difference.
pub fn model_diff(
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
            if let Some(field) = shared_key(x, y)
                && let (Some(before), Some(mut after)) = (by_key(x, field), by_key(y, field))
            {
                for (key, v) in before {
                    match after.remove(&key) {
                        Some(w) => model_diff(v, w, &format!("{path}[]"), out),
                        None => out.entry(format!("{path}[] only in the first")).or_default().0 += 1,
                    }
                }
                if let Some(w) = after.values().next() {
                    let e = out.entry(format!("{path}[] only in the second")).or_default();
                    e.0 += after.len();
                    if e.1.is_empty() {
                        e.1 = w.to_string().chars().take(300).collect();
                    }
                }
                return;
            }
            if x.len() != y.len() {
                let e = out
                    .entry(format!("{path}[] length {} -> {}", x.len(), y.len()))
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

/// The objects of a saved area made in the script world under their ids and restored from their structs, as the area
/// load makes them from the `.are` and lays the save over them (`apply_saved`, `restore_aoe`, `apply_area_state`).
fn put_area(
    world: &mut World,
    saved: &SavedArea,
    raw: Option<&crate::fields::SavedFile>,
    install: &paragon_assets::Index,
) -> u32 {
    const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    let area = world.add_as(
        Some(saved.id),
        ObjectType::Area,
        &saved.tag,
        &saved.tag,
        2,
        paragon_core::math::Vec3::ZERO,
    );
    // The area's own variables from its `.are`, the file's over them, as the host's spawn_area does.
    let declared = crate::save::area::Area::read(install, &saved.tag).map_or_default(|a| a.declared_locals());
    if let Some(a) = world.script_state_mut(area) {
        a.locals = declared.clone();
    }
    savegame::area_overlay::apply_area_state(world, area, &saved.vars, &saved.effects);
    world.insert_declared_vars(area, declared);
    if let Some(min) = saved.min_creature_importance {
        world.set_min_importance(area, min);
    }
    world.restore_rooms_ever_seen(area, savegame::area_overlay::rooms_seen(saved));
    world
        .interface_mut()
        .explored
        .insert(saved.tag.to_ascii_lowercase(), saved.explored.clone());
    for c in &saved.creatures {
        let cid = c.id.unwrap_or(0);
        if world.get(cid).is_some() {
            continue;
        }
        let id = world.add_as(
            Some(cid),
            ObjectType::Creature,
            c.tag.as_deref().unwrap_or(""),
            c.template.as_deref().unwrap_or(""),
            area,
            paragon_core::math::Vec3::from_array(c.position.unwrap_or_default()),
        );
        crate::save::test_support::with_install_data(world, install, |f| {
            // Combatant type and inherited script names live on the UTC, not in the save.
            let utc = paragon_core::world::area::creature_file(c.template.as_deref().unwrap_or_default());
            if let Some(template) = f.game.tables.object_template(&utc) {
                paragon_core::world::objects::create::load_creature_template(
                    &mut f.game,
                    id,
                    &utc,
                    template,
                    paragon_core::game::abilities::giving::Acquisition::FromSave,
                );
            }
            savegame::saved_objects::apply_creature(f, id, c);
        });
    }
    for p in &saved.placeables {
        let p_tmpl = p.template.as_deref().unwrap_or("");
        let id = world.add_as(
            Some(p.id.unwrap_or(0)),
            ObjectType::Placeable,
            p.tag.as_deref().unwrap_or(""),
            p_tmpl,
            area,
            paragon_core::math::Vec3::from_array(p.position.unwrap_or_default()),
        );
        // Its template's Appearance, which names its state table (the area's load reads the template first).
        let utp = format!("{p_tmpl}.utp");
        let appearance = crate::templates::template_script(install, &utp).and_then(|t| t.appearance);
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(paragon_core::math::Quat::from_array(p.orientation.unwrap_or(IDENTITY)));
        }
        if let Some(m) = world.model_state_mut(id) {
            m.appearance = appearance.unwrap_or(0);
        }
        // With the install's tables, as the area's load restores one (area_contents.rs): the marker its state shows.
        crate::save::test_support::with_install_data(world, install, |f| {
            f.game.tables.with_template_fields(&utp, &mut |s| {
                paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, id, s);
            });
            savegame::saved_objects::apply_placeable(f, id, p, raw);
            paragon_core::world::objects::placeables::finish_load(&mut f.game, id);
        });
    }
    for s in &saved.stores {
        let s_tmpl = s.template.as_deref().unwrap_or("");
        let id = world.add_as(
            Some(s.id.unwrap_or(0)),
            ObjectType::Store,
            s.tag.as_deref().unwrap_or(""),
            s_tmpl,
            area,
            paragon_core::math::Vec3::from_array(s.position.unwrap_or_default()),
        );
        let template = crate::templates::store_template(install, s_tmpl);
        crate::save::test_support::with_install_data(world, install, |f| {
            savegame::saved_objects::apply_store(f, id, template.as_ref(), s);
        });
    }
    for t in &saved.triggers {
        let id = world.add_as(
            Some(t.id.unwrap_or(0)),
            ObjectType::Trigger,
            t.tag.as_deref().unwrap_or(""),
            t.template.as_deref().unwrap_or(""),
            area,
            paragon_core::math::Vec3::from_array(t.position.unwrap_or_default()),
        );
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(paragon_core::math::Quat::from_array(t.orientation.unwrap_or(IDENTITY)));
        }
        // Use the same trigger class and saved music units as the area loader.
        let trigger = savegame::area_overlay::saved_trigger(t);
        let mut state = paragon_core::world::objects::trigger::Trigger::made(trigger.class);
        if let paragon_core::world::objects::trigger::TriggerClass::MusicVolume(volume) = &mut state.class {
            *volume = trigger.music_volume();
        }
        world.insert_part(id, state);
        savegame::saved_objects::apply_saved(
            &mut paragon_core::scripting::delivery::functions(world),
            id,
            trigger.placed.saved.as_ref().unwrap(),
            None,
        );
    }
    for w in &saved.waypoints {
        let w_tag = w.tag.as_deref().unwrap_or("");
        let id = world.add_as(
            Some(w.id.unwrap_or(0)),
            ObjectType::Waypoint,
            w_tag,
            w_tag,
            area,
            paragon_core::math::Vec3::from_array(w.position.unwrap_or_default()),
        );
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(paragon_core::math::Quat::from_array(w.orientation.unwrap_or(IDENTITY)));
        }
        savegame::saved_objects::apply_saved(
            &mut paragon_core::scripting::delivery::functions(world),
            id,
            &savegame::SavedObject::Waypoint(w.clone()),
            None,
        );
    }
    for a in &saved.aoe_objects {
        crate::save::test_support::with_install_data(world, install, |f| {
            savegame::area_overlay::restore_aoe(f, area, a)
        });
    }
    area
}

/// A save of the original restored into the script world and captured again (the campaign, the hero, the party and the
/// area the party is in), with the bytes of the original file.
fn captured(name: &str) -> Option<(Save, Vec<u8>)> {
    let game = crate::test_support::game()?;
    let loaded = savegame::open(name, |_| {}).unwrap_or_else(|err| panic!("{name}: {err}"));
    let save = loaded.save;
    let campaign = super::campaign::normalize_index_campaign(&save.campaign.resource);
    let cache = std::env::temp_dir().join("paragon-index");
    let install =
        Arc::new(paragon_assets::Index::build_for_campaign(&game, None, Some(&cache), &campaign).expect("index"));
    let (talks, _) = crate::talk_tables::Talks::new(install.clone());
    let mut world = crate::save::test_support::world_from_save(&game, &install, &talks, &save);
    let saved_area = save.area(&save.campaign.entry_area).expect("the entry area");
    let kept = super::capture::looping::loaded_rows(&save, Some(saved_area));
    let area = put_area(&mut world, saved_area, Some(&loaded.raw), &install);
    paragon_core::world::transition::place_party(
        &mut world,
        area,
        paragon_core::world::transition::PartyPlacing::Loaded,
    );
    // The load's later steps: the saved events taken back, the saved selection applied (core's `save::game_load`).
    world.place_party_after_load(area, |_| {});
    let known = |id: u32| if world.get(id).is_some() { id } else { world.hero() };
    let party = save.party.as_ref();
    let (selected, leader) = (
        known(party.map_or(0, |p| p.selected)),
        known(party.and_then(|p| p.leader).unwrap_or(0)),
    );
    paragon_core::game::party::selection::restore_selected(&mut world, selected, leader);
    let mut again = capture(
        &world,
        Some(&save),
        &savegame::SaveTree::of_file(save.clone(), loaded.raw.clone()),
        &Default::default(),
        &|_, _| None,
    )
    .expect("capture");
    super::capture::looping::LoopingNow::of(world.ecs(), &kept).apply_save(&mut again);
    // Laid over a file as a write over a base is (savewrite.rs: the engine's quirks).
    crate::save::savewrite::quirks(&mut again, &|_| false);
    let original = std::fs::read(paragon_assets::save::find_save(name).expect("opened save")).expect("read");
    Some((again, original))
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
    std::env::var("PARAGON_TEST_SAVE").map_or_default(|v| {
        v.split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect()
    })
}

/// Written over the file it was read from, with no play: nothing differs.
#[test]
fn a_save_restored_and_captured_is_the_save() {
    let mut wrong = Vec::new();
    for name in names() {
        let Some((again, original)) = captured(&name) else {
            continue;
        };
        let written = again.write_original(&original).expect("written").bytes;
        keep("paragon.das", &written);
        eprintln!("{name}");
        let original = crate::savegame::parse(&original).expect("base");
        let written = crate::savegame::parse(&written).expect("reads");
        if written.story != original.story {
            wrong.push(format!("{name}: the story so far"));
        }
        let out = report(&original, &written);
        wrong.extend(
            out.keys()
                .filter(|p| !KNOWN.iter().any(|k| p.starts_with(k)))
                .map(|p| format!("{name}: {p}")),
        );
    }
    assert!(wrong.is_empty(), "not written as read: {wrong:#?}");
}

/// A save written over core's blank `.das` and read again keeps the journal, the plot actions, the world map's lists,
/// the explored map, the command lists and the AOEs that capture produced. Every difference is printed; one under these
/// prefixes fails the test.
#[test]
fn a_das_over_blank_reloads_with_every_captured_list() {
    // The lists that must survive a `.das` write over blank. (The story so far is `journal_conversations`.)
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
    // Left out: an area's `aoes`, the count of its AOE objects, which the file derives; and `current_subactions`, none
    // when absent where the file has an empty list, which both say as no command under way.
    let mut lost = Vec::new();
    for name in names() {
        let Some((again, _)) = captured(&name) else {
            continue;
        };
        let written = again
            .write_original(&paragon_formats::save::blank())
            .expect("written")
            .bytes;
        keep("blank.das", &written);
        eprintln!("{name}");
        let out = report(&again, &crate::savegame::parse(&written).expect("reads"));
        lost.extend(
            out.keys()
                .filter(|p| LISTS.iter().any(|l| p.starts_with(l)) && !KNOWN.iter().any(|k| p.starts_with(k)))
                .map(|p| format!("{name}: {p}")),
        );
    }
    assert!(lost.is_empty(), "the .das loses captured lists: {lost:#?}");
}

/// What a capture is known to give differently from the file, by path prefix, with the reason (each a gap, listed on
/// #373).
const KNOWN: &[&str] = &[
    // A map whose player pin names an area no pin of the game's data has is saved with none (the pin is looked up by
    // its area in the data, `World::read_world_map_from_save`).
    ".campaign.world_map.maps[].player_area",
    // A write adds the current module to the hero's list (GetModuleListWithCurrent 0x0062A3B0), as every save of the
    // engine does: a file that lacks it gains it.
    ".hero.module_names",
];

fn whole(save: &Save) -> serde_json::Value {
    let areas: Vec<_> = save.areas.iter().filter(|a| a.used()).collect();
    serde_json::json!({
        "campaign": save.campaign, "hero": save.hero, "party": save.party, "areas": areas,
        "events": save.events, "seconds": save.seconds_played, "timer": save.world_timer,
        "effect": save.next_effect_id_or_default(),
    })
}
