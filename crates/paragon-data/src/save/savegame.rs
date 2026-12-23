//! Save trees, saved objects and file reading.
use bevy_ecs::resource::Resource;
use paragon_formats::save::{Save, SavedArea, SavedCreature, SavedPlaceable, SavedStore, SavedTrigger, SavedWaypoint};
use std::{collections::HashMap, sync::Arc};

pub mod area_overlay;
pub mod saved_objects;
pub mod world_restore;

/// The save tree the game keeps in memory: the areas of the save it was loaded from (read when asked
/// for) and those written since by leaving them. A tag is "visited" when the tree holds it.
#[derive(Resource, Default, Clone)]
pub struct SaveTree {
    base: Option<Arc<Save>>,
    raw: Option<crate::fields::SavedFile>,
    written: HashMap<String, SavedArea>,
}

impl SaveTree {
    /// The tree of a game loaded from a save: its areas.
    pub fn of(save: Arc<Save>) -> Self {
        Self {
            base: Some(save),
            raw: None,
            written: HashMap::new(),
        }
    }

    /// The tree of a game loaded from a save file, retaining the shared GFF4 schema for O(1) placeable struct reads.
    pub fn of_file(save: Arc<Save>, raw: crate::fields::SavedFile) -> Self {
        Self {
            base: Some(save),
            raw: Some(raw),
            written: HashMap::new(),
        }
    }

    /// The shared parsed `.das` schema when this tree was opened from a save file.
    pub fn raw_file(&self) -> Option<&crate::fields::SavedFile> {
        self.raw.as_ref()
    }

    /// The struct the tree holds for an area, as last written, and the one to build it from when the party enters it.
    /// An area left in this game was written with both command lists empty, as the engine's kept, unsaved area has them
    /// (DAOLib dev/SAVES.md, SAVE_WRITER.md section A rows 14 and 15; `leave_areas`), so its creatures do not resume
    /// commands from the time the party left; the commands are restored only on a saved game's load (the common object
    /// read, 0x00698ED0).
    pub fn area(&self, tag: &str) -> Option<SavedArea> {
        self.area_ref(tag).cloned()
    }

    pub fn area_ref(&self, tag: &str) -> Option<&SavedArea> {
        self.written
            .get(&tag.to_ascii_lowercase())
            .or_else(|| self.base.as_ref()?.area(tag))
    }

    /// An area's struct written (an area left).
    pub fn write(&mut self, mut area: SavedArea) {
        for c in &mut area.creatures {
            (c.commands, c.current_command, c.current_subactions) = (Vec::new(), None, None);
        }
        for p in &mut area.placeables {
            (p.commands, p.current_command, p.current_subactions) = (Vec::new(), None, None);
        }
        for t in &mut area.triggers {
            (t.commands, t.current_command, t.current_subactions) = (Vec::new(), None, None);
        }
        self.written.insert(area.tag.to_ascii_lowercase(), area);
    }

    /// The tags of every area the tree holds: those written, then the save's.
    pub fn tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = self.written.values().map(|a| a.tag.clone()).collect();
        tags.sort();
        if let Some(b) = &self.base {
            for t in b.area_tags() {
                if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    tags.push(t.to_owned());
                }
            }
        }
        tags
    }
}

/// What a placed object carries of the save it was restored from.
#[derive(Clone, Debug)]
pub enum SavedObject {
    Creature(Box<SavedCreature>),
    Placeable(Box<SavedPlaceable>),
    Trigger(Box<SavedTrigger>),
    Waypoint(SavedWaypoint),
    Store(Box<SavedStore>),
}

impl SavedObject {
    /// The id the save gave the object.
    pub fn id(&self) -> u32 {
        match self {
            Self::Creature(c) => c.id.unwrap_or(0),
            Self::Placeable(p) => p.id.unwrap_or(0),
            Self::Trigger(t) => t.id.unwrap_or(0),
            Self::Waypoint(w) => w.id.unwrap_or(0),
            Self::Store(s) => s.id.unwrap_or(0),
        }
    }
}

/// The model and shared raw `.das` schema read from a save file.
pub struct SaveFile {
    pub name: String,
    pub save: Arc<Save>,
    pub raw: crate::fields::SavedFile,
}

/// Resolves the on-disk `.das` file path for a save name (`<character>/<slot>` or `own:<character>/<slot>`),
/// using `own_chars` for `own:` saves when provided instead of [`paragon_assets::save::own_characters_dir`].
pub(crate) fn find_save_with_own_chars(name: &str, own_chars: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    if let Some(chars) = own_chars
        && let Some(rest) = name.strip_prefix("own:")
    {
        let (character, slot) = rest.split_once(['/', '\\'])?;
        if !paragon_assets::save::is_single_normal_component(character)
            || !paragon_assets::save::is_single_normal_component(slot)
        {
            return None;
        }
        return paragon_assets::save::slot_file(&paragon_assets::save::slot_folder(chars, character, slot));
    }
    paragon_assets::save::find_save(name)
}

/// Resolves the on-disk `.das` file path for a save name (`<character>/<slot>` or `own:<character>/<slot>`),
/// honoring `own_saves_dir` when set instead of [`paragon_assets::save::own_saves_dir`].
pub fn save_path_in(name: &str, own_saves_dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let own_chars = own_saves_dir.map(|dir| dir.join("Characters"));
    find_save_with_own_chars(name, own_chars.as_deref())
}

/// Resolves the on-disk `.das` file path for a save name (`<character>/<slot>` or `own:<character>/<slot>`).
pub fn save_path(name: &str) -> Option<std::path::PathBuf> {
    save_path_in(name, None)
}

fn read_save_file(
    name: &str,
    own_saves_dir: Option<&std::path::Path>,
) -> Result<(std::path::PathBuf, Arc<[u8]>), String> {
    let path = save_path_in(name, own_saves_dir).ok_or_else(|| format!("no save {name} in the profile"))?;
    let bytes: Arc<[u8]> = Arc::from(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?);
    Ok((path, bytes))
}

/// Shared `SaveGame::Read` (0x00645650) + `LoadGameFromSlot` (0x005DA500) validation over raw `.das` bytes:
/// checks PC GFF V4.0 header, supported version/build, and non-empty campaign resource for both lightweight
/// header pre-checks ([`open_header_in`]) and full save loads ([`open_in`]).
fn validate_save_bytes<T>(
    name: &str,
    bytes: &[u8],
    path: &str,
    players: &str,
    parse: impl FnOnce() -> Result<T, String>,
    version: impl Fn(&T) -> &paragon_formats::save::Version,
    campaign_resource: impl Fn(&T) -> &str,
) -> Result<(T, Option<(String, String)>), String> {
    let mut parsed = None;
    let read = paragon_core::gui::panels::saves::save_game_read(
        bytes,
        || matches!(parsed.insert(parse()), Ok(item) if version(item).supported()),
        path,
        players,
    );
    let item = match parsed {
        None => return Err(format!("save {name}: not a PC GFF V4.0 file")),
        Some(Err(e)) => return Err(e),
        Some(Ok(item)) => item,
    };
    let Some(read) = read else {
        let v = version(&item);
        return Err(format!(
            "save {name}: build {} version {} is not one the game loads",
            v.build, v.save_version
        ));
    };
    // `LoadGameFromSlot` (0x005DA500 at 0x005DA5D6) takes a save for unreadable where its campaign resource's name is
    // empty (`SaveGame::GetCampaignResource`): what a read that failed leaves, and what a save naming none has.
    if campaign_resource(&item).is_empty() {
        return Err(format!("save {name}: it names no campaign"));
    }
    Ok((item, read.picture))
}

fn parse_and_validate(
    name: &str,
    path: &std::path::Path,
    bytes: Arc<[u8]>,
    players: &str,
) -> Result<(Save, crate::fields::SavedFile, Option<(String, String)>), String> {
    let path_str = path.to_string_lossy();
    let ((save, raw), picture) = validate_save_bytes(
        name,
        &bytes,
        &path_str,
        players,
        || crate::savegame::parse_with_file(Arc::clone(&bytes)),
        |(save, _)| &save.version,
        |(save, _)| &save.campaign.resource,
    )?;
    Ok((save, raw, picture))
}

fn parse_and_validate_header(name: &str, bytes: &[u8]) -> Result<paragon_formats::save::SaveHeader, String> {
    let (header, _) = validate_save_bytes(
        name,
        bytes,
        "",
        "",
        || paragon_formats::save::SaveHeader::parse(bytes).map_err(|e| format!("save {name}: {e}")),
        |h| &h.version,
        |h| &h.campaign_resource,
    )?;
    Ok(header)
}

fn parse_and_validate_import(
    name: &str,
    bytes: &[u8],
    include_party: bool,
) -> Result<paragon_formats::save::SaveImport, String> {
    let (import, _) = validate_save_bytes(
        name,
        bytes,
        "",
        "",
        || paragon_formats::save::SaveImport::parse(bytes, include_party).map_err(|e| format!("save {name}: {e}")),
        |s| &s.version,
        |s| &s.campaign_resource,
    )?;
    Ok(import)
}

/// Reads only the `.das` header (version, campaign resource, and `SavegameAddinsList`) for fast pre-load
/// validation (`SaveGame::Read` 0x00645650 + `LoadGameFromSlot` 0x005DA500) before closing the Load screen or
/// entering `GameMode::Loading`.
pub fn open_header_in(
    name: &str,
    own_saves_dir: Option<&std::path::Path>,
) -> Result<paragon_formats::save::SaveHeader, String> {
    let (_, bytes) = read_save_file(name, own_saves_dir)?;
    parse_and_validate_header(name, &bytes)
}

/// Reads and validates only the header, hero record, and (when `include_party` is true) party record from a `.das`
/// save for character import / appearance preview without parsing areas, events, or updating last-played state.
pub fn open_import_in(
    name: &str,
    own_saves_dir: Option<&std::path::Path>,
    include_party: bool,
) -> Result<paragon_formats::save::SaveImport, String> {
    let _phase = paragon_assets::profile::phase("savegame::open_import");
    let (_, bytes) = read_save_file(name, own_saves_dir)?;
    parse_and_validate_import(name, &bytes, include_party)
}

/// The save named by `<character>/<slot>` or `own:<character>/<slot>`, opened with an optional
/// override for Paragon's own saves directory.
pub fn open_in(
    name: &str,
    own_saves_dir: Option<&std::path::Path>,
    remember_played: impl FnOnce(&str),
) -> Result<SaveFile, String> {
    let _phase = paragon_assets::profile::phase("savegame::open");
    let (path, bytes) = read_save_file(name, own_saves_dir)?;
    let own_chars = own_saves_dir.map_or_else(paragon_assets::save::own_characters_dir, |dir| dir.join("Characters"));
    let players = format!("{}\\", own_chars.display());
    let (save, raw, picture) = parse_and_validate(name, &path, bytes, &players)?;
    // A save taken is the last played (`SetLastPlayedGame` at 0x00645799), and the hero's picture in its folder is
    // copied to the character's, the copy's failure not looked at (0x006459A4).
    remember_played(name);
    if let Some((from, to)) = picture {
        let _ = std::fs::copy(from, to);
    }
    Ok(SaveFile {
        name: name.to_owned(),
        save: Arc::new(save),
        raw,
    })
}

/// The save named by PARAGON_LOAD (`<character>/<slot>` or `own:<character>/<slot>`), opened.
pub fn open(name: &str, remember_played: impl FnOnce(&str)) -> Result<SaveFile, String> {
    open_in(name, None, remember_played)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An area left in this game is written without its commands, as the engine's kept area has none (SAVES.md); a
    /// store of it is let go with the rest, or it would be made again beside the saved one on each return.
    #[test]
    fn an_area_left_returns_without_its_commands() {
        let command = paragon_formats::save::SavedCommand {
            kind: 13,
            ..Default::default()
        };
        let mut tree = SaveTree::default();
        tree.write(SavedArea {
            tag: "TST100AR".into(),
            creatures: vec![SavedCreature {
                commands: vec![command.clone()],
                current_command: Some(command),
                ..Default::default()
            }],
            ..Default::default()
        });
        let entered = tree.area("tst100ar").expect("written");
        assert!(entered.creatures[0].commands.is_empty() && entered.creatures[0].current_command.is_none());
        assert!(tree.area("other").is_none());
    }

    /// An area struct whose ObjectID is -1 is ignored whole (`CCArea::Load` 0x0068B1B0, 0x0068B350 `CMP EAX,-0x1` /
    /// 0x0068B353 `JZ 0x0068b377`): the area is built from its .are.
    #[test]
    fn an_area_struct_of_no_id_is_not_taken() {
        let area = |tag: &str, id| SavedArea {
            tag: tag.into(),
            id,
            ..Default::default()
        };
        let save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            vec![area("unused", u32::MAX), area("used", 5)],
            0,
            0,
        );
        assert!(save.area("unused").is_none() && save.area("used").is_some());
    }

    /// A `.das` written from a fresh New Game (`base = None`) passes `savegame::open`'s full validation
    /// (`save_game_read` + non-empty `campaign.resource`), while one with an empty campaign resource is rejected.
    #[test]
    fn new_game_das_passes_savegame_open_validation() {
        let mut world = paragon_core::world::World::default();
        let area = crate::save::test_support::add_area(&mut world);
        crate::save::test_support::put_party(&mut world, area);
        world.enter(area);
        world.module_lists_mut().module_name = crate::save::campaign::SINGLE_PLAYER_MODULE.into();
        world.module_lists_mut().current_list = Some("bhm01al_tower".into());

        let captured = crate::save::capture::game_record::capture(
            &world,
            None,
            &SaveTree::default(),
            &Default::default(),
            &|_, _| None,
        )
        .expect("capture");
        // LoadGameFromSlot (0x005DA500) rejects a save without its campaign. Check both
        // capture without an earlier save and validation of the resulting file.
        assert_eq!(captured.campaign.resource, crate::save::campaign::SINGLE_PLAYER_MODULE);
        assert_eq!(captured.campaign.entry_area_list, "bhm01al_tower");
        let blank = paragon_formats::save::blank();
        let written = captured.write_original(&blank).expect("write das");
        let path = std::path::Path::new("Characters/Hero/Saves/Slot_1/savegame.das");
        let written_bytes: Arc<[u8]> = Arc::from(written.bytes);
        let header = parse_and_validate_header("own:Hero/Slot_1", &written_bytes).expect("open valid header");
        let preview =
            parse_and_validate_import("own:Hero/Slot_1", &written_bytes, false).expect("open valid import preview");
        let full_import =
            parse_and_validate_import("own:Hero/Slot_1", &written_bytes, true).expect("open valid full import");
        let (opened, _, _) =
            parse_and_validate("own:Hero/Slot_1", path, written_bytes, "Characters\\").expect("open valid das");
        assert_eq!(header.campaign_resource, opened.campaign.resource);
        assert_eq!(header.version, opened.version);
        assert_eq!(header.add_ins, opened.add_ins);
        assert_eq!(preview.version, opened.version);
        assert_eq!(preview.campaign_resource, opened.campaign.resource);
        assert_eq!(preview.hero, opened.hero);
        assert!(preview.has_party && preview.party.is_none());
        assert_eq!(full_import.hero, opened.hero);
        assert_eq!(full_import.party, opened.party);
        assert_eq!(opened.campaign.resource, crate::save::campaign::SINGLE_PLAYER_MODULE);
        assert_eq!(opened.campaign.entry_area_list, "bhm01al_tower");

        let mut no_campaign = captured;
        no_campaign.campaign.resource.clear();
        let broken = no_campaign.write_original(&blank).expect("write broken das");
        let parsed = crate::savegame::parse(&broken.bytes).expect("otherwise readable");
        assert!(parsed.supported() && parsed.campaign.resource.is_empty());
        assert!(parse_and_validate_header("own:Hero/Slot_1", &broken.bytes).is_err());
        assert!(parse_and_validate_import("own:Hero/Slot_1", &broken.bytes, false).is_err());
        assert!(parse_and_validate("own:Hero/Slot_1", path, Arc::from(broken.bytes), "Characters\\").is_err());
    }
}
