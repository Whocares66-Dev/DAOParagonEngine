//! Prints what an area places: its creatures and placeables (template, tag, place, active), its
//! script triggers (tag, kind, script, place, outline) and waypoints: `cargo run --example area --
//! bhm600ar_fade_harrowing`.
use paragon_assets::{Area, AreaObject, Index};
fn main() {
    let name = std::env::args().nth(1).expect("an area's name");
    let game = paragon_assets::game_install();
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let area = Area::parse(&index.read(&format!("{name}.are")).unwrap()).unwrap();
    println!("{} (layout {}, script {})", area.tag, area.layout, area.script);
    let line = |kind: &str, o: &AreaObject| {
        println!(
            "{kind:9} {:32} {:32} ({:7.1} {:7.1} {:6.1}) {}",
            o.template,
            o.tag,
            o.at[0],
            o.at[1],
            o.at[2],
            if o.active { "" } else { "inactive" }
        );
    };
    area.creatures.iter().for_each(|o| line("creature", o));
    area.placeables.iter().for_each(|o| line("placeable", o));
    area.waypoints.iter().for_each(|o| line("waypoint", o));
    for t in &area.triggers {
        line("trigger", &t.object);
        println!(
            "          kind {} script {} ({} corners): {}",
            t.kind,
            t.script,
            t.outline.len(),
            t.outline
                .iter()
                .map(|p| format!("({:.2} {:.2} {:.2})", p[0], p[1], p[2]))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
}
