//! An area (`.are`): the level it is laid out on and what is placed in it, read by core's
//! `area::AreaOf` (DAOLib #160, lib-agent) through the shim; this was a stopgap over the generic
//! GFF3 access before. An object's template is a `.utc` (a creature) or a `.utp` (a placeable,
//! whose `Appearance` is a row of placeable_types.gda, whose `ModelName` is the model): what the script
//! world takes of a template is paragon-data's reading (`paragon_data::templates`); a placeable's
//! appearance and model are read here.

use bevy::ecs::{entity_disabling::Disabled, query::Allow};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::gui::Interface;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;
use paragon_formats::template::Template;

/// Something an area places: its template (or a waypoint's tag), where, and turned how, in the
/// game's space.
#[derive(Clone, Debug)]
pub struct Placed {
    pub template: String,
    /// Its Importance (a creature's: 1 is one the harder difficulties add,
    /// `paragon_core::world::area_index::CreatureSelection`); none for an object restored from a save without one, and
    /// for the other kinds.
    pub importance: Option<i32>,
    /// Its own tag (the template's name where it has none).
    pub tag: String,
    pub at: Vec3,
    pub turn: Quat,
    pub active: bool,
    /// The ints of its own VarTable, which the area sets over its template's.
    pub vars: Vec<(String, i64)>,
    /// sf-creatures (#18): the floats and texts of its own VarTable ((name, type, text): 3 a
    /// string, 12 a resource), which the area sets over its template's as it does the ints: the
    /// camp's vet talk trigger is a gen00tr_talk whose TRIG_TALK_SPEAKER, pre100cr_vet, is its own.
    pub floats: Vec<(String, f32)>,
    pub texts: Vec<(String, u8, String)>,
    /// A creature's WeaponsDrawn as the area places it: the state its idle re-check brings it back to
    /// (scripting/performer.rs's `idle_twitch`). No template has the field.
    pub weapons_drawn: bool,
    /// A placeable's InitialState: its state controller's row (PLC_STATE_*); 0 for the others.
    pub state: i32,
    /// A placeable's RoomIDs, the rooms it stands between (a door's two sides), -1 for none (rooms.rs).
    pub rooms: (i32, i32),
    /// A waypoint's map note as the area places it (HasMapNote and the rest); none for the others.
    pub map_note: Option<paragon_assets::MapNote>,
    /// A creature's or placeable's own fields which the engine takes over its template's (a creature's by
    /// `instance_state`, a placeable's by its class's reader over paragon-data's `InstanceFields`; #275); all none for
    /// the other kinds and for one restored from a save (whose values are the save's).
    pub fields: paragon_assets::InstanceFields,
    /// Its reaction override, last hostile actor and event listeners (`World::read_instance_reactions`); empty for an
    /// object restored from a save.
    pub reactions: paragon_assets::ObjectReactions,
    /// What the save it was restored from kept of it (savegame.rs); none for an object of the file.
    pub saved: Option<crate::save::savegame::SavedObject>,
}

/// An instance's fields as script states, those it has alone (`Placed::instance_state`): core's rule over its values.
fn instance_state_of(
    f: &paragon_assets::InstanceFields,
    kind: paragon_core::world::state::object::ObjectType,
) -> Vec<(&'static str, i32)> {
    paragon_core::world::area::instance_state(
        &paragon_core::world::area::InstanceValues {
            treasure_category: f.treasure_category,
            is_selectable: f.is_selectable,
            trackable: f.trackable,
            team: f.team,
            rank: f.rank,
        },
        kind,
    )
}

impl Placed {
    /// Its reaction block as core's rule takes it.
    pub fn instance_reactions(&self) -> paragon_core::world::area::InstanceReactions {
        paragon_core::world::area::InstanceReactions {
            last_hostile_actor: self.reactions.last_hostile_actor,
            group_overridden: self.reactions.group_overridden,
            group_force_hostile: self.reactions.group_force_hostile,
            listeners: self.reactions.listeners.clone(),
            event_script: self.reactions.event_script.clone(),
            is_destroyable: self.reactions.is_destroyable,
            plot: self.reactions.plot,
            immortal: self.reactions.immortal,
            enabled_events: self.reactions.enabled_events.clone(),
            group_id: self.reactions.group_id,
            ai_level: self.reactions.ai_level,
            conversation: self.reactions.conversation.clone(),
        }
    }

    /// A creature's own fields as script states, to be set over its template's (#275; the engine's reading is in
    /// `paragon_core::world::area::instance_state`); none for a placeable, whose class reads its instance.
    pub fn instance_state(&self, kind: paragon_core::world::state::object::ObjectType) -> Vec<(&'static str, i32)> {
        instance_state_of(&self.fields, kind)
    }

    /// Its own VarTable set over a template's variables: ints, floats, strings and resources, each with its changed
    /// byte set as the instance's field reader stores them (`ScriptVariableTable::ReadFromGff3` 0x00704240).
    pub fn set_vars(&self, locals: &mut paragon_core::world::state::script_variables::Locals) {
        use paragon_core::world::area::INSTANCE_VARS_CHANGED;
        paragon_core::world::area::set_vars(locals, &self.vars, &self.floats, &self.texts, INSTANCE_VARS_CHANGED);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Area {
    pub tag: String,
    /// The level it is laid out on.
    pub layout: String,
    /// The script its events go to (ScriptResRefID).
    pub script: String,
    pub creatures: Vec<Placed>,
    pub placeables: Vec<Placed>,
    pub waypoints: Vec<Placed>,
    /// Its StageList: where a conversation line's cut is set, by tag (cutscene.rs).
    pub stages: Vec<Placed>,
    /// Its StoreList: the merchants' stores (`.utm`), which the scripts find by tag and OpenStore opens (#148).
    pub stores: Vec<Placed>,
    pub triggers: Vec<Trigger>,
    /// Its row of areadata.gda: the int AREA_ID in its own VarTable, which the engine reads when
    /// the area loads (0x00688340) and grades the frame by (0x0067AFD0; lib-agent-2).
    pub area_id: Option<i32>,
    /// The area's own VarTable, which its object takes at its first entry (level.rs spawn_area).
    pub variables: paragon_assets::AreaVars,
    /// Its sound (#30): MusicPreset (`music\Mage Origin`), ReverbPreset and the sound objects of its
    /// SoundList.
    pub music_preset: String,
    pub reverb_preset: String,
    pub sounds: Vec<paragon_assets::AreaSound>,
    /// The id a save gave the area (savegame.rs).
    pub saved_id: Option<u32>,
    /// What the save tree kept of the area object itself: its variables and effects.
    pub saved_state: Option<(Vec<paragon_assets::save::Var>, Vec<paragon_assets::save::SavedEffect>)>,
    /// The rooms the save tree's struct says the party had seen (SavegameAreaRoomsViewed), for the area object as it is
    /// made.
    pub saved_rooms_seen: Vec<i32>,
    /// The areas of effect the save tree kept (savegame.rs `restore_aoe`).
    pub saved_aoes: Vec<paragon_assets::save::SavedAoe>,
    /// The area's minimum creature importance (`CCArea` +0x23C) once its creatures are chosen (core's
    /// `CreatureSelection`): what the save writes as `AreaMinImportance` (`CCArea::WriteToSave` 0x00683C80,
    /// 0x00684092). None before they are.
    pub min_importance: Option<i32>,
    /// Its `Name` LocString's strref (the member at +0x158 of `CCArea`, DAOLib dev/GUI.md): what GetName answers.
    pub name_strref: Option<u32>,
}

/// A trigger an area places: its object, its kind (3 reverb, 4 sounds, 5 music; -1 from a
/// template, whose .utt has its script), its region's script, and its outline on the ground in
/// the game's x and y (its corners from its place, not turned).
#[derive(Clone, Debug)]
pub struct Trigger {
    pub placed: Placed,
    pub kind: i32,
    /// Its class (16112, `CCTrigger::Create` 0x0067A690): 0 to 5, as a save keeps it; the .are's by its kind
    /// (`trigger_type_of`).
    pub class: i32,
    pub script: String,
    pub outline: Vec<Vec2>,
    /// Its points as the file and a save keep them: x, y and z of each, less its place (the .are's Geometry, a save's
    /// 16101).
    pub geometry: Vec<[f32; 3]>,
    /// A reverb or sounds region's preset (kinds 3 and 4), a sounds region's sounds (kind 4) and a
    /// music region's states (kind 5; the kinds core's Area.h calls 3, 4 and 5).
    pub reverb: String,
    pub sounds: Vec<paragon_assets::AreaSound>,
    pub music: paragon_assets::MusicRegion,
    /// A music region's states and delays as a save holds them (seconds; savegame.rs `overlay_area`), over `music`'s.
    pub saved_music: Option<paragon_assets::save::SavedMusic>,
}

/// What the areas of the list in memory place that their triggers' objects in the script world do not hold, as their
/// loads made it, for a save to keep (capture.rs `area_of`): each trigger's class and points, by the trigger's id.
/// Nothing changes them after the load. The audio of the regions and the sound objects' fields are the audio host's for
/// the area shown and the area's load's for the others, the sound objects' ids and Active flags their objects' in the
/// script world (capture.rs `AudioNow`). `areas` are the area objects they are of.
#[derive(Resource, Clone, Debug, Default)]
pub struct Fixtures {
    pub areas: std::collections::HashSet<u32>,
    pub triggers: std::collections::HashMap<u32, TriggerShape>,
}

/// The areas of the list in memory (`CSAreaList`, module +0x2CC), by area object: each as its load read it (its file,
/// with what the save tree kept laid over) and the outlines of its script triggers by their objects (the rooms seen in
/// it are the area's own, core's `World::rooms_ever_seen`). Every area of the list is built at the list's load
/// (`CSAreaList::LoadAreas` 0x006FABB0) and kept until the list is dropped (`CSAreaList::~CSAreaList` 0x006FBEE0), so
/// an area entered again within the list is shown from its objects as they are, not built again.
#[derive(Resource, Default)]
pub struct KeptAreas(pub std::collections::HashMap<u32, KeptArea>);

/// Resolve an arrival from the areas in memory, the saved area, or its templates, in that order.
pub(super) fn prepare_arrival(
    In(mut area): In<Area>,
    interface: Res<Interface>,
    table: Res<Objects>,
    objects: Query<&Object, Allow<Disabled>>,
    kept: Res<KeptAreas>,
    saves: Res<crate::save::savegame::SaveTree>,
) -> Area {
    // The object table walks in id order, so the first matching area has the lowest id.
    let existing = table.iter().find(|&(_, entity)| {
        objects
            .get(entity)
            .is_ok_and(|object| object.kind == ObjectType::Area && object.tag.eq_ignore_ascii_case(&area.tag))
    });
    if let Some(kept) = existing.and_then(|(id, _)| kept.0.get(&id)) {
        info!("area {} entered as the list in memory keeps it", kept.area.tag);
        return kept.area.clone();
    }
    let detail = interface.graphics_detail_level;
    if let Some(saved) = saves.area(&area.tag) {
        crate::save::savegame::area_overlay::overlay_area(&mut area, &saved, detail);
        info!("area {} built from the save tree", area.tag);
    } else {
        area.select_creatures(detail);
    }
    area
}

/// One area of the list in memory ([`KeptAreas`]).
pub struct KeptArea {
    pub area: Area,
    /// Its script triggers' outlines, by their objects: the regions a creature is sought in (`World::trigger_outline`)
    /// while it is shown.
    pub outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The objects its load made of its own sound list (`area.sounds`), in the list's order: what the scripts' sound
    /// commands change and a save writes Active and the id from (`CCArea::ReadSoundList` 0x0067DA40).
    pub sounds: Vec<u32>,
}

/// A trigger's class (16112: 0 one made from a template, 3 to 5 the regions) and its points less its place (x, y, z).
#[derive(Clone, Debug, Default)]
pub struct TriggerShape {
    pub trigger_type: i32,
    pub geometry: Vec<[f32; 3]>,
}

impl Trigger {
    /// Its class and points, as a save keeps them.
    pub fn shape(&self) -> TriggerShape {
        TriggerShape {
            trigger_type: self.class,
            geometry: self.geometry.clone(),
        }
    }
}

impl From<&paragon_assets::AreaObject> for Placed {
    fn from(o: &paragon_assets::AreaObject) -> Self {
        let [x, y, z, w] = o.turn;
        let names = paragon_core::world::area::names(&o.template, &o.tag);
        Self {
            template: names.0,
            tag: names.1,
            at: Vec3::from_array(o.at),
            turn: Quat::from_xyzw(x, y, z, w).normalize(),
            active: o.active,
            vars: o.vars.clone(),
            floats: o.floats.clone(),
            texts: o.texts.clone(),
            importance: Some(o.importance),
            weapons_drawn: o.weapons_drawn,
            state: o.state,
            rooms: o.rooms,
            map_note: o.map_note,
            fields: o.fields,
            reactions: o.reactions.clone(),
            saved: None,
        }
    }
}

/// An instance as the area places it, its tag over the template's: `CCObject::ReadFields` (0x0069AAD0) assigns the Tag
/// read to +0xB8 only where it is not empty (`JZ` at 0x0069AD0B skips the assignment; called from a creature's
/// ReadFields at 0x006C0745, a placeable's at 0x007503C9), so an instance with none keeps the tag its template's load
/// gave. A template without a Tag is left to [`paragon_core::world::area::names`] (the resref).
fn placed_over_template(install: &Index, o: &paragon_assets::AreaObject, extension: &str) -> Placed {
    let mut placed = Placed::from(o);
    if o.tag.is_empty() && !o.template.is_empty() {
        let template = install.read(&format!("{}.{extension}", o.template)).ok();
        let tag = template.and_then(|bytes| {
            let file = Template::parse(&bytes).ok()?;
            match extension {
                "utc" => file.creature().tag(),
                _ => file.placeable().tag(),
            }
        });
        if let Some(tag) = tag.filter(|t| !t.is_empty()) {
            placed.tag = tag;
        }
    }
    placed
}

impl Area {
    /// A new area's creatures as the graphics detail chooses them (`CCArea::ReadCreatureList` 0x00683820, core's
    /// `CreatureSelection`): one of Importance 1 is made only at detail 2 or more. `detail` is the player's
    /// (`VideoOptions.GraphicsDetailLevel`, ClientOptions +0x4F0, the interface's `graphics_detail_level`; #438).
    pub fn select_creatures(&mut self, detail: i32) {
        let sel = paragon_core::world::area_index::CreatureSelection::of(detail, None);
        self.creatures.retain(|c| sel.makes_from_file(c.importance));
        self.min_importance = Some(sel.area_min);
    }

    /// The area object's variables as the area is made with them, before a save's are laid over: the `.are`'s whole
    /// VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...) and AREA_ID.
    pub fn declared_locals(&self) -> paragon_core::world::state::script_variables::Locals {
        let v = &self.variables;
        paragon_core::world::area::declared_locals(&v.ints, &v.floats, &v.texts, self.area_id)
    }

    /// The area named (`.are`, no extension), if the install has it.
    pub fn read(install: &Index, name: &str) -> Result<Self, String> {
        let _phase = paragon_assets::profile::phase("Area::read");
        let area = install
            .read(&format!("{name}.are"))
            .and_then(|b| paragon_assets::Area::parse(&b))
            .map_err(|e| format!("{name}.are: {e}"))?;
        if area.layout.is_empty() {
            return Err(format!("{name}.are names no layout"));
        }
        Ok(Self {
            tag: area.tag,
            layout: area.layout,
            script: area.script,
            creatures: area
                .creatures
                .iter()
                .map(|o| placed_over_template(install, o, "utc")) // call 0x006C0745
                .collect(),
            placeables: area
                .placeables
                .iter()
                .map(|o| placed_over_template(install, o, "utp")) // call 0x007503C9
                .collect(),
            waypoints: area.waypoints.iter().map(Placed::from).collect(),
            stages: area.stages.iter().map(Placed::from).collect(),
            stores: area.stores.iter().map(Placed::from).collect(),
            triggers: area
                .triggers
                .iter()
                .map(|t| Trigger {
                    placed: Placed::from(&t.object),
                    kind: t.kind,
                    class: paragon_core::world::area::trigger_type_of(t.kind),
                    script: t.script.clone(),
                    reverb: t.reverb.clone(),
                    sounds: t.sounds.clone(),
                    music: t.music,
                    saved_music: None,
                    outline: t
                        .outline
                        .iter()
                        .map(|p| Vec2::new(t.object.at[0] + p[0], t.object.at[1] + p[1]))
                        .collect(),
                    geometry: t.outline.clone(),
                })
                .collect(),
            area_id: area.area_id,
            variables: area.variables.clone(),
            music_preset: area.music_preset,
            reverb_preset: area.reverb_preset,
            sounds: area.sounds,
            saved_id: None,
            saved_state: None,
            saved_rooms_seen: Vec::new(),
            saved_aoes: Vec::new(),
            min_importance: None,
            name_strref: area.name,
        })
    }
}

/// A placeable's Appearance, its template's row of placeable_types.gda (m2da 93), which names its state controller.
pub fn placeable_appearance(install: &Index, template: &str) -> Option<i32> {
    let bytes = install.read(&format!("{template}.utp")).ok()?;
    Template::parse(&bytes).ok()?.placeable().appearance().map(|a| a as i32)
}

/// A placeable's model: its template's Appearance, a row of placeable_types.gda, its ModelName.
pub fn placeable_model(install: &Index, template: &str) -> Option<String> {
    let appearance = placeable_appearance(install, template)?;
    install
        .table_cell("placeable_types.gda", appearance, "ModelName")
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
        .filter(|m| !m.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creature(template: &str, importance: i32) -> Placed {
        Placed {
            importance: Some(importance),
            template: template.into(),
            tag: template.into(),
            at: Vec3::ZERO,
            turn: Quat::IDENTITY,
            active: true,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: None,
        }
    }

    /// A creature of Importance 1 is made only at graphics detail 2 or more (CCArea::ReadCreatureList 0x00683820).
    #[test]
    fn the_graphics_detail_chooses_the_creatures() {
        let area = |detail| {
            let mut a = Area {
                creatures: vec![creature("always", 0), creature("detail_only", 1)],
                ..Area::default()
            };
            a.select_creatures(detail);
            a.creatures.into_iter().map(|c| c.template).collect::<Vec<_>>()
        };
        assert_eq!(area(1), ["always"]);
        // Detail 2, the lowest ReadCreatureList (0x00683820) adds the importance-1 creatures at.
        assert_eq!(area(2), ["always", "detail_only"]);
    }

    #[test]
    fn the_towers_first_level() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = Area::read(&install, "bhm100ar_tower_level_1").expect("area");
        assert_eq!(area.layout.to_ascii_lowercase(), "lak303d");
        assert!(area.creatures.iter().any(|c| c.template == "bhm400cr_irving"));
        assert!(area.placeables.len() >= 20);
        assert_eq!(area.area_id, Some(54));
        assert_eq!(
            placeable_model(&install, "bhm100ip_tower_entrance").as_deref(),
            Some("PLC_DblWdDrR_01_0")
        );
    }

    /// An area's own VarTable reaches Paragon whole (#158): the camp says it is a camp and that its party picker is
    /// enabled, which sp_module_ppicker_closed and world_maps_h read; the tower's AREA_ID is among its variables too.
    #[test]
    fn an_areas_own_variables_are_read() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let camp = Area::read(&install, "cam104ar_camp_arch1").expect("area");
        let int = |name: &str| camp.variables.ints.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
        assert_eq!(int("AREA_PARTY_CAMP"), Some(1));
        assert_eq!(int("PARTY_PICKER_ENABLED"), Some(1));
        let tower = Area::read(&install, "bhm100ar_tower_level_1").expect("area");
        assert!(tower.variables.ints.iter().any(|(n, v)| n == "AREA_ID" && *v == 54));
    }

    /// The Fade's creatures: a template's talents and spells are its abilities (the wisp's attack
    /// is a spell), and an instance's team is its own (the plot summons the wolves by team).
    #[test]
    fn the_fades_creatures() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let wisp = paragon_data::templates::template_script(&install, "bhm600cr_wispwraith.utc").expect("wisp");
        // Which it holds, not the order: the order among the lists is core's `load_template_ability_lists`, pinned
        // by its own tests.
        let mut abilities = wisp.abilities;
        abilities.sort_unstable();
        assert_eq!(abilities, [11131, 150012]);
        let area = Area::read(&install, "bhm600ar_fade_harrowing").expect("area");
        let teams = |tag: &str| -> Vec<(i32, i32)> {
            let mut t: Vec<_> = area
                .creatures
                .iter()
                .filter(|c| c.tag == tag)
                .filter_map(|c| c.fields.team.zip(c.fields.rank))
                .collect();
            t.sort_unstable();
            t
        };
        assert_eq!(teams("bhm600cr_demon"), [(2, 3)]);
        assert_eq!(
            teams("bhm600cr_spirit_wolf"),
            [(4, 1), (5, 1), (6, 1), (9, 1), (9, 1), (9, 1), (9, 1)]
        );
    }

    /// An instance's field replaces its template's, and one it lacks leaves the template's: the instance's fields by
    /// name ([`paragon_data::fields::InstanceFields`]) read by the placeable's class (0x00750370 reads each with the
    /// current value as its default, 0x00A37050; #275).
    #[test]
    fn an_instances_fields_over_its_templates() {
        use paragon_core::world::state::object::ObjectType;
        let mut world = paragon_core::world::World::default();
        let p = world.add(ObjectType::Placeable, "p", "p", 0, paragon_core::math::Vec3::ZERO);
        let read = |world: &mut paragon_core::world::World, fields: paragon_assets::InstanceFields| {
            paragon_core::world::objects::placeable::saved::read_fields(
                &mut paragon_core::scripting::delivery::functions(world).game,
                p,
                &paragon_data::fields::InstanceFields(&fields),
            );
        };
        read(
            &mut world,
            paragon_assets::InstanceFields {
                pick_lock: Some(1),
                treasure_category: Some(3),
                team: Some(134),
                rank: Some(2),
                useable: Some(false),
                ..Default::default()
            },
        );
        read(
            &mut world,
            paragon_assets::InstanceFields {
                pick_lock: Some(10000),
                team: Some(4),
                ..Default::default()
            },
        );
        let h = world.placeable(p).unwrap();
        assert_eq!(
            (
                h.lock.pick_lock,
                h.container.treasure_category,
                h.container.treasure_rank
            ),
            (10000, 3, 2)
        );
        let standing = world.standing(p).unwrap();
        assert_eq!((standing.allegiance.team, standing.interaction.interactive), (4, false));
        read(
            &mut world,
            paragon_assets::InstanceFields {
                useable: Some(true),
                ..Default::default()
            },
        );
        assert!(world.standing(p).unwrap().interaction.interactive, "Useable as `!= 0`");
        assert!(
            instance_state_of(
                &paragon_assets::InstanceFields {
                    rank: Some(3),
                    ..Default::default()
                },
                ObjectType::Placeable
            )
            .is_empty(),
            "a placeable's instance is its class's to read"
        );
    }

    /// The Circle tower's second floor's Metal Door is locked past picking in the .are (PickLock 10000) and 1 in its
    /// .utp; Redcliffe's Harrith cannot be selected (IsSelectable 0, 1 in his template) and Hannah's TreasureCategory
    /// is 1 (13 in hers) (#275).
    #[test]
    fn the_areas_own_fields_over_the_templates() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = Area::read(&install, "cir210ar_tower_level_2").expect("area");
        let door = area
            .placeables
            .iter()
            .find(|p| p.template == "genip_door_tev_lrg_r" && p.at.truncate().distance(Vec2::new(-19.88, 6.2)) < 0.1)
            .expect("the Metal Door");
        let mut world = paragon_core::world::World::default();
        let p = world.add(
            paragon_core::world::state::object::ObjectType::Placeable,
            "door",
            "genip_door_tev_lrg_r",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let pick_lock = |world: &paragon_core::world::World| world.placeable(p).unwrap().lock.pick_lock;
        crate::scripting::install_data::with_install_data(&mut world, &install, |f| {
            let d = f.game.tables();
            assert!(d.with_template_fields("genip_door_tev_lrg_r.utp", &mut |s| {
                paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, p, s);
            }));
        });
        assert_eq!(pick_lock(&world), 1);
        paragon_core::world::objects::placeable::saved::read_fields(
            &mut paragon_core::scripting::delivery::functions(&mut world).game,
            p,
            &paragon_data::fields::InstanceFields(&door.fields),
        );
        assert_eq!(pick_lock(&world), 10000);

        let village = Area::read(&install, "arl100ar_redcliffe_village").expect("village");
        let creature = |template: &str| {
            village
                .creatures
                .iter()
                .find(|c| c.template == template)
                .expect(template)
                .instance_state(paragon_core::world::state::object::ObjectType::Creature)
        };
        assert!(creature("lite_mage_harrith").contains(&("interaction.interactive", 0)));
        assert!(creature("arl110cr_hannah").contains(&("creature.profile.treasure_category", 1)));
    }
}
