//! Prints a cutscene: its length, frames a second, blend tree and stage, and each actor with its
//! actions (type, times, curves' vertices): `cargo run -p paragon-data --example cutscene -- bhmcs_intro`, or a
//! conversation's line's cut `-- bhm100_jowan 23`.
use daolib_sys::Index;
use paragon_formats::conversation::{Conversation, Cut};
use paragon_formats::cutscene::{Cutscene, Kind};
use paragon_formats::gff4;
fn main() {
    let name = std::env::args()
        .nth(1)
        .expect("a cutscene's name, or a conversation's and a line");
    let game = std::env::var_os("PARAGON_GAME").map_or_else(
        || std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        std::path::PathBuf::from,
    );
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let cut = match std::env::args().nth(2).and_then(|l| l.parse::<usize>().ok()) {
        Some(at) => {
            let bytes = index.read(&format!("{name}.dlg")).unwrap();
            let c = Conversation::parse(&bytes).unwrap();
            let l = c.lines[at].as_ref().unwrap();
            println!(
                "line {at}: cut {:?} stage {:?} at speaker {:?} speaker {:?}",
                l.cut, l.stage_name, l.stage_at_current_location, l.speaker
            );
            match &l.cut {
                Some(Cut::InLine) => Cutscene::of_line(&gff4::File::parse(&bytes).unwrap(), at).unwrap(),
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
            let (mut speed, mut offset) = (0.0, 0.0);
            match &x.kind {
                Kind::PlayAnimation(animation) => {
                    extra.push_str(&format!(" anim {:?}", animation.animation));
                    (speed, offset) = (animation.speed, animation.start_offset);
                }
                Kind::SpeakLine(line) => {
                    if !line.vo_bank.is_empty() {
                        extra.push_str(&format!(" vo {:?}", line.vo_bank));
                    }
                    if let Some(text) = &line.text {
                        extra.push_str(&format!(" text {}", text.strref));
                    }
                }
                Kind::AnimateFace(face) => {
                    if let Some(text) = &face.text {
                        extra.push_str(&format!(" text {}", text.strref));
                    }
                }
                Kind::JumpToCamera(jump) => {
                    extra.push_str(&format!(" tag {:?}", jump.tag));
                    if jump.place_default {
                        extra.push_str(" [default camera]");
                    }
                    if jump.henchman {
                        extra.push_str(" [henchman camera]");
                    }
                }
                Kind::JumpToPlace(jump) => extra.push_str(&format!(" tag {:?} look at {:?}", jump.tag, jump.look_at)),
                Kind::FrameBufferEffect(effect) => extra.push_str(&format!(" effect {:?}", effect.effect)),
                Kind::Sound { event } => extra.push_str(&format!(" sound {event:?}")),
                Kind::MakeActiveCamera { camera: Some(id) } => extra.push_str(&format!(" actor {id}")),
                Kind::Headtracking(look) => {
                    if let Some(id) = look.target {
                        extra.push_str(&format!(" actor {id}"));
                    }
                }
                Kind::LinkToActor(link) => extra.push_str(&format!(" actor {} node {}", link.target, link.node)),
                _ => {}
            }
            println!(
                "  {} {:2} cat {:2} {:8.3}..{:8.3} speed {:.2} off {:.2} curves {}{extra}",
                x.template,
                x.kind.number(),
                x.category,
                x.start,
                x.stop.min(9999.0),
                speed,
                offset,
                x.curves.len()
            );
            if let Kind::FrameBufferEffect(effect) = &x.kind {
                for p in &effect.parameters {
                    println!(
                        "      parameter {:?} value {} curve {} element {}",
                        p.name, p.value, p.curve, p.element
                    );
                }
            }
            if verbose {
                for c in &x.curves {
                    let v: Vec<String> = c
                        .vertices
                        .iter()
                        .enumerate()
                        .map(|(k, v)| {
                            let transition = c.transitions.get(k).map_or(0, |t| t.kind);
                            format!("({:.2},{:.2},{transition})", v.time, v.value)
                        })
                        .collect();
                    println!("      base {:.2}: {}", c.base, v.join(" "));
                }
            }
        }
    }
}
