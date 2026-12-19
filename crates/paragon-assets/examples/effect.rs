//! Prints a visual effect: its row, its model's nodes (emitters with their main numbers and
//! materials, lights, hooks) and its phases' clips and events: `cargo run --example effect -- <row>`.
use paragon_assets::{Clip, Effect, Index, clip_events};
fn main() {
    let arg = std::env::args()
        .nth(1)
        .expect("a row of the visual effects table, or a model");
    let game = paragon_assets::game_install();
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let row = match arg.parse::<i64>() {
        Ok(id) => index.effect_row(id).unwrap(),
        Err(_) => paragon_assets::EffectRow {
            sizes: vec![(arg.clone(), 0.0)],
            tree: arg,
            ..Default::default()
        },
    };
    println!("{row:?}");
    let (name, _) = row.sizes.first().expect("a model in slot 1");
    let model = name.trim().to_ascii_lowercase();
    let effect = Effect::parse(&index.read(&format!("{model}.mmh")).unwrap()).unwrap();
    println!("presimulate {} s", effect.presimulate_time);
    if let Some(rm) = effect.remote_material {
        let rm_exports: Vec<_> = effect
            .exports
            .iter()
            .map(|e| format!("{}:{}", e.name, e.parameter))
            .collect();
        println!(
            "remote_material decal={:?} tint={:?} falloff={} invert={} alpha={} exports={rm_exports:?}",
            effect.remote_decal, rm.tint, rm.falloff, rm.invert, rm.alpha
        );
    }
    for (i, item) in effect.items.iter().enumerate() {
        print!(
            "{i} {} {} under {:?} at {:?}",
            item.kind, item.name, item.parent, item.translation
        );
        if let Some(hook) = item.crust_hook {
            print!(" hook {hook}");
        }
        if let Some(e) = &item.emitter {
            print!(
                " | {} ({}) type {} rate {}+-{} life {}+-{} speed {} facing {} inherit {} sheet {}x{} at {} fps, {} keys {:?} linked {}",
                e.material,
                e.material_library,
                e.kind,
                e.birth_rate,
                e.birth_rate_range,
                e.life,
                e.life_range,
                e.initial_speed,
                e.orientation_behavior,
                e.particle_inheritance,
                e.flipbook_columns,
                e.flipbook_rows,
                e.flipbook_frames_per_second,
                e.age_map.len(),
                e.spawn_volume.as_ref().map(|v| (v.kind, v.radius)),
                e.link_particles_together
            );
        }
        if let Some(e) = &item.emitter {
            let keys: Vec<_> = e
                .age_map
                .iter()
                .map(|k| {
                    format!(
                        "[{:.2} rgba({:.2},{:.2},{:.2},{:.2}) sx{:.2} sy{:.2}]",
                        k.life_elapsed, k.colour[0], k.colour[1], k.colour[2], k.colour[3], k.scale_x, k.scale_y
                    )
                })
                .collect();
            print!(
                " | scale x{} y{} range {} accel {:?} | ages {}",
                e.age_map_scale_x_multiplier,
                e.age_map_scale_y_multiplier,
                e.scale_range,
                e.acceleration,
                keys.join(" ")
            );
        }
        if let Some(l) = &item.light {
            print!(" | light {:?} radius {}", l.colour, l.radius);
        }
        let exports: Vec<_> = item
            .exports
            .iter()
            .map(|e| format!("{}:{}", e.name, e.parameter))
            .collect();
        println!(" exports {exports:?}");
    }
    let tree = format!("{}.anb", row.tree.trim().to_ascii_lowercase());
    for (phase, animation) in [("cast", 500), ("impact", 502), ("duration", 501), ("cessation", 503)] {
        let Some(file) = index.anim_clip_in_tree(&tree, animation) else {
            continue;
        };
        let clip = Clip::parse(&index.read(&file).unwrap()).unwrap();
        println!("{phase}: {file}, {} s", clip.length);
        for c in &clip.channels {
            let keys: Vec<_> = c.keys.iter().map(|(t, v)| format!("{t:.2}:{v:.2?}")).collect();
            println!("  {}_{}: {}", c.node, c.what, keys.join(" "));
        }
        let stem = file.strip_suffix(".ani").unwrap_or(&file);
        if let Ok(events) = index.read(&format!("{stem}.evt")).and_then(|b| clip_events(&b)) {
            for e in events {
                println!("  event {} at {:.2} s: {}", e.id, e.time, e.text);
            }
        }
    }
}
