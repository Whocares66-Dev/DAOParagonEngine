//! Check the area view used by the engine against each installed .are's parsed fields.
//! The asset adapter splits variables by type and supplies defaults for absent instance fields.
//! Trigger sounds pass through the same load as area sounds (0x0079A000 and 0x007C2880).
//! Skipped where there is no install (PARAGON_GAME names another).

use std::collections::BTreeSet;

use paragon_assets::Index;
use paragon_formats::area::{self, Area, Placed, Sound, Variable};
use paragon_formats::template;

fn install() -> Option<Index> {
    let game = paragon_assets::game_install();
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

/// The areas the game takes: 297 (DAOLib #160), the campaign's and the readable add-ins'.
const AREAS_AT_LEAST: usize = 200;

/// A text as it crosses the shim: up to its first NUL.
fn c(text: &str) -> String {
    text.split('\0').next().unwrap_or_default().to_owned()
}

/// Variables in paragon-assets's three lists: the ints, the floats, and the texts with their Type.
type Split = (Vec<(String, i64)>, Vec<(String, u32)>, Vec<(String, u8, String)>);

fn split(variables: &[Variable]) -> Split {
    let mut out: Split = Default::default();
    for v in variables {
        let name = c(&v.name);
        match &v.value {
            template::Variable::Int(i) => out.0.push((name, i64::from(*i))),
            template::Variable::Float(f) => out.1.push((name, f.to_bits())),
            template::Variable::String(s) | template::Variable::Resource(s) => out.2.push((name, v.kind, c(s))),
            template::Variable::Object | template::Variable::Other(_) => {}
        }
    }
    out
}

fn their_split(ints: &[(String, i64)], floats: &[(String, f32)], texts: &[(String, u8, String)]) -> Split {
    (
        ints.to_vec(),
        floats.iter().map(|(n, f)| (n.clone(), f.to_bits())).collect(),
        texts.to_vec(),
    )
}

fn bits(floats: &[f32]) -> Vec<u32> {
    floats.iter().map(|f| f.to_bits()).collect()
}

/// What every object has, compared: template, tag, place, turn, active, importance, variables, reactions.
fn same_placed(t: &paragon_assets::AreaObject, o: &Placed) -> Result<(), &'static str> {
    if t.template != c(&o.template_res_ref) || t.tag != c(&o.tag) {
        return Err("template or tag");
    }
    if bits(&t.at) != bits(&o.at) || bits(&t.turn) != bits(&o.turn) {
        return Err("place");
    }
    if t.active != (o.active.unwrap_or(1) != 0) || t.importance != o.importance {
        return Err("active or importance");
    }
    if their_split(&t.vars, &t.floats, &t.texts) != split(&o.variables) {
        return Err("variables");
    }
    let r = &t.reactions;
    let listeners: Vec<(i32, Vec<u32>)> = o
        .event_listeners
        .iter()
        .map(|l| (l.event_type, l.object_ids.iter().map(|&id| id as u32).collect()))
        .collect();
    let same = r.last_hostile_actor == o.last_hostile_actor
        && r.group_overridden == o.group_overridden.map(i32::from)
        && r.group_force_hostile == o.group_force_hostile.map(i32::from)
        && r.listeners == listeners
        && r.event_script == o.event_script.as_deref().map(c)
        && r.is_destroyable == o.is_destroyable
        && r.plot == o.plot
        && r.immortal == o.immortal
        && r.enabled_events == o.enabled_events
        && r.group_id == o.group_id
        && r.ai_level == o.ai_level
        && r.conversation == o.conversation.as_deref().map(c);
    if !same {
        return Err("reactions or event scripts");
    }
    Ok(())
}

/// The audio host keeps the fields read by CCSoundObject::ReadFields (0x007C21C0).
/// The trigger sound tag is checked separately against the original .are.
fn same_sound(t: &paragon_assets::AreaSound, o: &Sound) -> bool {
    // ObjectId defaults to 0xFFFFFFFF for both lists (0x0067DA40, 0x0079A000). The asset
    // adapter uses zero to ask the world to allocate the missing id.
    let id = if o.object_id == -1 { 0 } else { o.object_id as u32 };
    let present = u8::from(o.max_distance_mult.is_some())
        | (u8::from(o.cone_inside.is_some()) << 1)
        | (u8::from(o.cone_outside.is_some()) << 2)
        | (u8::from(o.cone_volume.is_some()) << 3);
    let zero = |f: Option<f32>| f.unwrap_or(0.0).to_bits();
    t.id == id
        && t.event == c(&o.sound)
        && bits(&t.at) == bits(&o.placed.at)
        && bits(&t.turn) == bits(&o.placed.turn)
        && t.active == (o.placed.active.unwrap_or(1) != 0)
        && t.volume.to_bits() == o.volume.to_bits()
        && t.pitch.to_bits() == o.pitch.to_bits()
        && t.fade_in_ms == o.fade_in
        && t.fade_out_ms == o.fade_out
        && t.max_distance_mult.to_bits() == zero(o.max_distance_mult)
        && t.cone_inside.to_bits() == zero(o.cone_inside)
        && t.cone_outside.to_bits() == zero(o.cone_outside)
        && t.cone_volume.to_bits() == zero(o.cone_volume)
        && t.present == present
        && t.priority == o.priority
        && t.occludable == o.occludable
}

fn same_area(theirs: &paragon_assets::Area, ours: &Area) -> Result<(), String> {
    let differs = |what: &str| Err(format!("the area's {what} differs"));
    if theirs.tag != c(&ours.tag) || theirs.layout != c(&ours.layout) || theirs.script != c(&ours.script) {
        return differs("tag, layout or script");
    }
    if theirs.area_id != ours.area_id() {
        return differs("AREA_ID");
    }
    let v = &theirs.variables;
    if their_split(&v.ints, &v.floats, &v.texts) != split(&ours.variables) {
        return differs("variables");
    }
    if theirs.name != Some(ours.name).filter(|&n| n != paragon_formats::gff3::NO_STRREF) || theirs.north != ours.north {
        return differs("name or north");
    }
    if theirs.music_preset != c(&ours.music_preset) || theirs.reverb_preset != c(&ours.reverb_preset) {
        return differs("presets");
    }
    let counts = [
        (theirs.creatures.len(), ours.creatures.len()),
        (theirs.placeables.len(), ours.placeables.len()),
        (theirs.waypoints.len(), ours.waypoints.len()),
        (theirs.stores.len(), ours.stores.len()),
        (theirs.stages.len(), ours.stages.len()),
        (theirs.triggers.len(), ours.triggers.len()),
        (theirs.sounds.len(), ours.sounds.len()),
    ];
    if counts.iter().any(|(t, o)| t != o) {
        return Err(format!("the counts of objects differ: {counts:?}"));
    }
    for (i, (t, o)) in theirs.creatures.iter().zip(&ours.creatures).enumerate() {
        same_placed(t, &o.placed).map_err(|what| format!("creature {i}'s {what} differs"))?;
        let f = &t.fields;
        let same = f.treasure_category == o.treasure_category
            && f.interact_radius.map(f32::to_bits) == o.interact_radius.map(f32::to_bits)
            && f.is_selectable == o.is_selectable
            && f.trackable == o.trackable
            && f.team == o.team_id
            && f.rank == o.rank
            && t.weapons_drawn == (o.weapons_drawn == Some(true))
            && t.state == 0
            && t.rooms == (-1, -1)
            && t.map_note.is_none();
        if !same {
            return Err(format!("creature {i}'s own fields differ"));
        }
    }
    for (i, (t, o)) in theirs.placeables.iter().zip(&ours.placeables).enumerate() {
        same_placed(t, &o.placed).map_err(|what| format!("placeable {i}'s {what} differs"))?;
        let f = &t.fields;
        let same = f.treasure_category == o.treasure_category
            && f.interact_radius.map(f32::to_bits) == o.interact_radius.map(f32::to_bits)
            && f.pick_lock == o.pick_lock
            && f.trap_detection == o.trap_detection
            && f.trap_disarm == o.trap_disarm
            && f.team == o.team_id
            && f.rank == o.rank
            && f.useable == o.useable
            && t.state == o.initial_state.unwrap_or(0)
            && t.rooms == (o.rooms[0], o.rooms[1])
            && !t.weapons_drawn;
        if !same {
            return Err(format!("placeable {i}'s own fields differ"));
        }
    }
    for (i, (t, o)) in theirs.waypoints.iter().zip(&ours.waypoints).enumerate() {
        same_placed(t, &o.placed).map_err(|what| format!("waypoint {i}'s {what} differs"))?;
        let note = o.map_note.map(|n| (n.enabled, n.kind, n.text));
        if t.map_note.map(|n| (n.enabled, n.kind, n.text)) != note {
            return Err(format!("waypoint {i}'s map note differs"));
        }
    }
    for (i, (t, o)) in theirs.stores.iter().zip(&ours.stores).enumerate() {
        same_placed(t, &o.placed).map_err(|what| format!("store {i}'s {what} differs"))?;
        if t.store.as_ref() != Some(&o.store) {
            return Err(format!("store {i}'s own fields differ"));
        }
    }
    for (i, (t, o)) in theirs.stages.iter().zip(&ours.stages).enumerate() {
        same_placed(t, o).map_err(|what| format!("stage {i}'s {what} differs"))?;
    }
    for (i, (t, o)) in theirs.triggers.iter().zip(&ours.triggers).enumerate() {
        same_placed(&t.object, &o.placed).map_err(|what| format!("trigger {i}'s {what} differs"))?;
        let outline: Vec<Vec<u32>> = o.geometry.iter().map(|p| bits(&p[..])).collect();
        let their_outline: Vec<Vec<u32>> = t.outline.iter().map(|p| bits(&p[..])).collect();
        let m = &t.music;
        let same = t.kind == o.kind.unwrap_or(-1)
            && t.script == c(&o.script)
            && outline == their_outline
            && t.reverb == c(&o.reverb_preset)
            && (m.enter_state, m.enter_delay_ms, m.exit_state, m.exit_delay_ms)
                == (o.enter_state, o.enter_state_delay, o.exit_state, o.exit_state_delay)
            && t.sounds.len() == o.sounds.len()
            && t.sounds.iter().zip(&o.sounds).all(|(ts, os)| same_sound(ts, os));
        if !same {
            return Err(format!("trigger {i}'s region differs"));
        }
    }
    if let Some(i) = theirs
        .sounds
        .iter()
        .zip(&ours.sounds)
        .position(|(t, o)| t.tag != c(&o.placed.tag) || !same_sound(t, o))
    {
        return Err(format!("sound {i} differs"));
    }
    Ok(())
}

/// Every area of the install shall read through paragon-formats as through the asset adapter: the same files refused, and in each
/// the area's own fields and variables, and every creature, placeable, waypoint, store, stage, trigger and sound with
/// its own fields the same.
#[test]
fn the_area_adapter_preserves_each_installed_areas_fields() {
    let Some(index) = install() else { return };
    let mut read = 0usize;
    let mut wrong = Vec::new();
    for name in names(&index, "are") {
        let Ok(bytes) = index.read(&name) else { continue };
        let result = match (paragon_assets::Area::parse(&bytes), area::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => {
                read += 1;
                same_area(&theirs, &ours)
            }
            (Err(_), Err(_)) => Ok(()),
            (Ok(_), Err(e)) => Err(format!("paragon-assets reads it, paragon-formats refuses it: {e}")),
            (Err(e), Ok(_)) => Err(format!("paragon-formats reads it, paragon-assets refuses it: {e}")),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!("{read} areas compared");
    assert!(
        wrong.is_empty(),
        "{} areas differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(read >= AREAS_AT_LEAST, "only {read} areas read");
}

/// CCTriggerAudioVolume::ReadSoundList (0x0079A000) loads each type-6 entry with
/// CCSoundObject::LoadFromAreaStruct (0x007C2880), which registers the Tag read by
/// CCObject::ReadFields (0x0069AAD0). arl300ar_fade.are includes amb_wierdamb_sgl.
#[test]
fn trigger_sound_tags_survive_loading_the_fade() {
    let Some(index) = install() else { return };
    let bytes = index.read("arl300ar_fade.are").expect("the Fade");
    let area = paragon_assets::Area::parse(&bytes).expect("the Fade's area");
    // modules/single player/data/designerareas.erf, TriggerList[27].SoundList, in file order.
    let tags: Vec<_> = area.triggers[27].sounds.iter().map(|s| s.tag.as_str()).collect();
    assert_eq!(
        tags,
        [
            "amb_ext_nitewind2_lp",
            "amb_int_caveres_sgl",
            "amb_int_lowair_lp",
            "amb_int_rumble1_lp",
            "amb_rockgrnd_lp",
            "amb_wierdamb_sgl",
        ]
    );
}
