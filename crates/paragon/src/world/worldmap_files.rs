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

/// The map's tag field, `MapTag` (24000 = 0x5DC0, the id `MapObject::LoadFromResource` pushes at 0x007C8EB7 for its
/// `ReadWStringById`, called at 0x007C8EBF).
const MAP_TAG_FIELD: u32 = 0x5DC0;

/// The game's world maps, read once, in the order the game loads them: `WorldMap::LoadMapResources` (0x00701990) lists
/// the `.map` files through `ListNames` (0x004C56B0) as `GdaStore::Load` lists its tables, by source (add-ins, then the
/// core, then the offers) and then by name, each the copy the game takes, and keeps that order (DAOLib dev/FILES.md, the
/// world map's line; core's `Index::Listed`). A pin's click carries its index on its map, so the order is the game's.
pub fn map_files(install: &daolib_sys::Index) -> &'static [MapFile] {
    static MAPS: std::sync::OnceLock<Vec<MapFile>> = std::sync::OnceLock::new();
    MAPS.get_or_init(|| {
        let names = install.listed_files(".map").unwrap_or_default();
        names
            .iter()
            .filter_map(|n| {
                let bytes = install.read(n).ok()?;
                let file = Gff4::parse(&bytes).ok()?;
                let root = file.root()?;
                // `ReadWStringById` with an empty default (0x007C8EBF): a map with no tag is kept with an empty one.
                let tag = root.string(MAP_TAG_FIELD).unwrap_or_default();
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
pub fn map_defs(install: &daolib_sys::Index) -> Vec<paragon_core::gui::worldmap::MapDef> {
    map_files(install)
        .iter()
        .map(|m| paragon_core::gui::worldmap::MapDef {
            name: m.name.clone(),
            parent: m.parent.clone(),
            tag: m.tag.clone(),
            kind: m.kind,
            pins: m
                .pins
                .iter()
                .map(|p| paragon_core::gui::worldmap::PinDef {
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
                .map(|(pins, points)| paragon_core::gui::worldmap::TrailDef {
                    pins: pins.clone(),
                    points: points.clone(),
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// The install, with the player's copies of the add-ins (PARAGON_ADDINS); none without them or the game.
    fn install_with_addins() -> Option<daolib_sys::Index> {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        let copies = std::env::var_os("PARAGON_ADDINS").map(std::path::PathBuf::from)?;
        if !game.join("bin_ship").exists() {
            return None;
        }
        let documents = daolib_sys::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
        let cache = std::env::temp_dir().join("paragon-index");
        Some(
            daolib_sys::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), Some(&copies))
                .expect("index"),
        )
    }

    /// #223: the maps in the game's order (DAOLib dev/FILES.md: by source, then by name), not by name alone: The Stone
    /// Prisoner's `shl_honnleath_map.map`, an add-in's, gives its pins to the campaign's map before the offer
    /// `kco_wide_open_world.map` does, though "kco" sorts first by name. A pin's click carries its index on the map.
    #[test]
    fn an_add_ins_pins_come_before_an_offers() {
        let Some(install) = install_with_addins() else {
            return;
        };
        let defs = super::map_defs(&install);
        let at = |name: &str| defs.iter().position(|m| m.name == name);
        let (Some(shale), Some(offer)) = (at("shl_honnleath_map.map"), at("kco_wide_open_world.map")) else {
            eprintln!("an add-in's or an offer's map is not listed (not enabled here)");
            return;
        };
        assert!(shale < offer, "the add-in's map listed first");
        let pins = |i: usize| defs[i].pins.iter().map(|p| p.tag.clone()).collect::<Vec<_>>();
        let (shale_pins, offer_pins) = (pins(shale), pins(offer));
        let (parent_s, parent_o) = (defs[shale].parent.clone(), defs[offer].parent.clone());
        assert_eq!(parent_s, parent_o, "both add their pins to one map");
        let merged = paragon_core::gui::worldmap::merge_loaded_maps(defs);
        let primary = merged
            .iter()
            .find(|m| m.name.strip_suffix(".map") == Some(parent_s.as_str()))
            .expect("the primary map");
        let index = |tag: &String| primary.pins.iter().position(|p| &p.tag == tag).expect("the pin merged");
        let last_shale = shale_pins.iter().map(index).max().expect("Shale's pins");
        let first_offer = offer_pins.iter().map(index).min().expect("the offer's pins");
        assert!(last_shale < first_offer, "{last_shale} before {first_offer}");
    }

    /// #223: with the player's copies of the add-ins (PARAGON_ADDINS), Warden's Keep's `gwb_wide_open_world.map` (parent
    /// `wide_open_world`) gives its pins to the campaign's world map, which the add-in's list script then sets.
    #[test]
    fn an_add_ins_pins_are_on_the_campaigns_world_map() {
        let Some(install) = install_with_addins() else {
            return;
        };
        let defs = super::map_defs(&install);
        let Some(child) = defs.iter().find(|m| m.name == "gwb_wide_open_world.map") else {
            eprintln!("Warden's Keep's map is not listed (the add-in not enabled here)");
            return;
        };
        assert_eq!(child.parent, "wide_open_world");
        let merged = paragon_core::gui::worldmap::merge_loaded_maps(defs);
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
