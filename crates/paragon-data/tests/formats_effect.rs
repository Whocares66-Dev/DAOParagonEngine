//! Visual effect models (`fx*.mmh`) and the visual effects table (`vfx_base.gda`, worksheet 8) from the installed
//! game: compare `paragon_formats::effect` against the engine-facing `paragon_assets` adapters across every installed
//! effect model and row. Skipped where there is no install (`PARAGON_GAME` names another, and panics if invalid).

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use paragon_assets::{Effect as AssetEffect, EffectItem, EffectLight, GdaTables, Index};
use paragon_formats::effect::{self, Effect, Item, Light, RemoteMaterial};

/// The `fx*.mmh` effect models the install holds, at the least (DAOLib #181: 600 shipped).
const EFFECT_MODELS_AT_LEAST: usize = 500;
/// The rows of `vfx_base.gda` (worksheet 8), at the least (993 in base Origins).
const EFFECT_ROWS_AT_LEAST: usize = 800;
/// `m2da_base` worksheet 8 (`vfx_base.gda`).
const VISUAL_EFFECTS_WORKSHEET: i32 = 8;

fn effect_model_names(index: &Index) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            let lower = n.to_ascii_lowercase();
            lower.starts_with("fx") && lower.ends_with(".mmh")
        })
        .collect()
}

fn same_remote(asset: &AssetEffect, ours: Option<&RemoteMaterial>) -> bool {
    match (&asset.remote_material, ours) {
        (None, None) => asset.remote_decal.is_empty(),
        (Some(a), Some(b)) => {
            asset.remote_decal == b.decal
                && a.tint.map(f32::to_bits) == b.tint.map(f32::to_bits)
                && a.falloff.to_bits() == b.fresnel_falloff.to_bits()
                && a.invert == b.invert_fresnel
                && a.alpha.to_bits() == b.alpha.to_bits()
        }
        _ => false,
    }
}

fn same_light(asset: Option<&EffectLight>, ours: Option<&Light>) -> bool {
    match (asset, ours) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.colour.map(f32::to_bits) == b.colour.map(f32::to_bits)
                && a.radius.to_bits() == b.radius.to_bits()
                && a.intensity_variation.to_bits() == b.intensity_variation.to_bits()
                && a.intensity_period.to_bits() == b.intensity_period.to_bits()
                && a.intensity_period_delta.to_bits() == b.intensity_period_delta.to_bits()
                && a.affect_domain == u32::from(b.affect_domain)
                && a.use_variation_tint == b.use_variation_tint
        }
        _ => false,
    }
}

fn same_item(asset: &EffectItem, ours: &Item) -> bool {
    let exports_match = asset.exports.len() == ours.node.exports.len()
        && asset
            .exports
            .iter()
            .zip(&ours.node.exports)
            .all(|(a, b)| a.name == b.name && a.parameter == b.variable_type);
    let emitter_match = match (&asset.emitter, &ours.emitter) {
        (None, None) => !asset.is_physics_object_spawn_emitter && asset.emitter_attachments.is_empty(),
        (Some(a), Some(b)) => {
            a.kind == u32::from(b.kind)
                && a.material == b.material
                && a.material_library == b.material_library
                && a.mesh_particle_model == b.mesh_particle_model
                && a.birth_rate.to_bits() == b.birth_rate.to_bits()
                && a.life.to_bits() == b.life.to_bits()
                && a.age_map.len() == b.age_map.len()
                && a.splat.is_some() == b.splat.is_some()
                && a.spawn_volume.is_some() == b.spawn_volume.is_some()
                && asset.is_physics_object_spawn_emitter == b.is_physics_object_spawn_emitter
                && asset.emitter_attachments == b.attachments
        }
        _ => false,
    };
    asset.name == ours.node.name
        && asset.kind == ours.node.kind
        && asset.parent == ours.node.parent
        && asset.translation.map(f32::to_bits) == ours.node.translation.map(f32::to_bits)
        && asset.rotation.map(f32::to_bits) == ours.node.rotation.map(f32::to_bits)
        && asset.scale.to_bits() == ours.node.scale.unwrap_or(1.0).to_bits()
        && asset.crust_hook == ours.node.crust_hook
        && exports_match
        && emitter_match
        && same_light(asset.light.as_ref(), ours.light.as_ref())
}

fn check_effect_model(name: &str, bytes: &[u8], faults: &mut Vec<String>) -> Option<Effect> {
    let (theirs, ours) = match (AssetEffect::parse(bytes), effect::read(bytes)) {
        (Ok(theirs), Ok(ours)) => (theirs, ours),
        (Err(_), Err(_)) => return None,
        (theirs, ours) => {
            faults.push(format!("{name}: asset read {}, ours {:?}", theirs.is_ok(), ours.err()));
            return None;
        }
    };
    if theirs.presimulate_time.to_bits() != ours.presimulate_time.to_bits() {
        faults.push(format!("{name}: presimulate_time differs"));
    }
    if !same_remote(&theirs, ours.remote_material.as_ref()) {
        faults.push(format!("{name}: remote material differs"));
    }
    let blueprint_exports_match = theirs.exports.len() == ours.exports.len()
        && theirs
            .exports
            .iter()
            .zip(&ours.exports)
            .all(|(a, b)| a.name == b.name && a.parameter == b.variable_type);
    if !blueprint_exports_match {
        faults.push(format!("{name}: blueprint exports differ"));
    }
    if theirs.items.len() != ours.items.len() {
        faults.push(format!(
            "{name}: {} items, ours {}",
            theirs.items.len(),
            ours.items.len()
        ));
        return Some(ours);
    }
    for (idx, (their, our)) in theirs.items.iter().zip(&ours.items).enumerate() {
        if !same_item(their, our) {
            faults.push(format!("{name}: item {idx} ({}) differs", our.node.name));
        }
        if !our.node.name.is_empty() && ours.find(&our.node.name).is_none() {
            faults.push(format!("{name}: Effect::find missed {:?}", our.node.name));
        }
        for exported in &our.node.exports {
            if !exported.name.is_empty() && ours.drives(&exported.name).is_none() {
                faults.push(format!("{name}: Effect::drives missed {:?}", exported.name));
            }
        }
    }
    for exported in &ours.exports {
        if !exported.name.is_empty() && ours.remote_material_export(&exported.name).is_none() {
            faults.push(format!(
                "{name}: Effect::remote_material_export missed {:?}",
                exported.name
            ));
        }
    }
    Some(ours)
}

/// Every installed `fx*.mmh` effect model shall parse identically through `paragon_formats::effect::read` and
/// `paragon_assets::Effect::parse`, covering emitters, lights, remote materials, splats, spawn volumes, and exports.
#[test]
fn installed_effect_models_retain_their_authored_fields() {
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let mut files = 0usize;
    let mut unread = 0usize;
    let mut emitters = 0usize;
    let mut lights = 0usize;
    let mut remotes = 0usize;
    let mut splats = 0usize;
    let mut volumes = 0usize;
    let mut exports = 0usize;
    let mut faults = Vec::new();

    for name in effect_model_names(&index) {
        let Ok(bytes) = index.read(&name) else {
            unread += 1;
            continue;
        };
        files += 1;
        if let Some(parsed) = check_effect_model(&name, &bytes, &mut faults) {
            remotes += usize::from(parsed.remote_material.is_some());
            exports += parsed.exports.len();
            for item in &parsed.items {
                if let Some(e) = &item.emitter {
                    emitters += 1;
                    splats += usize::from(e.splat.is_some());
                    volumes += usize::from(e.spawn_volume.is_some());
                }
                lights += usize::from(item.light.is_some());
                exports += item.node.exports.len();
            }
        }
    }
    println!(
        "effects: {files} models ({unread} unread), {emitters} emitters, {lights} lights, \
         {remotes} remote materials, {splats} splats, {volumes} spawn volumes, {exports} exports, {} faults",
        faults.len()
    );
    assert!(
        faults.is_empty(),
        "effects: {} faults, the first: {:#?}",
        faults.len(),
        &faults[..faults.len().min(12)]
    );
    assert!(files >= EFFECT_MODELS_AT_LEAST, "only {files} effect models read");
    assert!(emitters > 0, "no emitters found");
    assert!(lights > 0, "no lights found");
    assert!(remotes > 0, "no remote materials found");
    assert!(splats > 0, "no splats found");
    assert!(volumes > 0, "no spawn volumes found");
    assert!(exports > 0, "no exports found");
}

/// Every row of the merged `vfx_base` worksheet (table 8) shall match between `paragon_formats::effect::row_of` and
/// `Index::effect_row`, and every referenced `.mmh` model present in the install shall parse cleanly.
#[test]
fn installed_vfx_table_rows_and_referenced_models_read() {
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let tables = GdaTables::of(&index);
    let merged = tables
        .worksheet(&index, VISUAL_EFFECTS_WORKSHEET)
        .expect("vfx_base worksheet 8");
    let mut rows = 0usize;
    let mut referenced_models = BTreeSet::new();
    let mut faults = Vec::new();

    for entry in merged.rows() {
        let id = entry.id;
        let Some(ours) = effect::row_of(merged, id) else {
            faults.push(format!("vfx row {id}: row_of returned None"));
            continue;
        };
        let theirs = match index.effect_row(i64::from(id)) {
            Ok(row) => row,
            Err(e) => {
                faults.push(format!("vfx row {id}: Index::effect_row failed: {e}"));
                continue;
            }
        };
        rows += 1;
        let our_sizes: Vec<(String, u32)> = ours.sizes.iter().map(|s| (s.model.clone(), s.size.to_bits())).collect();
        let their_sizes: Vec<(String, u32)> = theirs.sizes.iter().map(|(m, s)| (m.clone(), s.to_bits())).collect();
        if ours.label != theirs.label
            || ours.kind != theirs.kind
            || ours.tree != theirs.tree
            || ours.crust != theirs.crust
            || ours.fixed_orientation != theirs.fixed_orientation
            || ours.align_to_ground != theirs.align_to_ground
            || ours.pause_animate != theirs.pause_animate
            || ours.show_in_paper_doll != theirs.show_in_paper_doll
            || ours.tint != theirs.tint
            || ours.impact.name != theirs.sound_impact
            || ours.duration.name != theirs.sound_duration
            || ours.cessation.name != theirs.sound_cessation
            || our_sizes != their_sizes
        {
            faults.push(format!("vfx row {id} ({}): differs from Index::effect_row", ours.label));
        }
        for sized in &ours.sizes {
            let trimmed = sized.model.trim();
            if !trimmed.is_empty() {
                referenced_models.insert(format!("{}.mmh", trimmed.to_ascii_lowercase()));
            }
        }
    }

    let mut checked_models = 0usize;
    for model in &referenced_models {
        let Ok(bytes) = index.read(model) else { continue };
        checked_models += 1;
        let _ = check_effect_model(model, &bytes, &mut faults);
    }

    println!(
        "vfx rows: {rows} rows, {checked_models}/{} referenced models parsed, {} faults",
        referenced_models.len(),
        faults.len()
    );
    assert!(
        faults.is_empty(),
        "vfx rows: {} faults, the first: {:#?}",
        faults.len(),
        &faults[..faults.len().min(12)]
    );
    assert!(rows >= EFFECT_ROWS_AT_LEAST, "only {rows} vfx rows read");
    assert!(checked_models >= 200, "only {checked_models} referenced models parsed");
}
