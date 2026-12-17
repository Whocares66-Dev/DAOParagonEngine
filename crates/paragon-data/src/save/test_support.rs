//! What the save module's tests share: the worlds they capture, the save made of one, and the fixtures more than one
//! file reads.

use crate::save::capture::game_record::capture;
use crate::save::savegame;
use glam::{Vec2, Vec3};
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{DataArrays, Save, SavedArea, SavedCreature, SavedEffect};

/// Tables with an item template, of stack 1 and nothing else, for every resref: a saved item's load makes no item whose
/// template it cannot read (`ItemLocation::LoadItemList` 0x007626C0).
pub(crate) struct AnyItem;

impl paragon_core::world::game::Data for AnyItem {
    fn item_template(&self, _: &str) -> Option<paragon_core::game::items::ItemTemplate> {
        Some(paragon_core::game::items::ItemTemplate {
            stack: 1,
            ..Default::default()
        })
    }
}

/// Empty creature templates for save tests whose hero and companions need no installed data.
pub(super) struct PartyTemplates;

impl paragon_core::world::game::Data for PartyTemplates {
    fn object_template(&self, file: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
        file.ends_with(".utc").then(Default::default)
    }
}

/// The area the party stands in in [`party_area`].
pub(super) const PARTY_AREA: &str = "tst100ar";

/// The area [`PARTY_AREA`] added to `world` at the origin, its id.
pub(super) fn add_area(world: &mut World) -> u32 {
    world.add(
        ObjectType::Area,
        PARTY_AREA,
        PARTY_AREA,
        2,
        paragon_core::math::Vec3::ZERO,
    )
}

/// Each creature of the party pool put in `area` silently, its lists and team only (no events, no effects): the party
/// as a capture reads it.
pub(super) fn put_party(world: &mut World, area: u32) {
    for member in paragon_core::game::party::membership::pool(world) {
        world.put_in_area(member, area);
    }
}

/// A world with the party put in the area [`PARTY_AREA`]: (world, area).
pub(super) fn party_area() -> (World, u32) {
    let mut world = World::default();
    let area = add_area(&mut world);
    crate::save::test_support::put_party(&mut world, area);
    (world, area)
}

/// A world with the party in an area, and a creature of each tag in it with its follower state.
pub(super) fn party_world(members: &[(&str, i32)]) -> (World, Vec<u32>) {
    let (mut world, area) = party_area();
    let ids = members
        .iter()
        .map(|&(tag, state)| {
            let id = world.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
            paragon_core::game::party::membership::set_follower_state(&mut world, id, state);
            id
        })
        .collect();
    (world, ids)
}

/// A world with an area `tst_area` and no party: (world, area).
pub(super) fn bare_area() -> (World, u32) {
    let mut world = World::default();
    let area = world.add(
        ObjectType::Area,
        "tst_area",
        "tst_area",
        0,
        paragon_core::math::Vec3::ZERO,
    );
    (world, area)
}

/// The save a manual save of `world` makes, with no save loaded before it and no area left.
pub(super) fn captured(world: &World) -> Save {
    capture(
        world,
        None,
        &savegame::SaveTree::default(),
        &Default::default(),
        &|_, _| None,
    )
    .expect("capture")
}

/// `save` written as a `.das` over a blank save (`Save::write_original`) and read back (`savegame::parse`).
pub(super) fn through_das(save: &Save) -> Save {
    let blank = paragon_formats::save::blank();
    let written = save.write_original(&blank).expect("write .das");
    crate::savegame::parse(&written.bytes).expect("parse .das")
}

/// The area of `save` tagged `tag`.
pub(super) fn area_in<'a>(save: &'a Save, tag: &str) -> &'a SavedArea {
    save.areas.iter().find(|a| a.tag == tag).expect("the area")
}

/// The hero's record: `id`, the player's template and tag, active.
pub(super) fn saved_hero(id: u32) -> SavedCreature {
    SavedCreature {
        id: Some(id),
        template: Some("default_player".into()),
        tag: Some("player".into()),
        active: Some(true),
        ..Default::default()
    }
}

/// An [`empty_save`] holding the hero [`saved_hero`] 4.
pub(super) fn hero_save() -> Save {
    let mut save = empty_save();
    save.hero = Some(saved_hero(4));
    save
}

/// A save with nothing in it.
pub(super) fn empty_save() -> Save {
    Save::from_parts(
        Default::default(),
        Default::default(),
        Default::default(),
        Vec::new(),
        0,
        0,
    )
}

fn placed(tag: &str, at: Vec3) -> crate::save::area::Placed {
    let mut placed = crate::save::area::Placed::from(&paragon_assets::AreaObject {
        template: String::new(),
        tag: tag.into(),
        at: at.to_array(),
        turn: [0.0, 0.0, 0.0, 1.0],
        active: true,
        importance: 0,
        vars: Vec::new(),
        floats: Vec::new(),
        texts: Vec::new(),
        state: 0,
        rooms: (-1, -1),
        weapons_drawn: false,
        map_note: None,
        fields: Default::default(),
        reactions: Default::default(),
        store: None,
    });
    placed.at = at;
    placed
}

/// An area of one sound object, a sound region at (10, 10) with a reverb and a sound of its own, and a music region at
/// (30, 10).
pub(super) fn audio_area() -> crate::save::area::Area {
    use crate::save::area::{Area, Trigger};
    let ring = |at: Vec3| {
        vec![
            at.truncate(),
            at.truncate() + Vec2::X * 4.0,
            at.truncate() + Vec2::Y * 4.0,
        ]
    };
    let (a, b) = (Vec3::new(10.0, 10.0, 0.0), Vec3::new(30.0, 10.0, 0.0));
    Area {
        tag: "tst100ar_audio".into(),
        sounds: vec![paragon_assets::AreaSound {
            tag: "amb_a".into(),
            active: true,
            ..Default::default()
        }],
        triggers: vec![
            Trigger {
                placed: placed("sounds_region", a),
                kind: 4,
                class: 4,
                script: String::new(),
                outline: ring(a),
                geometry: Vec::new(),
                reverb: "cave".into(),
                sounds: vec![paragon_assets::AreaSound {
                    tag: "in_region".into(),
                    active: true,
                    ..Default::default()
                }],
                music: Default::default(),
                saved_music: None,
            },
            Trigger {
                placed: placed("music_region", b),
                kind: 5,
                class: 5,
                script: String::new(),
                outline: ring(b),
                geometry: Vec::new(),
                reverb: String::new(),
                sounds: Vec::new(),
                music: paragon_assets::MusicRegion {
                    enter_state: 3,
                    enter_delay_ms: 500,
                    exit_state: 1,
                    exit_delay_ms: 2000,
                },
                saved_music: None,
            },
        ],
        ..Default::default()
    }
}

/// A saved effect with every field its own value, so that a field put in another's place shows.
pub(super) fn saved_effect() -> SavedEffect {
    SavedEffect {
        id: 41,
        kind: 1014,
        duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
        duration_ms: 12_000,
        elapsed_ms: 5000,
        animation: 148,
        saved_priority: Some(981),
        creator: 77,
        ability: 10_001,
        aoe_object_id: Some(88),
        flags: Some(0x30),
        engine: DataArrays {
            ints: vec![1, 2, 3],
            floats: vec![0.5],
            bools: vec![1],
            objects: vec![9],
            strings: vec!["engine".into()],
            vectors: vec![[1.0, 2.0, 3.0]],
            quaternions: vec![[0.0, 0.0, 0.0, 1.0]],
        },
        data: DataArrays {
            ints: vec![7, 8],
            floats: vec![1.5, 2.5],
            bools: vec![0, 1],
            objects: vec![21, 22],
            strings: vec!["script".into()],
            vectors: vec![[4.0, 5.0, 6.0], [0.25, 0.0, 0.0]],
            quaternions: vec![[1.0, 0.0, 0.0, 0.0]],
        },
    }
}

pub(super) fn with_install_data<T>(
    world: &mut World,
    install: &paragon_assets::Index,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    let data = crate::install_data::InstallData::new(install, None);
    let mut f = paragon_core::scripting::delivery::functions(world);
    f.game.tables = &data;
    call(&mut f)
}

/// The install's compiled scripts, each read once; its copies share what they have read.
#[derive(Clone)]
pub(super) struct InstallScripts {
    install: std::sync::Arc<paragon_assets::Index>,
    cache: std::sync::Arc<
        std::sync::Mutex<
            std::collections::HashMap<String, Option<std::sync::Arc<paragon_core::scripting::machine::Script>>>,
        >,
    >,
}

impl InstallScripts {
    pub(super) fn new(install: &std::sync::Arc<paragon_assets::Index>) -> Self {
        Self {
            install: install.clone(),
            cache: Default::default(),
        }
    }
}

impl paragon_core::scripting::events::Scripts for InstallScripts {
    fn load(&mut self, name: &str) -> Option<std::sync::Arc<paragon_core::scripting::machine::Script>> {
        let key = name.to_ascii_lowercase();
        if let Some(script) = self.cache.lock().unwrap().get(&key) {
            return script.clone();
        }
        let script = super::campaign::load_script(&self.install, &key)
            .ok()
            .map(std::sync::Arc::new);
        self.cache.lock().unwrap().insert(key, script.clone());
        script
    }
}

/// The world's script machine over the install: its scripts and its tables, as the game installs them for the events
/// a rule raises now.
struct InstallHost {
    scripts: InstallScripts,
    talks: crate::talk_tables::Talks,
}

impl paragon_core::scripting::delivery::ScriptHost for InstallHost {
    fn with(
        &self,
        run: &mut dyn FnMut(&mut dyn paragon_core::scripting::events::Scripts, &dyn paragon_core::world::game::Data),
    ) {
        let data = crate::install_data::InstallData::new(&self.scripts.install, Some(&self.talks));
        run(&mut self.scripts.clone(), &data);
    }
}

/// The world a load of `save` makes, its scripts the install's.
pub(super) fn world_from_save(
    game: &std::path::Path,
    install: &std::sync::Arc<paragon_assets::Index>,
    talks: &crate::talk_tables::Talks,
    save: &Save,
) -> World {
    let data = crate::install_data::InstallData::new(install, None);
    let mut world = super::campaign::world_of_module(
        game,
        install,
        &super::profile::profile_file(),
        &super::campaign::normalize_module_name(&save.campaign.resource),
        &data,
        |world| {
            let files = crate::plot_files::read_plot_files(install).map_or_else(|_| Vec::new(), |read| read.files);
            let mut f = paragon_core::scripting::delivery::functions(world);
            f.game.tables = &data;
            paragon_core::world::plots::saves::load_plot_resources(&mut f.game, files);
        },
    );
    let data = crate::install_data::InstallData::new(install, Some(talks));
    let mut scripts = InstallScripts::new(install);
    // Synchronous events and capture's passive removal consult the installed host.
    world.set_script_host(std::sync::Arc::new(InstallHost {
        scripts: scripts.clone(),
        talks: talks.clone(),
    }));
    super::savegame::world_restore::restore_world(
        &mut world,
        install,
        talks,
        save,
        (0.0, None),
        &data,
        |world, call| {
            let mut f = paragon_core::scripting::delivery::functions(world);
            f.game.scripts = Some(&mut scripts);
            f.game.tables = &data;
            call(&mut f);
        },
    );
    world
}
