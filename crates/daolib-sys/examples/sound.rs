//! Prints what an area says of its sound and what its events are: `cargo run --example sound -- <area>`,
//! or `-- fev <project> [event path prefix]` for a project's events with their layers and sounds.
use daolib_sys::{Area, Fev, Index};
use std::path::PathBuf;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let game = PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    if args.first().map(String::as_str) == Some("fev") {
        let dir = game.join(r"packages\core\audio\sound");
        let fev = Fev::parse(&std::fs::read(dir.join(format!("{}.fev", args[1]))).unwrap()).unwrap();
        if args.get(2).map(String::as_str) == Some("--loops") {
            let (mut agree, mut dis) = (0, 0);
            for e in &fev.events {
                let rule = e
                    .layers
                    .iter()
                    .flat_map(|l| &l.instances)
                    .any(|i| i.mode == 0 || i.loop_mode == 1);
                let named = e.path.to_lowercase().ends_with("_lp") || e.path.to_lowercase().contains("loop");
                if rule == named {
                    agree += 1
                } else {
                    dis += 1;
                    if dis < 12 {
                        println!("  differs: {} rule={rule}", e.path)
                    }
                }
            }
            println!(
                "{} events: rule agrees with the name {agree}, differs {dis}",
                fev.events.len()
            );
            return;
        }
        let prefix = args.get(2).cloned().unwrap_or_default().to_lowercase();
        println!(
            "{}: banks {:?}, {} events, {} definitions",
            fev.name,
            fev.banks,
            fev.events.len(),
            fev.definitions.len()
        );
        for e in fev
            .events
            .iter()
            .filter(|e| e.path.to_lowercase().starts_with(&prefix))
            .take(40)
        {
            println!(
                "{} cat={} vol={} pitch={} mode={:#x} dist={}..{} fade={}/{} maxpb={} simple={}",
                e.path,
                e.category,
                e.volume,
                e.pitch,
                e.mode,
                e.min_distance,
                e.max_distance,
                e.fade_in_ms,
                e.fade_out_ms,
                e.max_playbacks,
                e.simple
            );
            for p in &e.parameters {
                println!("    param {} {}..{}", p.name, p.min, p.max);
            }
            for l in &e.layers {
                println!("    layer param={:?}", l.parameter);
                for en in &l.envelopes {
                    println!(
                        "      envelope param={:?} dsp={:?} flags={:#x} {:?}",
                        en.parameter, en.dsp, en.flags, en.points
                    );
                }
                for i in &l.instances {
                    let d = &fev.definitions[i.definition as usize];
                    println!(
                        "      inst {}..+{} loop={} mode={} count={} def {} mode={} vol={} pitch={} entries={} spawn={}..{} max={} unk={:?}",
                        i.start,
                        i.length,
                        i.loop_mode,
                        i.mode,
                        i.loop_count,
                        d.name,
                        d.play_mode,
                        d.volume,
                        d.pitch,
                        d.entries.len(),
                        d.spawn_min,
                        d.spawn_max,
                        d.max_spawned,
                        d.unknown
                    );
                    for en in d.entries.iter().take(3) {
                        println!(
                            "        {} {} #{} {}ms w{} {}",
                            en.kind, en.bank, en.sample_index, en.length_ms, en.weight, en.file
                        );
                    }
                }
            }
        }
        return;
    }
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let area = Area::parse(&index.read(&format!("{}.are", args[0])).unwrap()).unwrap();
    println!(
        "music {:?} reverb {:?} sounds {}",
        area.music_preset,
        area.reverb_preset,
        area.sounds.len()
    );
    for s in area.sounds.iter().take(60) {
        println!(
            "  {} tag={:?} at {:?} vol {} pitch {} fade {}/{} mult {} cone {}/{}/{} pri {} occ {} active {}",
            s.event,
            s.tag,
            s.at,
            s.volume,
            s.pitch,
            s.fade_in_ms,
            s.fade_out_ms,
            s.max_distance_mult,
            s.cone_inside,
            s.cone_outside,
            s.cone_volume,
            s.priority,
            s.occludable,
            s.active
        );
    }
    for (i, t) in area.triggers.iter().enumerate() {
        println!(
            "trigger {i} kind {} tag {:?} reverb {:?} sounds {} music {:?} at {:?}",
            t.kind,
            t.object.tag,
            t.reverb,
            t.sounds.len(),
            t.music,
            t.object.at
        );
    }
}
