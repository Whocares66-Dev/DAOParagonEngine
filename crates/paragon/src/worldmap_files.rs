//! The game's world maps as files: each `.map` read once (DAOLib dev/gff4_fields.csv, 24000 to 24020: the pins and the trails), and given to the script
//! world, which makes the map and pin objects of them (the script crate's worldmap.rs).

use daolib_sys::Gff4;

/// One `.map` file.
#[derive(Clone, Debug, Default)]
pub struct MapFile {
    pub tag: String,
    pub kind: i32,
    pub pins: Vec<PinFile>,
    /// The trails between the pins: the pins' tags at its ends, its points from the first (24014 to 24019).
    pub trails: Vec<((String, String), Vec<(i32, i32)>)>,
}

#[derive(Clone, Debug, Default)]
pub struct PinFile {
    pub tag: String,
    pub name: u32,
    pub tooltip: u32,
    pub area: String,
    pub kind: i32,
    pub state: i32,
    pub x: i32,
    pub y: i32,
    pub waypoint: String,
    pub terrain: i32,
}

/// The game's world maps, read once.
pub fn map_files(install: &daolib_sys::Index) -> &'static [MapFile] {
    static MAPS: std::sync::OnceLock<Vec<MapFile>> = std::sync::OnceLock::new();
    MAPS.get_or_init(|| {
        let mut names: Vec<String> = install
            .names()
            .filter(|n| n.to_ascii_lowercase().ends_with(".map"))
            .collect();
        names.sort();
        names.dedup();
        names
            .iter()
            .filter_map(|n| {
                let bytes = install.read(n).ok()?;
                let file = Gff4::parse(&bytes).ok()?;
                let root = file.root()?;
                let tag = root.string(24000)?;
                Some(MapFile {
                    kind: root.int(24001).unwrap_or(0) as i32,
                    pins: root
                        .list(24002)
                        .iter()
                        .map(|p| PinFile {
                            tag: p.string(24007).unwrap_or_default(),
                            name: p.strref(24006).unwrap_or(u32::MAX),
                            tooltip: p.strref(24020).unwrap_or(u32::MAX),
                            area: p.string(24008).unwrap_or_default(),
                            kind: p.int(24010).unwrap_or(0) as i32,
                            state: p.int(24003).unwrap_or(1) as i32,
                            x: p.int(24004).unwrap_or(0) as i32,
                            y: p.int(24005).unwrap_or(0) as i32,
                            waypoint: p.string(24013).unwrap_or_default(),
                            terrain: p.int(24009).unwrap_or(0) as i32,
                        })
                        .collect(),
                    trails: root
                        .list(24014)
                        .iter()
                        .map(|t| {
                            let ends = (t.string(24015).unwrap_or_default(), t.string(24016).unwrap_or_default());
                            let points = t
                                .list(24017)
                                .iter()
                                .map(|p| (p.int(24018).unwrap_or(0) as i32, p.int(24019).unwrap_or(0) as i32))
                                .collect();
                            (ends, points)
                        })
                        .collect(),
                    tag,
                })
            })
            .collect()
    })
}

/// The map files as the script world's maps (`World::add_world_maps`).
pub fn map_defs(install: &daolib_sys::Index) -> Vec<paragon_script::MapDef> {
    map_files(install)
        .iter()
        .map(|m| paragon_script::MapDef {
            tag: m.tag.clone(),
            kind: m.kind,
            pins: m
                .pins
                .iter()
                .map(|p| paragon_script::PinDef {
                    tag: p.tag.clone(),
                    name: p.name,
                    tooltip: p.tooltip,
                    area: p.area.clone(),
                    waypoint: p.waypoint.clone(),
                    terrain: p.terrain,
                    icon: p.kind,
                    state: p.state,
                    x: p.x,
                    y: p.y,
                })
                .collect(),
            trails: m
                .trails
                .iter()
                .map(|(pins, points)| paragon_script::TrailDef {
                    pins: pins.clone(),
                    points: points.clone(),
                })
                .collect(),
        })
        .collect()
}
