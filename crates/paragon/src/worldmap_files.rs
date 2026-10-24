//! The game's world maps as files: each `.map` read once (DAOLib dev/gff4_fields.csv, 24000 to 24020: the pins and the trails), and given to the script
//! world, which makes the map and pin objects of them (the script crate's worldmap.rs), an add-in's map merged into the one its
//! `MapMapParentResRef` names (`merge_loaded_maps`, 0x00701550).

use daolib_sys::Gff4;

/// One `.map` file.
#[derive(Clone, Debug, Default)]
pub struct MapFile {
    /// The resource's name (`wide_open_world.map`) and its `MapMapParentResRef` (24012): the map it adds its pins to.
    pub name: String,
    pub parent: String,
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
                    name: n.clone(),
                    parent: root.string(24012).unwrap_or_default(),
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
            name: m.name.clone(),
            parent: m.parent.clone(),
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

#[cfg(test)]
mod tests {
    /// #223: with the player's copies of the add-ins (PARAGON_ADDINS), Warden's Keep's `gwb_wide_open_world.map` (parent
    /// `wide_open_world`) gives its pins to the campaign's world map, which the add-in's list script then sets.
    #[test]
    fn an_add_ins_pins_are_on_the_campaigns_world_map() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        let Some(copies) = std::env::var_os("PARAGON_ADDINS").map(std::path::PathBuf::from) else {
            return;
        };
        if !game.join("bin_ship").exists() {
            return;
        }
        let documents = daolib_sys::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
        let cache = std::env::temp_dir().join("paragon-index");
        let install = daolib_sys::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), Some(&copies))
            .expect("index");
        let defs = super::map_defs(&install);
        let Some(child) = defs.iter().find(|m| m.name == "gwb_wide_open_world.map") else {
            eprintln!("Warden's Keep's map is not listed (the add-in not enabled here)");
            return;
        };
        assert_eq!(child.parent, "wide_open_world");
        let merged = paragon_script::merge_loaded_maps(defs);
        assert!(merged.iter().all(|m| m.name != "gwb_wide_open_world.map"));
        let world = merged
            .iter()
            .find(|m| m.name == "wide_open_world.map")
            .expect("the campaign's map");
        assert!(
            world.pins.iter().any(|p| p.tag == "wml_wow_base"),
            "the add-in's pin on the campaign's map"
        );
    }
}
