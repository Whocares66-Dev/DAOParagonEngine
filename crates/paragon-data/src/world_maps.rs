//! World map resources read in the order used by the game.

use paragon_core::world::worldmap::maps::{MapDef, PinDef, TrailDef};
use paragon_core::world::worldmap::{NO_STRING, PinStatus};
use paragon_formats::gff4;

/// A map's fields (DAOLib dev/gff4_fields.csv).
mod field {
    /// `MapTag`, the id `MapObject::LoadFromResource` pushes at 0x007C8EB7.
    pub const TAG: u32 = 24000;
    pub const WORLD_MAP: u32 = 24001;
    pub const PINS: u32 = 24002;
    pub const PIN_STATE: u32 = 24003;
    pub const PIN_X: u32 = 24004;
    pub const PIN_Y: u32 = 24005;
    pub const PIN_NAME: u32 = 24006;
    pub const PIN_TAG: u32 = 24007;
    pub const PIN_AREA: u32 = 24008;
    pub const PIN_TERRAIN: u32 = 24009;
    pub const PIN_TYPE: u32 = 24010;
    pub const PARENT: u32 = 24012;
    pub const PIN_WAYPOINT: u32 = 24013;
    pub const TRAILS: u32 = 24014;
    pub const TRAIL_PIN_1: u32 = 24015;
    pub const TRAIL_PIN_2: u32 = 24016;
    pub const TRAIL_POINTS: u32 = 24017;
    pub const POINT_X: u32 = 24018;
    pub const POINT_Y: u32 = 24019;
    pub const PIN_TOOLTIP: u32 = 24020;
}

/// A pin's status where its file has none: not active.
const FILE_STATUS: i64 = PinStatus::NOT_ACTIVE.0 as i64;

/// The install's world maps, as read.
#[derive(Debug, Default)]
pub struct WorldMapFiles {
    /// The maps read, in the order listed: by source (add-ins, then the core, then the offers) and then by name, each
    /// the copy the game takes (`WorldMap::LoadMapResources` 0x00701990 lists them through `ListNames` 0x004C56B0,
    /// DAOLib dev/FILES.md). A pin's click carries its index on its map, so the order is the game's.
    pub maps: Vec<MapDef>,
    /// The files listed that could not be read, each with why.
    pub unreadable: Vec<(String, String)>,
}

/// Reads every `.map` of the install. Fails only where the install cannot list them.
pub fn read_world_maps(install: &paragon_assets::Index) -> Result<WorldMapFiles, String> {
    let names = install
        .listed_files(".map")
        .map_err(|e| format!("listing the world maps: {e}"))?;
    let mut files = WorldMapFiles::default();
    for name in names {
        match read_map(install, &name) {
            Ok(map) => files.maps.push(map),
            Err(why) => files.unreadable.push((name, why)),
        }
    }
    Ok(files)
}

fn read_map(install: &paragon_assets::Index, name: &str) -> Result<MapDef, String> {
    let bytes = install.read(name).map_err(|e| e.to_string())?;
    let file = gff4::File::parse(&bytes).map_err(|e| e.to_string())?;
    let root = file.root().ok_or("no root struct")?;
    let int = |v: Option<i64>, default: i64| v.unwrap_or(default) as i32;
    Ok(MapDef {
        name: name.to_owned(),
        parent: root.string(field::PARENT).unwrap_or_default(),
        // `ReadWStringById` with an empty default (0x007C8EBF): a map with no tag is kept with an empty one.
        tag: root.string(field::TAG).unwrap_or_default(),
        kind: int(root.int(field::WORLD_MAP), 0),
        pins: root
            .structs(field::PINS)
            .iter()
            .map(|p| PinDef {
                tag: p.string(field::PIN_TAG).unwrap_or_default(),
                name: p.tlk(field::PIN_NAME).map_or(NO_STRING, |t| t.strref),
                tooltip: p.tlk(field::PIN_TOOLTIP).map_or(NO_STRING, |t| t.strref),
                area: p.string(field::PIN_AREA).unwrap_or_default(),
                waypoint: p.string(field::PIN_WAYPOINT).unwrap_or_default(),
                terrain: int(p.int(field::PIN_TERRAIN), 0),
                icon: int(p.int(field::PIN_TYPE), 0),
                state: int(p.int(field::PIN_STATE), FILE_STATUS),
                x: int(p.int(field::PIN_X), 0),
                y: int(p.int(field::PIN_Y), 0),
            })
            .collect(),
        trails: root
            .structs(field::TRAILS)
            .iter()
            .map(|t| TrailDef {
                pins: (
                    t.string(field::TRAIL_PIN_1).unwrap_or_default(),
                    t.string(field::TRAIL_PIN_2).unwrap_or_default(),
                ),
                points: t
                    .structs(field::TRAIL_POINTS)
                    .iter()
                    .map(|p| (int(p.int(field::POINT_X), 0), int(p.int(field::POINT_Y), 0)))
                    .collect(),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    /// The install, with the player's copies of the add-ins (PARAGON_ADDINS); none without them or the game.
    fn install_with_addins() -> Option<paragon_assets::Index> {
        let game = paragon_assets::game_install();
        let copies = std::env::var_os("PARAGON_ADDINS").map(std::path::PathBuf::from)?;
        if !game.join("bin_ship").exists() {
            return None;
        }
        let documents = paragon_assets::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
        let cache = std::env::temp_dir().join("paragon-index");
        Some(
            paragon_assets::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), Some(&copies))
                .expect("index"),
        )
    }

    /// The maps in the game's order (DAOLib dev/FILES.md: by source, then by name), not by name alone: The Stone
    /// Prisoner's `shl_honnleath_map.map`, an add-in's, gives its pins to the campaign's map before the offer
    /// `kco_wide_open_world.map` does, though "kco" sorts first by name. A pin's click carries its index on the map.
    #[test]
    fn an_add_ins_pins_come_before_an_offers() {
        let Some(install) = install_with_addins() else {
            return;
        };
        let defs = super::read_world_maps(&install).expect("listed").maps;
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
        let merged = paragon_core::world::worldmap::maps::merge_loaded_maps(defs);
        let primary = merged
            .iter()
            .find(|m| m.name.strip_suffix(".map") == Some(parent_s.as_str()))
            .expect("the primary map");
        let index = |tag: &String| primary.pins.iter().position(|p| &p.tag == tag).expect("the pin merged");
        let last_shale = shale_pins.iter().map(index).max().expect("Shale's pins");
        let first_offer = offer_pins.iter().map(index).min().expect("the offer's pins");
        assert!(last_shale < first_offer, "{last_shale} before {first_offer}");
    }

    /// With the player's copies of the add-ins (PARAGON_ADDINS), Warden's Keep's `gwb_wide_open_world.map` (parent
    /// `wide_open_world`) gives its pins to the campaign's world map, which the add-in's list script then sets.
    #[test]
    fn an_add_ins_pins_are_on_the_campaigns_world_map() {
        let Some(install) = install_with_addins() else {
            return;
        };
        let defs = super::read_world_maps(&install).expect("listed").maps;
        let Some(child) = defs.iter().find(|m| m.name == "gwb_wide_open_world.map") else {
            eprintln!("Warden's Keep's map is not listed (the add-in not enabled here)");
            return;
        };
        assert_eq!(child.parent, "wide_open_world");
        let merged = paragon_core::world::worldmap::maps::merge_loaded_maps(defs);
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
