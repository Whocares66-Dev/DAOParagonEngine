//! Prints a cutscene: its length, frames a second, blend tree and stage, and each actor with its
//! actions (type, times, curves' vertices): `cargo run -p paragon-data --example cutscene -- bhmcs_intro`, or a
//! conversation's line's cut `-- bhm100_jowan 23`.
use daolib_sys::{Cutscene, Index};
use paragon_formats::conversation::{Conversation, Cut};
fn main() {
    let name = std::env::args()
        .nth(1)
        .expect("a cutscene's name, or a conversation's and a line");
    let game = std::env::var_os("PARAGON_GAME").map_or_else(
        || std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        std::path::PathBuf::from,
    );
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let cut = match std::env::args().nth(2).and_then(|l| l.parse::<u32>().ok()) {
        Some(at) => {
            let bytes = index.read(&format!("{name}.dlg")).unwrap();
            let c = Conversation::parse(&bytes).unwrap();
            let l = c.lines[at as usize].as_ref().unwrap();
            println!(
                "line {at}: cut {:?} stage {:?} at speaker {:?} speaker {:?}",
                l.cut, l.stage_name, l.stage_at_current_location, l.speaker
            );
            match &l.cut {
                Some(Cut::InLine) => Cutscene::of_line(&bytes, at).unwrap(),
                Some(Cut::Named(Some(name))) => {
                    let n = name.strip_suffix(".cut").unwrap_or(name);
                    Cutscene::parse(&index.read(&format!("{n}.cut")).unwrap()).unwrap()
                }
                other => panic!("line {at} has no cut this reads: {other:?}"),
            }
        }
        None => Cutscene::parse(&index.read(&format!("{name}.cut")).unwrap()).unwrap(),
    };
    println!(
        "{:.2} s at {} fps, tree {:?}, stage {:?}, area {:?}, end script {:?}",
        cut.run_time, cut.fps, cut.blend_tree, cut.stage, cut.area, cut.end_script
    );
    println!("henchman tag {:?}", cut.henchman_tag);
    let verbose = std::env::var_os("CUT_CURVES").is_some();
    for a in &cut.actors {
        println!(
            "actor {} {:?} model {:?} creature {:?} tag {:?} target {:?} pose {:?} origin {:?} {:?} final {:?} {:?}",
            a.id,
            a.name,
            a.model,
            a.creature,
            a.mapping_tag,
            a.camera_target,
            a.pose,
            a.origin_position,
            a.origin_orientation,
            a.final_position,
            a.final_orientation
        );
        for x in &a.actions {
            let mut extra = String::new();
            for (k, v) in [
                ("anim", &x.animation),
                ("vo", &x.vo_bank),
                ("tag", &x.tag),
                ("effect", &x.effect),
                ("sound", &x.sound),
            ] {
                if !v.is_empty() {
                    extra.push_str(&format!(" {k} {v:?}"));
                }
            }
            if x.stage_camera_default {
                extra.push_str(" [default camera]");
            }
            if x.stage_camera_henchman {
                extra.push_str(" [henchman camera]");
            }
            if x.actor >= 0 {
                extra.push_str(&format!(" actor {}", x.actor));
            }
            if x.text != u32::MAX && x.text != 0 {
                extra.push_str(&format!(" text {}", x.text));
            }
            println!(
                "  {} {:2} cat {:2} {:8.3}..{:8.3} speed {:.2} off {:.2} curves {}{extra}",
                x.kind,
                x.kind_type,
                x.category,
                x.start,
                x.stop.min(9999.0),
                x.speed,
                x.start_offset,
                x.curves.len()
            );
            for p in &x.parameters {
                println!(
                    "      parameter {:?} value {} curve {:?} element {:?}",
                    p.name, p.value, p.curve, p.vector
                );
            }
            if verbose {
                for c in &x.curves {
                    let v: Vec<String> = c
                        .vertices
                        .iter()
                        .map(|v| format!("({:.2},{:.2},{})", v.time, v.value, v.transition))
                        .collect();
                    println!("      base {:.2}: {}", c.base, v.join(" "));
                }
            }
        }
    }
}
