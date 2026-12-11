//! A saved game of the original, read into Paragon's model by paragon-data's `savegame` (over paragon-formats' reader)
//! and written by DAOLib's typed writer (#221), over one of the profile's saves: PARAGON_TEST_SAVE names it
//! (`<character>/<slot>`); skipped where it is not set or there is no such save. Moved from paragon-assets's tests when the
//! reading left it (#565): the writer's tests read back what it wrote.

use paragon_assets::save::find_save;
use paragon_data::savegame;
use paragon_formats::save::{Meta, Save};

fn the_save() -> Option<std::path::PathBuf> {
    std::env::var("PARAGON_TEST_SAVE").ok().and_then(|n| find_save(&n))
}

/// The save's area of the same tag replaced by `area`: a save read holds every area it keeps.
fn put_area(save: &mut Save, area: paragon_formats::save::SavedArea) {
    let held = save
        .areas
        .iter_mut()
        .find(|a| a.tag.eq_ignore_ascii_case(&area.tag))
        .expect("the area is held");
    *held = area;
}

#[test]
fn a_save_of_the_original_reads() {
    let Some(path) = the_save() else {
        return;
    };
    let save = savegame::open(&path).expect("save");
    assert!(!save.campaign.entry_area.is_empty());
    assert!(
        save.area_tags()
            .any(|t| t.eq_ignore_ascii_case(&save.campaign.entry_area))
    );
    let hero = save.hero.as_ref().expect("hero");
    assert_eq!(hero.template.as_deref(), Some("default_player"));
    assert_eq!(hero.tag.as_deref(), Some("player"));
    assert!(!hero.equipment.as_deref().unwrap_or_default().is_empty());
    assert!(!hero.stats.is_empty());
    assert!(!hero.morph.is_empty());
    assert!(!save.party.as_ref().expect("party").plots.is_empty());
    let area = save.area(&save.campaign.entry_area).expect("area");
    assert!(!area.creatures.is_empty());
    assert!(area.creatures.iter().all(|c| c.id.unwrap_or(0) != 0));
}

/// What core's reader gives beyond the first test: the hero's own name, the area looked up whatever its case, the
/// area map and the journal's map fields, and the stats of a creature that has them.
#[test]
fn the_typed_reader_gives_the_rest_of_the_save() {
    let Some(path) = the_save() else {
        return;
    };
    let save = savegame::open(&path).expect("save");
    let hero = save.hero.as_ref().expect("hero");
    let party = save.party.as_ref().expect("party");
    // The hero's name is the save's own text (the player typed it): core keeps the string reference only.
    assert!(hero.name.as_ref().is_some_and(|n| !n.is_empty()));
    assert!(hero.has_stats);
    assert!(
        hero.stats.iter().any(|s| s.current.is_some()),
        "a depletable's current value"
    );
    assert!(party.pool.iter().all(|m| m.id.unwrap_or(0) != 0));
    // The hero's portrait camera (SavegamePlayerPortrait*): a distance in the range of creation's slider, 0.5 to 0.72,
    // and only the hero's.
    let portrait = hero.portrait.expect("the hero's portrait camera");
    assert!(
        portrait.distance.is_some_and(|d| (0.5..=0.72).contains(&d)),
        "{portrait:?}"
    );
    assert!(party.pool.iter().all(|m| m.portrait.is_none()));
    assert!(save.last_object_id() > 0);
    assert!(save.next_effect_id_or_default() > 0);
    let tag = save.campaign.entry_area.to_ascii_uppercase();
    let area = save.area(&tag).expect("an area is found whatever the case of its tag");
    assert!(area.id != u32::MAX && area.id != 0);
    // The kept areas all read, and the explored grid is in bytes where the save has one.
    let mut explored = 0;
    for a in &save.areas {
        if a.used() {
            explored += usize::from(!a.explored.is_empty());
        }
    }
    assert!(explored > 0, "some area has a map");
}

/// What core's reader gives of the creatures' commands and tactics and of the game state (the clocks and the event
/// queue): the party's tactics have rows, a queued event is due on a day of the world timer, and the commands read with
/// their data.
#[test]
fn the_save_carries_commands_tactics_and_the_clock() {
    let Some(path) = the_save() else {
        return;
    };
    let save = savegame::open(&path).expect("save");
    // The world timer is a day and the milliseconds into it; every save seen has a day well past 0.
    assert!(
        save.world_timer.0 > 0 && save.world_timer.1 >= 0,
        "{:?}",
        save.world_timer
    );
    assert!(save.seconds_played >= 0);
    for e in &save.events {
        assert!(e.day >= save.world_timer.0 - 1 && e.id != 0, "{e:?}");
    }
    let party_rec = save.party.as_ref().expect("party");
    let party: Vec<_> = save.hero.iter().chain(&party_rec.pool).collect();
    let with_tactics: Vec<_> = party.iter().filter_map(|c| c.tactics.as_ref()).collect();
    if party_rec
        .pool
        .iter()
        .any(paragon_formats::save::SavedCreature::in_party)
    {
        assert!(!with_tactics.is_empty(), "a party member has a tactics table");
    }
    assert!(with_tactics.iter().all(|t| !t.entries.is_empty()));
    // A command is its type and its parameter block; the hero's wait of every save is 1000 ms or 2000 in one.
    let commands = party
        .iter()
        .flat_map(|c| c.current_command.iter().chain(&c.commands))
        .count();
    let area = save.area(&save.campaign.entry_area).expect("area");
    let of_area = area
        .creatures
        .iter()
        .flat_map(|c| c.current_command.iter().chain(&c.commands))
        .count()
        + area
            .placeables
            .iter()
            .flat_map(|p| p.current_command.iter().chain(&p.commands))
            .count();
    println!("{commands} commands in the party, {of_area} in the entry area");
    for c in party
        .iter()
        .flat_map(|c| c.current_command.iter().chain(&c.commands))
        .chain(
            area.creatures
                .iter()
                .flat_map(|c| c.current_command.iter().chain(&c.commands)),
        )
    {
        assert!(c.kind != 0, "{c:?}");
    }
}

#[test]
fn a_saves_metadata_reads() {
    let Some(path) = the_save() else {
        return;
    };
    let Ok(bytes) = std::fs::read(path.with_extension("das.met")) else {
        return;
    };
    let meta = savegame::meta(&bytes).expect("metadata");
    assert!(meta.level >= 1);
    assert!(!meta.character.is_empty());
}

/// A save read and written back over its own file with nothing changed (DAOLib's writer, #221), through the model
/// and the shim's views, into a temp folder, never the profile: how close the bytes come, and that it reads again.
#[test]
fn a_save_written_unchanged_reads_the_same() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let save = savegame::parse(&original).expect("save");
    let written = save.write_original(&original).expect("written");
    eprintln!(
        "unchanged: {} bytes against {}, created {}, removed {}, renumbered {}, unwritten {}, duplicates {}\n{}",
        written.bytes.len(),
        original.len(),
        written.created,
        written.removed,
        written.renumbered,
        written.unwritten,
        written.duplicate_ids.len(),
        written.report
    );
    let dir = std::env::temp_dir().join("paragon-save-writer-test");
    std::fs::create_dir_all(&dir).expect("dir");
    let out = dir.join("unchanged.das");
    std::fs::write(&out, &written.bytes).expect("write");
    let again = savegame::open(&out).expect("the written save reads");
    assert_eq!(again.campaign.entry_area, save.campaign.entry_area);
    let (again_hero, save_hero) = (again.hero.as_ref().unwrap(), save.hero.as_ref().unwrap());
    assert_eq!(again_hero.id, save_hero.id);
    assert_eq!(again_hero.position, save_hero.position);
    assert_eq!(again_hero.portrait, save_hero.portrait);
    assert_eq!(
        again.party.as_ref().unwrap().pool.len(),
        save.party.as_ref().unwrap().pool.len()
    );
    assert_eq!(
        again.area_tags().collect::<Vec<_>>(),
        save.area_tags().collect::<Vec<_>>()
    );
    assert_eq!(written.created, 0);
    assert_eq!(written.removed, 0);
    assert!(
        written.bytes == original,
        "an unchanged save is written back byte for byte"
    );
    let differing = written.bytes.iter().zip(&original).filter(|(a, b)| a != b).count();
    eprintln!(
        "{differing} bytes differ in the first {} of both",
        written.bytes.len().min(original.len())
    );
}

/// A change in the model reaches the file: the hero moved, a plot flag set, an item added.
#[test]
fn a_changed_model_is_written() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let hero = save.hero.as_mut().expect("hero");
    if let Some(pos) = hero.position.as_mut() {
        pos[0] += 3.0;
    }
    if let Some(p) = save.party.as_mut().and_then(|p| p.plots.first_mut()) {
        p.words[0] ^= 1;
    }
    let bp = hero.backpack.get_or_insert_with(Vec::new);
    let mut item = bp.first().cloned().unwrap_or_default();
    item.id = Some(0);
    item.template = Some("gen_im_misc_deed".into());
    item.tag = Some("gen_im_misc_deed".into());
    item.stack = Some(1);
    bp.push(item);
    let written = save.write_original(&original).expect("written");
    let again = savegame::parse(&written.bytes).expect("reads");
    assert!(
        (again.hero.as_ref().unwrap().position.unwrap()[0] - save.hero.as_ref().unwrap().position.unwrap()[0]).abs()
            < 1e-4
    );
    assert_eq!(
        again.party.as_ref().unwrap().plots[0].words[0],
        save.party.as_ref().unwrap().plots[0].words[0]
    );
    eprintln!("changed: {}\n{}", written.report, written.duplicate_ids.len());
}

/// The approval list is the model's: a record changed, one added and one dropped come back as written, with the
/// description (APRV's Desc), in memory only.
#[test]
fn the_approval_list_is_written_as_given() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let party = save.party.as_mut().expect("party");
    eprintln!("approvals read: {:?} {:?}", party.approval, party.approval_desc);
    let first = party.approval.first().map(|a| a.0);
    party.approval = vec![(0x1234, 42), (0x5678, -17)];
    party.approval_desc = vec![(0x5678, 99)];
    let written = save.write_original(&original).expect("written");
    let again = savegame::parse(&written.bytes).expect("reads");
    let again_party = again.party.as_ref().expect("party");
    assert_eq!(again_party.approval, vec![(0x1234, 42), (0x5678, -17)]);
    assert_eq!(again_party.approval_desc, vec![(0x5678, 99)]);
    let _ = first;
}

/// The fields at which two models differ, by path (arrays of objects by their id, tag or place), counted by the path
/// with its indices taken out.
fn model_diff(
    a: &serde_json::Value,
    b: &serde_json::Value,
    path: &str,
    out: &mut std::collections::BTreeMap<String, usize>,
) {
    use serde_json::Value;
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => model_diff(v, w, &format!("{path}.{k}"), out),
                    None => *out.entry(format!("{path}.{k} (gone)")).or_default() += 1,
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            // Objects with an id, or a name, are paired by it (a list's order is not a field).
            let key = |v: &Value| {
                let o = v.as_object()?;
                ["id", "name", "tag", "guid", "resref"]
                    .iter()
                    .find_map(|k| o.get(*k).filter(|v| !v.is_null() && v.as_u64() != Some(0)))
                    .map(ToString::to_string)
            };
            let keys: Vec<Option<String>> = x.iter().map(key).collect();
            let unique = keys.iter().all(Option::is_some) && {
                let mut k: Vec<_> = keys.iter().flatten().collect();
                k.sort();
                k.dedup();
                k.len() == keys.len()
            };
            if unique {
                let mut gone = 0;
                for (v, k) in x.iter().zip(&keys) {
                    match y.iter().find(|w| key(w) == *k) {
                        Some(w) => model_diff(v, w, &format!("{path}[]"), out),
                        None => gone += 1,
                    }
                }
                if gone > 0 {
                    *out.entry(format!("{path}[] gone from the other")).or_default() += gone;
                }
                let new = y.iter().filter(|w| !keys.contains(&key(w))).count();
                if new > 0 {
                    if path.ends_with("vars") && std::env::var_os("PARAGON_TEST_VARS").is_some() {
                        for w in y.iter().filter(|w| !keys.contains(&key(w))) {
                            eprintln!("    new var {path}: {w}");
                        }
                    }
                    *out.entry(format!("{path}[] only in the other")).or_default() += new;
                }
                return;
            }
            if x.len() != y.len() {
                *out.entry(format!("{path}[] length {} -> {}", x.len().min(9), y.len().min(9)))
                    .or_default() += 1;
            }
            for (v, w) in x.iter().zip(y) {
                model_diff(v, w, &format!("{path}[]"), out);
            }
        }
        _ if a != b => *out.entry(path.to_owned()).or_default() += 1,
        _ => {}
    }
}

fn whole(save: &Save) -> serde_json::Value {
    let areas: Vec<_> = save.areas.iter().filter(|a| a.used()).collect();
    serde_json::json!({
        "campaign": save.campaign, "hero": save.hero, "party": save.party, "areas": areas,
        "events": save.events, "seconds": save.seconds_played, "timer": save.world_timer,
        "effect": save.next_effect_id_or_default(), "last": save.last_object_id(),
    })
}

/// What the unchanged write changes, field by field: the model of the file read again against the original's.
#[test]
fn the_unchanged_write_differs_in_these_fields() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let save = savegame::parse(&original).expect("save");
    let written = save.write_original(&original).expect("written");
    let again = savegame::parse(&written.bytes).expect("reads");
    let mut out = std::collections::BTreeMap::new();
    model_diff(&whole(&save), &whole(&again), "", &mut out);
    eprintln!("{} differing fields", out.len());
    for (path, n) in &out {
        eprintln!("  {n:6} {path}");
    }
}

/// Two saves' models compared field by field: PARAGON_TEST_SAVE and the file PARAGON_TEST_OTHER (a `.das`, such as
/// one Paragon wrote over it).
#[test]
fn another_save_differs_in_these_fields() {
    let (Some(path), Ok(other)) = (the_save(), std::env::var("PARAGON_TEST_OTHER")) else {
        return;
    };
    let a = savegame::open(&path).expect("save");
    let b = savegame::open(std::path::Path::new(&other)).expect("other");
    let mut out = std::collections::BTreeMap::new();
    model_diff(&whole(&a), &whole(&b), "", &mut out);
    eprintln!("{} differing fields", out.len());
    for (path, n) in &out {
        eprintln!("  {n:6} {path}");
    }
}

/// The metadata written through core's SaveMeta::Write: unchanged it is the file, changed it takes the four fields and
/// keeps the rest (class, race, background, the two fields the load screen needs).
#[test]
fn a_saves_metadata_is_written_over_its_file() {
    let Some(path) = the_save() else {
        return;
    };
    let Ok(bytes) = std::fs::read(path.with_extension("das.met")) else {
        return;
    };
    let meta = savegame::meta(&bytes).expect("metadata");
    assert_eq!(
        meta.write(Some(&bytes)).expect("written"),
        bytes,
        "unchanged is byte for byte"
    );
    let mut changed = savegame::meta(&bytes).unwrap();
    changed.seconds_played += 3600;
    changed.level += 2;
    changed.name = "A longer name than the file had".into();
    let out = changed.write(Some(&bytes)).expect("written");
    let again = savegame::meta(&out).expect("reads");
    assert_eq!(
        (again.seconds_played, again.level, again.name.as_str()),
        (changed.seconds_played, changed.level, changed.name.as_str())
    );
    assert_eq!(
        (
            again.class,
            again.gender,
            again.race,
            again.background,
            &again.area,
            &again.character
        ),
        (
            meta.class,
            meta.gender,
            meta.race,
            meta.background,
            &meta.area,
            &meta.character
        )
    );
}

/// The event queue written is the model's: a plain event built, a script event with its payload, the others removed.
#[test]
fn the_event_queue_written_is_the_models() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    eprintln!("events in the file: {}", save.events.len());
    let hero_id = save.hero.as_ref().and_then(|h| h.id).unwrap_or(0);
    save.events.clear();
    save.events.push(paragon_formats::save::SavedEvent {
        kind: "EBAS".into(),
        day: 450_280,
        time: 7_199_000,
        caller: hero_id,
        target: hero_id,
        id: 7,
        script: None,
    });
    save.events.push(paragon_formats::save::SavedEvent {
        kind: "ESCR".into(),
        day: 450_281,
        time: 12_000,
        caller: hero_id,
        target: hero_id,
        id: 10,
        script: Some(paragon_formats::save::SavedScriptEvent {
            kind: 1001,
            creator: hero_id,
            target: hero_id,
            script: "my_script".into(),
            data: Default::default(),
        }),
    });
    let written = save.write_original(&original).expect("written");
    let again = savegame::parse(&written.bytes).expect("reads");
    assert_eq!(again.events.len(), 2, "{}", written.report);
    assert_eq!(
        (again.events[0].id, again.events[0].day, again.events[0].time),
        (7, 450_280, 7_199_000)
    );
    assert!(again.events[0].script.is_none());
    let s = again.events[1].script.as_ref().expect("the payload");
    assert_eq!((again.events[1].id, s.kind, s.script.as_str()), (10, 1001, "my_script"));
}

/// A creature made with changed stats gets the full element (issue #145): its health, taken from a real one's kinds.
#[test]
fn a_made_creatures_stats_are_written_in_full() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let tag = save.campaign.entry_area.clone();
    let mut area = save.area(&tag).expect("area").clone();
    let Some(mut made) = area
        .creatures
        .iter()
        .find(|c| c.has_stats && c.stats.iter().any(|s| s.current.is_some()))
        .cloned()
    else {
        return;
    };
    let old = area.creatures.iter().filter_map(|c| c.id).max().unwrap();
    made.id = Some(0);
    made.tag = Some("made_for_the_test".into());
    let health = made.stats.iter().position(|s| s.current.is_some()).unwrap();
    made.stats[health].current = Some(7.0);
    let property = made.stats[health].property;
    area.creatures.push(made);
    put_area(&mut save, area);
    let written = save.write_original(&original).expect("written");
    eprintln!("{}", written.report);
    let again = savegame::parse(&written.bytes).expect("reads");
    let area = again.area(&tag).expect("area");
    let c = area
        .creatures
        .iter()
        .find(|c| c.tag.as_deref() == Some("made_for_the_test"))
        .expect("made");
    assert!(c.id.unwrap_or(0) > old.min(1) && c.has_stats);
    let s = c.stats.iter().find(|s| s.property == property).expect("the property");
    assert_eq!(s.current, Some(7.0));
    assert!(c.stats.len() > 1);
}

/// A store of the save round-trips through the model (issue #154): its money, marks and buy lists changed, an item sold
/// to it added and one bought from it taken out are what the written file reads back; the file's other stores stay.
#[test]
fn a_changed_store_is_written() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let Some(mut area) = save
        .areas
        .iter()
        .filter(|a| a.used())
        .find(|a| a.stores.iter().any(|s| !s.items.is_empty()))
        .cloned()
    else {
        eprintln!("no store with items in this save");
        return;
    };
    let tag = area.tag.clone();
    let stores = area.stores.len();
    let s = area.stores.iter_mut().find(|s| !s.items.is_empty()).unwrap();
    let store_tag = match s.tag.as_deref() {
        Some(t) if !t.is_empty() => t.to_owned(),
        _ => s.template.clone().unwrap_or_default(),
    };
    eprintln!(
        "{tag}: {stores} stores; {store_tag} gold {:?} up {:?} down {:?}, {} items",
        s.gold,
        s.markup,
        s.markdown,
        s.items.len()
    );
    let gone = s.items.remove(0).id;
    let mut sold = s.items[0].clone();
    sold.id = Some(0);
    sold.template = Some("gen_im_misc_deed".into());
    sold.tag = Some("store_test_sold".into());
    sold.stack = Some(1);
    s.items.push(sold);
    s.gold = Some(12_345);
    s.markup = Some(150);
    s.markdown = Some(50);
    s.will_not_buy = vec![3, 4];
    let left = s.items.len();
    put_area(&mut save, area);
    let written = save.write_original(&original).expect("written");
    let again = savegame::parse(&written.bytes).expect("reads");
    let area = again.area(&tag).expect("area");
    assert_eq!(area.stores.len(), stores);
    let s = area
        .stores
        .iter()
        .find(|s| {
            s.tag.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(&store_tag))
                || s.template
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(&store_tag))
        })
        .expect("the store");
    assert_eq!((s.gold, s.markup, s.markdown), (Some(12_345), Some(150), Some(50)));
    assert_eq!(s.will_not_buy, [3, 4]);
    assert_eq!(s.items.len(), left);
    assert!(s.items.iter().all(|i| i.id != gone));
    assert!(
        s.items
            .iter()
            .any(|i| i.tag.as_deref() == Some("store_test_sold") && i.id.unwrap_or(0) != 0)
    );
}

/// A pin's "activated once" flag (field 16792, the pin's +0x1B8) is read, and written back as changed: flipped on the first pin,
/// it reads flipped from the written file, the rest as they were.
#[test]
fn a_pins_activated_flag_round_trips() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let before = save.campaign.world_map_activated.clone();
    let Some((map, tag, _)) = save.campaign.world_map_pins.first().cloned() else {
        return;
    };
    // Unchanged it reads back the same.
    let same = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(same.campaign.world_map_activated, before);
    let mut flipped = before;
    match flipped.iter().position(|(m, t)| *m == map && *t == tag) {
        Some(at) => _ = flipped.remove(at),
        None => flipped.push((map, tag)),
    }
    save.campaign.world_map_activated = flipped.clone();
    let again = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    let mut got = again.campaign.world_map_activated;
    let mut want = flipped;
    got.sort();
    want.sort();
    assert_eq!(got, want);
}

/// Each map's player pin and route (16785, 16796, 16797) are read, and written back as changed: the first map given a route
/// and another player area reads them from the written file, the other maps as they were.
#[test]
fn a_maps_route_round_trips() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let before = save.campaign.world_map_maps.clone();
    let Some(first) = before.first() else {
        return;
    };
    let same = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(same.campaign.world_map_maps, before);
    let changed = paragon_formats::save::SavedWorldMapMap {
        tag: first.tag.clone(),
        player: "lot100ar_lothering".into(),
        before: vec![(1.0, 2.0), (3.5, 4.0)],
        after: vec![(5.0, 6.0)],
    };
    save.campaign.world_map_maps[0] = changed.clone();
    let again = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(again.campaign.world_map_maps[0], changed);
    assert_eq!(again.campaign.world_map_maps[1..], before[1..]);
}

/// The world map's secondary map (16782, #295) reads from the save, is written back as it was, and a changed one comes back
/// (Lyna/Slot_71, in Denerim: primary "denerim", secondary "wide_open_world").
#[test]
fn the_world_maps_secondary_map_round_trips() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    eprintln!(
        "world map: primary {:?}, secondary {:?}",
        save.campaign.world_map, save.campaign.world_map_secondary
    );
    let same = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(same.campaign.world_map_secondary, save.campaign.world_map_secondary);
    save.campaign.world_map_secondary = "wm_test".into();
    let again = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(again.campaign.world_map_secondary, "wm_test");
}

/// A world map pin's activated-once flag (16792) round-trips through `.das` over blank.
#[test]
fn a_pins_activated_flag_round_trips_in_das() {
    let mut save = Save::from_parts(
        paragon_formats::save::SavedCampaign {
            world_map: "wm_wow".into(),
            world_map_maps: vec![paragon_formats::save::SavedWorldMapMap {
                tag: "wm_wow".into(),
                ..Default::default()
            }],
            world_map_pins: vec![("wm_wow".into(), "wml_wow_camp".into(), 2)],
            world_map_activated: vec![("wm_wow".into(), "wml_wow_camp".into())],
            ..Default::default()
        },
        Default::default(),
        Default::default(),
        Vec::new(),
        0,
        0,
    );
    let blank = paragon_formats::save::blank();
    let written = save.write_original(&blank).expect("written");
    let back = savegame::parse(&written.bytes).expect("reads");
    assert_eq!(
        back.campaign.world_map_activated,
        vec![("wm_wow".into(), "wml_wow_camp".into())]
    );
    save.campaign.world_map_activated = Vec::new();
    let cleared = save.write_original(&blank).expect("written");
    let back = savegame::parse(&cleared.bytes).expect("reads");
    assert_eq!(back.campaign.world_map_activated, Vec::<(String, String)>::new());
}

/// With no original, the metadata is written over core's blank one and every field the load list shows is set.
#[test]
fn blank_metadata_takes_every_field_it_is_given() {
    let meta = Meta {
        area: "Castle Cousland".into(),
        character: "Lyna".into(),
        name: "A save".into(),
        seconds_played: 27,
        level: 3,
        class: 1,
        gender: 2,
        race: 3,
        background: 5,
        // The blank's story, none: a write leaves the file's.
        story: String::new(),
        // The blank's: a single-player save's module list and its overrides, which a write leaves as the file has them.
        modules: "single player;".into(),
        module_overrides: "SP;".into(),
    };
    let out = meta.write(None).expect("written");
    let again = savegame::meta(&out).expect("reads");
    assert_eq!(again, meta);
}

/// Every `.das` under the folder PARAGON_TEST_SAVES names (a scratch copy of saves, from any number of characters, in
/// any area) read and written back with nothing changed: core's round trip (`Read`, then `Write` over the same bytes)
/// is byte for byte the file, and a `.das.met` beside it likewise. Skipped where the variable is not set.
#[test]
fn every_save_in_a_folder_is_written_back_byte_for_byte() {
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("das")) {
                out.push(p);
            }
        }
    }

    let Some(root) = std::env::var_os("PARAGON_TEST_SAVES") else {
        return;
    };
    let mut saves = Vec::new();
    files(std::path::Path::new(&root), &mut saves);
    saves.sort();
    let mut bad = Vec::new();
    for path in &saves {
        let original = std::fs::read(path).expect("read");
        // As a save's write writes it (savewrite.rs's `write_slot`): single-pass write with story carried directly.
        let written = savegame::parse_with_story(&original).and_then(|(mut s, story)| {
            s.story = Some(savegame::story_for_file(&story));
            s.write_original(&original)
        });
        match written {
            Ok(w) if w.bytes == original => {}
            Ok(w) => bad.push(format!(
                "{}: {} bytes against {}, differ at {:x?} (offset, written, original)",
                path.display(),
                w.bytes.len(),
                original.len(),
                w.bytes
                    .iter()
                    .zip(&original)
                    .enumerate()
                    .filter(|(_, (a, b))| a != b)
                    .take(8)
                    .map(|(i, (a, b))| (i, *a, *b))
                    .collect::<Vec<_>>()
            )),
            Err(e) => bad.push(format!("{}: {e}", path.display())),
        }
        let met = path.with_extension("das.met");
        if let Ok(meta) = std::fs::read(&met) {
            let model = savegame::meta(&meta).expect("meta");
            let back = model.write(Some(&meta));
            match back {
                Ok(b) if b == meta => {}
                Ok(b) => bad.push(format!("{}: {} bytes against {}", met.display(), b.len(), meta.len())),
                Err(e) => bad.push(format!("{}: {e}", met.display())),
            }
        }
    }
    eprintln!("{} saves", saves.len());
    assert!(bad.is_empty(), "not written back as read:\n{}", bad.join("\n"));
}

/// The story so far (16008) of every `.das` under PARAGON_TEST_SAVES (a scratch copy of saves, never the player's profile):
/// read and written back over its own file it is the file byte for byte; a level-up and an event appended (as
/// `RecordStorySoFarLevelUp` 0x00646740 and `ForScript_LogStoryEvent` 0x00643BF0 append them) read back after the saved
/// ones, and the grown file written again with the same story is unchanged. At least one save has a story to read.
#[test]
fn every_saves_story_so_far_round_trips() {
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("das")) {
                out.push(p);
            }
        }
    }

    use paragon_core::save::story_so_far::{StoryEvent, StoryItem, StoryLevelUp};
    let Some(root) = std::env::var_os("PARAGON_TEST_SAVES") else {
        return;
    };
    let mut saves = Vec::new();
    files(std::path::Path::new(&root), &mut saves);
    let mut told = 0;
    for path in &saves {
        let original = std::fs::read(path).expect("read");
        let Ok((mut save, story)) = savegame::parse_with_story(&original) else {
            continue;
        };
        told += usize::from(!story.events.is_empty() || !story.level_ups.is_empty());
        save.story = Some(savegame::story_for_file(&story));
        let same = save.write_original(&original).expect("written").bytes;
        assert!(
            same == original,
            "{}: the story written back changed the file",
            path.display()
        );
        let mut grown = story;
        grown.level_ups.push(StoryLevelUp {
            id: 100_099,
            level: 99,
            area: "Ostagar".into(),
            talents: vec![1, 2],
            attributes: vec![(10, 1); 6],
            equipment: vec![StoryItem {
                slot: 4,
                resref: "gen_im_arm_cht_lgt_ltr".into(),
                stack: 1,
                properties: vec![(1004, 3)],
            }],
            ..Default::default()
        });
        grown.events.push(StoryEvent {
            id: 7,
            play_time: 1,
            logged_at: 2,
            screenshot: String::new(),
        });
        save.story = Some(savegame::story_for_file(&grown));
        let bytes = save.write_original(&original).expect("grown").bytes;
        assert_eq!(
            savegame::parse_with_story(&bytes).expect("reads").1,
            grown,
            "{}",
            path.display()
        );
        assert!(
            save.write_original(&bytes).expect("again").bytes == bytes,
            "{}: written again",
            path.display()
        );
    }
    assert!(
        saves.is_empty() || told > 0,
        "no save under the folder has a story to read"
    );
}

/// Every variable list of every `.das` under PARAGON_TEST_SAVES (a scratch copy of saves, never the player's profile) that
/// the exe wrote into an empty list, read into an object's table as a load reads it and written as a save writes it,
/// comes back in the file's order: `ScriptVariableTable::WriteToSave` (0x00705A70) writes the buckets by type (SVI1, SVF1,
/// SVS1, SVO1, SVR1), each in the order its variables were made, and a load makes them in the file's order
/// (`ReadFromSave` 0x00705E90). A list the exe wrote over the one the save it came from held keeps that list's order with
/// the new ones after it (the writer's in-place pass, which the save's writer does over the file too): its elements are
/// not grouped by type, and it is left out (119 of the 315,453 lists of the review's 61 saves, 2026-12-05). The module's,
/// the areas', the creatures', the placeables' and the triggers' lists are asked; at least one is.
#[test]
fn every_variable_list_the_exe_wrote_whole_writes_back_in_its_order() {
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("das")) {
                out.push(p);
            }
        }
    }
    /// A saved value as core's table holds it, and its bucket's place in the writer's walk.
    fn held(value: &VarValue) -> (SavedVar, u8) {
        match value {
            VarValue::Int(v) => (SavedVar::Int(*v), 1),
            VarValue::Float(v) => (SavedVar::Float(*v), 2),
            VarValue::Text(v) => (SavedVar::Text(v.clone()), 3),
            VarValue::Object(v) => (SavedVar::Object(*v), 4),
            VarValue::Resource(v) => (SavedVar::Resource(v.clone()), 12),
        }
    }

    use paragon_core::world::state::script_variables::{Locals, SavedVar};
    use paragon_formats::save::{Var, VarValue};
    let Some(root) = std::env::var_os("PARAGON_TEST_SAVES") else {
        return;
    };
    let mut saves = Vec::new();
    files(std::path::Path::new(&root), &mut saves);
    let mut asked = 0;
    let mut bad = Vec::new();
    for path in &saves {
        let save = savegame::open(path).expect("save");
        let mut lists: Vec<&[Var]> = vec![save.campaign.vars.as_slice()];
        let creatures = save.hero.iter().chain(save.party.iter().flat_map(|p| p.pool.iter()));
        lists.extend(creatures.map(|c| c.vars.as_slice()));
        for area in &save.areas {
            lists.push(&area.vars);
            lists.extend(area.creatures.iter().map(|c| c.vars.as_slice()));
            lists.extend(area.placeables.iter().map(|p| p.vars.as_slice()));
            lists.extend(area.triggers.iter().map(|t| t.vars.as_slice()));
        }
        for list in lists {
            let file: Vec<(String, SavedVar, u8)> = list
                .iter()
                .map(|v| {
                    let (value, bucket) = held(&v.value);
                    (v.name.clone(), value, bucket)
                })
                .collect();
            if !file.is_sorted_by_key(|v| v.2) {
                continue;
            }
            asked += 1;
            let mut locals = Locals::default();
            for (name, value, _) in &file {
                locals.read_from_save(name, value.clone());
            }
            let written = locals.write_to_save();
            let expected: Vec<(String, SavedVar)> = file.into_iter().map(|(n, v, _)| (n, v)).collect();
            if written != expected {
                bad.push(format!(
                    "{}: {:?}",
                    path.display(),
                    written.iter().map(|w| &w.0).collect::<Vec<_>>()
                ));
            }
        }
    }
    assert!(saves.is_empty() || asked > 0, "no variable list read");
    assert!(
        bad.is_empty(),
        "written in another order:
{}",
        bad.join(
            "
"
        )
    );
}

/// The journal's conversations (the story so far, 16516 to 16520) read from the save, are written back as they were, and a
/// changed list comes back: a line added to the newest and a record dropped, the player's line with speaker 0.
#[test]
fn the_journals_conversations_round_trip() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let before = save.campaign.journal_conversations.clone();
    let same = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(same.campaign.journal_conversations, before);
    if before.is_empty() {
        save.campaign.journal_conversations.push(Vec::new());
    }
    save.campaign.journal_conversations[0].push([100_912, 12_194, 0]);
    save.campaign.journal_conversations[0].push([0, 12_233, 1]);
    let changed = save.campaign.journal_conversations.clone();
    let again = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(again.campaign.journal_conversations, changed);
}

/// The hero's module history (the party creature's 16339 and 16340) is read, written back as it was, and a longer one
/// comes back with the current module still listed.
#[test]
fn the_heros_module_history_round_trips() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let mut save = savegame::parse(&original).expect("save");
    let hero = save.hero.as_mut().expect("hero");
    let (names, overrides) = (hero.module_names.clone(), hero.module_overrides.clone());
    eprintln!("module lists: {names:?} {overrides:?}");
    let same = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(same.hero.as_ref().unwrap().module_names, names);
    assert_eq!(same.hero.as_ref().unwrap().module_overrides, overrides);
    save.hero.as_mut().unwrap().module_names = Some(format!("{}an_addin;", names.as_deref().unwrap_or("")));
    let again = savegame::parse(&save.write_original(&original).expect("written").bytes).expect("reads");
    assert_eq!(
        again.hero.as_ref().unwrap().module_names.as_deref(),
        Some(format!("{}an_addin;", names.as_deref().unwrap_or("")).as_str())
    );
    assert_eq!(again.hero.as_ref().unwrap().module_overrides, overrides);
}

/// A trigger's outline, class and region fields go into a `.das` and come back as the file keeps them (SavegameAreaTrigger-
/// Geometry 16101, a list of vec3, each point less the trigger's position: the writer 0x00799E10, the load 0x0079A7E0), with no
/// install: written over core's blank save and read again.
#[test]
fn a_triggers_outline_and_class_round_trip_through_a_das() {
    use paragon_formats::save::{SavedArea, SavedTrigger};
    let music = paragon_formats::save::SavedMusic {
        enter_state: Some(4),
        exit_state: Some(2),
        enter_delay_s: Some(1.5),
        exit_delay_s: Some(0.25),
    };
    let trigger = SavedTrigger {
        id: Some(4001),
        kind: "TRAM".into(),
        position: Some([10.0, 20.0, 1.5]),
        orientation: Some([0.0, 0.0, 0.0, 1.0]),
        active: Some(true),
        geometry: vec![[-1.0, -1.0, 0.25], [1.0, -1.0, 0.5], [0.0, 1.0, -0.75]],
        trigger_type: Some(5),
        music: Some(music),
        ..Default::default()
    };
    let area = SavedArea {
        tag: "tst100ar".into(),
        id: 4000,
        triggers: vec![trigger.clone()],
        whole: true,
        ..Default::default()
    };
    let save = Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        vec![area],
        0,
        4001,
    );
    let written = save.write_original(&paragon_formats::save::blank()).expect("written");
    let again = savegame::parse(&written.bytes).expect("reads");
    let back = &again.area("tst100ar").expect("area").triggers[0];
    assert_eq!(back.geometry, trigger.geometry);
    assert_eq!((back.trigger_type, back.music), (Some(5), Some(music)));
}

/// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): a save made after a travel to an area the save it is laid over has no
/// struct for holds that area in a struct of its own after the file's (the area list grown at 0x006FB817, the Tag set at
/// 0x006FB985), filled as `CCArea::WriteToSave` (0x00683C80) fills it; the file's areas keep their places and contents, and
/// the save written again over itself is the same bytes (#542). With no install: over a save written on core's blank.
#[test]
fn prepare_save_structs_0x006fb3a0_adds_an_area_the_save_laid_over_lacks() {
    use paragon_formats::save::{SavedArea, SavedTrigger};
    let mut save = Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        vec![SavedArea {
            tag: "tst100ar".into(),
            id: 4000,
            whole: true,
            ..Default::default()
        }],
        0,
        4000,
    );
    let hero = save.hero.as_mut().unwrap();
    hero.id = Some(4);
    hero.template = Some("default_player".into());
    hero.tag = Some("player".into());
    let first = save.write_original(&paragon_formats::save::blank()).expect("written");
    let mut travelled = savegame::parse(&first.bytes).expect("reads");
    let before = travelled.area("tst100ar").expect("the file's area").clone();
    let trigger = SavedTrigger {
        id: Some(4101),
        kind: "TRGR".into(),
        position: Some([5.0, 6.0, 0.0]),
        orientation: Some([0.0, 0.0, 0.0, 1.0]),
        active: Some(true),
        geometry: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
        trigger_type: Some(0),
        ..Default::default()
    };
    travelled.areas.push(SavedArea {
        tag: "tst200ar".into(),
        id: 4100,
        triggers: vec![trigger.clone()],
        whole: true,
        ..Default::default()
    });
    let second = travelled.write_original(&first.bytes).expect("written");
    let back = savegame::parse(&second.bytes).expect("reads");
    assert_eq!(back.area_tags().collect::<Vec<_>>(), vec!["tst100ar", "tst200ar"]);
    assert_eq!(back.area("tst100ar"), Some(&before), "the file's area is as it was");
    let added = back.area("tst200ar").expect("the area travelled to is held");
    assert_eq!(added.id, 4100);
    assert_eq!(added.triggers.len(), 1);
    assert_eq!(added.triggers[0].geometry, trigger.geometry);
    let again = back.write_original(&second.bytes).expect("written");
    assert!(again.bytes == second.bytes, "the rewrite changed the file");
}

/// `Journal::WriteToSave` (0x006EE250) writes every entry of the journal's lists, and a list may hold one resref twice (an
/// original's orphans hold lot100pt_bandits2_sub twice, with two texts): each entry is written from its own, a save holding
/// two such entries is written over itself byte for byte, and the two swapped come back swapped. With no install: over a
/// save written on core's blank.
#[test]
fn journal_write_to_save_0x006ee250_keeps_two_entries_of_one_resref_apart() {
    use paragon_formats::save::SavedQuest;
    let quest = |text| SavedQuest {
        resref: "tst100pt_sub".into(),
        parent: "tst100pt".into(),
        title: Some(100),
        text: Some(text),
        updated: true,
        ..Default::default()
    };
    let mut save = Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        Vec::new(),
        0,
        0,
    );
    let hero = save.hero.as_mut().unwrap();
    hero.id = Some(4);
    hero.template = Some("default_player".into());
    hero.tag = Some("player".into());
    save.campaign.journal_bare = vec![quest(101), quest(102)];
    let first = save.write_original(&paragon_formats::save::blank()).expect("written");
    let back = savegame::parse(&first.bytes).expect("reads");
    let texts = |s: &Save| s.campaign.journal_bare.iter().map(|q| q.text).collect::<Vec<_>>();
    assert_eq!(texts(&back), vec![Some(101), Some(102)]);
    let again = back.write_original(&first.bytes).expect("written");
    assert!(again.bytes == first.bytes, "the rewrite changed the file");
    let mut swapped = back;
    swapped.campaign.journal_bare.reverse();
    let written = swapped.write_original(&first.bytes).expect("written");
    let read = savegame::parse(&written.bytes).expect("reads");
    assert_eq!(texts(&read), vec![Some(102), Some(101)]);
}

/// `CCPlayer::LoadFromSavegame` (0x0069DBB0): the player's MapZoom (field 16295, set at 0x0069DC81) and LegendVisible (16296,
/// any byte but 0 true, set at 0x0069DCB1) are kept by a save and read back from it, and a save that does not carry them
/// (0x0069DC53 taken) has a new party's, 1.0 and false (`CreateParty` 0x0069D200). Through a written blank save, no install.
#[test]
fn load_from_savegame_0x0069dbb0_keeps_the_maps_zoom_and_legend() {
    let write = |zoom: f32, legend: bool| {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            0,
            1,
        );
        assert_eq!(
            (save.map_zoom_or_default(), save.map_legend_or_default()),
            (1.0, false),
            "a new party's settings"
        );
        save.map_zoom = Some(zoom);
        save.map_legend = Some(legend);
        let written = save.write_original(&paragon_formats::save::blank()).expect("written");
        savegame::parse(&written.bytes).expect("reads")
    };
    let back = write(0.5, true);
    assert_eq!((back.map_zoom, back.map_legend), (Some(0.5), Some(true)));
    let back = write(2.25, false);
    assert_eq!((back.map_zoom, back.map_legend), (Some(2.25), Some(false)));
}

/// `GetPartyListStruct` (0x00642F60, the PartyList's 16003 pushed at 0x00642F7B): a save with a PartyList, even an empty
/// one, reads as having a party, which `CreateHeroFromChargen` (0x0069DF70) needs. The shim tells the two apart from core's
/// optional party (DAOLib c68b2c15, whose own test holds the none case: writing a save never removes a list its original
/// has, so a save without one is not made here). No install or profile is read.
#[test]
fn party_list_0x00642f60_an_empty_party_list_reads_as_present() {
    let blank = paragon_formats::save::blank();
    let mut save = Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        Vec::new(),
        0,
        0,
    );
    let hero = save.hero.as_mut().unwrap();
    hero.id = Some(4);
    hero.template = Some("default_player".into());
    hero.tag = Some("player".into());
    assert!(save.party.is_some(), "a save of Paragon's own has its party");
    let written = save.write_original(&blank).expect("written");
    let back = savegame::parse(&written.bytes).expect("reads");
    assert!(back.party.as_ref().is_some_and(|p| p.pool.is_empty()));
}

/// `SaveLoadProxy::RefreshHeroes` (0x006CFB60) reads a save's module list (16809 at 0x006CFD27) and its overrides (16810,
/// 0x006CFD56) from the `.met`: a metadata made over core's blank carries a single-player save's, "single player;" and "SP;",
/// and they come back through the shim.
#[test]
fn refresh_heroes_0x006cfb60_reads_a_metas_module_list_and_overrides() {
    let bytes = Meta::default().write(None).expect("written");
    let meta = savegame::meta(&bytes).expect("reads");
    assert_eq!(meta.modules, "single player;");
    assert_eq!(meta.module_overrides, "SP;");
}

/// `SaveGame::WriteMetadata` (0x00648110) sets the module list (0x41A9) and its overrides (0x41AA) from the wstrings
/// `CreatureAbilities::GetModuleListWithCurrent` (0x0062A3B0) and `GetModuleOverrideListWithCurrent` build, which grow by a
/// module each time one is played and have no bound; the area, save name and character are set from wstrings as well.
/// Lists and names longer than any fixed buffer (#540: a 309-byte list from a game with add-ins) come back whole.
#[test]
fn write_metadata_0x00648110_writes_long_module_lists_and_names_whole() {
    let modules = (0..24).map(|i| format!("add-in module {i};")).collect::<String>();
    let module_overrides = (0..24).map(|i| format!("override {i};")).collect::<String>();
    assert!(modules.len() > 300 && module_overrides.len() > 256);
    let meta = Meta {
        area: "Á".repeat(300),
        character: "Lyna ".repeat(40),
        name: "A save with a long name ".repeat(10),
        modules,
        module_overrides,
        ..Default::default()
    };
    let out = meta.write(None).expect("written");
    let again = savegame::meta(&out).expect("reads");
    assert_eq!(again.modules, meta.modules);
    assert_eq!(again.module_overrides, meta.module_overrides);
    assert_eq!(again.area, meta.area);
    assert_eq!(again.character, meta.character);
    assert_eq!(again.name, meta.name);
}

/// `SaveLoadProxy::ReadMetaAreaName` (0x006CC130): the area is the metadata's string 0x41A0 (16800), read as written.
#[test]
fn read_meta_area_name_0x006cc130_reads_the_area_string() {
    let meta = Meta {
        area: "Lothering".into(),
        ..Default::default()
    };
    let bytes = meta.write(None).expect("written");
    assert_eq!(savegame::meta(&bytes).expect("reads").area, "Lothering");
}

/// `SaveLoadProxy::ReadMetaAreaName` (0x006CC130): with no area string the default L"" (0x006CC153) is given: core's blank
/// metadata leaves 16800 null, and the area reads empty.
#[test]
fn read_meta_area_name_0x006cc130_gives_empty_without_an_area() {
    let bytes = Meta::default().write(None).expect("written");
    assert_eq!(savegame::meta(&bytes).expect("reads").area, "");
}

/// `SaveLoadProxy::ReadMetaSaveName` (0x006CC1D0): the save's name is the metadata's string 0x41A8 (16808), read as
/// written, and not the area's (16800) or the character's (16807).
#[test]
fn read_meta_save_name_0x006cc1d0_reads_the_save_name_string() {
    let meta = Meta {
        name: "Before the tower".into(),
        area: "Lothering".into(),
        character: "Lyna".into(),
        ..Default::default()
    };
    let bytes = meta.write(None).expect("written");
    let back = savegame::meta(&bytes).expect("reads");
    assert_eq!(back.name, "Before the tower");
}

/// `SaveLoadProxy::ReadMetaSaveName` (0x006CC1D0): with no save name the default L"" (0x006CC1F3) is given: core's blank
/// metadata leaves 16808 null, and the name reads empty even with an area and character set.
#[test]
fn read_meta_save_name_0x006cc1d0_gives_empty_without_a_name() {
    let meta = Meta {
        area: "Lothering".into(),
        character: "Lyna".into(),
        ..Default::default()
    };
    let bytes = meta.write(None).expect("written");
    assert_eq!(savegame::meta(&bytes).expect("reads").name, "");
}

/// The metadata's journal story field, SavegameJournalStoryText (`ReadMetaStoryText` 0x006CC270 reads it, PUSH 0x407F at
/// 0x006CC29D).
const STORY_TEXT: u32 = 0x407F;

/// `bytes`, a GFF V4.0 file, with the top struct's string field `label` set to `text`: the string is appended to the data
/// (its count of UTF-16 units with the NUL, the units, the NUL) and the field's slot given its offset.
fn with_root_string(mut bytes: Vec<u8>, label: u32, text: &str) -> Vec<u8> {
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    assert_eq!(&bytes[0..8], b"GFF V4.0");
    let data = u32_at(&bytes, 24) as usize;
    // The top struct's template is the first, right after the header (label, field count, fields' offset, size).
    let (count, fields) = (u32_at(&bytes, 28 + 4) as usize, u32_at(&bytes, 28 + 8) as usize);
    let slot = (0..count)
        .map(|j| fields + 12 * j)
        .find(|&f| u32_at(&bytes, f) == label)
        .map(|f| data + u32_at(&bytes, f + 8) as usize)
        .expect("the field is in the template");
    let offset = (bytes.len() - data) as u32;
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    bytes.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for u in units {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    bytes[slot..slot + 4].copy_from_slice(&offset.to_le_bytes());
    bytes
}

/// `SaveLoadProxy::ReadMetaStoryText` (0x006CC270): the story is the metadata's string 0x407F (16511), read as written,
/// and not the save's name or area.
#[test]
fn read_meta_story_text_0x006cc270_reads_the_story_string() {
    let meta = Meta {
        name: "Before the tower".into(),
        area: "Lothering".into(),
        ..Default::default()
    };
    let bytes = with_root_string(meta.write(None).expect("written"), STORY_TEXT, "The Blight has come.");
    let back = savegame::meta(&bytes).expect("reads");
    assert_eq!(back.story, "The Blight has come.");
    assert_eq!(
        (back.name.as_str(), back.area.as_str()),
        ("Before the tower", "Lothering")
    );
}

/// `SaveLoadProxy::ReadMetaStoryText` (0x006CC270): with no story the default, an empty string (0x006CC297), is given:
/// core's blank metadata leaves 16511 null.
#[test]
fn read_meta_story_text_0x006cc270_gives_empty_without_a_story() {
    let meta = Meta {
        name: "Before the tower".into(),
        area: "Lothering".into(),
        ..Default::default()
    };
    let bytes = meta.write(None).expect("written");
    assert_eq!(savegame::meta(&bytes).expect("reads").story, "");
}

/// `SaveLoadProxy::ReadMetaClass` (0x006CC300): the class ID is the metadata's dword 0x41A3 (16803), read as written,
/// and 0 where the file has none (the default at 0x006CC38B: core's blank metadata leaves every number 0).
#[test]
fn read_meta_class_0x006cc300_reads_the_class_dword_else_0() {
    let meta = Meta {
        class: 2,
        level: 5,
        race: 3,
        ..Default::default()
    };
    let bytes = meta.write(None).expect("written");
    assert_eq!(savegame::meta(&bytes).expect("reads").class, 2);
    let blank = Meta::default().write(None).expect("written");
    assert_eq!(savegame::meta(&blank).expect("reads").class, 0);
}

/// `SaveGame::WriteMetadata` (0x00648110, 0x41A9 and 0x41AA): the module lists given are written together, an empty override
/// list too; with no module list the file's ride along.
#[test]
fn write_metadata_0x00648110_writes_the_module_lists_given() {
    let meta = Meta {
        modules: "single player;dao_prc_ep_1;".into(),
        module_overrides: String::new(),
        ..Default::default()
    };
    let out = meta.write(None).expect("written");
    let again = savegame::meta(&out).expect("reads");
    assert_eq!(again.modules, "single player;dao_prc_ep_1;");
    assert_eq!(again.module_overrides, "");
    let none = Meta::default().write(Some(&out)).expect("written");
    let kept = savegame::meta(&none).expect("reads");
    assert_eq!(
        kept.modules, "single player;dao_prc_ep_1;",
        "no list given: the file's stays"
    );
}

/// `WorldMap::WriteToSave` (0x00700FE0): the last pin clicked (+0xB8) is written as 0x4197 and read back as written, over core's
/// blank save (no install or profile).
#[test]
fn world_map_write_to_save_0x00700fe0_writes_the_last_pin_clicked() {
    let blank = paragon_formats::save::blank();
    let mut save = Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        Vec::new(),
        0,
        0,
    );
    let hero = save.hero.as_mut().unwrap();
    hero.id = Some(4);
    hero.template = Some("default_player".into());
    hero.tag = Some("player".into());
    save.campaign.world_map_last_pin = 7;
    let written = save.write_original(&blank).expect("written");
    let back = savegame::parse(&written.bytes).expect("reads");
    assert_eq!(back.campaign.world_map_last_pin, 7);
}

/// `PlotManager::WriteToSave` (0x0075CE00): the file's plot list is the model's, every plot in its order with zero words and
/// all; a plot the model lacks is not kept from the original.
#[test]
fn plot_manager_write_to_save_0x0075ce00_writes_the_models_list_in_its_order() {
    use paragon_formats::save::SavedPlot;
    let blank = paragon_formats::save::blank();
    let mut save = Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        Vec::new(),
        0,
        0,
    );
    let hero = save.hero.as_mut().unwrap();
    hero.id = Some(4);
    hero.template = Some("default_player".into());
    hero.tag = Some("player".into());
    let plot = |guid: &str, word: u32| SavedPlot {
        guid: guid.into(),
        words: [word, 0, 0, 0],
    };
    save.party.as_mut().unwrap().plots = vec![plot("B-PLOT", 2), plot("A-PLOT", 0), plot("C-PLOT", 4)];
    let first = save.write_original(&blank).expect("written");
    let back = savegame::parse(&first.bytes).expect("reads");
    assert_eq!(back.party.as_ref().unwrap().plots, save.party.as_ref().unwrap().plots);
    // Written over that file, a shorter and reordered list is the list: the plot left out is gone.
    let mut again = savegame::parse(&first.bytes).expect("reads");
    again.party.as_mut().unwrap().plots = vec![plot("C-PLOT", 4), plot("A-PLOT", 1)];
    let second = again.write_original(&first.bytes).expect("written");
    let back = savegame::parse(&second.bytes).expect("reads");
    assert_eq!(back.party.as_ref().unwrap().plots, again.party.as_ref().unwrap().plots);
}

/// `CAppearance::SaveToStruct` (0x00748E90): the heraldry list (16326) is resized to 7 and each slot's byte written
/// (`GetSlotHeraldry` 0x00747D70), read back as written, over core's blank save.
#[test]
fn appearance_save_to_struct_0x00748e90_writes_the_seven_heraldry_slots() {
    let blank = paragon_formats::save::blank();
    let mut save = Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        Vec::new(),
        0,
        0,
    );
    let hero = save.hero.as_mut().unwrap();
    hero.id = Some(4);
    hero.template = Some("default_player".into());
    hero.tag = Some("player".into());
    hero.appearance.heraldry = Some(vec![1, 0, 2, 0, 0, 0, 3]);
    let written = save.write_original(&blank).expect("written");
    let back = savegame::parse(&written.bytes).expect("reads");
    assert_eq!(
        back.hero.as_ref().unwrap().appearance.heraldry,
        Some(vec![1, 0, 2, 0, 0, 0, 3])
    );
}

/// The PLC1 fields `CCPlaceable::SaveToStruct` (0x0074D600) and its bases write on every save, each where the struct has
/// it, that the native writer once wrote only into a struct it made (#512, #543): MaxHealth, MaxItems
/// (`ListItemLocation::SaveItemList` 0x007CA810), TreasureGroup, Rank, PickLock, TrapDetected, the two trap checks,
/// IsBodybag, LootableObjectId, the event script and the name's string (`CCObject::SaveToStruct` 0x00697EE0).
const PLACEABLE_SAVED: [u32; 12] = [
    16252, // SavegameObjectMaxHealth
    16226, // MaxItems
    16254, // SavegameObjectTreasureGroup
    16253, // SavegameObjectRank
    16258, // SavegameObjectPickLock
    16259, // SavegameObjectTrapDetected
    16260, // SavegameObjectDCDetectCheck
    16261, // SavegameObjectDCDisarmCheck
    16601, // SavegameIsBodybag
    16602, // SavegameLootableObjectID
    16221, // SavegameObjectEventScript
    16255, // SavegameObjectName
];

/// Each PLC1 struct of the save's area of `tag` by its ObjectID, with the values of [`PLACEABLE_SAVED`] it has: a whole
/// number, a float's bits, a text or a talk-table string's reference.
fn placeable_saved_fields(bytes: &[u8], tag: &str) -> std::collections::BTreeMap<i64, Vec<(u32, String)>> {
    const AREA_LIST: u32 = 16001;
    const AREA_PLACEABLES: u32 = 16010;
    const TAG: u32 = 1;
    const OBJECT_ID: u32 = 23;
    let file = paragon_formats::gff4::File::parse(bytes).expect("the file parses");
    let root = file.root().expect("a top struct");
    let area = root
        .structs(AREA_LIST)
        .into_iter()
        .find(|a| a.string(TAG).is_some_and(|t| t.eq_ignore_ascii_case(tag)))
        .expect("the area's struct");
    area.structs(AREA_PLACEABLES)
        .into_iter()
        .filter_map(|p| {
            let id = p.int(OBJECT_ID)?;
            let fields = PLACEABLE_SAVED
                .iter()
                .filter(|&&l| p.has(l))
                .map(|&l| {
                    let v = p
                        .int(l)
                        .map(|v| v.to_string())
                        .or_else(|| p.f32(l).map(|f| format!("f{:08x}", f.to_bits())))
                        .or_else(|| p.tlk(l).map(|t| format!("tlk {}", t.strref)))
                        .or_else(|| p.string(l))
                        .unwrap_or_default();
                    (l, v)
                })
                .collect();
            Some((id, fields))
        })
        .collect()
}

/// A placeable's run-time changes reach the struct the file already has, as `CCPlaceable::SaveToStruct` (0x0074D600)
/// writes them on every save (#512, #543): its health's maximum, item limit, treasure, lock, trap, body bag, link and
/// event script changed come back as written, a cleared link as none; and an area written with nothing changed keeps
/// every placeable's struct as the file had it, those fields byte for byte.
#[test]
fn a_placeables_changed_fields_are_written_over_its_struct() {
    let Some(path) = the_save() else {
        return;
    };
    let original = std::fs::read(&path).expect("read");
    let save = savegame::parse(&original).expect("save");
    let Some(area) = save
        .areas
        .iter()
        .filter(|a| a.used())
        .find(|a| a.placeables.len() >= 2)
        .cloned()
    else {
        eprintln!("no area with placeables in this save");
        return;
    };
    let tag = area.tag.clone();

    let mut unchanged = savegame::parse(&original).expect("save");
    put_area(&mut unchanged, area.clone());
    let same = unchanged.write_original(&original).expect("written");
    assert_eq!(
        placeable_saved_fields(&same.bytes, &tag),
        placeable_saved_fields(&original, &tag),
        "an area written unchanged keeps each placeable's fields as the file had them"
    );

    let mut changed_area = area;
    let before = changed_area.placeables[0].clone();
    let p = &mut changed_area.placeables[0];
    p.max_health = Some(p.max_health.unwrap_or(0) + 7);
    p.max_items = p.max_items.map(|m| m + 2);
    p.treasure_group = Some(p.treasure_group.unwrap_or(0) + 1);
    p.rank = Some(p.rank.unwrap_or(0) + 1);
    p.pick_lock = Some(p.pick_lock.unwrap_or(0) + 5);
    p.trap_detected = Some(!p.trap_detected.unwrap_or(false));
    p.detect_check = p.detect_check.map(|c| c + 3);
    p.disarm_check = p.disarm_check.map(|c| c + 4);
    p.body_bag = Some(!p.body_bag.unwrap_or(false));
    p.lootable_object = match p.lootable_object.filter(|&id| id != 0 && id != u32::MAX) {
        Some(_) => None,
        None => save.hero.as_ref().and_then(|h| h.id),
    };
    p.event_script = Some("paragon_test_script".into());
    let wanted = p.clone();
    let mut changed = savegame::parse(&original).expect("save");
    put_area(&mut changed, changed_area);
    let written = changed.write_original(&original).expect("written");
    let again = savegame::parse(&written.bytes).expect("reads");
    let back = again.area(&tag).expect("the area");
    let got = back
        .placeables
        .iter()
        .find(|q| q.id == before.id)
        .expect("the placeable");
    assert_eq!(
        (
            got.max_health,
            got.max_items,
            got.treasure_group,
            got.rank,
            got.pick_lock,
            got.trap_detected,
            got.detect_check,
            got.disarm_check,
            got.body_bag,
            got.lootable_object.filter(|&id| id != 0 && id != u32::MAX),
            got.event_script.as_deref(),
        ),
        (
            wanted.max_health,
            wanted.max_items,
            wanted.treasure_group,
            wanted.rank,
            wanted.pick_lock,
            wanted.trap_detected,
            wanted.detect_check,
            wanted.disarm_check,
            wanted.body_bag,
            wanted.lootable_object,
            wanted.event_script.as_deref(),
        ),
        "the changed placeable's fields are the model's"
    );
    let others = |b: &[u8]| {
        let mut f = placeable_saved_fields(b, &tag);
        f.remove(&i64::from(before.id.unwrap_or(0)));
        f
    };
    assert_eq!(
        others(&written.bytes),
        others(&original),
        "the area's other placeables are as they were"
    );
}

#[test]
fn round_trip_preserves_placeable_inline_name_id_pools_meta_story_and_looping_animation() {
    let blank = paragon_formats::save::blank();
    let mut save = paragon_formats::save::Save::from_parts(
        paragon_formats::save::SavedCampaign::default(),
        paragon_formats::save::SavedCreature {
            id: Some(1),
            template: Some("default_player".into()),
            tag: Some("player".into()),
            looping_animation: Some(912),
            ..Default::default()
        },
        paragon_formats::save::SavedParty::default(),
        vec![paragon_formats::save::SavedArea {
            tag: "camp_area".into(),
            id: 10,
            whole: true,
            placeables: vec![paragon_formats::save::SavedPlaceable {
                id: Some(20),
                template: Some("plc_chest".into()),
                tag: Some("party_chest".into()),
                name_text: Some("Party Storage Chest".into()),
                ..Default::default()
            }],
            ..Default::default()
        }],
        10,
        20,
    );
    save.id_pools = vec![(0, 20), (1, 100), (2, 200)];

    let first = save.write_original(&blank).expect("write first").bytes;
    let mut parsed = savegame::parse(&first).expect("parse first");
    parsed.seconds_played = 99;
    parsed.id_pools = vec![(0, 25), (1, 140), (2, 260)];
    let second = parsed.write_original(&first).expect("write second").bytes;
    let back = savegame::parse(&second).expect("parse second");

    assert_eq!(back.hero.as_ref().unwrap().looping_animation, Some(912));
    assert_eq!(
        back.area("camp_area").unwrap().placeables[0].name_text.as_deref(),
        Some("Party Storage Chest")
    );
    assert_eq!(back.id_pools, vec![(0, 25), (1, 140), (2, 260)]);

    let meta = paragon_formats::save::Meta {
        area: "Party Camp".into(),
        character: "Warden".into(),
        name: "Camp Save".into(),
        story: "Journeying toward Denerim.".into(),
        ..Default::default()
    };
    let met_bytes = meta.write(None).expect("write meta");
    let met_back = savegame::meta(&met_bytes).expect("parse meta");
    assert_eq!(met_back.story, "Journeying toward Denerim.");
}
