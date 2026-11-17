//! An area (`.are`): the level it is laid out on and what is placed in it, read by core's
//! `area::AreaOf` (DAOLib #160, lib-agent) through the shim; this was a stopgap over the generic
//! GFF3 access before. An object's template is a `.utc` (a creature) or a `.utp` (a placeable,
//! whose `Appearance` is a row of placeable_types.gda, whose `ModelName` is the model); those are
//! still read here over the generic access, until core's resolver reads templates.

use bevy::prelude::*;
use daolib_sys::{
    Creature, CreatureInt, CreatureText, Index, Item, Placeable, PlaceableInt, PlaceableText, Store, StoreText,
    TemplateVar, Trigger as TriggerTemplate,
};

/// Something an area places: its template (or a waypoint's tag), where, and turned how, in the
/// game's space.
#[derive(Clone, Debug)]
pub struct Placed {
    pub template: String,
    /// Its Importance (a creature's: 1 is one the harder difficulties add, `paragon_core::world::area_index::CreatureSelection`); none for an
    /// object restored from a save without one, and for the other kinds.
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
    pub map_note: Option<daolib_sys::MapNote>,
    /// A creature's or placeable's own fields which the engine takes over its template's (`instance_state`, #275); all
    /// none for the other kinds and for one restored from a save (whose values are the save's).
    pub fields: daolib_sys::InstanceFields,
    /// Its reaction override, last hostile actor and event listeners (`World::read_instance_reactions`); empty for an
    /// object restored from a save.
    pub reactions: daolib_sys::ObjectReactions,
    /// What the save it was restored from kept of it (savegame.rs); none for an object of the file.
    pub saved: Option<crate::save::savegame::SavedObject>,
}

/// An instance's fields as script states, those it has alone (`Placed::instance_state`): core's rule over its values.
fn instance_state_of(f: &daolib_sys::InstanceFields) -> Vec<(&'static str, i32)> {
    paragon_core::world::area::instance_state(&paragon_core::world::area::InstanceValues {
        treasure_category: f.treasure_category,
        pick_lock: f.pick_lock,
        trap_detection: f.trap_detection,
        trap_disarm: f.trap_disarm,
        is_selectable: f.is_selectable,
        trackable: f.trackable,
        useable: f.useable,
        team: f.team,
        rank: f.rank,
    })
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

    /// Its own fields as script states, to be set over its template's (#275; the engine's reading is in
    /// `paragon_core::world::area::instance_state`).
    pub fn instance_state(&self) -> Vec<(&'static str, i32)> {
        instance_state_of(&self.fields)
    }

    /// Its own VarTable set over a template's variables: ints, floats, strings and resources, each with its changed byte
    /// set as the instance's field reader stores them (`ScriptVariableTable::ReadFromGff3` 0x00704240).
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
    pub variables: daolib_sys::AreaVars,
    /// Its sound (#30): MusicPreset (`music\Mage Origin`), ReverbPreset and the sound objects of its
    /// SoundList.
    pub music_preset: String,
    pub reverb_preset: String,
    pub sounds: Vec<daolib_sys::AreaSound>,
    /// The id a save gave the area (savegame.rs).
    pub saved_id: Option<u32>,
    /// What the save tree kept of the area object itself: its variables and effects.
    pub saved_state: Option<(Vec<daolib_sys::save::Var>, Vec<daolib_sys::save::SavedEffect>)>,
    /// The areas of effect the save tree kept (savegame.rs `restore_aoe`).
    pub saved_aoes: Vec<daolib_sys::save::SavedAoe>,
    /// The area's minimum creature importance (`CCArea` +0x23C) once its creatures are chosen (core's `CreatureSelection`): what
    /// the save writes as `AreaMinImportance` (`CCArea::WriteToSave` 0x00683C80, 0x00684092). None before they are.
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
    /// Its class (16112, `CCTrigger::Create` 0x0067A690): 0 to 5, as a save keeps it; the .are's by its kind (`trigger_type_of`).
    pub class: i32,
    pub script: String,
    pub outline: Vec<Vec2>,
    /// Its points as the file and a save keep them: x, y and z of each, less its place (the .are's Geometry, a save's 16101).
    pub geometry: Vec<[f32; 3]>,
    /// A reverb or sounds region's preset (kinds 3 and 4), a sounds region's sounds (kind 4) and a
    /// music region's states (kind 5; the kinds core's Area.h calls 3, 4 and 5).
    pub reverb: String,
    pub sounds: Vec<daolib_sys::AreaSound>,
    pub music: daolib_sys::MusicRegion,
    /// A music region's states and delays as a save holds them (seconds; savegame.rs `overlay_area`), over `music`'s.
    pub saved_music: Option<daolib_sys::save::SavedMusic>,
}

/// What the areas of the list in memory place that their triggers' objects in the script world do not hold, as their loads
/// made it, for a save to keep (capture.rs `area_of`): each trigger's class and points, by the trigger's id. Nothing changes
/// them after the load. The audio of the regions and the sound objects' fields are the audio host's for the area shown and
/// the area's load's for the others, the sound objects' ids and Active flags their objects' in the script world (capture.rs
/// `AudioNow`). `areas` are the area objects they are of.
#[derive(Resource, Clone, Debug, Default)]
pub struct Fixtures {
    pub areas: std::collections::HashSet<u32>,
    pub triggers: std::collections::HashMap<u32, TriggerShape>,
}

/// The areas of the list in memory (`CSAreaList`, module +0x2CC), by area object: each as its load read it (its file, with
/// what the save tree kept laid over), the outlines of its script triggers by their objects, and the rooms seen in it when it
/// was last shown. Every area of the list is built at the list's load (`CSAreaList::LoadAreas` 0x006FABB0) and kept until
/// the list is dropped (`CSAreaList::~CSAreaList` 0x006FBEE0), so an area entered again within the list is shown from its
/// objects as they are, not built again.
#[derive(Resource, Default)]
pub struct KeptAreas(pub std::collections::HashMap<u32, KeptArea>);

/// One area of the list in memory ([`KeptAreas`]).
pub struct KeptArea {
    pub area: Area,
    /// Its script triggers' outlines, by their objects: the regions a creature is sought in (`World::triggers`) while it is shown.
    pub outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The objects its load made of its own sound list (`area.sounds`), in the list's order: what the scripts' sound
    /// commands change and a save writes Active and the id from (`CCArea::ReadSoundList` 0x0067DA40).
    pub sounds: Vec<u32>,
    /// The rooms seen in it, as its struct writes them (16018, `CCArea` +0x464), kept while it is not shown.
    pub rooms_viewed: Vec<u32>,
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

impl From<&daolib_sys::AreaObject> for Placed {
    fn from(o: &daolib_sys::AreaObject) -> Self {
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

/// An instance as the area places it, its tag over the template's: `CCObject::ReadFields` (0x0069AAD0) assigns the Tag read
/// to +0xB8 only where it is not empty (`JZ` at 0x0069AD0B skips the assignment; called from a creature's ReadFields at 0x006C0745, a placeable's at
/// 0x007503C9), so an instance with none keeps the tag its template's load gave. A
/// template without a Tag is left to [`paragon_core::world::area::names`] (the resref).
fn placed_over_template(install: &Index, o: &daolib_sys::AreaObject, extension: &str) -> Placed {
    let mut placed = Placed::from(o);
    if o.tag.is_empty() && !o.template.is_empty() {
        let template = install.read(&format!("{}.{extension}", o.template)).ok();
        let tag = template.and_then(|bytes| match extension {
            "utc" => Creature::parse(&bytes).ok()?.text(CreatureText::Tag),
            _ => Placeable::parse(&bytes).ok()?.text(daolib_sys::PlaceableText::Tag),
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
        let _phase = daolib_sys::profile::phase("Area::read");
        let area = install
            .read(&format!("{name}.are"))
            .and_then(|b| daolib_sys::Area::parse(&b))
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
            saved_aoes: Vec::new(),
            min_importance: None,
            name_strref: area.name,
        })
    }
}

/// What the script world takes of a template: its EventScript, its VarTable, and the state the
/// script functions read (creature.rs's keys).
pub struct TemplateScript {
    pub script: String,
    pub locals: paragon_core::world::state::script_variables::Locals,
    pub state: Vec<(&'static str, i32)>,
    /// The text the script functions read (a placeable's KeyName, which GetPlaceableKeyTag answers).
    pub strings: Vec<(&'static str, String)>,
    /// Its conversation (a creature's DialogResRef, a placeable's Conversation); empty for none.
    pub dialog: String,
    /// A creature's SoundSet (the creature's template load, 0x006C06F0, string 0x00B10728 at 0x006C08DF; DAOLib
    /// dev/AUDIO.md Q10), which paragon-core's `load_sound_set` takes; empty for none.
    pub sound_set: String,
    /// A creature's HeadMorph (its `Appearance Data`'s, `CAppearance::ReadFromGff3` 0x00748AE0 at 0x00748CAB), as the
    /// file has it: what core's `set_morph_name` cuts and the creature keeps; empty for none.
    pub head_morph: String,
    /// Its PerceptionClass, a row of ranges.gda (m2da 134), where it has one.
    pub perception_class: Option<i32>,
    /// A creature's abilities in the order the template gives them (core's `load_template_ability_lists`,
    /// `CCCreatureStats::LoadTemplateAbilityLists` 0x0071F1F0: its SpellList's SpellNumbers, TalentList's TalentNumbers,
    /// then SkillList's SkillIDs, each added by 0x0071EAC0; the perception class below is the tail of
    /// `LoadFromTemplate` 0x0071F520).
    pub abilities: Vec<i32>,
    /// Its Appearance: a placeable's row of placeable_types (m2da 93), which names its state
    /// controller.
    pub appearance: Option<i32>,
}

/// A template's script, VarTable and state (`<template>.<extension>`): each variable as (name,
/// value) by its type: 1 int, 2 float, 3 string, 12 resource, 4 object (none set in a
/// template); its GroupId, TeamId, Rank, Plot, Immortal, Combatant, gender, race and packages;
/// its abilities.
pub fn template_script(install: &Index, template: &str) -> Option<TemplateScript> {
    let kind = template.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match kind.as_str() {
        "utc" => {
            let bytes = install.read(template).ok()?;
            let mut script = creature_script(&Creature::parse(&bytes).ok()?);
            // NoPermDeath and IsSelectable, which the typed view does not carry (0x006C0A0E, 0x006C0A63): by the generic
            // reading of the same file, core's rule over them.
            if let Ok(file) = daolib_sys::Gff3::parse(&bytes) {
                let byte = |label: &str| file.int(label).map(|v| v as u8);
                script.state.extend(paragon_core::world::area::creature_template_state(
                    &paragon_core::world::area::CreatureTemplateBytes {
                        no_perm_death: byte("NoPermDeath"),
                        is_selectable: byte("IsSelectable"),
                    },
                ));
            }
            Some(script)
        }
        "uti" => {
            // An item's template carries a VarTable and nothing else of what the script world takes.
            let file = install.read(template).and_then(|b| Item::parse(&b)).ok()?;
            Some(TemplateScript {
                script: String::new(),
                locals: locals_of(file.vars()),
                state: Vec::new(),
                strings: Vec::new(),
                dialog: String::new(),
                sound_set: String::new(),
                head_morph: String::new(),
                perception_class: None,
                appearance: None,
                abilities: Vec::new(),
            })
        }
        "utp" => {
            let bytes = install.read(template).ok()?;
            let file = Placeable::parse(&bytes).ok()?;
            // The same file by its labels, for the fields core's `world::objects::placeables::read_fields` asks by name.
            let fields = daolib_sys::Gff3::parse(&bytes).ok()?;
            Some(placeable_script(&file, &fields))
        }
        "utm" => {
            // A store's template carries a script and a VarTable and nothing else of what the script world takes.
            let file = install.read(template).and_then(|b| Store::parse(&b)).ok()?;
            Some(TemplateScript {
                script: file.text(StoreText::EventScript).unwrap_or_default(),
                locals: locals_of(file.vars()),
                state: Vec::new(),
                strings: Vec::new(),
                dialog: String::new(),
                sound_set: String::new(),
                head_morph: String::new(),
                perception_class: None,
                appearance: None,
                abilities: Vec::new(),
            })
        }
        "utt" => {
            let file = install.read(template).and_then(|b| TriggerTemplate::parse(&b)).ok()?;
            Some(trigger_script(&file))
        }
        _ => None,
    }
}

fn locals_of(vars: Vec<(String, TemplateVar)>) -> paragon_core::world::state::script_variables::Locals {
    let mut locals = paragon_core::world::state::script_variables::Locals::default();
    for (name, value) in vars {
        match value {
            TemplateVar::Int(v) => _ = locals.ints.declare(name, v),
            TemplateVar::Float(v) => _ = locals.floats.declare(name, v),
            TemplateVar::String(v) => _ = locals.strings.declare(name, v),
            // An object variable loads as OBJECT_INVALID whatever the file holds (-1 passed at 0x00704520), and must be
            // declared: SetLocalObject of an undeclared name does nothing (0x00703E70), so rules_core's
            // AI_THREAT_TARGET was never kept and no creature attacked (#429).
            TemplateVar::Object => {
                _ = locals
                    .objects
                    .declare(name, paragon_core::scripting::value::OBJECT_INVALID)
            }
            // A resource is GetLocalResource's, not GetLocalString's: a talk trigger's
            // TRIG_TALK_DIALOG_OVERRIDE (sf-creatures, the basement's first door).
            TemplateVar::Resource(v) => _ = locals.resources.declare(name, v),
        }
    }
    locals
}

/// A creature template's script, VarTable, state and abilities, through core's typed view.
fn creature_script(file: &Creature) -> TemplateScript {
    let state = [
        ("group", CreatureInt::GroupId),
        ("team", CreatureInt::TeamId),
        ("rank", CreatureInt::Rank),
        // The treasure scripts roll its loot by it (GetCreatureProperty 315).
        ("treasure_category", CreatureInt::TreasureCategory),
        ("plot", CreatureInt::Plot),
        // SetPlotGiver's flag from the template (exe +0x25A), which the area map points to.
        ("plot_giver", CreatureInt::IsPlotGiver),
        ("health", CreatureInt::Health),
        ("max_health", CreatureInt::MaxHealth),
        ("immortal", CreatureInt::Immortal),
        ("combatant", CreatureInt::Combatant),
        ("gender", CreatureInt::Gender),
        ("race", CreatureInt::Race),
        ("package", CreatureInt::Package),
        ("package_ai", CreatureInt::PackageAI),
        // The template load reads CharType with the creature's own as its default (0x006C0A16, stored by 0x0069E480 at
        // 0x006C0A41), so a template without it leaves it unset (DAOLib dev/script_commands/players.md, IsHero).
        (
            paragon_core::world::creature::char_type::CHAR_TYPE,
            CreatureInt::CharType,
        ),
    ]
    .into_iter()
    .filter_map(|(key, field)| file.int(field).map(|v| (key, v as i32)))
    .chain(file.name_strref().map(|s| ("name_strref", s as i32)))
    .collect();
    TemplateScript {
        script: file.text(CreatureText::EventScript).unwrap_or_default(),
        locals: locals_of(file.vars()),
        state,
        strings: Vec::new(),
        dialog: file.text(CreatureText::DialogResRef).unwrap_or_default(),
        sound_set: file.text(CreatureText::SoundSet).unwrap_or_default(),
        head_morph: file.text(CreatureText::HeadMorph).unwrap_or_default(),
        perception_class: file.int(CreatureInt::PerceptionClass).map(|v| v as i32),
        appearance: None,
        // ReadFieldINT's 32 bits (0x00A37050), an entry of -1 given none (0x0071ECD0).
        abilities: paragon_core::game::combat::abilities::load_template_ability_lists(|kind| {
            file.ability_list(kind).into_iter().map(|v| v as i32)
        })
        .collect(),
    }
}

/// A placeable template's script, VarTable, state, key and conversation, through core's typed view
/// (`templates::utp::Placeable`; the creature-only fields the generic access also asked of it, such as IsPlotGiver,
/// Race and TalentList, are in no placeable template: crates/daolib-sys/tests/templates.rs). The whole-number fields
/// `CCPlaceable::ReadFields` (0x00750370) itself reads are core's rule (`world::objects::placeables::read_fields`), given the file's fields by
/// their labels (`fields`); what `CCObject::ReadFields` (0x0069AAD0) reads before them is listed here.
fn placeable_script(file: &Placeable, fields: &daolib_sys::Gff3) -> TemplateScript {
    let state = [
        ("group", PlaceableInt::GroupId),
        ("team", PlaceableInt::TeamId),
        ("plot", PlaceableInt::Plot),
    ]
    .into_iter()
    .filter_map(|(key, field)| file.int(field).map(|v| (key, v as i32)))
    // Its lock, health, trap, treasure and Useable (the interactive flag, +0x42C): the template's, which the .are
    // instance's then stand over where it has them (`Placed::instance_state`).
    .chain(paragon_core::world::objects::placeables::read_fields(&|label| {
        fields.int(label)
    }))
    .chain(
        file.strref(daolib_sys::PlaceableLoc::LocName)
            .map(|s| ("name_strref", s as i32)),
    )
    // LocPopupText (+0x5B8): the string reference, which GetPlaceablePopupText (0x0065F2E0) resolves through the talk table
    // when it is asked (core's scripting/commands/world/placeable_fields.rs).
    .chain(
        file.strref(daolib_sys::PlaceableLoc::PopupText)
            .map(|s| ("popup_strref", s as i32)),
    )
    .collect();
    let strings = file
        .text(PlaceableText::KeyName)
        .filter(|t| !t.is_empty())
        .map(|t| ("key_tag", t))
        .into_iter()
        .collect();
    TemplateScript {
        script: file.text(PlaceableText::EventScript).unwrap_or_default(),
        locals: locals_of(file.vars()),
        state,
        strings,
        // sf-creatures: the basement's cannon, bookcase, statue and phylactery talk through their Conversation.
        dialog: file.text(PlaceableText::Conversation).unwrap_or_default(),
        sound_set: String::new(),
        head_morph: String::new(),
        perception_class: None,
        appearance: file.int(PlaceableInt::Appearance).map(|v| v as i32),
        abilities: Vec::new(),
    }
}

/// A trigger template's script, VarTable and group, through core's typed view (`templates::utt::Trigger`; the other
/// fields the generic access asked of it, as a creature's, are in no trigger template: crates/daolib-sys/tests/templates.rs).
fn trigger_script(file: &TriggerTemplate) -> TemplateScript {
    TemplateScript {
        script: file.event_script().unwrap_or_default(),
        locals: locals_of(file.vars()),
        state: file.group_id().map(|v| ("group", v as i32)).into_iter().collect(),
        strings: Vec::new(),
        dialog: String::new(),
        sound_set: String::new(),
        head_morph: String::new(),
        perception_class: None,
        appearance: None,
        abilities: Vec::new(),
    }
}

/// A store's template (`.utm`, DAOLib dev/script_commands/stores.md: the template load 0x007EBDD0), through core's typed
/// view (`templates::utm::Store`): its MarkUp and MarkDown (100 where absent), the base items of its WillNotBuy and
/// WillOnlyBuy lists, and the items of its StoreList's panels, each (InventoryRes, StackSize, Infinite). StoreGold and
/// MaxBuyPrice are in no store template (crates/daolib-sys/tests/templates.rs) and the schema has no field for them:
/// -1, infinite and no limit, as when absent.
pub fn store_template(install: &Index, template: &str) -> Option<paragon_core::game::store::StoreTemplate> {
    let file = install
        .read(&format!("{template}.utm"))
        .and_then(|b| Store::parse(&b))
        .ok()?;
    let items = file
        .stock()
        .into_iter()
        .filter_map(|e| {
            Some(paragon_core::game::store::StoreStock {
                resref: e.inventory_res.filter(|r| !r.is_empty())?,
                // Read over the item's own, as read (`CCItem::ReadEntryFields` 0x00753710).
                stack: e.stack_size.map(|v| v as i32),
                infinite: e.infinite.unwrap_or(0) != 0,
            })
        })
        .collect();
    let rows = |list: Vec<i64>| list.into_iter().map(|v| v as i32).collect();
    Some(paragon_core::game::store::StoreTemplate {
        data: paragon_core::game::store::StoreData {
            markup: file.mark_up().map_or(100, |v| v as i32),
            markdown: file.mark_down().map_or(100, |v| v as i32),
            gold: -1,
            max_buy_price: -1,
            will_not_buy: rows(file.will_not_buy()),
            will_only_buy: rows(file.will_only_buy()),
        },
        items,
    })
}

/// A placeable's Appearance, its template's row of placeable_types.gda (m2da 93), which names its state controller.
pub fn placeable_appearance(install: &Index, template: &str) -> Option<i32> {
    install
        .read(&format!("{template}.utp"))
        .and_then(|b| Placeable::parse(&b))
        .ok()?
        .int(PlaceableInt::Appearance)
        .map(|a| a as i32)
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

    /// The template loader 0x00704240 declares a template's object variable as OBJECT_INVALID (-1 passed at 0x00704520),
    /// so a script's SetLocalObject of it, which never creates (0x00703E70), keeps its value: rules_core's AI_THREAT_TARGET
    /// (#429).
    #[test]
    fn template_loader_0x00704240_declares_an_object_variable_as_object_invalid() {
        /// Fixture: a creature template's object variable, as rules_core keeps its threat target.
        const THREAT_TARGET: &str = "AI_THREAT_TARGET";
        let locals = locals_of(vec![(THREAT_TARGET.into(), TemplateVar::Object)]);
        assert_eq!(
            locals.objects.get(THREAT_TARGET),
            Some(&paragon_core::scripting::value::OBJECT_INVALID)
        );
    }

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

    /// An area's own VarTable reaches Paragon whole (#158): the camp says it is a camp and that its party picker is enabled, which
    /// sp_module_ppicker_closed and world_maps_h read; the tower's AREA_ID is among its variables too.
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
        let wisp = template_script(&install, "bhm600cr_wispwraith.utc").expect("wisp");
        // Which it holds, not the order: the order among the lists is core's `load_template_ability_lists`, pinned
        // by its own tests.
        let mut abilities = wisp.abilities.clone();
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

    /// A placeable's lock is its template's: the laboratory key's door keeps its KeyName, which the unlock reads, and its
    /// flags (issue #142: the door was unlockable by nothing).
    #[test]
    fn a_locked_doors_key_is_its_templates() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let door = template_script(&install, "bhm200ip_to_spider_cave.utp").expect("door");
        assert_eq!(door.strings, [("key_tag", "bhm200ip_laboratory_key".to_owned())]);
        let state = |k: &str| door.state.iter().find(|s| s.0 == k).map(|s| s.1);
        assert_eq!(state("key_required"), Some(1));
        assert_eq!(state("auto_remove_key"), Some(1));
        assert_eq!(state("pick_lock_level"), Some(10000));
    }

    /// An instance's field replaces its template's, and one it lacks leaves the template's (0x00750370 reads each with
    /// the current value as its default, 0x00A37050; #275).
    #[test]
    fn an_instances_fields_over_its_templates() {
        let mut state: std::collections::HashMap<&str, i32> = [("pick_lock_level", 1), ("treasure_category", 3)].into();
        state.extend(instance_state_of(&daolib_sys::InstanceFields {
            pick_lock: Some(10000),
            ..Default::default()
        }));
        assert_eq!(state["pick_lock_level"], 10000);
        assert_eq!(state["treasure_category"], 3);
        assert!(instance_state_of(&Default::default()).is_empty());
        // TeamId, Rank and a placeable's Useable as well: an instance without them leaves the template's (#275).
        let mut state: std::collections::HashMap<&str, i32> = [("team", 134), ("rank", 2), ("interactive", 0)].into();
        state.extend(instance_state_of(&daolib_sys::InstanceFields {
            team: Some(4),
            ..Default::default()
        }));
        assert_eq!((state["team"], state["rank"], state["interactive"]), (4, 2, 0));
        let fields = daolib_sys::InstanceFields {
            rank: Some(3),
            useable: Some(true),
            ..Default::default()
        };
        assert_eq!(instance_state_of(&fields), [("interactive", 1), ("rank", 3)]);
    }

    /// The Circle tower's second floor's Metal Door is locked past picking in the .are (PickLock 10000) and 1 in its
    /// .utp; Redcliffe's Harrith cannot be selected (IsSelectable 0, 1 in his template) and Hannah's TreasureCategory is 1
    /// (13 in hers) (#275).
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
        let template = template_script(&install, "genip_door_tev_lrg_r.utp").expect("its template");
        let mut state: std::collections::HashMap<&str, i32> = template.state.into_iter().collect();
        assert_eq!(state.get("pick_lock_level"), Some(&1));
        state.extend(door.instance_state());
        assert_eq!(state.get("pick_lock_level"), Some(&10000));

        let village = Area::read(&install, "arl100ar_redcliffe_village").expect("village");
        let creature = |template: &str| {
            village
                .creatures
                .iter()
                .find(|c| c.template == template)
                .expect(template)
                .instance_state()
        };
        assert!(creature("lite_mage_harrith").contains(&("interactive", 0)));
        assert!(creature("arl110cr_hannah").contains(&("treasure_category", 1)));
    }
}
