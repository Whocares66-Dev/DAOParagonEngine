//! The oracle for paragon-formats' level readers: every level layout (`.arl`), room definition (`.rml`) and room light
//! layout (`_ll.mmh`, `_lc.mmh`) of the install read both ways, by DAOLib (through paragon-assets) and by
//! `paragon_formats::level`, and every value paragon-assets gives compared, floats by their bits. Skipped where there is
//! no install (PARAGON_GAME names another).
//!
//! paragon-assets gives less than the new readers do (a layout's id, names, centre, winds, chunks, minimap and room bounds;
//! a light's ambient name, place and tint; a probe's name and irradiance file are not passed through the shim), and in
//! its own shapes: the atmosphere and the clouds as one list, an effect's parameter as its first float, a lamp's flags
//! as numbers. Each is compared in paragon-assets's shape.

use std::collections::BTreeSet;
use std::path::PathBuf;

use paragon_assets::Index;
use paragon_formats::level::{layout, lights, room};

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

/// The resources whose names end in `suffix` (any case), each name once.
fn ending(index: &Index, suffix: &str) -> BTreeSet<String> {
    let suffix = suffix.to_ascii_lowercase();
    index
        .names()
        .filter(|n| n.to_ascii_lowercase().ends_with(&suffix))
        .collect()
}

/// Floats compared by their bits, so that a NaN of the file equals itself.
fn bits(floats: &[f32]) -> Vec<u32> {
    floats.iter().map(|f| f.to_bits()).collect()
}

fn same_floats(theirs: &[f32], ours: &[f32]) -> bool {
    bits(theirs) == bits(ours)
}

/// What became of one file read both ways.
enum Outcome {
    Same,
    BothRefused,
    Differs(String),
}

/// Both readers over one file: compared where both read it, else which refused it.
fn both<T, O>(
    theirs: Result<T, impl std::fmt::Display>,
    ours: Result<O, impl std::fmt::Display>,
    same: impl FnOnce(&T, &O) -> Result<(), String>,
) -> Outcome {
    match (theirs, ours) {
        (Ok(t), Ok(o)) => same(&t, &o).map_or_else(Outcome::Differs, |()| Outcome::Same),
        (Err(_), Err(_)) => Outcome::BothRefused,
        (Ok(_), Err(e)) => Outcome::Differs(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
        (Err(e), Ok(_)) => Outcome::Differs(format!("paragon-formats reads it, DAOLib refuses it: {e}")),
    }
}

/// Runs `check` over every file of `names`, and asserts that none differs and that at least `at_least` were read.
fn over(index: &Index, names: BTreeSet<String>, at_least: usize, check: impl Fn(&[u8]) -> Outcome) {
    let (mut read, mut refused) = (0usize, 0usize);
    let mut wrong = Vec::new();
    for name in names {
        let Ok(bytes) = index.read(&name) else { continue };
        match check(&bytes) {
            Outcome::Same => read += 1,
            Outcome::BothRefused => refused += 1,
            Outcome::Differs(what) => wrong.push(format!("{name}: {what}")),
        }
    }
    println!("{read} files read the same, {refused} refused by both");
    assert!(
        wrong.is_empty(),
        "{} files differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(read >= at_least, "only {read} files read");
}

/// The layouts the game takes: 213 (DAOLib #154), 158 of them in the core's folders.
const LAYOUTS_AT_LEAST: usize = 150;

fn same_layout(theirs: &paragon_assets::LevelLayout, ours: &layout::LevelLayout) -> Result<(), String> {
    let differs = |what: &str| Err(format!("the layout's {what} differs"));
    if theirs.sky_dome != ours.sky_dome || theirs.wind != ours.global_wind {
        return differs("sky dome or wind");
    }
    if !same_floats(&theirs.sun_direction, &ours.sun_direction) || !same_floats(&theirs.sun_colour, &ours.sun_colour) {
        return differs("sun");
    }
    if theirs.sun_colour_char.map(|c| bits(&c)) != ours.sun_colour_on_characters.map(|c| bits(&c)) {
        return differs("sun on characters");
    }
    if theirs.sun_occluded_char != ours.sun_occluded_on_characters {
        return differs("sun's occlusion on characters");
    }
    let effects: Vec<(String, Vec<(String, u32)>)> = ours
        .effects
        .iter()
        .map(|e| {
            let parameters = e
                .parameters
                .iter()
                .map(|p| (p.name.clone(), p.first().to_bits()))
                .collect();
            (e.name.clone(), parameters)
        })
        .collect();
    let their_effects: Vec<(String, Vec<(String, u32)>)> = theirs
        .effects
        .iter()
        .map(|e| {
            let parameters = e.parameters.iter().map(|(n, v)| (n.clone(), v.to_bits())).collect();
            (e.name.clone(), parameters)
        })
        .collect();
    if effects != their_effects {
        return differs("frame effects");
    }
    let sky: Vec<(String, Vec<u32>)> = ours
        .atmosphere
        .iter()
        .chain(&ours.clouds)
        .map(|v| (v.name.clone(), bits(&v.floats)))
        .collect();
    let their_sky: Vec<(String, Vec<u32>)> = theirs.atmosphere.iter().map(|(n, f)| (n.clone(), bits(f))).collect();
    if sky != their_sky {
        return differs("atmosphere or clouds");
    }
    if theirs.trees != ours.trees || !same_floats(&theirs.tree_tint, &ours.tree_tint) {
        return differs("trees");
    }
    let rooms: Vec<(i32, String)> = ours.rooms.iter().map(|r| (r.id, r.file.clone())).collect();
    if theirs.rooms != rooms {
        return differs("rooms");
    }
    if theirs.chunked != ours.chunks.is_some() {
        return differs("chunking");
    }
    if theirs.cutoff_height != ours.cutoff_height || theirs.cutoff_enabled != ours.cutoff_enabled {
        return differs("cutoff");
    }
    if theirs.light_subsets != ours.light_subsets {
        return differs("light subsets");
    }
    Ok(())
}

/// Every level layout of the install shall read through paragon-formats as through DAOLib: the same files refused, and
/// in each the sky, sun, effects, atmosphere, clouds, trees, rooms, chunking, cutoff and light subsets the same.
#[test]
fn the_installs_level_layouts_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let names = ending(&index, ".arl");
    over(&index, names, LAYOUTS_AT_LEAST, |bytes| {
        both(
            paragon_assets::LevelLayout::parse(bytes),
            layout::read(bytes),
            same_layout,
        )
    });
}

/// The room definitions the game takes: 6,738 read by DAOLib (#182), 6,027 of them in the core's levels.
const ROOMS_AT_LEAST: usize = 5000;

fn same_room(theirs: &paragon_assets::Room, ours: &room::Room) -> Result<(), String> {
    let differs = |what: &str| Err(format!("the room's {what} differs"));
    let (at, turn) = theirs.transform();
    if !same_floats(&at, &ours.at) || !same_floats(&turn, &ours.turn) {
        return differs("place");
    }
    if theirs.sees() != ours.sees || theirs.connects() != ours.connects || theirs.light_vis() != ours.light_vis {
        return differs("rooms seen, connected or lit");
    }
    let models = theirs.models();
    if models.len() != ours.models.len() {
        return Err(format!("{} models against {}", models.len(), ours.models.len()));
    }
    for (i, (t, o)) in models.iter().zip(&ours.models).enumerate() {
        let differs = |what: &str| Err(format!("model {i}'s {what} differs"));
        if t.file != o.file || t.instance_id != o.instance_id {
            return differs("file or instance id");
        }
        if !same_floats(&t.at, &o.at) || !same_floats(&t.turn, &o.turn) || t.scale.to_bits() != o.scale.to_bits() {
            return differs("place");
        }
        let parts: Vec<(String, String, Vec<u32>)> = o
            .parts
            .iter()
            .map(|p| (p.part.clone(), p.atlas.clone(), bits(&p.offset_scale)))
            .collect();
        let their_parts: Vec<(String, String, Vec<u32>)> = t
            .parts
            .iter()
            .map(|p| (p.part.clone(), p.atlas.clone(), bits(&p.offset_scale)))
            .collect();
        if parts != their_parts {
            return differs("lightmaps");
        }
        let params: Vec<(String, Vec<u32>)> = o.user_params.iter().map(|p| (p.name.clone(), bits(&p.value))).collect();
        let their_params: Vec<(String, Vec<u32>)> = t.user_params.iter().map(|(n, v)| (n.clone(), bits(v))).collect();
        if params != their_params {
            return differs("user parameters");
        }
        if t.cut_away_override != o.cut_away_override
            || t.default_animation != o.default_animation
            || t.blend_tree != o.blend_tree
        {
            return differs("cut-away override or animation");
        }
    }
    let trees = theirs.trees();
    if trees.len() != ours.trees.len() {
        return Err(format!("{} trees against {}", trees.len(), ours.trees.len()));
    }
    for (i, (t, o)) in trees.iter().zip(&ours.trees).enumerate() {
        if !same_floats(&t.at, &o.at)
            || !same_floats(&t.turn, &o.turn)
            || t.scale.to_bits() != o.scale.to_bits()
            || t.tree != o.tree
            || !same_floats(&t.tint, &o.tint)
            || t.draw_distance != i32::from(o.draw_distance)
        {
            return Err(format!("tree {i} differs"));
        }
    }
    Ok(())
}

/// Every room definition of the install shall read through paragon-formats as through DAOLib: the same files refused,
/// and in each the place, the rooms it sees, connects and takes lights from, every placed model and every tree the
/// same.
#[test]
fn the_installs_rooms_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let names = ending(&index, ".rml");
    over(&index, names, ROOMS_AT_LEAST, |bytes| {
        both(paragon_assets::Room::parse(bytes), room::read(bytes), same_room)
    });
}

/// The room light layouts the game takes: 2,581 `_ll.mmh` and 1,448 `_lc.mmh` (DAOLib #152), 2,257 of them in the
/// core's levels.
const LIGHTS_AT_LEAST: usize = 2000;

fn same_lights(theirs: &paragon_assets::Layout, ours: &lights::Lights) -> Result<(), String> {
    if theirs.lamps.len() != ours.lamps.len() {
        return Err(format!("{} lamps against {}", theirs.lamps.len(), ours.lamps.len()));
    }
    for (i, (t, o)) in theirs.lamps.iter().zip(&ours.lamps).enumerate() {
        let same = t.name == o.name
            && same_floats(&t.at, &o.at)
            && same_floats(&t.colour, &o.colour)
            && t.radius.to_bits() == o.radius.to_bits()
            && t.variation.to_bits() == o.variation.to_bits()
            && t.period.to_bits() == o.period.to_bits()
            && t.period_delta.to_bits() == o.period_delta.to_bits()
            && t.is_static == o.is_static
            && t.affect_domain == o.affect_domain
            && t.can_be_occluded == o.can_be_occluded
            && t.version == o.version;
        if !same {
            return Err(format!("lamp {i} differs"));
        }
    }
    if theirs.ambient.map(|c| bits(&c)) != ours.ambient.as_ref().map(|a| bits(&a.colour)) {
        return Err("the ambient light differs".to_owned());
    }
    if theirs.probes.len() != ours.probes.len() {
        return Err(format!("{} probes against {}", theirs.probes.len(), ours.probes.len()));
    }
    for (i, (t, o)) in theirs.probes.iter().zip(&ours.probes).enumerate() {
        if !same_floats(&t.at, &o.at) || t.cube != o.cube || !same_floats(&t.irradiance, &o.irradiance) {
            return Err(format!("probe {i} differs"));
        }
    }
    Ok(())
}

/// Every room light layout of the install shall read through paragon-formats as through DAOLib: the same files
/// refused, and in each every lamp, the ambient light and every probe the same, each at the same place.
#[test]
fn the_installs_room_lights_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut names = ending(&index, "_ll.mmh");
    names.extend(ending(&index, "_lc.mmh"));
    over(&index, names, LIGHTS_AT_LEAST, |bytes| {
        both(paragon_assets::Layout::parse(bytes), lights::read(bytes), same_lights)
    });
}
