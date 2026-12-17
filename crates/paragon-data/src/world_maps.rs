//! The world map's files and its part of a save, as core's world map takes them.
//!
//! - [`read_world_maps`]: every `.map` of the install, in the order the game lists them, read into core's
//!   [`MapDef`]s (the fields are DAOLib's dev/gff4_fields.csv, 24000 to 24020).
//! - [`saved_world_map`] and [`write_saved_world_map`]: the world map's fields of a save's campaign, as DAOLib's reader
//!   gives them (parallel lists by map tag and pin tag), turned into core's one record and back.

use std::collections::{HashMap, HashSet};

use paragon_core::world::state::object::TlkString;
use paragon_core::world::worldmap::maps::{MapDef, PinDef, TrailDef};
use paragon_core::world::worldmap::saved::{SavedMap, SavedPin, SavedWorldMap};
use paragon_core::world::worldmap::{NO_STRING, PinStatus};
use paragon_formats::gff4;
use paragon_formats::plot::LocalisedString;
use paragon_formats::save::{SavedCampaign, SavedWorldMapMap};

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

/// The world map of a save's campaign. DAOLib's reader gives a pin's `LastState` only where it is not 0 and carries no
/// word of the field's presence: a pin it does not list is 0, as every 1.05 save writes the field. A Paragon save of
/// the older JSON form has no list of the pins active once: a pin not "not active" is taken as having been active, so
/// it does not flash again.
pub fn saved_world_map(c: &SavedCampaign) -> SavedWorldMap {
    // `find` took the first duplicate; keep that value for both parallel value lists.
    let mut last_states = HashMap::with_capacity(c.world_map_pin_last_states.len());
    for (map, tag, state) in &c.world_map_pin_last_states {
        last_states.entry((map.as_str(), tag.as_str())).or_insert(*state);
    }
    let mut names = HashMap::with_capacity(c.world_map_pin_names.len());
    for (map, tag, name) in &c.world_map_pin_names {
        names.entry((map.as_str(), tag.as_str())).or_insert(name);
    }
    let flashing: HashSet<_> = c
        .world_map_flashing
        .iter()
        .map(|(m, t)| (m.as_str(), t.as_str()))
        .collect();
    let activated: HashSet<_> = c
        .world_map_activated
        .iter()
        .map(|(m, t)| (m.as_str(), t.as_str()))
        .collect();
    let pins_of = |map: &str, ids: &[Option<u32>]| -> Vec<SavedPin> {
        c.world_map_pins
            .iter()
            .filter(|(m, ..)| m == map)
            .enumerate()
            .map(|(i, (_, tag, status))| SavedPin {
                id: ids.get(i).copied().flatten(),
                tag: tag.clone(),
                status: PinStatus(*status),
                last_state: PinStatus(*last_states.get(&(map, tag.as_str())).unwrap_or(&0)),
                recently_activated: flashing.contains(&(map, tag.as_str())),
                activated_once: Some(activated.contains(&(map, tag.as_str()))),
                name: names.get(&(map, tag.as_str())).map(|name| TlkString {
                    strref: (name.strref != NO_STRING).then_some(name.strref as i32),
                    text: (!name.text.is_empty()).then(|| name.text.clone()),
                }),
            })
            .collect()
    };
    // The maps as the save lists them, then any map only its pins name (a save of the older JSON form kept no maps).
    let mut maps: Vec<SavedMap> = c
        .world_map_maps
        .iter()
        .map(|m| SavedMap {
            id: m.id,
            tag: m.tag.clone(),
            player_area: m.player.clone(),
            before: m.before.clone(),
            after: m.after.clone(),
            pins: pins_of(&m.tag, &m.pin_ids),
        })
        .collect();
    for (map, ..) in &c.world_map_pins {
        if maps.iter().all(|m| m.tag != *map) {
            maps.push(SavedMap {
                tag: map.clone(),
                pins: pins_of(map, &[]),
                ..SavedMap::default()
            });
        }
    }
    SavedWorldMap {
        primary: c.world_map.clone(),
        secondary: c.world_map_secondary.clone(),
        gui_status: c.world_map_gui,
        last_clicked_pin: c.world_map_last_pin,
        maps,
    }
}

/// Writes the world map into a save's campaign, in DAOLib's lists.
pub fn write_saved_world_map(saved: &SavedWorldMap, c: &mut SavedCampaign) {
    c.world_map = saved.primary.clone();
    c.world_map_secondary = saved.secondary.clone();
    c.world_map_gui = saved.gui_status;
    c.world_map_last_pin = saved.last_clicked_pin;
    let pins = || {
        saved
            .maps
            .iter()
            .flat_map(|m| m.pins.iter().map(move |p| (m.tag.clone(), p)))
    };
    c.world_map_pins = pins().map(|(m, p)| (m, p.tag.clone(), p.status.0)).collect();
    c.world_map_activated = pins()
        .filter(|(_, p)| p.activated_once == Some(true))
        .map(|(m, p)| (m, p.tag.clone()))
        .collect();
    c.world_map_flashing = pins()
        .filter(|(_, p)| p.recently_activated)
        .map(|(m, p)| (m, p.tag.clone()))
        .collect();
    c.world_map_pin_names = pins()
        .filter_map(|(m, p)| {
            let name = p.name.as_ref()?;
            let name = LocalisedString {
                strref: name.strref.map_or(NO_STRING, |id| id as u32),
                text: name.text.clone().unwrap_or_default(),
            };
            (name.strref != NO_STRING || !name.text.is_empty()).then(|| (m, p.tag.clone(), name))
        })
        .collect();
    c.world_map_pin_last_states = pins()
        .filter(|(_, p)| p.last_state.0 != 0)
        .map(|(m, p)| (m, p.tag.clone(), p.last_state.0))
        .collect();
    c.world_map_maps = saved
        .maps
        .iter()
        .map(|m| SavedWorldMapMap {
            id: m.id,
            pin_ids: m.pins.iter().map(|p| p.id).collect(),
            tag: m.tag.clone(),
            player: m.player_area.clone(),
            before: m.before.clone(),
            after: m.after.clone(),
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::{saved_world_map, write_saved_world_map};
    use paragon_core::world::worldmap::PinStatus;
    use paragon_formats::save::{SavedCampaign, SavedWorldMapMap};

    fn name(strref: u32) -> super::LocalisedString {
        super::LocalisedString {
            strref,
            text: String::new(),
        }
    }

    #[test]
    fn duplicate_pin_values_keep_the_first_and_membership_uses_any_match() {
        let campaign = SavedCampaign {
            world_map_pins: vec![("m".into(), "p".into(), 2), ("other".into(), "p".into(), 1)],
            world_map_pin_last_states: vec![("m".into(), "p".into(), 3), ("m".into(), "p".into(), 5)],
            world_map_pin_names: vec![("m".into(), "p".into(), name(7)), ("m".into(), "p".into(), name(8))],
            world_map_flashing: vec![("m".into(), "p".into()), ("m".into(), "p".into())],
            world_map_activated: vec![("m".into(), "p".into()), ("m".into(), "p".into())],
            ..Default::default()
        };
        let saved = saved_world_map(&campaign);
        let pin = &saved.maps[0].pins[0];
        assert_eq!(pin.last_state, PinStatus(3));
        assert_eq!(pin.name.as_ref().unwrap().strref, Some(7));
        assert!(pin.recently_activated);
        assert_eq!(pin.activated_once, Some(true));
        let other = &saved.maps[1].pins[0];
        assert_eq!(other.last_state, PinStatus(0));
        assert_eq!(other.name, None);
        assert!(!other.recently_activated);
        assert_eq!(other.activated_once, Some(false));
    }

    /// A pin's `activated_once` flag follows `world_map_activated` directly.
    #[test]
    fn pins_activated_once_reads_from_activated_list() {
        let mut c = SavedCampaign {
            world_map_pins: vec![("m".into(), "on".into(), 2), ("m".into(), "off".into(), 1)],
            world_map_activated: vec![("m".into(), "on".into())],
            ..Default::default()
        };
        let once = |c: &SavedCampaign| -> Vec<Option<bool>> {
            saved_world_map(c).maps[0]
                .pins
                .iter()
                .map(|p| p.activated_once)
                .collect()
        };
        assert_eq!(once(&c), [Some(true), Some(false)]);
        c.world_map_activated.clear();
        assert_eq!(once(&c), [Some(false), Some(false)]);
    }

    /// The world map written into a save's lists reads back the same.
    #[test]
    fn a_saved_world_map_reads_back_from_the_lists() {
        let c = SavedCampaign {
            world_map: "m".into(),
            world_map_gui: 2,
            world_map_last_pin: 1,
            world_map_pins: vec![("m".into(), "a".into(), 2), ("m".into(), "b".into(), 5)],
            world_map_activated: vec![("m".into(), "a".into())],
            world_map_flashing: vec![("m".into(), "b".into())],
            world_map_pin_names: vec![("m".into(), "a".into(), name(7)), ("m".into(), "b".into(), name(8))],
            world_map_pin_last_states: vec![("m".into(), "b".into(), 3)],
            world_map_maps: vec![SavedWorldMapMap {
                id: Some(123),
                pin_ids: vec![None, Some(4321)],
                tag: "m".into(),
                player: "area_a".into(),
                before: vec![(1.0, 2.0)],
                after: vec![(3.0, 4.0)],
            }],
            ..Default::default()
        };
        let saved = saved_world_map(&c);
        assert_eq!(saved.maps[0].pins[1].last_state, PinStatus(3));
        let mut back = SavedCampaign::default();
        write_saved_world_map(&saved, &mut back);
        assert_eq!(back, c);
    }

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
