//! The original game's saved games, loaded (issue #20): a save from the player's profile opens at
//! its area, with the hero and the party as they were, the plots, the module's variables, and the
//! area's objects as left, each under the id the save gave it.
//!
//! The reading is `daolib_sys::save`, core's typed reader of a saved game (DAOLib #202) copied into Paragon's
//! model of a save, which its own saves share (capture.rs). What a load does is the engine's (DAOLib dev/LOAD_EVENTS.md, dev/SAVES.md):
//! the area is built from its saved struct rather than its template, the objects restored from
//! save data send no SPAWN, and the area's load events are the save's (AREALOADSAVE_SPECIAL 41,
//! PRELOADEXIT 42, POSTLOADEXIT 43), the game in mode 9 (Loading) until the last has run.
//!
//! A save is the tree the engine keeps in memory all the time (client app +0x14C; DAOLib
//! dev/LOAD_EVENTS.md, "Area lists"): [`SaveTree`] is that tree here. Leaving an area writes its struct
//! into it ([`leave_areas`], the engine's 0x00683C80) and lets its objects go; entering builds the area
//! from the struct under the same object ids (0x0068B1B0 -> 0x006882C0), or from its templates when the
//! tree has none. A save written later holds every area of the tree (capture.rs).
//!
//! The creatures', placeables' and triggers' commands and the party's tactics are restored as a saved game's load does
//! (savecommand.rs; not when an area comes back from the tree), the event queue's script events and the clocks (the world
//! timer, the time played) too. Not restored: the queue's engine events (no consumer), a command's sub-actions, a heroic
//! list and an item's properties are kept as saved, not interpreted.

use crate::vector::ToCore;
use crate::world::area::{Area, Placed};
use bevy::prelude::*;
use daolib_sys::save::{
    Save, SavedArea, SavedCreature, SavedEffect, SavedItem, SavedPlaceable, SavedStore, SavedTrigger, SavedWaypoint,
    Var, VarValue,
};
use paragon_core::game::effects::EffectData;
use paragon_core::game::items::saved::Holding;
use paragon_core::gui::GameMode;
use paragon_core::scripting::functions::Functions;
use paragon_core::world::World;
use paragon_core::world::area::template_name;
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::script_variables::Locals;
use std::collections::HashMap;
use std::sync::Arc;

/// The save tree the game keeps in memory: the areas of the save it was loaded from (read when asked
/// for) and those written since by leaving them. A tag is "visited" when the tree holds it.
#[derive(Resource, Default, Clone)]
pub struct SaveTree {
    base: Option<Arc<Save>>,
    written: HashMap<String, SavedArea>,
}

impl SaveTree {
    /// The tree of a game loaded from a save: its areas.
    pub fn of(save: Arc<Save>) -> Self {
        Self {
            base: Some(save),
            written: HashMap::new(),
        }
    }

    /// The struct the tree holds for an area, as last written, and the one to build it from when the party enters it. An area
    /// left in this game was written with both command lists empty, as the engine's kept, unsaved area has them (DAOLib
    /// dev/SAVES.md, SAVE_WRITER.md section A rows 14 and 15; `leave_areas`), so its creatures do not resume commands from the
    /// time the party left; the commands are restored only on a saved game's load (the common object read, 0x00698ED0).
    pub fn area(&self, tag: &str) -> Option<SavedArea> {
        let key = tag.to_ascii_lowercase();
        self.written
            .get(&key)
            .cloned()
            .or_else(|| self.base.as_ref().and_then(|b| b.area(tag)))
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
            for t in b.area_tags.iter().chain(b.areas.iter().map(|a| &a.tag)) {
                if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    tags.push(t.clone());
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
            SavedObject::Creature(c) => c.id,
            SavedObject::Placeable(p) => p.id,
            SavedObject::Trigger(t) => t.id,
            SavedObject::Waypoint(w) => w.id,
            SavedObject::Store(s) => s.id,
        }
    }
}

/// The game loaded: its save, kept for what it holds of the areas not entered yet.
#[derive(Resource, Clone)]
pub struct LoadedGame {
    pub name: String,
    pub save: Arc<Save>,
}

/// The save named by PARAGON_LOAD (`<character>/<slot>`, as `Hero/Slot_4`), opened.
pub fn open(name: &str) -> Result<Arc<Save>, String> {
    let _phase = daolib_sys::profile::phase("savegame::open");
    // One of Paragon's own (capture.rs): `paragon:<name>` in its saves folder, or the path of a `.json`.
    let own = name
        .strip_prefix("paragon:")
        .map(crate::save::capture::save_file)
        .or_else(|| name.ends_with(".json").then(|| name.into()));
    if let Some(path) = own {
        let save = crate::save::capture::read(&path)?;
        crate::save::capture::remember_played(name);
        return Ok(Arc::new(save));
    }
    let path = daolib_sys::save::find_save(name).ok_or_else(|| format!("no save {name} in the profile"))?;
    let started = std::time::Instant::now();
    // `SaveGame::Read` (0x00645650, `paragon_core::gui::panels::saves::save_game_read`): the file read whole, then taken only
    // where it is a PC GFF V4.0 (0x00645728) of a supported version and build (0x0064573B); either refusal is a file that
    // cannot be opened (`LoadGameFromSlot` 0x005DA500 shows strref 374423, "Unable to open file. Your file may have been
    // corrupted."). The `PLAYERS` folder is Paragon's own characters folder, the only one it writes: a save of the
    // player's original profile is out of it, and its profile is left as it is.
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let players = format!("{}\\", daolib_sys::save::own_characters_dir().display());
    let mut parsed = None;
    let read = paragon_core::gui::panels::saves::save_game_read(
        &bytes,
        || matches!(parsed.insert(Save::parse(&bytes)), Ok(save) if save.supported()),
        &path.to_string_lossy(),
        &players,
    );
    let save = match parsed {
        None => return Err(format!("save {name}: not a PC GFF V4.0 file")),
        Some(Err(e)) => return Err(e.to_string()),
        Some(Ok(save)) => save,
    };
    let Some(read) = read else {
        return Err(format!(
            "save {name}: build {} version {} is not one the game loads",
            save.build, save.save_version
        ));
    };
    // A save taken is the last played (`SetLastPlayedGame` at 0x00645799), and the hero's picture in its folder is
    // copied to the character's, the copy's failure not looked at (0x006459A4).
    crate::save::capture::remember_played(name);
    if let Some((from, to)) = read.picture {
        let _ = std::fs::copy(from, to);
    }
    // `LoadGameFromSlot` (0x005DA500 at 0x005DA5D6) takes a save for unreadable where its campaign resource's name is empty
    // (`SaveGame::GetCampaignResource`): what a read that failed leaves, and what a save naming none has.
    if save.campaign.resource.is_empty() {
        return Err(format!("save {name}: it names no campaign"));
    }
    info!(
        "save {name}: {} kept areas, in {} at {:?}, read in {:?}",
        save.area_tags.len(),
        save.campaign.entry_area,
        save.campaign.entry_position,
        started.elapsed()
    );
    Ok(Arc::new(save))
}

/// The hero's turn in the scene from its saved quaternion: about z by the angle the loaded creature faces
/// (`paragon_core::world::state::object::Object::loaded_facing`, degrees), made radians for Bevy's rotation.
pub fn hero_turn(q: [f32; 4]) -> Quat {
    let facing = paragon_core::world::state::object::Object::loaded_facing(paragon_core::math::Quat::from_array(q));
    Quat::from_rotation_z(paragon_core::math::angle::degrees_to_radians(facing))
}

fn turn_of(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()
}

fn locals_of(vars: &[Var]) -> Locals {
    let mut l = Locals::default();
    set_vars(&mut l, vars);
    l
}

/// Variables set over an object's (the template's, the area's): the save's win (`Locals::read_from_save`).
pub(crate) fn set_vars(over: &mut Locals, vars: &[Var]) {
    for v in vars {
        let value = match &v.value {
            VarValue::Int(i) => paragon_core::world::state::script_variables::SavedVar::Int(*i),
            VarValue::Float(f) => paragon_core::world::state::script_variables::SavedVar::Float(*f),
            VarValue::Text(t) => paragon_core::world::state::script_variables::SavedVar::Text(t.clone()),
            VarValue::Object(o) => paragon_core::world::state::script_variables::SavedVar::Object(*o),
            VarValue::Resource(r) => paragon_core::world::state::script_variables::SavedVar::Resource(r.clone()),
        };
        over.read_from_save(&v.name, value);
    }
}

/// The arrays of a saved effect no script command reads, kept to be written back whole: none
/// where all four are empty.
fn kept_arrays(e: &SavedEffect) -> Option<Box<paragon_core::game::effects::KeptArrays>> {
    let kept = paragon_core::game::effects::KeptArrays {
        engine_strings: e.engine.strings.clone(),
        engine_quaternions: e.engine.quaternions.clone(),
        bools: e.data.bools.clone(),
        quaternions: e.data.quaternions.clone(),
    };
    (kept != paragon_core::game::effects::KeptArrays::default()).then(|| Box::new(kept))
}

/// An effect as a save holds it, `CGameEffect::ReadFromSave` (0x00A656F0), its GFF4 branch (the block reference's first
/// word not 0, 0x00A65705; the other branch reads a GFF3 struct by label, which no save DAOLib hands over is): id 0x40E5
/// (+0x20), type 0x40E6 (+0x24), duration type 0x40E7 (+0x28), duration 0x40E8 (+0x2C), time index 0x40EA (+0x30),
/// animation 0x40EB (+0x34), priority 0x40EC (+0x38), creator 0x40ED (+0x40, `SetCreator` 0x00A65250 only stores it),
/// ability 0x40EE (+0x44), flags 0x40F3 (+0x3C), the script data 0x4100 (the effect's own `CDataArrays`, 0x00A659A4) and
/// the engine data 0x40F0 (the second at +0x54, 0x00A658E6). The effect is only filled, not applied.
///
/// Left: where the save has 0x40F1 (`HasField` at 0x00A6582B), the exe stores it at +0x78 (0x00A6584C); `SavedEffect`
/// has no such field and none is taken here. +0x78 is the id of the area of effect the effect made:
/// `ApplyAreaOfEffect` (0x007A0230) writes it at 0x007A04A6 right after storing the same id as the script data's object
/// 0 (0x007A049A), and `RemoveAreaOfEffect` (0x007A0520) puts both back to -1 (0x007A0588, 0x007A058F). Paragon keeps
/// no second copy of it: `apply_area_of_effect` (core combat/aoe.rs) reads object 0 where the exe reads +0x78, and
/// object 0 comes back here with the script data.
fn effect_of(e: &SavedEffect, now: f64) -> EffectData {
    let vectors = |v: &[[f32; 3]]| {
        v.iter()
            .copied()
            .map(paragon_core::math::Vec3::from_array)
            .collect::<Vec<_>>()
    };
    EffectData {
        id: e.id,
        kind: e.kind,
        creator: e.creator,
        ability: e.ability,
        duration_type: e.duration_type,
        duration: e.duration,
        flags: e.flags,
        // The engine set's bools are its flag list (`CDataArrays` +0xC, what `GetFlag` 0x00A5A280 reads).
        marks: e.engine.bools.clone(),
        animation: e.animation,
        // 0x40EC into +0x38 (`CGameEffect::ReadFromSave` 0x00A656F0).
        priority: e.priority,
        ints: e.data.ints.clone(),
        floats: e.data.floats.clone(),
        objects: e.data.objects.clone(),
        strings: e.data.strings.clone(),
        vectors: vectors(&e.data.vectors),
        kept: kept_arrays(e),
        engine: paragon_core::game::effects::EngineArguments {
            ints: e.engine.ints.clone(),
            floats: e.engine.floats.clone(),
            objects: e.engine.objects.clone(),
            vectors: vectors(&e.engine.vectors),
        },
        invalid: false,
        top_skipped: false,
        visual_stopped: false,
        // A saved duration is already fitted (+0x2C as the game kept it).
        visual_fitted: true,
        ends: EffectData::loaded_ends(e.duration_type, e.duration, e.time_index, now),
    }
}

fn item_of(i: &SavedItem, now: f64) -> paragon_core::game::items::saved::SavedItem {
    paragon_core::game::items::saved::SavedItem {
        id: i.id,
        resref: i.template.clone(),
        tag: i.tag.clone(),
        stack: i.stack,
        droppable: i.droppable,
        damaged: i.damaged,
        irremovable: i.irremovable,
        indestructible: i.indestructible,
        stealable: i.stealable,
        plot: i.plot,
        material: i.material,
        ability: i.ability,
        value: i.cost,
        // The shim gives the field as 0 where the save lacks it, so a 0 is taken as absent (no presence flag crosses it).
        base_cost: (i.base_cost != 0).then_some(i.base_cost),
        subitems: i.subitems.clone(),
        locals: locals_of(&i.vars),
        props: paragon_core::game::items::ItemProps {
            properties: i.properties.clone(),
            powers: i.powers.clone(),
            property_effects: i.property_effects.clone(),
            crafting_recipe: i.crafting_recipe,
            infinite: i.infinite,
            stacking_group: i.position[1],
        },
        // The item loader's base (0x00758340 -> 0x00698ED0) reads SavegameEffectList back (0x0079F220 -> 0x00A64B10):
        // the effects made with their saved ids and put in the record (0x00A64900), not applied (#318).
        effects: i.effects.iter().map(|e| effect_of(e, now)).collect(),
        property_vfx: i.property_vfx.clone(),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

/// A party member's quick bars as the stats' load puts them (`paragon_core::gui::quickbar::load_quickbars`, 0x0062C3D0). A creature saved
/// without the party's data (no CPS1) has none.
pub(crate) fn restore_quickbars(world: &mut World, id: u32, c: &SavedCreature) {
    if !c.has_quickbar {
        return;
    }
    let slots: Vec<_> = c
        .quickslots
        .iter()
        .map(|q| paragon_core::gui::quickbar::SavedQuickslot {
            ability: q.ability,
            item_tag: q.item_tag.clone(),
            template: q.template.clone(),
            number: q.number,
            bar: q.bar,
        })
        .collect();
    paragon_core::gui::quickbar::load_quickbars(
        world,
        id,
        &slots,
        c.current_quickbar,
        c.quickbar_locked,
        c.auto_level_up,
    );
}

/// A creature's saved state put on its object in the script world: where it is, its states, its
/// variables, abilities, properties, effects and what it wears and carries. No event is raised
/// (the engine's restore of a saved object sends none: the events queued meanwhile are dropped).
/// A pool member's backpack is the party's, restored with the party. The stats' load is `CCCreatureStats::LoadFromStruct`'s call of
/// `CreatureProperties::Load` (CALL 0x0071EDE2), which is handed the flag `+0x7D4 == 1` (`CMP` and `SETZ` at 0x0071EDD0).
///
/// Left of `CCCreature::LoadFromStruct` (0x006BE980), for DAOLib's creature record (`dl_sv_creature`) does not carry them:
/// the ghost and statue bytes (0x4053, 0x4056), CanChangeEquipment (0x404F), ShowAsAllyOnMap (0x4055), the treasure group
/// (0x3F7E), the minimized skill and talent headers (0x4057, 0x4058) and the default sound set (0x4238); the template's
/// stand. The importance (0x3F87, +0xCF8) is kept by the spawn, from the area's saved list. The heartbeat interval (0x405B)
/// is read only outside a saved game's load (the load-mode bytes at 0x006BF4D3 and 0x006BF4DC).
pub fn apply_creature(f: &mut Functions<'_>, id: u32, c: &SavedCreature) {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedCreature {
        plot_giver: _,
        active: _,
        position: _,
        orientation: _,
        event_script: _,
        name: _,
        immortal: _,
        plot: _,
        group: _,
        team: _,
        race: _,
        rank: _,
        time_since_death: _,
        body_bag_id: _,
        stealth: _,
        items_scaled: _,
        interactive: _,
        trackable: _,
        follower_substate: _,
        follower_locked: _,
        follower_follow: _,
        roam_radius: _,
        roam_center: _,
        has_stats: _,
        spells: _,
        talents: _,
        skills: _,
        modal_abilities: _,
        stats: _,
        heroic_stats: _,
        heroic_party_stats: _,
        appearance: _,
        equipment_set: _,
        equipment: _,
        backpack: _,
        plot_items: _,
        effects: _,
        vars: _,
        sound_set: _,
        commands: _,
        current_command: _,
        current_subactions: _,
        tactics: _,
        id: _,               // the caller keys the object
        template: _,         // the caller makes the object from it
        tag: _,              // the caller names the object
        follower_state: _,   // restored by the caller before this, as SetFollowerState's (0x006BEAA1)
        name_strref: _,      // not restored: the name is the template's unless the save has a text
        importance: _,       // the caller's spawn keeps it (the Placed's importance, area_index::CREATURE_IMPORTANCE)
        no_perm_death: _,    // with the states below (0x006BF699)
        can_level_up: _,     // not restored: derived from the points (CanLevelUp 0x006ACBC0)
        controllable,        // through ForScript_SetControllable below (0x006BEEA1)
        non_party,           // through AddNonPartyFollower below
        pool_name,           // the area's pool it joins (SetLocation 0x006B6E0B, CCArea::AddPooledObject)
        pool_available,      // the pool reference's available byte (0x405F)
        money: _,            // the party's purse, restored with the party
        class_ranks,         // each entry through SetClassRank (CALL 0x006BEF48 in 0x006BE980), below
        morph: _,            // the hero's head, embedded by the caller
        portrait: _,         // the hero's portrait camera, read by the portrait screen
        quickslots: _,       // restored with the quick bars (restore_quickbars), once the backpack is back
        has_quickbar: _,     // restored with the quick bars
        current_quickbar: _, // restored with the quick bars
        quickbar_locked: _,  // restored with the quick bars
        auto_level_up: _,    // restored with the quick bars (the party data's, LoadQuickbars 0x0062C3D0)
        module_names: _,     // kept from the file by the capture
        module_overrides: _,
    } = c;
    let queued = f.world.queue_len();
    let now = f.world.now;
    // An area's pooled creature rejoins its area's pool, in the order the area's creatures are restored (the exe's
    // SetLocation 0x006B6E0B adds it as it enters). The party's own pool is another thing.
    // LoadFromStruct 0x006BF5E0..: the name (0x405E) ensures the reference, and the byte (0x405F), where the save has one,
    // sets it (its constructor leaves it available); then SetLocation adds it to its area's pool.
    if !pool_name.is_empty()
        && !paragon_core::game::party::membership::pool(f.world).contains(&id)
        && let Some(area) = f.world.get(id).map(|o| o.area)
    {
        f.world.ensure_pool_ref(id, pool_name);
        if let Some(available) = *pool_available {
            f.world.set_pool_available(id, available);
        }
        f.world.add_pooled_object(area, id);
    }
    // SavegameCreatureClassRankList (16464): each class and rank (16465, 16466) handed to `ForScript_SetClassRank`
    // (0x006B6120) in the list's order, over the template's list (`CCCreature::LoadFromStruct` 0x006BE980, 0x006BEEA6 to 0x006BEF54).
    for &(class, rank) in class_ranks {
        paragon_core::world::creature::set_class_rank(f.world, id, class, rank); // CALL 0x006BEF48
    }
    // The saved non-party byte (0x3F97) goes through AddNonPartyFollower (0x006342E0, called from CCCreature::LoadFromStruct
    // 0x006BE980 at 0x006BEB09), after the follower state: a pool member is refused, as the exe refuses it.
    if *non_party {
        paragon_core::game::party::membership::add_non_party_follower(f.world, id); // CALL 0x006BEB09 in 0x006BE980
    }
    let data = f.data;
    if let Some(o) = f.world.get_mut(id) {
        // Its saved Active, which a follower saved ACTIVE or LOCKED_ACTIVE overrides (0x006BEA6D).
        o.set_loaded_active(paragon_core::game::party::membership::load_from_struct_active(
            c.active,
            c.follower_state,
        ));
        o.position = paragon_core::math::Vec3::from_array(c.position);
        o.load_rotation(paragon_core::math::Quat::from_array(c.orientation));
        for (key, value) in [
            ("group", c.group),
            ("team", c.team),
            ("rank", c.rank),
            ("race", c.race),
            ("plot", c.plot.into()),
            ("plot_giver", c.plot_giver.into()),
            ("interactive", c.interactive.into()),
            ("can_be_tracked", c.trackable.into()),
            ("stealth", c.stealth),
            ("weapon_set", c.equipment_set),
            // SavegameCreatureNoPermDeath (0x4060, +0xBD8, the store at 0x006BF699), which the decay reads.
            ("no_perm_death", c.no_perm_death.into()),
        ] {
            o.state.insert(key, value);
        }
        // The follower's locked flag, sub-state and follow flag (SavegameFollowerLocked, -SubState, -Follow), put back after
        // `restore_follower_state` has cleared them (its renewed entry): scripts read them (commands 146 and 400).
        // They go through `ForScript_SetFollowerSubState`, `ForScript_SetFollowerLocked` and `ForScript_SetFollowPartyLeader`
        // (CALL 0x00632880 at 0x006BEC1B, CALL 0x00632950 at 0x006BEC55, CALL 0x00632A20 at 0x006BEC89), after this borrow.
        // The corpse's bag (+0x790) and clock (+0xC88, TimeSinceDeath), which the decay tick goes on adding to.
        if let Some(bag) = c.body_bag_id {
            o.state.insert("body_bag", bag as i32);
        }
        o.creature.decay.dead_ms = f64::from(c.time_since_death.max(0));
        // ItemsScaled (+0xCC4), as the creature's load 0x006BEDE5 restores it (DAOLib dev/ITEMS.md).
        o.creature.items_scaled = c.items_scaled;
        // `CAppearance::SetGender` (0x0074A890 calls it at 0x0074A99A): 1 to 3 are kept, any other gender is 1.
        if let Some(gender) = c.appearance.gender {
            o.state
                .insert("gender", paragon_core::world::creature::appearance::set_gender(gender)); // CALL 0x0074A99A
        }
        if let Some(kind) = c.appearance.kind {
            o.appearance = kind;
            // 0x0074A8FC: with the type read, the original type is the Appearance column (0x052BEA01) of the races table (table 5)
            // at the appearance's +0x54, else 0 means the type itself (`SetOriginalType`, CALL 0x0074A8F7..0x0074A931). A saved original
            // type (below) replaces it.
            // INFERRED: the row (+0x54) is the constructor's 0 (0x0074A440)
            let from_race = data
                .and_then(|d| d.m2da_int(RACES_TABLE, "Appearance", APPEARANCE_RACE_INDEX, ""))
                .filter(|&t| t != 0);
            o.creature.original_appearance = Some(from_race.unwrap_or(kind));
        }
        // SavegameAppearanceOriginalType (16327), the appearance's +0x5A (the writer 0x00748E90, DAOLib
        // dev/SAVE_WRITER.md section H; read back by 0x0074A890 with the type): what SetAppearanceType(-1) goes back
        // to, so a creature saved shapechanged turns back into itself when the shape's effect is removed after a load. A saved 0
        // is not stored (`JZ` at 0x0074A965).
        if let Some(original) = c.appearance.original.filter(|&t| t != 0) {
            o.creature.original_appearance = Some(original);
        }
        if let Some(name) = &c.name {
            o.strings.insert("name", name.clone());
        }
        set_vars(&mut o.locals, &c.vars);
        // `CAppearance::SetGore` (0x00747C40) keeps the gore between 0 and 1, and not a number is 1: the FCOM against 1.0 is
        // unordered, so the JP at 0x00747C4D is taken.
        o.set_gore(c.appearance.gore); // CALL 0x0074A9D1
        // `CAppearance::LoadFromStruct` (0x0074A890): the decapitated byte (0x3FC5).
        o.creature.decapitated = c.appearance.decapitated;
        // `CAppearance::LoadFromStruct` (0x0074A890): a head-morph name the save holds (0x3FC8) is the appearance's, through
        // `SetMorphName` (0x0074AAF6); an empty one leaves the name it has (the length test at 0x0074AAC8).
        if !c.appearance.morph_name.is_empty() {
            o.creature.morph_name =
                paragon_core::animation::character::set_morph_name(&c.appearance.morph_name).to_owned();
        }
        o.roam_radius = c.roam_radius;
        if c.roam_radius > 0.0 {
            o.roam = Some(paragon_core::game::commands::Location {
                area: 0,
                position: paragon_core::math::Vec3::from_array(c.roam_center),
                facing: 0.0,
                orientation: None,
            });
        }
        if !c.event_script.is_empty() {
            o.script = c.event_script.clone();
        }
        o.effects = c.effects.iter().map(|e| effect_of(e, now)).collect();
    }
    // SavegameFollowerSubState (0x3F98) through `ForScript_SetFollowerSubState`: kept only where the creature's restored state
    // gave it a follower-map entry.
    paragon_core::game::party::follower_info::for_script_set_follower_sub_state(f.world, id, c.follower_substate); // CALL 0x00632880 at 0x006BEC1B
    // SavegameFollowerLocked (0x3F99), its byte made a bool (`SETNZ` at 0x006BEC47), through `ForScript_SetFollowerLocked`.
    paragon_core::game::party::follower_info::for_script_set_follower_locked(f.world, id, c.follower_locked); // CALL 0x00632950 at 0x006BEC55
    // SavegameFollowerFollow, its byte made a bool (`SETNZ` at 0x006BEC7B), through `ForScript_SetFollowPartyLeader`.
    paragon_core::game::party::follower_info::for_script_set_follow_party_leader(f.world, id, c.follower_follow); // CALL 0x00632A20 at 0x006BEC89
    // SavegameCreatureControllable (0x404A) through `ForScript_SetControllable` (0x006A5F40), read whether the save has the
    // field or not: one saved uncontrollable is deselected as a script's call leaves it.
    paragon_core::game::party::selection::for_script_set_controllable(f.world, id, *controllable); // CALL 0x006BEEA1
    // The stats' abilities and modes (`CCCreatureStats::LoadFromStruct` 0x0071EDC0): the save's load fills the list
    // IsModalAbilityActive reads (SavegameCreatureModalAbilityList, through 0x0071DA90(id, 1, 1), quiet: the caller's call
    // at 0x0071DC47 still queues the mode's blend tree, its value 0; DAOLib dev/ABILITIES.md): the upkeep effects restored
    // with the creature do not run their apply script again, so without it a follower's mode is switched on a second time.
    paragon_core::game::combat::abilities::load_from_struct(
        f,
        id,
        &c.talents,
        &c.spells,
        &c.skills,
        &c.modal_abilities,
    );
    paragon_core::world::creature::restore_immortal(f.world, id, c.immortal.into());
    // SavegamePlayerSoundSet (16951) through SetSoundSet without the default (the save load 0x006BE980, 0x006BF06C to
    // 0x006BF0A9), where the record has one. SavegameDefaultSoundSet (16952, +0x988) is not carried by the save's
    // record: the default stays the template's.
    if !c.sound_set.is_empty() {
        paragon_core::world::creature::set_sound_set(f.world, id, &c.sound_set, false);
    }
    // The three property lists through `CreatureProperties::Load` (0x00795E30, core's `world::properties::load`): the own (0x3FDE),
    // the heroic (0x3FDF) and the party-wide (0x3FE0), which it reads for the hero only, after its follower state has
    // built the set (DAOLib dev/PROPERTIES.md, dev/SAVES.md). A creature whose save has no stats keeps its template's own
    // ones (core's `stats` none: the template's Combatant flag).
    let elements = |stats: &[daolib_sys::save::Stat]| -> Vec<paragon_core::world::properties::SavedProperty> {
        stats
            .iter()
            .map(|s| paragon_core::world::properties::SavedProperty {
                index: s.property,
                base: s.base,
                modifier: s.modifier,
                current: s.current,
                regen: s.regen,
                combat_regen: s.combat_regen,
            })
            .collect()
    };
    let own = if c.has_stats { elements(&c.stats) } else { Vec::new() };
    paragon_core::world::properties::load(
        f.world,
        id,
        &own,
        &elements(&c.heroic_stats),
        &elements(&c.heroic_party_stats),
    ); // CALL 0x0071EDE2
    // The saved modifiers hold the unconditional passives and not the conditional ones; the equipment's on-equips
    // below put those on for the hands (`restore_passives`, #303).
    if c.has_stats {
        paragon_core::world::properties::restore_passives(f, id);
        // The level-up flag (+0xB84) from the points the stats brought, as the restore's UpdateCanLevelUp does (0x006BE980).
        paragon_core::world::properties::update_can_level_up(f.world, id);
    }
    if c.effects
        .iter()
        .any(|e| e.duration_type == paragon_core::game::effects::DURATION_DEATH)
    {
        paragon_core::world::properties::restore_dead(f.world, id);
    }
    for item in &c.equipment {
        // `SlotItemLocation::PositionToLocation` (0x00797420): the Position's x and y truncated to the slot and the weapon set.
        let (slot, set) = paragon_core::game::items::saved::position_to_location(
            Vec2::new(item.position[0], item.position[1]).core(),
        ); // 0x00797420
        let holding = Holding::Slot { slot, set };
        let saved = item_of(item, f.world.now);
        paragon_core::game::items::saved::restore_item(f, id, &saved, holding);
    }
    // Made ammunition is never saved: the equipment's adds make it again.
    paragon_core::game::items::make_ammo(f, id);
    // `CAppearance::LoadFromStruct` (0x0074A890, reached at 0x006BF007 after the equipment's load at 0x006BEF69): the saved
    // heraldry list (0x3FC6) over what the equips wrote.
    if let Some(o) = f.world.get_mut(id) {
        let heraldry: Vec<u8> = c.appearance.heraldry.iter().map(|&h| h as u8).collect(); // GetListElementByte: one byte
        o.creature.slot_looks.load_from_struct(&heraldry);
    }
    if !paragon_core::game::party::membership::pool(f.world).contains(&id) && id != f.world.hero() {
        for item in c.backpack.iter().chain(&c.plot_items) {
            let saved = item_of(item, f.world.now);
            paragon_core::game::items::saved::restore_item(f, id, &saved, Holding::Pack);
        }
    }
    // Its commands and, for a party member, its tactics (the creature's restore, 0x006BE980, after its stats).
    crate::save::savecommand::restore_commands(
        f.world,
        id,
        c.current_command.as_ref(),
        &c.commands,
        c.current_subactions.as_deref(),
    );
    if let Some(t) = &c.tactics {
        crate::save::savecommand::restore_tactics(f.world, id, t);
    }
    // `RestoreState` (0x006A8AC0, from `CCArea::RestoreStateOnObjects`): the player's character's items droppable, and
    // the creature's IsHostile cached (`OnGroupChanged` 0x006B8250).
    paragon_core::world::creature::restore_state::restore_state(f.world, id);
    f.world.truncate_queue(queued);
}

/// A placeable's saved state: its state (open, closed, ...), whether it can be used, its health,
/// what it holds, its variables and effects.
pub fn apply_placeable(f: &mut Functions<'_>, id: u32, p: &SavedPlaceable) {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedPlaceable {
        plot_giver: _,
        active: _,
        position: _,
        orientation: _,
        state: _,
        useable: _,
        immortal: _,
        plot: _,
        health: _,
        max_health: _,
        event_script: _,
        items: _,
        treasure_group: _,
        rank: _,
        team: _,
        pick_lock: _,
        trap_detected: _,
        detect_check: _,
        disarm_check: _,
        body_bag: _,
        lootable_object: _,
        lootable_appearance: _,
        interaction_radius: _, // read with the object's fields as the area's placeables are made (`Placed::fields`)
        effects: _,
        vars: _,
        commands: _,
        current_command: _,
        current_subactions: _,
        id: _,          // the caller keys the object
        template: _,    // the caller makes the object from it
        tag: _,         // the caller names the object
        max_items,      // MaxItems (16226), read before the list (0x007CA990); None where the record has none
        name_strref: _, // not restored: the name is the template's
    } = p;
    let queued = f.world.queue_len();
    // `ListItemLocation::LoadItemList` (0x007CA990) reads MaxItems with the current limit as its default and sets whatever it
    // reads, 0 and below (unlimited) included: no test before the setter (slot 0x54, at 0x007CA9C6).
    if let Some(slots) = *max_items {
        f.world.set_max_slots(id, slots); // CALL 0x007CA9C6
    }
    let now = f.world.now;
    if let Some(o) = f.world.get_mut(id) {
        o.set_loaded_active(p.active);
        o.position = paragon_core::math::Vec3::from_array(p.position);
        o.load_rotation(paragon_core::math::Quat::from_array(p.orientation));
        o.state
            .insert(paragon_core::world::objects::PLACEABLE_STATE, p.state.max(0));
        o.state.insert("plot", p.plot.into());
        o.state.insert("plot_giver", p.plot_giver.into());
        o.state.insert("team", p.team);
        o.state.insert("interactive", p.useable.into());
        // A trap found (+0x5EC, 16259): the glow and the trap's getters follow it.
        o.state.insert("trap_detected", p.trap_detected.into());
        // Its health (+0x66C, as SetPlaceableHealth and damage leave it; the save's CurrentHealth): a gate bashed down
        // stays down after a load, not its template's again (#296).
        o.state.insert("health", p.health as i32);
        // The rest `CCPlaceable::LoadFromStruct` (0x0074FE30) reads: MaxHealth (+0x670), Rank (+0x6BC), TreasureCategory (+0x6C0)
        // and PickLock (+0x5E0), a lock changed since the template's staying so. The trap's detection and disarm difficulties
        // (+0x644, +0x648; 16260, 16261) too, where the record has them: else the template's stay.
        if let Some(d) = p.detect_check {
            o.state.insert("trap_detection_difficulty", d);
        }
        if let Some(d) = p.disarm_check {
            o.state.insert("trap_disarm_difficulty", d);
        }
        o.state.insert("max_health", p.max_health as i32);
        o.state.insert("rank", p.rank);
        o.state.insert("treasure_category", p.treasure_group);
        o.state.insert("pick_lock_level", p.pick_lock);
        // A body bag's corpse (+0x664, LootableObjectId): the link a take and the decay step follow.
        // (+0x664 is read whatever the flag, as it is saved whatever the flag: 0x0074D600.)
        if let Some(creature) = p.lootable_object {
            o.state.insert("body_bag_of", creature as i32);
        }
        // Its corpse's appearance (+0x668, LootableCreatureAppearanceType): what names the model a decayed bag is drawn
        // and met by (`level::corpse_model_of`), kept by the save as the engine's is.
        if let Some(appearance) = p.lootable_appearance.filter(|&a| a != 0) {
            o.state
                .insert(paragon_core::world::doors::BODY_BAG_APPEARANCE, appearance.into());
        }
        set_vars(&mut o.locals, &p.vars);
        if !p.event_script.is_empty() {
            o.script = p.event_script.clone();
        }
        o.effects = p.effects.iter().map(|e| effect_of(e, now)).collect();
    }
    // The body-bag flag (0x40D9) goes through `SetIsBodyBag` (CALL 0x0074BD70 at 0x0074FF15) whatever it is: a bag is
    // hidden and anything else shown, at once, and the flag (+0x600) kept as saved.
    paragon_core::world::objects::placeables::set_is_body_bag(f.world, id, p.body_bag.into());
    paragon_core::world::creature::restore_immortal(f.world, id, p.immortal.into());
    for item in &p.items {
        let saved = item_of(item, f.world.now);
        paragon_core::game::items::saved::restore_item(f, id, &saved, Holding::Pack);
    }
    crate::save::savecommand::restore_commands(
        f.world,
        id,
        p.current_command.as_ref(),
        &p.commands,
        p.current_subactions.as_deref(),
    );
    f.world.truncate_queue(queued);
}

/// A store's saved state over its template's (the store's load, 0x007EC0B0, after the template's): the record handed to
/// core's `store_load_from_struct`, which has the rule; the events the load raises are dropped (the global flags' 2).
pub fn apply_store(f: &mut Functions<'_>, id: u32, s: &SavedStore) {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedStore {
        event_script,
        markup,
        markdown,
        gold,
        max_buy_price,
        will_not_buy,
        will_only_buy,
        items,
        id: _,       // the caller keys the object
        template: _, // the caller makes the object from it
        tag: _,      // the caller names the object
        position: _, // the store object is placed by its area
        max_items,
    } = s;
    let queued = f.world.queue_len();
    let items: Vec<_> = items.iter().map(|i| item_of(i, f.world.now)).collect();
    let saved = paragon_core::game::store::SavedStoreState {
        event_script,
        markdown: *markdown,
        markup: *markup,
        gold: *gold,
        max_buy_price: *max_buy_price,
        will_not_buy,
        will_only_buy,
        max_items: *max_items,
        items: &items,
    };
    // `Store::LoadFromStruct` (0x007EB7F0), the save's branch: the store made from its template with the global flags' 2 (no
    // ADDED events), then its fields read (0x007EB7F0 → slot 0x88, 0x007EC0B0).
    paragon_core::game::store::store_load_from_struct(f, id, &saved);
    f.world.truncate_queue(queued);
}

/// A saved creature or placeable restored onto an object just made for it.
pub fn apply_saved(f: &mut Functions<'_>, id: u32, saved: &SavedObject) {
    match saved {
        SavedObject::Creature(c) => apply_creature(f, id, c),
        SavedObject::Placeable(p) => apply_placeable(f, id, p),
        SavedObject::Trigger(t) => {
            if let Some(o) = f.world.get_mut(id) {
                o.active = t.active;
                set_vars(&mut o.locals, &t.vars);
                // Its event script, where the save kept one: the common read `CCObject::LoadFromStruct` 0x00698ED0 reads
                // 16221 (0x3f5d) and sets it over the template's only past 0x00699177 `CMP dword ptr [ESP + 0x48],0x0; JZ
                // 0x006991b0` (an empty one is left) and 0x0069919B `JZ 0x006991b0` (one equal to the script it has, +0x26C, is left).
                if !t.event_script.is_empty() {
                    o.script = t.event_script.clone();
                }
            }
            crate::save::savecommand::restore_commands(
                f.world,
                id,
                t.current_command.as_ref(),
                &t.commands,
                t.current_subactions.as_deref(),
            );
        }
        SavedObject::Waypoint(w) => {
            if let Some(o) = f.world.get_mut(id) {
                o.active = w.active;
                crate::ui::fog::set_map_note(o, w.map_note);
            }
        }
        SavedObject::Store(s) => apply_store(f, id, s),
    }
}

/// The cheat flag the save carries (the version struct's SavegameCheatUsed 16007 = 0x3E87, which `SetCheatUsedFlag`
/// 0x00643570 sets on the game's save and nothing clears): the game goes on having used a cheat, and saves it so.
fn restore_cheat(world: &mut World, save: &Save) {
    world.interface.cheat_used = save.cheat_used;
}

/// The player's map settings from the save's PlayerChar (`CCPlayer::LoadFromSavegame` 0x0069DBB0): with its MapZoom
/// (16295, `HasField` at 0x0069DC4C, 0x0069DC53 not taken) the zoom is set (0x0069DC81) and the legend from 16296 read
/// as a byte, any but 0 true (`setnz` at 0x0069DCAB, set at 0x0069DCB1). PLYR's template (54) holds both, so a save of
/// the original always has them; one of Paragon's own from before carries a new party's, which the load's own
/// `CreateParty` (0x0069D200) left.
fn restore_map_settings(world: &mut World, save: &Save) {
    world.map_zoom = save.map_zoom;
    world.legend_visible = save.map_legend;
}

/// The corpse decay's total time as the save kept it (SavegameCreatureTimeBeforeDecay, ms; what script command 702 set);
/// a save with none leaves the world's default.
fn restore_decay(world: &mut World, save: &Save) {
    if let Some(ms) = save.campaign.creature_time_before_decay {
        world.decay.total_ms = f64::from(ms);
    }
}

/// The script world of a loaded game: the new game's world (the module's script and variables, the
/// area lists) with the hero and the party under the save's ids and as it left them, the plots,
/// the module's variables and the groups' hostilities set from the save.
///
/// `now` is the host's clock (the scripts' `World::now`, the app's elapsed seconds), set before anything
/// is restored: what the save keeps as time left (effects, the queue's events) comes due from it, not
/// from 0, which a load into a running game would put in the past. `talks` reads the journal's texts.
pub fn world_from_save(
    game: &std::path::Path,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::Talks,
    save: &Save,
    now: f64,
) -> World {
    let _phase = daolib_sys::profile::phase("world_from_save");
    // A load constructs the module as a new game does (`CCModule::CCModule` 0x00604410, the load request's module name into
    // +0x230 at 0x006046DA), so the campaign world below carries the same name.
    let mut world = crate::scripting::world_of_campaign(game, install);
    world.now = now;
    world.restore_module_id(save.campaign.id); // CALL 0x006C7AB6 (UpdateGameLoad constructs the module)
    // The world timer and the time played go on from the save's (WorldTimer::Load, 0x00A36010, at the load's step 5).
    world.set_clocks(save.world_timer.0, save.world_timer.1, f64::from(save.seconds_played));
    crate::creature::character::embed_morph(save.hero.morph.clone());
    let (hero, party) = (world.hero(), world.party());
    world.rekey(hero, save.hero.id);
    world.rekey(party, save.party.id);
    // Each pool the save holds is put back into the pool its number picks (`WorldDatabase::ReadFromSave` 0x004D5D00, the
    // pool 0, 1 or 2 chosen at 0x004D5D88, 0x004D5D91 and 0x004D5DA0). A save without the list (a Paragon save from before
    // it was kept) has only pool 0's last id.
    if save.id_pools.is_empty() {
        world.number_from(save.last_object_id + 1); // IdPool::Load, CALL 0x004D5DA8
    }
    for &(group, last_id) in &save.id_pools {
        world.load_id_pool(group, last_id); // ReadFromSave, CALL 0x006C7971 in the load
    }
    // The effect counter (SavegameEffectStartingID 16626, load step 5), so new effects number on from the restored ones.
    paragon_core::game::effects::restore_effect_counter(&mut world, save.next_effect_id);
    restore_cheat(&mut world, save);
    restore_map_settings(&mut world, save);
    // The module's variables.
    let module = world.module();
    if let Some(m) = world.get_mut(module) {
        set_vars(&mut m.locals, &save.campaign.vars);
    }
    // The plots, and the conversation lines seen once.
    restore_plots(&mut world, &save.party);
    world.lines_spoken.extend(save.party.seen_lines.iter().copied());
    // The journal, and the plot actions' states and counts.
    let entry = |q: &daolib_sys::save::SavedQuest| paragon_core::world::plots::journal::JournalEntry {
        resref: q.resref.clone(),
        parent: q.parent.clone(),
        group: q.group.clone(),
        completed: q.completed,
        title: q.title,
        text: q.text,
        updated: q.updated.unwrap_or(false),
        area: q.area.clone().unwrap_or_default(),
        offer_id: q.offer_id.clone().unwrap_or_default(),
    };
    // A save's journal does not say what the player has read: what was active is offered as new (as the game showed a save of
    // the original), what was finished is not.
    // A save that does keep the flag (the original's, and Paragon's since) restores it.
    let fresh = |q: &daolib_sys::save::SavedQuest| paragon_core::world::plots::journal::JournalEntry {
        updated: q.updated.unwrap_or(true),
        ..entry(q)
    };
    // The engine files a quest only on a flag whose journal text is a string, not empty (paragon-core's
    // `journal_flag`, LocString::HasText's gate, 0x004D1ED0, in the plot-flag set 0x0075F7E0), so a plot none of whose
    // flags has one is never in its journal. Paragon's own saves from before #317 kept such plots
    // (`gen00pt_generic_actions`, the `*_talked_to` ones, the promotional items' states), on which the journal's movie
    // made a group for each and froze: they are left out. An original save has none. The test is the plot's flags, not
    // the entry's saved text, which those saves also let an empty one replace; a plot the install does not have (an
    // add-in's not read) is kept, as an add-in's items are.
    let texted = |t: u32| t != u32::MAX && talks.string(t).is_some_and(|s| !s.is_empty());
    let filed = |q: &&daolib_sys::save::SavedQuest| {
        crate::scripting::plots::plot(install, &q.resref).is_none_or(|p| p.flags.iter().any(|f| texted(f.journal)))
    };
    // The plot manager's groups, made with the world (`world_of_campaign`, scripting/plots.rs `fill_journal`): the groups its
    // load adds, in the order it adds them, each with its name.
    let plot_manager_groups = std::mem::take(&mut world.journal.groups);
    world.journal = paragon_core::world::plots::journal::Journal {
        // The plot manager's codex, made with the world.
        codex: std::mem::take(&mut world.journal.codex),
        ..Default::default()
    };
    // The GROU list (0x408D) first: each group added with no name (`AddPlotGroup` 0x006F1DF0) and given its Priority,
    // open-in-current and open-in-completed values, `g_plotGroupLastId` raised as it goes (`Journal::ReadFromSave` 0x006F73B0 on; the
    // new journal above starts it unset, as the load's reset at 0x006F7326 does; `CCModule::ReadFromSave` calls it at 0x005FFAD4).
    for g in &save.campaign.journal_groups {
        world
            .journal
            .read_plot_group_from_save(&g.resref, g.priority, g.open_in_current, g.open_in_completed); // 0x005FFAD4
    }
    // The three lists replayed through the journal's own rules, then the marked quest (`Journal::ReadFromSave` 0x006F7290: the
    // active list through UpdateEntry, the completed one through UpdateEntry and CompletePlot, the third through AddEntry, and
    // SetActivePlot of the saved resref last, CALL 0x006F81F5; the lists' own fills at 0x006F77BA).
    {
        let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
        let mut f = Functions::new(&mut world);
        f.data = Some(&data);
        paragon_core::world::plots::read_from_save(
            &mut f,
            save.campaign.journal_active.iter().filter(filed).map(fresh).collect(),
            save.campaign
                .journal_completed
                .iter()
                .filter(filed)
                .map(entry)
                .collect(),
            save.campaign.journal_bare.iter().map(entry).collect(),
            save.campaign.journal_story_text.unwrap_or(u32::MAX),
            &save.campaign.journal_marked,
        );
    }
    // Then the plot manager's load (`CCParty::Load` at 0x006C817E, a later step of `GameModeLoading::UpdateGameLoad` 0x006C76F0
    // than `CCModule::Load` at 0x006C7B83, whose journal read is all of the above; `PlotManager::LoadPlotResources` 0x0075DB80):
    // its groups added again in its order, a saved one named and its saved values kept, the others new after the saved ones.
    for g in &plot_manager_groups {
        world.journal.add_plot_group(&g.resref, g.name);
    }
    // The plot manager's unread codex list (PLMR 0x4089): the codex plots' stored flags replayed, the entries it names Updated.
    crate::scripting::plots::load_codex(&mut world, install, &save.party.unread_codex);
    let routes: Vec<_> = save
        .campaign
        .world_map_maps
        .iter()
        .map(|m| (m.tag.clone(), m.player.clone(), m.before.clone(), m.after.clone()))
        .collect();
    world.restore_world_map_routes(&routes);
    world.restore_world_map(
        &save.campaign.world_map,
        &save.campaign.world_map_secondary,
        save.campaign.world_map_gui,
        &save.campaign.world_map_pins,
        save.campaign.world_map_activated.as_deref(),
        &paragon_core::gui::worldmap::SavedPinDetails {
            flashing: save.campaign.world_map_flashing.clone(),
            names: save.campaign.world_map_pin_names.clone(),
            last_states: save.campaign.world_map_pin_last_states.clone(),
            last_pin_clicked: save.campaign.world_map_last_pin,
        },
    );
    // The destinations (field 0x4081, one `AddPlotDestination` per tag and GUID, 0x006F7F2D) as saved: a save holds the map as
    // `AddPlotDestination` built it (sorted by tag, each tag's GUIDs in the order pushed), so replaying it gives the same list.
    world.interface.plot_destinations = save.campaign.plot_destinations.clone();
    // The conversation records (0x4084) replayed from the oldest, the empty ones skipped (0x006F803D; the records restored at
    // 0x006F8045 on), within `Journal::ReadFromSave`, which `CCModule::ReadFromSave` calls at 0x005FFAD4.
    world
        .journal
        .read_conversations_from_save(&save.campaign.journal_conversations); // 0x005FFAD4
    restore_decay(&mut world, save);
    // A Paragon save from before the bar (no set saved) kept that build's default, false, not a script's choice: it
    // takes ArmyControl's constructor default instead (enabled, 0x006FD5C2).
    let set = save.campaign.plot_actions_set;
    // The plot actions' load (`ArmyControl::ReadFromSave` 0x006FDCF0) over the action list the control was made with
    // (`LoadArmyInfosFromGda` 0x006FDA30), so a saved action the list lacks is passed by and SetPlotActionSet builds the
    // shown list at once. DAOLib's record carries Updated as a byte with no word of its presence: it is read as present.
    let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
    world.plot_actions.load_army_infos_from_gda(&data);
    world.plot_actions.army_control_read_from_save(
        &save.campaign.plot_actions,
        set.is_none() || save.campaign.plot_actions_enabled,
        set.unwrap_or(0),
    ); // CALL 0x005FF8B0 -> 0x006FDCF0
    // Which groups are hostile to which (`GroupHostility::Load` 0x0064C310).
    world.restore_hostility(&save.campaign.groups);
    let hero = world.hero();
    let party = world.party();
    // With the scripts: a restored creature's equipment delivers EQUIP at once to its script (0x00797D10 -> 0x006C16E0), and
    // player_core's handler puts a worn item set's bonus on it (#422).
    let mut cache = crate::scripting::ScriptCache::default();
    crate::scripting::with_world_functions(&mut world, install, &mut cache, Some(talks), |f| {
        let h = &save.hero;
        restore_hero(f, hero, h);
        // The pool: each member where it was, in the party or out of it.
        let mut barred = vec![(hero, h)];
        for m in &save.party.pool {
            let id = f.world.add_as(
                Some(m.id),
                ObjectType::Creature,
                &paragon_core::world::area::names(&m.template, &m.tag).1,
                &m.template,
                paragon_core::scripting::value::OBJECT_INVALID,
                paragon_core::math::Vec3::from_array(m.position),
            );
            let template = crate::world::area::template_script(install, &format!("{}.utc", m.template));
            // The template load's sound set (0x006C06F0), the save's laid over it by `apply_creature`.
            if let Some(template) = &template {
                paragon_core::world::creature::load_sound_set(f.world, id, &template.sound_set);
            }
            if let Some(template) = template
                && let Some(o) = f.world.get_mut(id)
            {
                // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9),
                // the save's laid over it by `apply_creature`.
                o.creature.morph_name =
                    paragon_core::animation::character::set_morph_name(&template.head_morph).to_owned();
                o.script = template.script;
                o.locals = template.locals;
                o.state.extend(template.state);
                paragon_core::world::area::load_template_dialog(o, &template.dialog);
            }
            // Joining the pool first, so that its items go where a pool member's go.
            // The state as saved (SavegamePartyMembers); a record without one is the camp's, AVAILABLE.
            let state = if m.follower_state == 0 { 2 } else { m.follower_state };
            paragon_core::game::party::membership::restore_follower_state(f.world, id, state);
            apply_creature(f, id, m);
            barred.push((id, m));
            if let Some(o) = f.world.get_mut(id) {
                o.state.insert("humanoid", 1);
            }
        }
        restore_inventory(f, party, &save.party);
        // The quick bars, once the backpack their items are used from is back.
        for (id, c) in barred {
            restore_quickbars(f.world, id, c);
        }
        // The approvals (PRTY's APRV list), after the pool is placed: the follower's state in the world is the one copy.
        let approvals: Vec<(i32, i32, Option<u32>)> = save
            .party
            .approval
            .iter()
            .map(|&(id, level)| {
                let desc = save.party.approval_desc.iter().find(|d| d.0 == id).map(|d| d.1);
                (id, level, desc)
            })
            .collect();
        paragon_core::game::party::approval::restore_approval(f.world, &approvals);
        restore_party_settings(f.world, &save.party);
        // The selection is the raw id (`controlledIdAcrossLoad`, +0x208, -1 where the save has none: 0x00637EDD), and
        // `restore_selected` leaves what the joins selected for -1 (0x00638560). A leader the world lacks is no change:
        // `ForScript_SetPartyLeader` (called at 0x00637EDD) does nothing for a missing creature, and the field's default is
        // the current leader (0x00637ED3).
        let selected = if save.party.selected == 0 {
            paragon_core::scripting::value::OBJECT_INVALID
        } else {
            save.party.selected
        };
        let leader = if f.world.get(save.party.leader).is_some() {
            save.party.leader
        } else {
            f.world.party_state.leader
        };
        paragon_core::game::party::selection::restore_selected(f.world, selected, leader);
        // The party's names (`CCParty::Load` sets the hero through `SetHero` 0x00630240): the hero's first name, the dog's by
        // its background.
        paragon_core::game::party::names::set_hero(f.world, f.data, hero);
        // The party's tracking is not saved (party +0x414/+0x428/+0x42C): a load recomputes it through the restore's own
        // path. Each creature's restore (0x006BE980) calls SetFollowerState at 0x006BEAA1, and states 1 and 7 reach
        // 0x00637560, whose call at 0x006377AD recomputes; each ability is then re-added by AddAbility (0x0071EAC0),
        // whose call at 0x0071EB7F recomputes (DAOLib dev/COMBAT.md, "When 0x00631F30 runs", COMBAT.md:114 on, f437faf). Paragon restores members
        // and abilities directly, so the one refresh comes here, after both.
        f.refresh_survival();
        restore_events(f.world, save);
        // Before the window's log is up (a load at start): said on the console.
        for line in f.log.drain(..) {
            eprintln!("load: {line}");
        }
    });
    world
}

/// The hero's saved creature laid over the hero: its follower state, its record, its event script.
fn restore_hero(f: &mut Functions<'_>, hero: u32, h: &SavedCreature) {
    // The hero's follower state as saved (SavegamePartyMembers 16203, as any creature's: each creature's restore
    // calls SetFollowerState at 0x006BEAA1): UNAVAILABLE keeps it out of the active party, as Fort Drakon's rescue
    // and the Fade leave it (#240). A save without one leaves it ACTIVE.
    if h.follower_state != 0 {
        paragon_core::game::party::membership::restore_follower_state(f.world, hero, h.follower_state);
    }
    // Its active flag as saved, as any object's (`apply_creature`; the common object read 0x00698ED0, CCObject slot
    // 34, reads `SavegameObjectActive` 16201 for every kind, the hero's CRP1 too: DAOLib dev/SAVES.md): a hero the
    // area put out of play, the city gates' reserve standing in for it (#297), stays out after a load, unless it was saved
    // ACTIVE or LOCKED_ACTIVE, which the creature's read puts back in play (`load_from_struct_active`, 0x006BEA6D).
    apply_creature(f, hero, h);
    if let Some(o) = f.world.get_mut(hero) {
        o.script = if h.event_script.is_empty() {
            o.script.clone()
        } else {
            h.event_script.clone()
        };
        o.state.insert("humanoid", 1);
    }
}

/// The plot manager's stored flags (16400, `PlotManager::Load` 0x0075E300), by each plot's GUID.
fn restore_plots(world: &mut World, party: &daolib_sys::save::SavedParty) {
    for plot in &party.plots {
        world.restore_plot(&plot.guid, plot.words);
    }
}

/// The party's inventory (`Inventory::Load` 0x00740790, the inventory's slot 0x70), handed to core's `inventory_load`: the
/// backpack, the plot items, the purse and the recipes.
fn restore_inventory(f: &mut Functions<'_>, party: u32, saved: &daolib_sys::save::SavedParty) {
    let now = f.world.now;
    let backpack: Vec<_> = saved.backpack.iter().map(|i| item_of(i, now)).collect();
    let plot_items: Vec<_> = saved.plot_items.iter().map(|i| item_of(i, now)).collect();
    // DAOLib's record does not say whether the recipe list was there; each caller loads into a new party, whose list is
    // empty (`World::create_party`), so a list read as present leaves what an absent one would.
    paragon_core::game::items::saved::inventory_load(
        f,
        party,
        &paragon_core::game::items::saved::SavedInventory {
            money: saved.money,
            max_items: saved.max_items,
            recipes: Some(&saved.recipes),
            backpack: &backpack,
            plot_items: &plot_items,
        },
    );
}

/// A saved hero put in creation's place (`CCPlayer::CreateHeroFromChargen` 0x0069DF10, core's
/// `create_hero_from_chargen`): its template (the record's resref, `CreateHero` 0x0069D910) and its record laid over a new
/// hero, and for the whole import the save's party (`CCParty::LoadFromSave` 0x0062F320: the plot manager, its unread codex
/// list with it, and the inventory). Answers whether the hero was put in place.
#[cfg(feature = "gui")]
pub fn import_hero(
    world: &mut World,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::Talks,
    save: &Save,
    appearance_only: bool,
) -> bool {
    // A save the shim opened has the hero's record (`dl_save_open` refuses one without SavegamePlayerCharChar); its party
    // list (16003, `GetPartyListStruct` 0x00642F60) it may lack.
    let saved = paragon_core::game_modes::chargen::SavedHero {
        has_hero: true,
        has_party: save.has_party,
    };
    let mut cache = crate::scripting::ScriptCache::default();
    let load_hero = |w: &mut World, hero: u32| {
        // The record's template (`CreateHero` 0x0069D910 with the record), empty included.
        let template = paragon_core::game::party::player::hero_template(Some(&save.hero.template));
        if !crate::scripting::hero_template_script(w, install, hero, &template) {
            return false;
        }
        crate::scripting::with_world_functions(w, install, &mut cache, Some(talks), |f| {
            restore_hero(f, hero, &save.hero)
        });
        true
    };
    let mut cache = crate::scripting::ScriptCache::default();
    let load_party = |w: &mut World| {
        restore_plots(w, &save.party);
        crate::scripting::plots::load_codex(w, install, &save.party.unread_codex);
        let party = w.party();
        crate::scripting::with_world_functions(w, install, &mut cache, Some(talks), |f| {
            restore_inventory(f, party, &save.party);
        });
    };
    paragon_core::game_modes::chargen::create_hero_from_chargen(world, saved, appearance_only, load_hero, load_party)
}

/// The party's own settings, its stored items and its newly acquired items, as `CCParty::Load` (0x00637D50) reads them
/// once the pool and the backpack are back.
pub(crate) fn restore_party_settings(world: &mut World, p: &daolib_sys::save::SavedParty) {
    world.interface.party_picker = p.picker_gui_status;
    // The party's settings as `CCParty::Load` (0x00637D50) reads them after the lines seen: AutoLevelDefault (16291),
    // QuickbarLocked (16292), HoldPositions (16293), RunInDriveMode (16294), QuickbarExpandValue (16310), the picker's
    // status (above) and the backpack's sort (16299); then the stored items (16288, the map at +0x434 keyed by item)
    // and the newly acquired items (16290: each item of that id, wherever it is, gets NewlyAcquired, +0x620).
    // Each flag only where the save has its field (a HasField gate before each: 0x00637FFE for AutoLevelDefault,
    // QuickbarLocked and HoldPositions, 0x006380DF for RunInDriveMode); else the party's value stays.
    if let Some(v) = p.auto_level_default {
        world.party_state.auto_level_default = v;
    }
    if let Some(v) = p.quickbar_locked {
        world.party_state.quickbar_locked = v;
    }
    if let Some(v) = p.hold_positions {
        world.party_state.hold = v;
    }
    if let Some(v) = p.run_in_drive_mode {
        world.party_state.run = v;
    }
    world.party_state.quickbar_expand = p.quickbar_expand;
    world.party_state.backpack_sort = p.backpack_sort;
    for s in &p.stored_items {
        let at = paragon_core::game::party::stored_items::StoredItem {
            owner: s.owner,
            slot: s.slot,
            weapon_set: s.weapon_set,
        };
        world.party_state.stored_items.insert(s.item, at);
    }
    for &id in &p.new_items {
        if let Some(item) = world.get_mut(id).and_then(|o| o.item.as_mut()) {
            item.newly_acquired = true;
        }
    }
}

/// The races table (`CRules::GetInt(5, race, 0x052BEA01)`, 0x0074A910), whose Appearance column `LoadFromStruct` derives a loaded
/// creature's original type from.
const RACES_TABLE: i32 = 5;

/// The appearance's +0x54, the races table's index `LoadFromStruct` reads (0x0074A8FC): the value the constructor gives it (0x0074A440).
const APPEARANCE_RACE_INDEX: i32 = 0;

/// The AI master's queue as the save keeps it (SavegameEventQueue), handed to core's [`World::load`] (`AIMaster::Load`
/// 0x0064AAD0), which keeps or deletes each record and queues it at its own due moment. An
/// event whose target isn't in the world (in an area not entered) stays queued, and is dropped when it
/// comes due with its target still absent, as the engine's ProcessEvent drops it (0x0064A9B5;
/// DAOLib dev/LOAD_EVENTS.md).
///
/// A plain entry (`EBAS`: ids 6, 7, 11, 12, 13, 16 and 27 are the ones seen, read by 0x0079BF60 from its five fields, whatever
/// the id) is an engine event with no data, delivered to its target's `EventHandler` (`AIMaster::ProcessEvent` 0x0064A8C0, slot 0xC8):
/// [`paragon_core::world::World::restore_plain_event`] says what each comes to (27 the creature's handler takes to the net layer at
/// 0x006A25D6 and nothing more; the placeable's handler 0x0074D030 and the item's
/// 0x00753B10 pass 6, 7, 12 and 13 by too, the item's using one of its stack up on 16 ([`paragon_core::world::World::stack_uses_due`]); the area's 0x0067F180 and the module's 0x005FF850 run a script only for an
/// event with data).
///
/// A script event's record (`SCE1`) comes with id 10 or 24 (0x0079C0C0). Id 10 is the script event, queued again for its
/// target; id 24 is the creature handler's own (0x006A25C0 at 0x006A2633), which places the creature of its data's object 0
/// (its SetLocation slot called at 0x006A26AF)
/// at its floats 0 to 2 in the receiver's area and runs no script ([`paragon_core::world::World::restore_location_event`]).
pub fn restore_events(world: &mut World, save: &Save) {
    let records = save
        .events
        .iter()
        .map(|e| paragon_core::world::state::ai_master::ReadEvent {
            day: e.day,
            time: e.time,
            caller: e.caller,
            target: e.target,
            id: e.id,
            data: e.script.as_ref().map(|s| {
                let mut event = paragon_core::scripting::events::EventData::new(s.kind);
                event.creator = s.creator;
                // The event's own target, apart from the object it is delivered to (a perception event names another).
                event.target = s.target;
                event.ints = s.data.ints.clone();
                event.floats = s.data.floats.clone();
                event.objects = s.data.objects.clone();
                event.strings = s.data.strings.clone();
                paragon_core::world::state::ai_master::ReadScriptEvent {
                    event,
                    script: (!s.script.is_empty()).then(|| s.script.clone()),
                }
            }),
        });
    let queued = world.load(records);
    let skipped = save.events.len() - queued;
    if queued + skipped > 0 {
        info!("load: {queued} events queued again from the save, {skipped} engine events not restored");
    }
}

/// The area the save was made in, read from the install and made the area the save left. With a saved struct the engine's load
/// takes each list from the save, none from the .are (`CCArea::ReadFromSave` 0x006882C0: waypoints `ReadWaypointList`
/// 0x0067DE40, placeables `ReadPlaceableList` 0x00683380, triggers `ReadTriggerList` 0x00687AC0, creatures, sounds
/// `ReadSoundList` 0x0067DA40, stores `ReadStoreList` 0x0067AC00, areas of effect `ReadAreaEffectList` 0x0067E0D0): an object the scripts
/// destroyed is not made again, a one-shot trigger among them. The .are's own lists are read only when the area has no struct
/// (`Save::area` gives none for one whose ObjectID is -1, `CCArea::Load` 0x0068B1B0).
///
/// The creatures are chosen as `CCArea::ReadCreatureList` (0x00683820) does, by core's `CreatureSelection` of the save's
/// AreaMinImportance (16020) and the graphics detail `detail` (VideoOptions.GraphicsDetailLevel, #438): the save's creatures
/// it keeps, and the file's creatures it adds (those of importance 1 a save made at 0 lacks, when the detail now adds them).
///
/// A saved creature's or placeable's tag is the save's, and where the save wrote "" its template's resref as saved
/// (`CCObject::LoadFromStruct` 0x00698ED0: 0x00699366 `JNZ` past 0x00699377, which copies field 3 TemplateResRef over the
/// empty 16222, then `SetTag` 0x00696590 at 0x0069939D; core's `area_rules::names`). Never a tag of the .are's: a wolf saved
/// without one is `pre200cr_wolf`, not the `pre200cr_wolf_t11` the file's first wolf has (#438).
///
/// A save of Paragon's from before its lists were whole (`SavedArea::whole` false) kept the file's triggers alone, and from
/// adf4a692 its sound objects and its regions' audio: the file's triggers are kept where the save kept them, with their audio
/// laid over, so that one destroyed is not made again here either (`older_triggers`); its sound objects where it has some.
pub fn overlay_area(area: &mut Area, saved: &daolib_sys::save::SavedArea, detail: i32) {
    let sel = paragon_core::world::area_index::CreatureSelection::of(detail, Some(saved.min_creature_importance));
    area.saved_id = Some(saved.id);
    area.min_importance = Some(sel.area_min);
    // The rooms it had seen (SavegameAreaRoomsViewed), for rooms.rs when the level is read.
    crate::world::rooms::set_pending(&area.layout, &saved.rooms_viewed);
    area.saved_state = Some((saved.vars.clone(), saved.effects.clone()));
    // The areas of effect (`CCArea::ReadAreaEffectList` 0x0067E0D0): the save's, an original's too. With a struct the reader
    // takes its list (0x0067E12C `CMP dword ptr [ECX],EBP; JZ 0x0067e22a` passes, 0x0067E157 `JZ 0x0067e22a` passes on the
    // field) and leaves at 0x0067E225 `JMP 0x0067e31d`, never reaching the .are's AreaEffectList.
    area.saved_aoes = saved.aoe_objects.clone();
    // The sound list (CCArea's sound-list load 0x0067DA40, DAOLib dev/AUDIO.md Q5): an area with a saved struct takes its sound
    // objects from the save alone, each made by CCSoundObject::LoadFromSaveStruct 0x007C2BE0, which keeps Active as saved
    // (the `.are`'s load goes through SetActive). A save of Paragon's from before they were kept has none: the file's stay.
    // A whole save's list is taken as it is, an empty one too: with a struct and its field 0x0067DAC7 `JZ 0x0067db8c` passes
    // and 0x0067DB87 `JMP 0x0067dc81` skips the .are's SoundList.
    if saved.whole || !saved.sound_objects.is_empty() {
        area.sounds = saved.sound_objects.iter().map(|s| area_sound(s, None)).collect();
    }
    let saved_creatures: Vec<Placed> = saved
        .creatures
        .iter()
        .map(|c| Placed {
            tag: paragon_core::world::area::names(&c.template, &c.tag).1,
            template: template_name(&c.template).to_owned(),
            at: Vec3::from_array(c.position),
            turn: turn_of(c.orientation),
            active: c.active,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: Some(c.importance),
            // A saved creature is made by `CCCreature::Load` with no .are instance (`CCArea::ReadCreatureList` 0x00683820,
            // its save list's loop), and its save struct has no WeaponsDrawn (`LoadFromStruct` 0x006BE980), so combat data
            // +0xA is its template's, which no shipped template sets: false.
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: Some(SavedObject::Creature(Box::new(c.clone()))),
        })
        .collect();
    let placeables: Vec<Placed> = saved
        .placeables
        .iter()
        .map(|p| Placed {
            tag: paragon_core::world::area::names(&p.template, &p.tag).1,
            template: template_name(&p.template).to_owned(),
            at: Vec3::from_array(p.position),
            turn: turn_of(p.orientation),
            active: p.active,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: p.state.max(0),
            // A save keeps no RoomIDs: the file's placeable at its X and Y gives them (core's `saved_placeable_rooms`).
            rooms: paragon_core::world::area::saved_placeable_rooms(
                paragon_core::math::Vec2::new(p.position[0], p.position[1]),
                area.placeables.iter().map(|f| (f.at.truncate().core(), f.rooms)),
            ),
            map_note: None,
            // Its InteractRadius as saved (`CCObject::LoadFromStruct` 0x00698ED0 reads 0x3F86 where the record has it, 0x006993D5),
            // over its template's as the area's instances are.
            fields: daolib_sys::InstanceFields {
                interact_radius: p.interaction_radius,
                ..Default::default()
            },
            reactions: Default::default(),
            saved: Some(SavedObject::Placeable(Box::new(p.clone()))),
        })
        .collect();
    // The save's creatures it keeps, then the file's it makes (core's `CreatureSelection::choose`).
    area.creatures = sel.choose(saved_creatures, std::mem::take(&mut area.creatures), |c| c.importance);
    area.placeables = placeables;
    // The stores as saved (the area's load takes the save's list, 0x0067AC00), each built from its template and then
    // given what the save kept; a tag the save wrote "" is the template's resref. A save has no Active for a store: the
    // file's store of that template gives it. A save of Paragon's from before #154 kept a count, read as none: the file's
    // stay, as their templates have them.
    if saved.whole || !saved.stores.is_empty() {
        area.stores = saved
            .stores
            .iter()
            .map(|s| {
                let file = area
                    .stores
                    .iter()
                    .find(|f| f.template.eq_ignore_ascii_case(&s.template));
                Placed {
                    tag: paragon_core::world::area::names(&s.template, &s.tag).1,
                    template: s.template.clone(),
                    at: Vec3::from_array(s.position),
                    turn: Quat::IDENTITY,
                    active: file.is_none_or(|f| f.active),
                    vars: Vec::new(),
                    floats: Vec::new(),
                    texts: Vec::new(),
                    importance: None,
                    weapons_drawn: false,
                    state: 0,
                    rooms: (-1, -1),
                    map_note: None,
                    fields: Default::default(),
                    reactions: Default::default(),
                    saved: Some(SavedObject::Store(Box::new(s.clone()))),
                }
            })
            .collect();
    }
    // The triggers (0x00687AC0): the save's alone. 0x00687AE7 `CMP dword ptr [ESI],EBP` / 0x00687B10 `JZ 0x00687d1a` goes to
    // the .are's TriggerList only with no struct; with one, each trigger of the field 16012 is made by its class (16112,
    // `PUSH 0x3ef0` at 0x00687C26) and the branch leaves at 0x00687D15 `JMP 0x00687e98`, so a trigger the save lacks is not
    // made: no fallback, an empty list too. Its outline is the saved points plus its place (`CCTrigger::LoadFromStruct`
    // 0x0079A7E0).
    area.triggers = if saved.whole {
        saved.triggers.iter().map(saved_trigger).collect()
    } else {
        older_triggers(&area.triggers, &saved.triggers)
    };
    // The waypoints (0x0067DE40): the save's, each with its map note (`CCWayPoint::Load` 0x007C4520). 0x0067DE9C `JZ
    // 0x0067df9a` (no struct) and 0x0067DEC7 `JZ 0x0067df9a` (no field 16015) are the only ways to the .are's WaypointList;
    // the save's branch ends at 0x0067DF95 `JMP 0x0067e0aa`. Paragon's saves have kept every waypoint of the area since their
    // first (b7af59b8, capture.rs `area_of`).
    area.waypoints = saved.waypoints.iter().map(saved_waypoint).collect();
}

/// A placed object of a save's, with nothing of the file's: no VarTable of its own (the save's variables go over its
/// template's, `apply_saved`) and no instance fields.
fn placed_of(template: String, tag: String, at: [f32; 3], turn: [f32; 4], active: bool, saved: SavedObject) -> Placed {
    Placed {
        template,
        tag,
        at: Vec3::from_array(at),
        turn: turn_of(turn),
        active,
        vars: Vec::new(),
        floats: Vec::new(),
        texts: Vec::new(),
        importance: None,
        weapons_drawn: false,
        state: 0,
        rooms: (-1, -1),
        map_note: None,
        fields: Default::default(),
        reactions: Default::default(),
        saved: Some(saved),
    }
}

/// A trigger as a whole save keeps it: its kind by its class, its template and tag (a tag saved "" is the template's), its
/// outline (each saved point, x, y and z, plus its place: `CCTrigger::LoadFromStruct` 0x0079A7E0) and its region's preset,
/// sounds and music.
fn saved_trigger(s: &SavedTrigger) -> crate::world::area::Trigger {
    let (template, tag) = paragon_core::world::area::names(&s.template, &s.tag);
    let [x, y, _] = s.position;
    let geometry = s.geometry.clone();
    let kind = paragon_core::world::area::trigger_kind(s.trigger_type);
    crate::world::area::Trigger {
        placed: placed_of(
            template,
            tag,
            s.position,
            s.orientation,
            s.active,
            SavedObject::Trigger(Box::new(s.clone())),
        ),
        kind,
        // A save's without one reads 0 (0x00687B9D), as an older save of Paragon's, which kept none.
        class: s.trigger_type.unwrap_or(0),
        // A region's script is its event script, which the save's restore sets (`apply_saved`).
        script: String::new(),
        outline: geometry.iter().map(|p| Vec2::new(x + p[0], y + p[1])).collect(),
        geometry,
        reverb: s.reverb.clone().unwrap_or_default(),
        // A sounds region's objects, each put at the region (`CCTriggerAudioVolume::LoadSoundListFromSave` 0x0079A620).
        // Only the sounds region's load reads the list (`CCTriggerAudioVolume::LoadFromStruct` 0x0079AB40: CALL 0x0079A620
        // at 0x0079AB56, its one caller, after the reverb region's fields, CALL 0x0079A9D0 at 0x0079AB4E): a struct of
        // another class makes no sound objects. With no struct the exe loads nothing and returns 0 (`JZ 0x0079ab65` at
        // 0x0079AB4B); a whole save makes a trigger only from a struct it holds, so there is none to refuse here.
        sounds: if kind == paragon_core::world::area::SOUNDS_REGION {
            s.sounds.iter().map(|x| area_sound(x, Some(s.position))).collect()
        } else {
            Vec::new()
        },
        music: Default::default(),
        saved_music: s.music,
    }
}

/// The triggers of a save of Paragon's from before its lists were whole: it kept the template triggers and music regions (every
/// trigger its script world had, each as the object made from the file's, with the file's template and place, a trigger never
/// moving) and, from adf4a692 on, the reverb and sounds regions' records the audio host held. Each file trigger the save kept
/// (the first saved one at its place of its template or tag, taken once) is kept with what it kept, its audio as `overlay_audio_trigger`
/// lays it; a file template trigger or music region the save does not keep was destroyed and is not made; a reverb or sounds
/// region the save does not keep is the file's (the saves before adf4a692 kept none). The save makes no trigger the file lacks:
/// its records are of the file's triggers.
fn older_triggers(file: &[crate::world::area::Trigger], saved: &[SavedTrigger]) -> Vec<crate::world::area::Trigger> {
    use paragon_core::world::area as area_rules;
    let mut taken = vec![false; saved.len()];
    let mut out = Vec::new();
    for t in file {
        let at = t.placed.at.to_array();
        let found = (0..saved.len()).find(|&i| {
            let s = &saved[i];
            !taken[i]
                && s.position == at
                && (s.template.eq_ignore_ascii_case(&t.placed.template) || s.tag.eq_ignore_ascii_case(&t.placed.tag))
        });
        match found {
            Some(i) => {
                taken[i] = true;
                let mut t = t.clone();
                t.placed.active = saved[i].active;
                t.placed.saved = Some(SavedObject::Trigger(Box::new(saved[i].clone())));
                overlay_audio_trigger(&mut t, &saved[i]);
                out.push(t);
            }
            None if matches!(t.kind, area_rules::REVERB_REGION | area_rules::SOUNDS_REGION) => out.push(t.clone()),
            None => {}
        }
    }
    out
}

/// A waypoint as the save keeps it: WPT1 has no TemplateResRef (its writer 0x007C3C30 writes the base's ObjectID, Position,
/// Orientation, Active and Tag alone), so a restored one has no resref.
fn saved_waypoint(s: &SavedWaypoint) -> Placed {
    let (template, tag) = (String::new(), s.tag.clone());
    Placed {
        map_note: s.map_note,
        ..placed_of(
            template,
            tag,
            s.position,
            s.orientation,
            s.active,
            SavedObject::Waypoint(s.clone()),
        )
    }
}

/// An `AreaSound` made from a saved sound object (`CCSoundObject::LoadFromSaveStruct` 0x007C2BE0: every field, the
/// orientation's w as saved). A sounds region's objects are put at the region's position after the load
/// (`CCTriggerAudioVolume::LoadSoundListFromSave` 0x0079A620, `SetPosition`), `at` here.
fn area_sound(s: &daolib_sys::save::SavedSound, at: Option<[f32; 3]>) -> daolib_sys::AreaSound {
    daolib_sys::AreaSound {
        id: s.id,
        event: s.event.clone(),
        tag: s.tag.clone(),
        at: at.unwrap_or(s.position),
        turn: s.orientation,
        active: s.active,
        volume: s.volume,
        pitch: s.pitch,
        fade_in_ms: s.fade_in_ms,
        fade_out_ms: s.fade_out_ms,
        max_distance_mult: s.max_distance_mult,
        cone_inside: s.cone_inside,
        cone_outside: s.cone_outside,
        cone_volume: s.cone_volume,
        present: 0x0F,
        priority: s.priority,
        occludable: s.occludable,
    }
}

/// A trigger the save holds laid over the area's own for what the audio kinds keep: a reverb or sounds region's preset
/// (`CCTriggerAudioReverb::LoadFromStruct` 0x0079A9D0), a sounds region's objects (`CCTriggerAudioVolume::LoadFromStruct`
/// 0x0079AB40, which loads the reverb's fields and then the sound list), a music region's states and delays
/// (`CCTriggerAudioMusicVolume::LoadFromStruct` 0x0079AAA0). A field the saved trigger lacks leaves the file's.
fn overlay_audio_trigger(t: &mut crate::world::area::Trigger, s: &SavedTrigger) {
    if matches!(t.kind, 3 | 4)
        && let Some(r) = &s.reverb
    {
        t.reverb.clone_from(r);
    }
    if t.kind == 4 && !s.sounds.is_empty() {
        let at = t.placed.at.to_array();
        t.sounds = s.sounds.iter().map(|x| area_sound(x, Some(at))).collect();
    }
    if t.kind == 5 {
        t.saved_music = s.music;
    }
}

/// A saved game loaded into the running game (the remote control's `paragon/load`): what is shown is
/// let go, the script world made again from the save, and its area built as the first was (its level,
/// walk grid, objects and the hero), as an area transition builds one.
/// The engine's load unloads the module in `GameModeLoading::UpdateGameLoad` (0x006C76F0, its CALL of `UnloadModule` at
/// 0x006C78CB), which [`load_opened`] does by making the world again.
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub fn load_game(world: &mut bevy::ecs::world::World, name: &str) -> Result<String, String> {
    let save = open(name)?;
    load_opened(world, name, save)
}

/// The module's teardown (`CClientExoApp::UnloadModule` 0x005D6A50, in the load's UnloadModule phase) is core's
/// `World::unload_module`, given the script world made again from the save: the AI events, the group hostility and the
/// GUI's highlights are the old world's and go with it, the random streams and the achievements go on. The app's
/// `SaveGame` (+0x14C), which the unload keeps while a saved game is loading (the loading data's byte +0x68, 0x005D6AE0),
/// is the [`LoadedGame`] below; the start-over, which unloads with no save loading, removes it.
/// [`load_game`] with the save already opened (`SaveGame::LoadFromSlot` first, then the module's load, whose
/// failure `LoadGameFromSlot` 0x005DA500 tells from the save's own).
pub fn load_opened(world: &mut bevy::ecs::world::World, name: &str, save: Arc<Save>) -> Result<String, String> {
    use crate::world::level::{
        AreaToShow, GameDir, Install, LevelBounds, LevelName, LevelRoot, ModuleLoaded, Player, StartAt,
    };
    let install = world.resource::<Install>().0.clone();
    let game = world.resource::<GameDir>().0.clone();
    // `LoadModule` (0x005D95C0) with the save's campaign: a module whose file cannot be opened asks for the missing module
    // box, named from the save's add-ins (`SaveGame::LoadAddInNames` 0x00647280 in the options' language), and loads
    // nothing; the world shown stays. Paragon's own saves made with no base save name no campaign (capture.rs) and are of
    // the module Paragon plays.
    let module = &save.campaign.resource;
    if !module.is_empty() && !crate::scripting::module_file_opens(&game, module) {
        let add_ins = paragon_core::gui::load_slot::load_add_in_names(
            save.add_ins.iter().map(|a| (a.uid.as_str(), a.names.as_slice())),
            &daolib_sys::language(),
        );
        world
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .interface
            .module_missing(module, Some(&add_ins));
        return Err(format!("save {name}: its module {module} cannot be opened"));
    }
    let mut area = Area::read(&install, &save.campaign.entry_area)?;
    // The creatures the graphics detail chooses (CCArea::ReadCreatureList 0x00683820, ClientOptions +0x4F0; #438).
    let detail = world
        .resource::<crate::scripting::ScriptWorld>()
        .0
        .interface
        .graphics_detail_level;
    if let Some(saved) = save.area(&area.tag) {
        overlay_area(&mut area, &saved, detail);
    } else {
        area.select_creatures(detail);
    }
    // The conversation under way and its line's cut let go, with the world they belong to.
    world.resource_scope(|world, mut dialogue: Mut<crate::conversation::dialogue::Dialogue>| {
        dialogue.stop(world);
    });
    // And the conversations asked and waiting (#245: Jowan's wake-up, asked in the mage origin's tower behind its opening
    // cutscene, was taken in Flemeth's hut once the save was loaded, its owner's id another object's there).
    crate::conversation::dialogue::let_go_requests(world);
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::let_go_line) {
        warn!("load: the line's cut: {e}");
    }
    // A script's cutscene under way goes with the world it plays in, as the start menu lets it go (#195; the engine's
    // load ends it: `GameModeController::SwitchMode` 0x00641D30 calls the current mode's Leave, `GameModeCutscene::Leave`
    // 0x00692450 tears the player down and runs its end script, before `UnloadModule` 0x005D6A50). Its movie ends
    // with it (video.rs: a cutscene's movie is cut once no cutscene plays).
    world.resource_mut::<crate::conversation::cutscene::Cutscenes>().playing = None;
    let roots: Vec<Entity> = world.query_filtered::<Entity, With<LevelRoot>>().iter(world).collect();
    for root in roots {
        world.despawn(root);
    }
    let heroes: Vec<Entity> = world.query_filtered::<Entity, With<Player>>().iter(world).collect();
    for hero in heroes {
        world.despawn(hero);
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    let talks = world.resource::<crate::conversation::dialogue::Talks>().clone();
    let script = world_from_save(&game, &install, &talks, &save, now);
    // The random streams and the achievements are the process's, not the save's: the unload carries them over.
    world
        .resource_mut::<crate::scripting::ScriptWorld>()
        .0
        .unload_module(script); // CALL 0x005D6A50 at 0x006C78CB
    // The HUD's selection is not the save's, and a load does not clear it: the engine's target (`g_selectedTarget`) is written
    // by `GameModeExplore::SelectTarget` 0x0070D030 alone, so it lives on across a load and is looked up afresh
    // (`GetObjectById`), as `drop_stale_selection` (hud.rs) does.
    world.insert_resource(crate::world::level::ShownArea::default());
    world.insert_resource(ModuleLoaded {
        sent: false,
        from_save: true,
        held: false,
    });
    let h = &save.hero;
    let turn = hero_turn(h.orientation);
    let grade = area
        .area_id
        .and_then(|id| crate::render::grade::of_area(&install, id).ok());
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(StartAt(Some(Vec2::new(h.position[0], h.position[1])), Some(turn)));
    // The game loaded is played through its explore camera, behind the hero (#180): a load into the level viewer's
    // free camera left it where the viewer had it, over the level's middle.
    world.resource_mut::<crate::camera::GameCamera>().set_on(true);
    let tag = area.tag.clone();
    world.insert_resource(AreaToShow(Some(area)));
    world.insert_resource(SaveTree::of(save.clone()));
    // The list in memory goes with the game it was built for.
    world.insert_resource(crate::world::area::KeptAreas::default());
    world.insert_resource(crate::world::area::Fixtures::default());
    world.insert_resource(crate::save::savewrite::HeroFolder::default()); // the save's own folder is the game's (0x006460E0)
    world.insert_resource(LoadedGame {
        name: name.to_owned(),
        save,
    });
    type Step = (&'static str, fn(&mut bevy::ecs::world::World) -> Result<(), String>);
    let steps: [Step; 4] = [
        ("level", |w| {
            w.run_system_cached(crate::world::level::spawn_level)
                .map_err(|e| e.to_string())
        }),
        ("walk grid", |w| {
            w.run_system_cached(crate::movement::walk::read_grid)
                .map_err(|e| e.to_string())
        }),
        ("area", |w| {
            w.run_system_cached(crate::world::level::spawn_area)
                .map_err(|e| e.to_string())
        }),
        ("character", |w| {
            if std::env::var_os("PARAGON_NO_CHARACTER").is_some() {
                return Ok(());
            }
            w.run_system_cached(crate::world::level::spawn_character)
                .map_err(|e| e.to_string())
        }),
    ];
    for (what, step) in steps {
        step(world).map_err(|e| format!("load: {what}: {e}"))?;
    }
    Ok(tag)
}

/// Back to the start menu (the Escape menu's Quit, `ExitToStartMenuMessage`; creation's own exit): the game let go as a
/// load lets it go, the script world made again as a new game's (the campaign's, the hero default_player's), and the stage
/// the menu and creation are over built again, its module's events held until New Game (the engine unloads the module and
/// goes to the pregame mode, which shows the start menu; DAOLib dev/GUI.md).
#[cfg(feature = "gui")]
pub fn start_over(world: &mut bevy::ecs::world::World) -> Result<(), String> {
    use crate::world::level::{
        AreaToShow, GameDir, Install, LevelBounds, LevelName, LevelRoot, ModuleLoaded, Paperdoll, Player, StartAt,
    };
    let install = world.resource::<Install>().0.clone();
    let game = world.resource::<GameDir>().0.clone();
    let area = Area::read(&install, "char_stage")?;
    world.resource_scope(|world, mut dialogue: Mut<crate::conversation::dialogue::Dialogue>| {
        dialogue.stop(world);
    });
    crate::conversation::dialogue::let_go_requests(world);
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::let_go_line) {
        warn!("start menu: the line's cut: {e}");
    }
    world.resource_mut::<crate::conversation::cutscene::Cutscenes>().playing = None;
    let gone: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<LevelRoot>, With<Player>, With<Paperdoll>)>>()
        .iter(world)
        .collect();
    for entity in gone {
        // A figure may be under a root let go before it.
        if let Ok(e) = world.get_entity_mut(entity) {
            e.despawn();
        }
    }
    let fresh = crate::scripting::world_of_campaign(&game, &install);
    // A new game goes on with the process's random streams and the profile's achievements: the unload carries them over.
    world
        .resource_mut::<crate::scripting::ScriptWorld>()
        .0
        .unload_module(fresh); // CALL 0x005D6A50 at 0x0064CB9F (the pregame mode's enter) and 0x006C5B2D (a failed load)
    // The old hero's head goes with it: the morph a loaded save held and the one creation made belong to the hero the
    // teardown lets go, not to the new game's default_player (else creation's paperdoll after New Game wore the old hero's
    // face, #301).
    crate::creature::character::embed_morph(Vec::new());
    world.insert_resource(crate::world::level::ShownArea::default());
    world.insert_resource(ModuleLoaded {
        held: true,
        ..Default::default()
    });
    world.remove_resource::<LoadedGame>();
    world.insert_resource(crate::save::savewrite::HeroFolder::default()); // a new game has no hero folder (0x006460E0)
    world.insert_resource(SaveTree::default());
    // The list in memory goes with the game it was built for.
    world.insert_resource(crate::world::area::KeptAreas::default());
    world.insert_resource(crate::world::area::Fixtures::default());
    let grade = area
        .area_id
        .and_then(|id| crate::render::grade::of_area(&install, id).ok());
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(StartAt::default());
    world.insert_resource(AreaToShow(Some(area)));
    type Step = (&'static str, fn(&mut bevy::ecs::world::World) -> Result<(), String>);
    let steps: [Step; 4] = [
        ("level", |w| {
            w.run_system_cached(crate::world::level::spawn_level)
                .map_err(|e| e.to_string())
        }),
        ("walk grid", |w| {
            w.run_system_cached(crate::movement::walk::read_grid)
                .map_err(|e| e.to_string())
        }),
        ("area", |w| {
            w.run_system_cached(crate::world::level::spawn_area)
                .map_err(|e| e.to_string())
        }),
        ("character", |w| {
            w.run_system_cached(crate::world::level::spawn_character)
                .map_err(|e| e.to_string())
        }),
    ];
    for (what, step) in steps {
        step(world).map_err(|e| format!("start menu: {what}: {e}"))?;
    }
    Ok(())
}

/// A load or a transition that has run its area events (AREALOAD_SPECIAL, PRELOADEXIT and POSTLOADEXIT, 40 to 43)
/// leaves the loading mode (the engine's loading state ends when the area's POSTLOADEXIT has been handled). The game is
/// in that mode from the load's start until then, and `SetPosition` keeps a position as given in it (0x006B5EF0 skips
/// the snap).
pub fn end_loading(mut world: ResMut<crate::scripting::ScriptWorld>) {
    let w = &mut world.0;
    // (A save's loading mode, kind 3, is left by the save itself: saving.rs.)
    if w.interface.game_mode == GameMode::Loading
        && w.interface.loading_kind != 3
        && !(38..=43).any(|kind| w.has_queued(kind))
    {
        // `AreaLoadSteps` state 6, once the load events of states 3 to 5 have run, sets the loading mode's LOD gate (0x006C9199).
        w.set_loading_lod();
        w.switch_mode(GameMode::Explore, true);
        info!("load: the area's load events have run, game mode 9 left");
    }
}

/// Areas written into the save tree and let go, as a swap to another list does to every area of the list it leaves
/// (`UpdateAreaListSwap` 0x006C8800: step 3 `CSAreaList::PrepareSaveStructs`, step 4 `WriteNextAreaToSave` one area a frame,
/// each `CCArea::WriteToSave` 0x00683C80; step 5 `CCModule::DropAreaList`, whose `CSAreaList::~CSAreaList` 0x006FBEE0 destroys
/// each area with its contents). The area shown gives its audio and rooms seen from the hosts, another area of the list its
/// load's audio and the rooms seen when it was last shown. Answers the tags written.
pub fn leave_areas(world: &mut bevy::ecs::world::World, areas: &[u32]) -> Vec<String> {
    // The shown area's audio is taken while the areas kept still name its sound objects.
    let shown = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
    let shown_audio = crate::save::capture::AudioNow::of(world);
    let mut fixtures = world
        .remove_resource::<crate::world::area::Fixtures>()
        .unwrap_or_default();
    let mut kept = world
        .remove_resource::<crate::world::area::KeptAreas>()
        .unwrap_or_default();
    let kept_audio: HashMap<u32, crate::save::capture::AudioNow> = kept
        .0
        .iter()
        .filter(|(id, _)| Some(**id) != shown && areas.contains(id))
        .map(|(id, k)| (*id, crate::save::capture::AudioNow::of_kept(world, k)))
        .collect();
    let mut tree = world.remove_resource::<SaveTree>().unwrap_or_default();
    let mut left = Vec::new();
    {
        let mut script = world.resource_mut::<crate::scripting::ScriptWorld>();
        let w = &mut script.0;
        for &area in areas {
            let Some(tag) = w
                .get(area)
                .filter(|a| a.kind == ObjectType::Area)
                .map(|a| a.tag.clone())
            else {
                continue;
            };
            let Some(mut saved) = crate::save::capture::area_of(w, area, &fixtures, &|_, _| None) else {
                continue;
            };
            if !saved.whole
                && let Some(before) = tree.area(&tag)
            {
                crate::save::capture::keep_audio(&mut saved, &before);
            }
            let audio = if Some(area) == shown {
                shown_audio.as_ref()
            } else {
                kept_audio.get(&area)
            };
            if let Some(audio) = audio {
                audio.apply(&mut saved);
            }
            // The rooms seen: the area shown keeps them (rooms.rs), another of the list those of its last showing, else the
            // tree's.
            let before = tree.area(&tag).map(|b| b.rooms_viewed).unwrap_or_default();
            let kept_rooms = kept.0.get(&area).map(|k| k.rooms_viewed.clone()).unwrap_or_default();
            saved.rooms_viewed = if Some(area) == shown {
                crate::world::rooms::viewed_now(before)
            } else if !kept_rooms.is_empty() {
                kept_rooms
            } else {
                before
            };
            let (created, placeables) = (saved.creatures.len(), saved.placeables.len());
            tree.write(saved);
            // Let go: everything the area holds that is not the party's.
            let travelling = paragon_core::game::party::membership::travelling(w);
            let mut gone: Vec<u32> = w
                .ids()
                .into_iter()
                .filter(|id| {
                    w.get(*id).is_some_and(|o| {
                        o.area == area
                            && matches!(
                                o.kind,
                                ObjectType::Creature
                                    | ObjectType::Placeable
                                    | ObjectType::Trigger
                                    | ObjectType::Store
                                    | ObjectType::Waypoint
                                    | ObjectType::AreaOfEffect
                                    | ObjectType::Sound
                            )
                            && !travelling.contains(id)
                    })
                })
                .collect();
            gone.sort_unstable();
            let count = gone.len();
            // Its triggers' shapes go with them.
            for id in &gone {
                fixtures.triggers.remove(id);
            }
            fixtures.areas.remove(&area);
            kept.0.remove(&area);
            gone.push(area);
            w.unload(&gone);
            info!(
                "area {tag} left: {created} creatures and {placeables} placeables written to the save tree, {} objects let go",
                count
            );
            left.push(tag);
        }
    }
    world.insert_resource(tree);
    world.insert_resource(fixtures);
    world.insert_resource(kept);
    left
}

/// An area of effect as the save keeps it (0x007E4C70, DAOLib dev/script_commands/aoe.md): its object's place, facing
/// and event script, and its own fields. Not the creatures inside: no field of the creature's keeps its +0xBA8, which
/// its crossings build again after a load.
pub fn aoe_of(o: &paragon_core::world::state::object::Object) -> Option<daolib_sys::save::SavedAoe> {
    let a = o.aoe.as_ref()?;
    Some(daolib_sys::save::SavedAoe {
        id: o.id,
        position: o.position.to_array(),
        orientation: o.saved_rotation().to_array(),
        event_script: o.script.clone(),
        tag: o.tag.clone(),
        row: a.row,
        shape: a.shape,
        radius: a.radius,
        width: a.width,
        length: a.length,
        creator: a.creator,
        duration_ms: a.duration_ms,
        duration_type: a.duration_type,
        linked: a.linked,
        ability: a.ability,
        flags: a.flags,
        stationary: a.stationary,
    })
}

/// An area of effect put back in `area` under its saved id, as its load (0x007E5060, the GFF4 part from 0x007E52C0)
/// reads it: the object's own fields (its place, turn, event script 16221 and tag), then its own fields as saved, which
/// core's `game::combat::aoe::read_fields` takes (its shape set again, its first heartbeat not to run, its tag its row's Label again).
/// No effect linked (+0x49C stays the constructor's -1, not saved); no owner (+0x118 is read only by the older format's
/// `LinkedToObject`). The creatures inside are found by their next crossing (`creatures_moved`), each sent ENTER again,
/// as nothing kept them.
pub fn restore_aoe(
    functions: &mut paragon_core::scripting::functions::Functions<'_>,
    area: u32,
    s: &daolib_sys::save::SavedAoe,
) -> u32 {
    let world = &mut *functions.world;
    let id = world.add_as(
        Some(s.id),
        ObjectType::AreaOfEffect,
        &s.tag,
        "",
        area,
        paragon_core::math::Vec3::from_array(s.position),
    );
    if let Some(o) = world.get_mut(id) {
        o.load_rotation(paragon_core::math::Quat::from_array(s.orientation));
        o.script = s.event_script.clone();
    }
    let saved = paragon_core::game::combat::aoe::AoeData {
        row: s.row,
        shape: s.shape,
        radius: s.radius,
        width: s.width,
        length: s.length,
        creator: s.creator,
        duration_ms: s.duration_ms,
        duration_type: s.duration_type,
        linked: s.linked,
        ability: s.ability,
        flags: s.flags,
        stationary: s.stationary,
        ..Default::default()
    };
    paragon_core::game::combat::aoe::read_fields(functions, id, saved);
    // Added to its area as the load builds it (slot 62, 0x007E60D0), its corners laid there.
    if let Some(o) = functions.world.get_mut(id) {
        let facing = o.facing();
        if let Some(a) = o.aoe.as_mut() {
            a.place_corners(paragon_core::math::Vec3::from_array(s.position), facing);
        }
    }
    id
}

/// What the save tree kept of the area object, put on the object made for it: its variables over the
/// file's, and its effects.
pub fn apply_area_state(
    a: &mut paragon_core::world::state::object::Object,
    vars: &[Var],
    effects: &[SavedEffect],
    now: f64,
) {
    set_vars(&mut a.locals, vars);
    a.effects = effects.iter().map(|e| effect_of(e, now)).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An area with an area of effect at (1, 2, 3) facing 90, its script "plate" and tag "t", its own fields `a`:
    /// (world, area of effect).
    fn aoe_world(a: paragon_core::game::combat::aoe::AoeData) -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        let id = w.add(
            ObjectType::AreaOfEffect,
            "t",
            "",
            area,
            paragon_core::math::Vec3::new(1.0, 2.0, 3.0),
        );
        let o = w.get_mut(id).unwrap();
        o.set_facing(90.0);
        o.script = "plate".into();
        o.aoe = Some(a);
        (w, id)
    }

    fn saved(a: paragon_core::game::combat::aoe::AoeData) -> daolib_sys::save::SavedAoe {
        let (w, id) = aoe_world(a);
        aoe_of(w.get(id).unwrap()).unwrap()
    }

    /// `CCAreaOfEffectObject::SaveToStruct` (0x007E4C70) writes the object's own fields first (`CCObject::SaveToStruct`
    /// 0x00697EE0 at 0x007E4C79): its id, place, turn, event script and tag.
    #[test]
    fn save_to_struct_0x007e4c70_writes_the_objects_own_fields() {
        let (w, id) = aoe_world(paragon_core::game::combat::aoe::AoeData::default());
        let o = w.get(id).unwrap();
        let s = aoe_of(o).unwrap();
        assert_eq!(s.id, id);
        assert_eq!(s.position, [1.0, 2.0, 3.0]);
        assert_eq!(s.orientation, o.saved_rotation().to_array());
        assert_eq!((s.event_script.as_str(), s.tag.as_str()), ("plate", "t"));
    }

    /// 16603 (`SetInt32` at 0x007E4C8C): the row, +0x4CC.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_row() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            row: 10,
            ..Default::default()
        });
        assert_eq!(s.row, 10);
    }

    /// 16604 (`SetUInt8` at 0x007E4CA7): the shape byte, +0x483.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_shape_byte() {
        for shape in [b'S', b'R', 0] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                shape,
                ..Default::default()
            });
            assert_eq!(s.shape, shape);
        }
    }

    /// 16605-16607 (`SetFloat` at 0x007E4CBA, 0x007E4CCD, 0x007E4CE0): radius, width and length (+0x468, +0x46C, +0x470),
    /// each its own and unchanged.
    #[test]
    fn save_to_struct_0x007e4c70_writes_radius_width_and_length() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            radius: 0.25,
            width: 1.5,
            length: 2.75,
            ..Default::default()
        });
        assert_eq!((s.radius, s.width, s.length), (0.25, 1.5, 2.75));
    }

    /// 16608 (`SetInt32` at 0x007E4CFB): the creator's id, +0x4AC; an invalid one is -1 as an Int32.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_creator() {
        for creator in [7, paragon_core::scripting::value::OBJECT_INVALID] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                creator,
                ..Default::default()
            });
            assert_eq!(s.creator, creator);
        }
        let none = saved(paragon_core::game::combat::aoe::AoeData {
            creator: paragon_core::scripting::value::OBJECT_INVALID,
            ..Default::default()
        });
        assert_eq!(none.creator as i32, -1);
    }

    /// 16609 (`SetUInt32` at 0x007E4D16): the milliseconds left, +0x4B8, as the countdown left them.
    #[test]
    fn save_to_struct_0x007e4c70_writes_the_milliseconds_left() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            duration_ms: 70,
            duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
        assert_eq!(s.duration_ms, 70);
    }

    /// 16610 (`SetUInt8` at 0x007E4D29): the duration type, +0x4BC.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_duration_type() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
        assert_eq!(s.duration_type, paragon_core::game::effects::DURATION_TEMPORARY);
    }

    /// 16611 (`SetUInt8` at 0x007E4D44): whether its placing at its owner is pending, +0x4C4.
    #[test]
    fn save_to_struct_0x007e4c70_writes_whether_its_placing_is_pending() {
        for linked in [true, false] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                linked,
                ..Default::default()
            });
            assert_eq!(s.linked, linked);
        }
    }

    /// 16750 and 16751 (`SetInt32` at 0x007E4D57 and 0x007E4D6A): its ability (+0x4D4) and its flags (+0x4DC).
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_ability_and_flags() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            ability: 12,
            flags: 5,
            ..Default::default()
        });
        assert_eq!((s.ability, s.flags), (12, 5));
    }

    /// 16752 (`SetUInt8` at 0x007E4D95): whether it was applied at a location, +0x4A4.
    #[test]
    fn save_to_struct_0x007e4c70_writes_whether_it_is_stationary() {
        for stationary in [true, false] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                stationary,
                ..Default::default()
            });
            assert_eq!(s.stationary, stationary);
        }
    }

    /// No write of 0x007E4C70 reads +0x118, +0x49C, +0x4D8 or the corners (+0x4C8): two areas of effect that differ
    /// only in owner, effect, first heartbeat and corners save the same.
    #[test]
    fn save_to_struct_0x007e4c70_writes_no_owner_effect_heartbeat_or_corners() {
        let one = saved(paragon_core::game::combat::aoe::AoeData {
            owner: 3,
            effect: 9,
            heartbeat_pending: true,
            ..Default::default()
        });
        let other = saved(paragon_core::game::combat::aoe::AoeData {
            owner: paragon_core::scripting::value::OBJECT_INVALID,
            effect: -1,
            heartbeat_pending: false,
            corners: [paragon_core::math::Vec2::new(1.0, 1.0); 4],
            ..Default::default()
        });
        assert_eq!(one, other);
    }

    /// abi_base's row 200203 as an item ability (AbilityType 4).
    struct ItemAbility;
    impl paragon_core::world::game::Data for ItemAbility {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 1 && row == 200203).then_some(if column.eq_ignore_ascii_case("AbilityType") {
                4
            } else {
                0
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The quick bars come back as the stats' load puts them (0x0062C3D0, #196): each list its bar, each slot at its
    /// number, the bar shown and the lock; an item slot whose item is not held is kept with its copies and no item, greyed
    /// with 244342 (DAOLib dev/GUI.md, "The quickbar: ... a slot's item"), and written back with them; a creature saved
    /// without the party's data has none.
    /// ItemsScaled (+0xCC4) comes back with the creature, as the engine's load 0x006BEDE5 restores it, so a later
    /// ScaleEquippedItems at level 0 leaves its items alone.
    #[test]
    fn items_scaled_comes_back() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        for scaled in [true, false] {
            let saved = SavedCreature {
                items_scaled: scaled,
                ..Default::default()
            };
            apply_creature(&mut Functions::new(&mut world), id, &saved);
            assert_eq!(world.get(id).unwrap().creature.items_scaled, scaled);
        }
    }

    /// A saved waypoint made and loaded as the area's load does it: `add_waypoint`, its note set, then its record applied
    /// (`CCWayPoint::Load` 0x007C4520 from `CCArea::ReadWaypointList` 0x0067DE40).
    fn waypoint_loaded(saved: SavedWaypoint) -> (World, u32) {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
        let id = paragon_core::world::area::add_waypoint(
            &mut world,
            area,
            Some(saved.id),
            &saved.tag,
            "",
            paragon_core::math::Vec3::from_array(saved.position),
            saved.active,
            paragon_core::math::Quat::IDENTITY,
        );
        crate::ui::fog::set_map_note(world.get_mut(id).unwrap(), saved.map_note);
        apply_saved(&mut Functions::new(&mut world), id, &SavedObject::Waypoint(saved));
        (world, id)
    }

    fn note(enabled: bool) -> daolib_sys::MapNote {
        daolib_sys::MapNote {
            enabled,
            kind: 4,
            text: 1234,
        }
    }

    /// `CCWayPoint::Load` (0x007C4520): HasMapNote (0x4146) set, the note's enabled byte (0x4147), its type (0x4149) and its
    /// text (0x414A) are the waypoint's.
    #[test]
    fn load_0x007c4520_a_saved_map_note_is_the_waypoints() {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            active: true,
            map_note: Some(note(true)),
            ..Default::default()
        });
        let o = world.get(id).unwrap();
        assert_eq!(o.state.get("has_map_note"), Some(&1));
        assert_eq!(o.state.get("map_note_enabled"), Some(&1));
        assert_eq!(o.state.get("map_note_type"), Some(&4));
        assert_eq!(o.state.get("map_note_text"), Some(&1234));
    }

    /// 0x007C46FD `MOVZX EDX, AL` stored at 0x007C470C: a note saved disabled is loaded disabled.
    #[test]
    fn load_0x007c4520_a_note_saved_disabled_stays_disabled() {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: Some(note(false)),
            ..Default::default()
        });
        let o = world.get(id).unwrap();
        assert_eq!(o.state.get("has_map_note"), Some(&1));
        assert_eq!(o.state.get("map_note_enabled"), Some(&0));
        assert_eq!(crate::ui::fog::map_note_of(o), Some(note(false)));
    }

    /// 0x007C46E1 `JZ 0x007c483a`: HasMapNote zero is no note, the rest unread.
    #[test]
    fn load_0x007c4520_no_map_note_leaves_none() {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: None,
            ..Default::default()
        });
        let o = world.get(id).unwrap();
        assert_eq!(crate::ui::fog::map_note_of(o), None);
        for key in ["has_map_note", "map_note_enabled", "map_note_type", "map_note_text"] {
            assert_eq!(o.state.get(key), None, "{key}");
        }
    }

    /// SaveToStruct (0x007C3C30) writes +0x440, +0x444, +0x448 and the text, Load reads them back: a note a script disabled
    /// comes back disabled after a save and a load.
    #[test]
    fn load_0x007c4520_a_note_comes_back_as_it_was_left() {
        let (mut world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: Some(note(true)),
            ..Default::default()
        });
        // SetMapPinState's change of the enabled flag (+0x444).
        world.get_mut(id).unwrap().state.insert("map_note_enabled", 0);
        let kept = crate::ui::fog::map_note_of(world.get(id).unwrap());
        assert_eq!(kept, Some(note(false)));
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: 300,
            tag: "wp".into(),
            map_note: kept,
            ..Default::default()
        });
        assert_eq!(crate::ui::fog::map_note_of(world.get(id).unwrap()), Some(note(false)));
    }

    /// SetNamedSlot (0x00602650 at 0x007C4859), with a note or without: the loaded waypoint is found by its tag.
    #[test]
    fn load_0x007c4520_the_waypoint_is_found_by_its_tag() {
        for map_note in [None, Some(note(true))] {
            let (world, id) = waypoint_loaded(SavedWaypoint {
                id: 300,
                tag: "wp_dest".into(),
                map_note,
                ..Default::default()
            });
            assert_eq!(world.by_tag("wp_dest", 0), Some(id));
        }
    }

    /// A world with one active placeable in the module, the object a save's placeable record is restored onto.
    fn placeable_in_world() -> (World, u32) {
        let mut world = World::default();
        let module = world.module();
        let id = world.add(ObjectType::Placeable, "p", "p", module, paragon_core::math::Vec3::ZERO);
        world.get_mut(id).unwrap().active = true;
        (world, id)
    }

    /// The placeable `saved` is restored onto, with the record's Active set as the world's placeable is.
    fn placeable_loaded(saved: SavedPlaceable) -> (World, u32) {
        let (mut world, id) = placeable_in_world();
        let saved = SavedPlaceable { active: true, ..saved };
        apply_placeable(&mut Functions::new(&mut world), id, &saved);
        (world, id)
    }

    fn state_of(world: &World, id: u32, key: &str) -> Option<i32> {
        world.get(id).unwrap().state.get(key).copied()
    }

    /// `CCPlaceable::LoadFromStruct` (0x0074FE30): a set body-bag flag (0x40D9) goes through `SetIsBodyBag(1)` (0x0074FF15),
    /// so the bag is flagged and hidden at once.
    #[test]
    fn load_from_struct_0x0074fe30_a_saved_body_bag_is_flagged_and_hidden() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            body_bag: true,
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::placeables::IS_BODY_BAG),
            Some(1)
        );
        assert!(!paragon_core::world::objects::scene::drawn(&world, id));
        assert_eq!(paragon_core::world::objects::scene::scene_alpha(&world, id), 0.0);
    }

    /// 0x0074FF0F `MOVZX EDX, AL` then the call with no test: a clear flag goes through `SetIsBodyBag(0)` too, the flag 0 and
    /// the placeable shown at once, a bag hidden before the load included.
    #[test]
    fn load_from_struct_0x0074fe30_a_clear_body_bag_flag_shows_the_placeable() {
        let (mut world, id) = placeable_in_world();
        paragon_core::world::objects::placeables::set_is_body_bag(&mut world, id, 1);
        let saved = SavedPlaceable {
            active: true,
            body_bag: false,
            ..Default::default()
        };
        apply_placeable(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::placeables::IS_BODY_BAG),
            Some(0)
        );
        assert!(paragon_core::world::objects::scene::drawn(&world, id));
        assert_eq!(paragon_core::world::objects::scene::scene_alpha(&world, id), 1.0);
    }

    /// 0x0074FE62: the saved state (0x3EE4) is stored as the current state (+0x658), not set through SetPlaceableState: no
    /// transition is begun.
    #[test]
    fn load_from_struct_0x0074fe30_the_state_is_stored_without_a_transition() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            state: 2,
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::PLACEABLE_STATE),
            Some(2)
        );
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::PLACEABLE_TRANSITION),
            None
        );
    }

    /// SetMaxHealth (slot 0x12C) with 0x3F7C and SetCurrentHealth (slot 0x124) with 0x3F7B: the saved maximum and health.
    #[test]
    fn load_from_struct_0x0074fe30_the_saved_health_and_maximum_come_back() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 20.0,
            max_health: 50.0,
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "health"), Some(20));
        assert_eq!(state_of(&world, id, "max_health"), Some(50));
    }

    /// SetObjectInteractive with 0x3EE6 (0x0074FEEB) comes after SetCurrentHealth: a saved health of 0 on an empty placeable
    /// does not leave it not interactive where the save says it is useable, and a not-useable one stays so.
    #[test]
    fn load_from_struct_0x0074fe30_interactive_is_the_saved_useable_after_the_health() {
        for useable in [true, false] {
            let (world, id) = placeable_loaded(SavedPlaceable {
                health: 0.0,
                useable,
                ..Default::default()
            });
            assert_eq!(
                state_of(&world, id, "interactive"),
                Some(useable.into()),
                "useable {useable}"
            );
        }
    }

    /// The interactive byte (+0x42C) is taken before the item list's load (0x0075008B) and put back after it (0x007500AD):
    /// a placeable saved as not usable stays so though its items are added.
    #[test]
    fn load_from_struct_0x0074fe30_the_items_leave_the_interactive_flag_as_saved() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            useable: false,
            items: vec![SavedItem {
                template: "x".into(),
                stack: 1,
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(world.get(id).unwrap().inventory.len(), 1);
        assert_eq!(state_of(&world, id, "interactive"), Some(0));
    }

    /// 0x0074FF30: the lootable object (0x40DA, +0x664) is read whatever the body-bag flag: a placeable not flagged keeps it.
    #[test]
    fn load_from_struct_0x0074fe30_the_lootable_object_is_kept_without_the_flag() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            body_bag: false,
            lootable_object: Some(7),
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "body_bag_of"), Some(7));
    }

    /// Rank (0x3F7D), PickLock (0x3F82) and TreasureCategory (0x3F7E) replace the template's.
    #[test]
    fn load_from_struct_0x0074fe30_rank_lock_and_treasure_are_the_saves() {
        let (mut world, id) = placeable_in_world();
        world.get_mut(id).unwrap().state.insert("pick_lock_level", 10);
        let saved = SavedPlaceable {
            active: true,
            rank: 3,
            pick_lock: 40,
            treasure_group: 6,
            ..Default::default()
        };
        apply_placeable(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(state_of(&world, id, "rank"), Some(3));
        assert_eq!(state_of(&world, id, "pick_lock_level"), Some(40));
        assert_eq!(state_of(&world, id, "treasure_category"), Some(6));
    }

    /// 0x0074FFCD: the lootable creature appearance (0x3F81, +0x668) is kept as saved.
    #[test]
    fn load_from_struct_0x0074fe30_the_lootable_appearance_is_kept() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            lootable_appearance: Some(3),
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, paragon_core::world::doors::BODY_BAG_APPEARANCE),
            Some(3)
        );
    }

    /// SetPlotGiver (slot 0x188) with 0x4047, non-zero as 1 (0x00750005 SETNZ).
    #[test]
    fn load_from_struct_0x0074fe30_the_plot_giver_flag_comes_back() {
        for giver in [true, false] {
            let (world, id) = placeable_loaded(SavedPlaceable {
                plot_giver: giver,
                ..Default::default()
            });
            assert_eq!(state_of(&world, id, "plot_giver"), Some(giver.into()));
        }
    }

    /// 0x0075003B: the trap-detected flag (0x3F83, +0x5EC) is the saved byte.
    #[test]
    fn load_from_struct_0x0074fe30_the_trap_detected_flag_comes_back() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            trap_detected: true,
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "trap_detected"), Some(1));
    }

    /// HasField at 0x00750048 and 0x0075006D: the trap's detection (0x3F84) and disarm (0x3F85) difficulties are replaced
    /// only where the record has them; otherwise the template's stay.
    #[test]
    fn load_from_struct_0x0074fe30_trap_difficulties_only_where_saved() {
        let (mut world, id) = placeable_in_world();
        let o = world.get_mut(id).unwrap();
        o.state.insert("trap_detection_difficulty", 5);
        o.state.insert("trap_disarm_difficulty", 6);
        let saved = SavedPlaceable {
            active: true,
            detect_check: Some(9),
            disarm_check: None,
            ..Default::default()
        };
        apply_placeable(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(state_of(&world, id, "trap_detection_difficulty"), Some(9));
        assert_eq!(state_of(&world, id, "trap_disarm_difficulty"), Some(6));
    }

    /// The item list (0x3F5F, the item location's load at 0x007500AB) puts the saved items in the placeable, in order.
    #[test]
    fn load_from_struct_0x0074fe30_the_saved_items_are_held() {
        let item = |id: u32| SavedItem {
            id,
            template: "x".into(),
            stack: 1,
            ..Default::default()
        };
        let (world, id) = placeable_loaded(SavedPlaceable {
            useable: true,
            items: vec![item(500), item(501)],
            ..Default::default()
        });
        assert_eq!(world.get(id).unwrap().inventory, vec![500, 501]);
    }

    /// 0x0074FE50: a record loaded sets the first-entry flag (+0x6D0) to 1, so the placeable's entry into its area sends no
    /// SPAWN (the area's loader marks it, `World::mark_spawned`); with no record (0x0074FE3B, the flag 0 at 0x007500BF) the
    /// first entry sends one.
    #[test]
    fn load_from_struct_0x0074fe30_a_loaded_placeable_sends_no_spawn_and_a_fresh_one_does() {
        let (mut world, id) = placeable_loaded(SavedPlaceable::default());
        world.mark_spawned(id);
        let queued = world.queue_len();
        world.add_to_area(id);
        assert_eq!(world.queue_len(), queued, "loaded: no SPAWN");
        let (mut world, fresh) = placeable_in_world();
        world.get_mut(fresh).unwrap().disabled_events.clear();
        let queued = world.queue_len();
        world.add_to_area(fresh);
        assert_eq!(world.queue_len(), queued + 1, "no record: its SPAWN");
    }

    /// SetMaxHealth (slot 0x12C, 0x00750F70) leaves the current health, and SetCurrentHealth (0x0074E8E0) stores the saved one
    /// with no clamp: a saved health above the saved maximum is kept.
    #[test]
    fn load_from_struct_0x0074fe30_the_saved_health_is_not_clamped_to_the_maximum() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 30.0,
            max_health: 10.0,
            useable: true,
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "health"), Some(30));
        assert_eq!(state_of(&world, id, "max_health"), Some(10));
    }

    /// SetCurrentHealth (slot 0x124, 0x0074E8E0) with a saved 0: a type removed when dead has no walk patch and its shapes
    /// take Items alone; a type that stays keeps both; a saved health above 0 keeps both for either type.
    #[test]
    fn load_from_struct_0x0074fe30_a_saved_dead_placeable_of_a_removed_type_has_no_patch_or_collision() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 0.0,
            useable: true,
            ..Default::default()
        });
        let o = world.get(id).unwrap();
        assert_eq!(paragon_core::world::doors::walk_patch_stamp(o, || true), None);
        assert_eq!(
            paragon_core::world::objects::placeables::placeable_shapes(o, false, false, || true),
            paragon_core::world::objects::placeables::Shapes::Dead
        );
        assert!(paragon_core::world::doors::walk_patch_stamp(o, || false).is_some());
        assert_eq!(
            paragon_core::world::objects::placeables::placeable_shapes(o, false, false, || false),
            paragon_core::world::objects::placeables::Shapes::Own
        );
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: 5.0,
            useable: true,
            ..Default::default()
        });
        let o = world.get(id).unwrap();
        assert!(paragon_core::world::doors::walk_patch_stamp(o, || true).is_some());
        assert_eq!(
            paragon_core::world::objects::placeables::placeable_shapes(o, false, false, || true),
            paragon_core::world::objects::placeables::Shapes::Own
        );
    }

    /// HasField at 0x0074FFB1: with no corpse appearance in the record (0x3F81), the one the placeable had stays.
    #[test]
    fn load_from_struct_0x0074fe30_no_saved_lootable_appearance_keeps_the_one_it_had() {
        let (mut world, id) = placeable_in_world();
        world
            .get_mut(id)
            .unwrap()
            .state
            .insert(paragon_core::world::doors::BODY_BAG_APPEARANCE, 4);
        let saved = SavedPlaceable {
            active: true,
            lootable_appearance: None,
            ..Default::default()
        };
        apply_placeable(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(
            state_of(&world, id, paragon_core::world::doors::BODY_BAG_APPEARANCE),
            Some(4)
        );
    }

    /// 0x0074FF3C: with no lootable object in the record, the corpse link the placeable had stays.
    #[test]
    fn load_from_struct_0x0074fe30_no_saved_lootable_object_keeps_the_link() {
        let (mut world, id) = placeable_in_world();
        world.get_mut(id).unwrap().state.insert("body_bag_of", 9);
        let saved = SavedPlaceable {
            active: true,
            lootable_object: None,
            ..Default::default()
        };
        apply_placeable(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(state_of(&world, id, "body_bag_of"), Some(9));
    }

    /// 0x0075003B stores the byte as +0x5EC with no `ForScript_SetTrapDetected` (0x0074FBD0): a trap saved undetected is
    /// undetected after the load though the template's was detected.
    #[test]
    fn load_from_struct_0x0074fe30_a_saved_undetected_trap_is_undetected() {
        let (mut world, id) = placeable_in_world();
        world.get_mut(id).unwrap().state.insert("trap_detected", 1);
        let saved = SavedPlaceable {
            active: true,
            trap_detected: false,
            ..Default::default()
        };
        apply_placeable(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(state_of(&world, id, "trap_detected"), Some(0));
    }

    /// SetIsBodyBag (0x0074FF15) after SetObjectInteractive (0x0074FEEB): a body bag saved usable is flagged, hidden and
    /// still usable.
    #[test]
    fn load_from_struct_0x0074fe30_a_usable_body_bag_stays_usable() {
        let (world, id) = placeable_loaded(SavedPlaceable {
            body_bag: true,
            useable: true,
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, paragon_core::world::objects::placeables::IS_BODY_BAG),
            Some(1)
        );
        assert_eq!(state_of(&world, id, "interactive"), Some(1));
    }

    /// A world with an area and one creature in it, the object a save's creature record is restored onto.
    fn creature_in_area() -> (World, u32, u32) {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
        let id = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
        (world, id, area)
    }

    /// `CCCreature::LoadFromStruct` (0x006BE980) runs the common object read first (CALL 0x00698ED0 at 0x006BE9FB): the
    /// creature comes back where it was saved, with its saved Plot, team and variables.
    #[test]
    fn load_from_struct_0x006be980_reads_the_common_fields_first() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            position: [1.0, 2.0, 3.0],
            plot: true,
            team: 5,
            vars: vec![Var {
                name: "SAVED".into(),
                value: VarValue::Int(4),
            }],
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        let o = world.get(id).unwrap();
        assert_eq!(o.position, paragon_core::math::Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((o.state.get("plot"), o.state.get("team")), (Some(&1), Some(&5)));
        assert_eq!(o.locals.ints.get("SAVED"), Some(&4));
    }

    /// 0x006BEA6D: a creature saved ACTIVE (1) or LOCKED_ACTIVE (7) comes back active though saved inactive; saved
    /// AVAILABLE (2), or with no state (0), it keeps the Active it was saved with.
    #[test]
    fn load_from_struct_0x006be980_an_active_follower_comes_back_active() {
        for (state, active) in [(1, true), (7, true), (2, false), (0, false)] {
            let (mut world, id, _) = creature_in_area();
            let saved = SavedCreature {
                active: false,
                follower_state: state,
                ..Default::default()
            };
            apply_creature(&mut Functions::new(&mut world), id, &saved);
            assert_eq!(world.get(id).unwrap().active, active, "state {state}");
        }
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            active: true,
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        assert!(world.get(id).unwrap().active, "a saved Active stays");
    }

    /// 0x006BEB09: a set non-party byte (0x3F97) makes the creature a non-party follower (AddNonPartyFollower).
    #[test]
    fn load_from_struct_0x006be980_a_non_party_byte_lists_the_creature() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            active: true,
            non_party: true,
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        assert!(paragon_core::game::party::membership::is_non_party_follower(&world, id));
    }

    /// 0x006BEEF3 to 0x006BEF54: each saved class and rank goes through SetClassRank in the list's order, so a later 0 takes
    /// out the class an earlier entry gave.
    #[test]
    fn load_from_struct_0x006be980_class_ranks_go_through_set_class_rank_in_order() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            class_ranks: vec![(1, 3), (2, 4), (1, 0)],
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(world.get(id).unwrap().creature.class_ranks, [(2, 4)]);
    }

    /// 0x006BF60E and 0x006BF644: a saved pool name makes the creature's pool reference, and the saved available byte sets it.
    #[test]
    fn load_from_struct_0x006be980_a_pool_name_makes_the_reference_and_its_byte_sets_it() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            pool_name: "pool_a".into(),
            pool_available: Some(false),
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        let pool = world.get(id).unwrap().creature.pool.as_ref().expect("a pool reference");
        assert_eq!(pool.name, "pool_a");
        assert!(!world.get_pool_available(id));
    }

    /// 0x006BEDE5 and 0x006BF6D8: ItemsScaled (+0xCC4) and TimeSinceDeath (+0xC88) come back as saved.
    #[test]
    fn load_from_struct_0x006be980_items_scaled_and_time_since_death_come_back() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            items_scaled: true,
            time_since_death: 1500,
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        let o = world.get(id).unwrap();
        assert!(o.creature.items_scaled);
        assert_eq!(o.creature.decay.dead_ms, 1500.0);
    }

    /// 0x006BF0A9: SavegamePlayerSoundSet goes through SetSoundSet without the default flag: the set is the saved one, and the
    /// default stays the template's.
    #[test]
    fn load_from_struct_0x006be980_the_saved_sound_set_is_set_without_the_default() {
        let (mut world, id, _) = creature_in_area();
        paragon_core::world::creature::load_sound_set(&mut world, id, "template_set");
        let saved = SavedCreature {
            sound_set: "saved_set".into(),
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        assert_eq!(paragon_core::world::creature::sound_set(&world, id), "saved_set");
        assert_eq!(
            world
                .get(id)
                .unwrap()
                .strings
                .get("default_sound_set")
                .map(String::as_str),
            Some("template_set")
        );
    }

    /// 0x006BEB97 then 0x006BEB9E: the saved stats are loaded, then UpdateCanLevelUp runs over them: saved attribute points
    /// (property 34) leave the creature able to level up.
    #[test]
    fn load_from_struct_0x006be980_the_stats_load_then_update_can_level_up() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            has_stats: true,
            stats: vec![daolib_sys::save::Stat {
                property: 34,
                base: 2.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        assert!(world.interface.can_level_up.contains(&id));
    }

    /// 0x006BEE41 and 0x006BEE79: the saved racial type and Interactive are the creature's after the load.
    #[test]
    fn load_from_struct_0x006be980_race_and_interactive_come_back() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            race: 3,
            interactive: true,
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        let o = world.get(id).unwrap();
        assert_eq!((o.state.get("race"), o.state.get("interactive")), (Some(&3), Some(&1)));
    }

    /// 0x006BEBA9 to 0x006BEBCF: with a death effect among the restored effects and health above 0, SetCurrentHealth(0)
    /// runs: the creature comes back dead. Without one it lives.
    #[test]
    fn load_from_struct_0x006be980_a_death_effect_leaves_the_creature_dead() {
        let (mut world, id, _) = creature_in_area();
        apply_creature(&mut Functions::new(&mut world), id, &SavedCreature::default());
        assert!(!world.creature_dead(id));
        let saved = SavedCreature {
            effects: vec![SavedEffect {
                duration_type: paragon_core::game::effects::DURATION_DEATH,
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        assert!(world.creature_dead(id));
    }

    /// 0x006BEC1B, 0x006BEC55 and 0x006BEC89: the saved sub-state, locked flag and follow-leader flag are the follower's, a
    /// creature its restored follower state (0x006BEAA1) put in the pool, whose follower-map entry ForScript_SetFollowerSubState
    /// (0x00632880) writes.
    #[test]
    fn load_from_struct_0x006be980_the_follower_sub_state_locked_and_follow_come_back() {
        let (mut world, id, _) = creature_in_area();
        paragon_core::game::party::membership::set_follower_state(&mut world, id, 2); // AVAILABLE, as the caller restores it first
        let saved = SavedCreature {
            follower_substate: 4,
            follower_locked: true,
            follower_follow: false, // a fresh entry's is 1 (0x0063A0D5): the saved 0 is what shows the write
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        let o = world.get(id).unwrap();
        assert_eq!(
            (
                o.state.get("follower_substate"),
                o.state.get("follower_locked"),
                o.state.get("follow_party_leader")
            ),
            (Some(&4), Some(&1), Some(&0))
        );
    }

    /// 0x006BEC1B, 0x006BEC55 and 0x006BEC89: a creature outside the pool has no follower-map entry, so
    /// ForScript_SetFollowerSubState (0x00632880), ForScript_SetFollowerLocked (0x00632950) and ForScript_SetFollowPartyLeader
    /// (0x00632A20) keep none of its saved sub-state, locked flag and follow flag (0x006328C3, 0x00632993, 0x00632A63).
    #[test]
    fn load_from_struct_0x006be980_a_creature_outside_the_pool_keeps_no_sub_state() {
        let (mut world, id, _) = creature_in_area();
        let saved = SavedCreature {
            follower_substate: 4,
            follower_locked: true,
            follower_follow: false,
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        let o = world.get(id).unwrap();
        assert_eq!(o.state.get("follower_substate"), None);
        assert_eq!(o.state.get("follower_locked"), None);
        assert_eq!(o.state.get("follow_party_leader"), None);
    }

    /// 0x006BEEA1: the saved Controllable byte goes through ForScript_SetControllable (0x006A5F40): the flag is stored as
    /// saved, and the selected creature saved uncontrollable is deselected, control going to a living controllable member.
    #[test]
    fn load_from_struct_0x006be980_controllable_goes_through_set_controllable() {
        let (mut world, id, area) = creature_in_area();
        for (saved, state) in [(true, 1), (false, 0)] {
            let saved = SavedCreature {
                controllable: saved,
                ..Default::default()
            };
            apply_creature(&mut Functions::new(&mut world), id, &saved);
            assert_eq!(world.get(id).unwrap().state.get("controllable"), Some(&state));
        }
        let hero = world.hero();
        let member = world.add(ObjectType::Creature, "m", "m", area, paragon_core::math::Vec3::ZERO);
        paragon_core::game::party::membership::set_follower_state(&mut world, member, 1);
        paragon_core::game::party::selection::set_selection(&mut world, hero, false);
        assert_eq!(paragon_core::game::party::selection::controlled(&world), hero);
        apply_creature(&mut Functions::new(&mut world), hero, &SavedCreature::default());
        assert_eq!(paragon_core::game::party::selection::controlled(&world), member);
    }

    /// 0x006BF699: SavegameCreatureNoPermDeath (+0xBD8) comes back as saved.
    #[test]
    fn load_from_struct_0x006be980_no_perm_death_comes_back() {
        for (saved, state) in [(true, 1), (false, 0)] {
            let (mut world, id, _) = creature_in_area();
            let saved = SavedCreature {
                no_perm_death: saved,
                ..Default::default()
            };
            apply_creature(&mut Functions::new(&mut world), id, &saved);
            assert_eq!(world.get(id).unwrap().state.get("no_perm_death"), Some(&state));
        }
    }

    /// A creature saved shapechanged (the bear's row 9, its own 3 as SavegameAppearanceOriginalType) comes back as the
    /// bear, with its own row kept for SetAppearanceType(-1).
    #[test]
    fn the_original_appearance_comes_back() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let saved = SavedCreature {
            appearance: daolib_sys::save::SavedAppearance {
                kind: Some(9),
                original: Some(3),
                ..Default::default()
            },
            ..Default::default()
        };
        apply_creature(&mut Functions::new(&mut world), id, &saved);
        let o = world.get(id).unwrap();
        assert_eq!((o.appearance, o.creature.original_appearance), (9, Some(3)));
    }

    /// A creature made in an empty world and given `saved` by `apply_creature`.
    fn appearance_loaded(saved: &SavedCreature) -> (World, u32) {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let mut f = Functions::new(&mut world);
        apply_creature(&mut f, id, saved);
        (world, id)
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): with the type in the save and no races table to read, the original type is
    /// the type itself (`GetInt` leaves 0, `JNZ` at 0x0074A925 not taken).
    #[test]
    fn load_from_struct_0x0074a890_original_is_the_type_where_the_race_gives_0() {
        let saved = SavedCreature {
            appearance: daolib_sys::save::SavedAppearance {
                kind: Some(9),
                ..Default::default()
            },
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&saved);
        let o = world.get(id).unwrap();
        assert_eq!(o.appearance, 9);
        assert_eq!(o.creature.original_appearance, Some(9));
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the gender goes through `SetGender` (0x0074A99A): 1 to 3 kept, any other 1.
    #[test]
    fn load_from_struct_0x0074a890_gender_goes_through_set_gender() {
        for (saved_gender, kept) in [(1, 1), (2, 2), (3, 3), (0, 1), (4, 1)] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    gender: Some(saved_gender),
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(
                world.get(id).unwrap().state.get("gender").copied(),
                Some(kept),
                "{saved_gender}"
            );
        }
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): a save without the gender leaves the creature's as it was (`HasField`,
    /// 0x0074A97D).
    #[test]
    fn load_from_struct_0x0074a890_no_gender_leaves_it() {
        let (world, id) = appearance_loaded(&SavedCreature::default());
        assert_eq!(world.get(id).unwrap().state.get("gender"), None);
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the gore goes through `SetGore` (0x0074A9D1): kept within 0 and 1, NaN 1.
    #[test]
    fn load_from_struct_0x0074a890_gore_goes_through_set_gore() {
        for (saved_gore, kept) in [(0.5, 0.5), (2.0, 1.0), (-1.0, 0.0), (f32::NAN, 1.0)] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    gore: saved_gore,
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(world.get(id).unwrap().gore, kept, "{saved_gore}");
        }
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the decapitated byte is kept as a bool (`SETNZ` at 0x0074AA00).
    #[test]
    fn load_from_struct_0x0074a890_keeps_the_decapitated_byte() {
        for decapitated in [false, true] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    decapitated,
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(world.get(id).unwrap().creature.decapitated, decapitated);
        }
    }

    /// The name `CAppearance::SaveToStruct` (0x00748E90) writes at 0x3FC8 is read back by `LoadFromStruct` (0x0074A890)
    /// through `SetMorphName` (0x0074AAF6): a saved name is the creature's, cut before its first '.'.
    #[test]
    fn appearance_save_to_struct_0x00748e90_a_saved_head_morph_name_is_the_creatures_after_a_load() {
        for (written, kept) in [("dm_saved", "dm_saved"), ("dm_saved.mor", "dm_saved")] {
            let saved = SavedCreature {
                appearance: daolib_sys::save::SavedAppearance {
                    morph_name: written.into(),
                    ..Default::default()
                },
                ..Default::default()
            };
            let (world, id) = appearance_loaded(&saved);
            assert_eq!(world.get(id).unwrap().creature.morph_name, kept);
        }
    }

    /// The empty name `CAppearance::SaveToStruct` (0x00748E90) leaves for a head named "Head_Morph", or writes for a head
    /// with no name, changes nothing at the load (`LoadFromStruct` 0x0074A890, the length test at 0x0074AAC8): the
    /// creature keeps the name its template gave it.
    #[test]
    fn appearance_save_to_struct_0x00748e90_an_empty_saved_name_leaves_the_templates() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        world.get_mut(id).unwrap().creature.morph_name = "dm_template".into();
        let mut f = Functions::new(&mut world);
        apply_creature(&mut f, id, &SavedCreature::default());
        assert_eq!(world.get(id).unwrap().creature.morph_name, "dm_template");
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): the saved heraldry list gives each of the seven slots its byte, slot `i`
    /// element `i` (0x0074AA50 to 0x0074AA74).
    #[test]
    fn load_from_struct_0x0074a890_restores_the_heraldry_list() {
        let saved = SavedCreature {
            appearance: daolib_sys::save::SavedAppearance {
                heraldry: vec![1, 2, 3, 4, 5, 6, 7],
                ..Default::default()
            },
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&saved);
        assert_eq!(
            world.get(id).unwrap().creature.slot_looks.saved_heraldry(),
            [1, 2, 3, 4, 5, 6, 7]
        );
    }

    /// The creature's load reaches `CAppearance::LoadFromStruct` (0x006BF007) after its equipment (0x006BEF69): the saved
    /// heraldry list wins over the byte the chest's equip wrote in its appearance slot (inventory slot 4, appearance slot 0).
    #[test]
    fn load_from_struct_0x0074a890_heraldry_list_comes_after_the_equips() {
        let chest = SavedItem {
            template: "chest".into(),
            position: [4.0, 0.0, 0.0],
            heraldry: Some(9),
            stack: 1,
            ..Default::default()
        };
        let without_list = SavedCreature {
            equipment: vec![chest.clone()],
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&without_list);
        assert_eq!(
            world.get(id).unwrap().creature.slot_looks.heraldry[0],
            Some(9),
            "the equip writes the slot"
        );
        let with_list = SavedCreature {
            equipment: vec![chest],
            appearance: daolib_sys::save::SavedAppearance {
                heraldry: vec![1, 2, 3, 4, 5, 6, 7],
                ..Default::default()
            },
            ..Default::default()
        };
        let (world, id) = appearance_loaded(&with_list);
        assert_eq!(world.get(id).unwrap().creature.slot_looks.heraldry[0], Some(1));
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): a save with the appearance type and no original type has the original derived from
    /// the races table's Appearance column at the race (0x0074A910), the type itself where that is 0; a saved original of 0 is
    /// ignored (the `JZ` at 0x0074A965).
    #[test]
    fn the_original_appearance_is_derived_from_the_race_when_the_save_has_none() {
        /// Fixture: a race the save names, which the load does not use.
        const RACE: i32 = 3;
        /// Fixture: the races table's appearance for index `APPEARANCE_RACE_INDEX`.
        const RACE_APPEARANCE: i32 = 40;
        /// Fixture: the saved appearance type.
        const TYPE: i32 = 9;
        /// Fixture: a saved original type.
        const SAVED_ORIGINAL: i32 = 5;
        struct Races;
        impl paragon_core::world::game::Data for Races {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == RACES_TABLE && column == "Appearance" && row == APPEARANCE_RACE_INDEX)
                    .then_some(RACE_APPEARANCE)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let load = |race: i32, original: Option<i32>| {
            let mut world = World::default();
            let id = world.add(
                ObjectType::Creature,
                "c",
                "c",
                paragon_core::scripting::value::OBJECT_INVALID,
                paragon_core::math::Vec3::ZERO,
            );
            let saved = SavedCreature {
                race,
                appearance: daolib_sys::save::SavedAppearance {
                    kind: Some(TYPE),
                    original,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut f = Functions::new(&mut world);
            f.data = Some(&Races);
            apply_creature(&mut f, id, &saved);
            world.get(id).unwrap().creature.original_appearance
        };
        assert_eq!(load(RACE, None), Some(RACE_APPEARANCE));
        assert_eq!(load(RACE, Some(0)), Some(RACE_APPEARANCE));
        assert_eq!(load(RACE, Some(SAVED_ORIGINAL)), Some(SAVED_ORIGINAL));
    }

    #[test]
    fn the_quick_bars_come_back_by_bar_and_number() {
        let mut world = World::default();
        let hero = world.add_as(
            Some(7),
            ObjectType::Creature,
            "player",
            "player",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let slot = |bar, number, ability, tag: &str| daolib_sys::save::Quickslot {
            ability,
            item_tag: tag.into(),
            template: String::new(),
            number: Some(number),
            bar,
        };
        let saved = SavedCreature {
            has_quickbar: true,
            current_quickbar: 1,
            quickbar_locked: true,
            quickslots: vec![
                slot(0, 4, 11, ""),
                slot(0, 4, 12, ""),
                slot(1, 9, 100071, ""),
                slot(0, 6, 200203, "gen_im_missing"),
                slot(1, 7, 200203, "gen_im_missing"),
            ],
            ..Default::default()
        };
        restore_quickbars(&mut world, hero, &saved);
        let bar = &world.interface.quickbars[&hero];
        assert_eq!(bar.current, 1);
        assert!(bar.locked);
        let of = |k| bar.slots.get(&k).map(|s| (s.ability, s.item));
        assert_eq!(
            of((0, 4)),
            Some((11, paragon_core::scripting::value::OBJECT_INVALID)),
            "the first of a key is kept"
        );
        assert_eq!(of((1, 9)).map(|s| s.0), Some(100071));
        assert_eq!(
            of((0, 6)),
            Some((200203, paragon_core::scripting::value::OBJECT_INVALID)),
            "an item not held: kept"
        );
        assert_eq!(bar.slots[&(0, 6)].tag, "gen_im_missing", "with its copies");
        assert!(!bar.slots[&(0, 4)].is_item(), "an ability's slot has no copies");
        assert!(
            !bar.slots.contains_key(&(0, 0)),
            "slots keep their numbers, not their order"
        );
        // Greyed on the current bar (1): the has-item test, first of CanUseAbility's, whatever the tables.
        let usable = {
            let mut f = paragon_core::scripting::functions::Functions::new(&mut world);
            f.data = Some(&ItemAbility);
            paragon_core::gui::quickbar::quickslot_usable(&mut f, hero, 7, None)
        };
        assert_eq!(usable, Err(Some(paragon_core::game::combat::ability::REASON_NO_ITEM)));
        // Written back with its copies (the writer 0x0062B1E0), the slot number always.
        let written = crate::save::capture::quickslots_of(&world, hero);
        let gone = written.iter().find(|q| (q.bar, q.number) == (0, Some(6))).unwrap();
        assert_eq!((gone.ability, gone.item_tag.as_str()), (200203, "gen_im_missing"));
        let other = world.add_as(
            Some(8),
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        restore_quickbars(&mut world, other, &SavedCreature::default());
        assert!(!world.interface.quickbars.contains_key(&other));
    }

    /// The saved queue comes due from the loading world's clock, as far on as it was from the save's
    /// world timer; a script event keeps its data and script, a bare engine event is left out.
    #[test]
    fn a_saved_event_comes_due_as_far_from_the_load_as_from_the_save() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.world_timer = (450_162, 2_000_000);
        let script = |kind| {
            Some(daolib_sys::save::SavedScriptEvent {
                kind,
                creator: 7,
                target: 9,
                script: "gen00pt_test".into(),
                data: daolib_sys::save::DataArrays {
                    floats: vec![1.013],
                    ..Default::default()
                },
            })
        };
        let event = |time, script| daolib_sys::save::SavedEvent {
            kind: "ESCR".into(),
            day: 450_162,
            time,
            caller: 7,
            target: 9,
            id: 10,
            script,
        };
        // (An ESCR entry always has its script: `CAIEvent::GetSaveStructType` 0x0079BDF0 answers ESCR for type 10 only, and a
        // plain event of any other id is now kept, not dropped.)
        save.events = vec![event(2_002_500, script(81))];
        let mut world = World::default();
        world.now = 50.0;
        world.set_clocks(save.world_timer.0, save.world_timer.1, 0.0);
        restore_events(&mut world, &save);
        assert_eq!(world.queue_len(), 1);
        world.now = 52.4;
        assert!(world.next_due().is_none());
        world.now = 52.6;
        let due = world.next_due().expect("due 2.5 s after the load");
        assert_eq!((due.event.kind, due.event.creator, due.event.target), (81, 7, 9));
        assert_eq!(due.event.floats, vec![1.013]);
        assert_eq!(due.script.as_deref(), Some("gen00pt_test"));
    }

    /// An engine event 24 is loaded into the world's one queue (`AIMaster::Load` 0x0064AAD0) and written back with its id and
    /// data in queue order (`CAIEvent::WriteToSave` 0x0079BF10), beside the script events and as one list.
    #[test]
    fn an_engine_event_24_is_written_back_in_queue_order_with_its_data() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.world_timer = (450_162, 2_000_000);
        let payload = |kind, floats: Vec<f32>, objects: Vec<u32>| {
            Some(daolib_sys::save::SavedScriptEvent {
                kind,
                creator: 7,
                target: 9,
                script: String::new(),
                data: daolib_sys::save::DataArrays {
                    floats,
                    objects,
                    ..Default::default()
                },
            })
        };
        let event = |id, time, script| daolib_sys::save::SavedEvent {
            kind: "ESCR".into(),
            day: 450_162,
            time,
            caller: 7,
            target: 9,
            id,
            script,
        };
        save.events = vec![
            event(10, 2_001_000, payload(81, vec![1.5], Vec::new())),
            event(24, 2_002_000, payload(1001, vec![1.0, 2.0, 3.0], vec![42])),
        ];
        let mut world = World::default();
        world.now = 50.0;
        world.set_clocks(450_162, 2_000_000, 0.0);
        restore_events(&mut world, &save);
        assert_eq!(world.queue_len(), 2, "one queue holds both");
        let written = crate::save::capture::events_of(&world);
        assert_eq!(written.len(), 2);
        assert_eq!((written[0].id, written[0].kind.as_str()), (10, "ESCR"));
        let (e, s) = (&written[1], written[1].script.as_ref().expect("its data"));
        assert_eq!((e.id, e.kind.as_str(), e.target), (24, "EBAS", 9));
        assert_eq!((e.day, e.time), (450_162, 2_002_000));
        assert_eq!((s.kind, s.creator, s.target), (1001, 7, 9));
        assert_eq!(
            (s.data.floats.as_slice(), s.data.objects.as_slice()),
            (&[1.0, 2.0, 3.0][..], &[42][..])
        );
    }

    /// A new game's first transition leaves no area (the hero is in none): the save tree must still be there for the
    /// area entered to read.
    #[test]
    fn leaving_no_area_keeps_the_save_tree() {
        let mut world = bevy::ecs::world::World::new();
        world.init_resource::<crate::scripting::ScriptWorld>();
        world.init_resource::<SaveTree>();
        assert!(leave_areas(&mut world, &[]).is_empty());
        assert!(world.get_resource::<SaveTree>().is_some());
    }

    /// An area's store is let go when the area is left: it is saved once and made again from that one on each return, not
    /// kept beside it (stores doubled with each visit).
    #[test]
    fn a_store_does_not_double_when_an_area_is_left_again() {
        let mut bevy_world = bevy::ecs::world::World::new();
        bevy_world.init_resource::<crate::scripting::ScriptWorld>();
        bevy_world.init_resource::<SaveTree>();
        let area_id;
        {
            let w = &mut bevy_world.resource_mut::<crate::scripting::ScriptWorld>().0;
            let area = w.add(
                ObjectType::Area,
                "tst_area",
                "tst_area",
                0,
                paragon_core::math::Vec3::ZERO,
            );
            area_id = area;
            let hero = w.hero();
            w.get_mut(hero).unwrap().area = area;
            w.add(
                ObjectType::Store,
                "store_tst",
                "store_tst",
                area,
                Vec3::new(4.0, 5.0, 0.0).core(),
            );
        }
        assert_eq!(leave_areas(&mut bevy_world, &[area_id]), ["tst_area"]);
        let tree = bevy_world.resource::<SaveTree>();
        assert_eq!(tree.area("tst_area").expect("written").stores.len(), 1);
        let w = &bevy_world.resource::<crate::scripting::ScriptWorld>().0;
        assert!(
            w.ids()
                .into_iter()
                .all(|id| w.get(id).is_none_or(|o| o.kind != ObjectType::Store)),
            "the store is let go with its area {area_id}"
        );
    }

    /// A cheat used stays used (SetCheatUsedFlag 0x00643570, VERS 16007): the flag a save carries comes back on a load and
    /// goes into the next save, and a save written before the field existed (no key in its JSON) had none.
    #[test]
    fn the_cheat_flag_survives_a_save_and_a_load() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        let mut world = World::default();
        restore_cheat(&mut world, &save);
        assert!(!world.interface.cheat_used);
        world.interface.cheat_used = true;
        save.cheat_used = world.interface.cheat_used;
        let json = serde_json::to_string(&save).unwrap();
        let read: Save = serde_json::from_str(&json).unwrap();
        let mut again = World::default();
        restore_cheat(&mut again, &read);
        assert!(again.interface.cheat_used);
        // A save of Paragon's before the field: the key is absent.
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value.as_object_mut().unwrap().remove("cheat_used");
        let old: Save = serde_json::from_value(value).unwrap();
        assert!(!old.cheat_used);
    }

    /// The corpse decay's total time is the save's (command 702's value, 16499), the default where the save has none.
    #[test]
    fn the_saved_decay_total_is_restored() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        let mut world = World::default();
        restore_decay(&mut world, &save);
        assert_eq!(world.decay.total_ms, 60_000.0);
        save.campaign.creature_time_before_decay = Some(90_000);
        restore_decay(&mut world, &save);
        assert_eq!(world.decay.total_ms, 90_000.0);
    }

    /// An area left in this game is written without its commands, as the engine's kept area has none (SAVES.md); a store of it
    /// is let go with the rest, or it would be made again beside the saved one on each return.
    #[test]
    fn an_area_left_returns_without_its_commands() {
        let command = daolib_sys::save::SavedCommand {
            kind: 13,
            ..Default::default()
        };
        let mut tree = SaveTree::default();
        tree.write(SavedArea {
            tag: "TST100AR".into(),
            creatures: vec![SavedCreature {
                commands: vec![command.clone()],
                current_command: Some(command.clone()),
                ..Default::default()
            }],
            ..Default::default()
        });
        let entered = tree.area("tst100ar").expect("written");
        assert!(entered.creatures[0].commands.is_empty() && entered.creatures[0].current_command.is_none());
        assert!(tree.area("other").is_none());
    }

    /// The party-wide properties are the hero's record alone (SavegameHeroicPartyStatList 16352): Lyna/Slot_10's property 2001
    /// (index 1) reads 1589 from any creature in the game; read from the save and written back. Skipped without the save.
    #[test]
    fn the_party_wide_properties_come_from_the_heroes_record() {
        let Some(path) = daolib_sys::save::find_save("Lyna/Slot_10") else {
            return;
        };
        let save = daolib_sys::save::Save::open(&path).expect("save");
        let saved = save
            .hero
            .heroic_party_stats
            .iter()
            .find(|s| s.property == 1)
            .expect("index 1 (2001) in the hero's record");
        assert_eq!(saved.base, 1589.0);
        assert!(
            save.party.pool.iter().all(|m| m.heroic_party_stats.is_empty()),
            "no other record holds it"
        );
        let mut world = World::default();
        for s in &save.hero.heroic_party_stats {
            paragon_core::world::properties::restore_party_property(&mut world, s.property, s.base);
        }
        assert!(paragon_core::world::properties::party_properties_saved(&world).contains(&(1, 1589.0)));
        // Written back by capture for the hero only.
        let again =
            crate::save::capture::capture(&world, None, &SaveTree::default(), &Default::default(), &|_, _| None)
                .expect("capture");
        assert!(
            again
                .hero
                .heroic_party_stats
                .iter()
                .any(|s| s.property == 1 && s.base == 1589.0)
        );
        assert!(again.party.pool.iter().all(|m| m.heroic_party_stats.is_empty()));
    }

    /// #303: a dual-wielding hero restored from a save takes Dual-Weapon Finesse's attack and defense +5 back from its
    /// restored weapons, as the equipment loader's on-equip does in the game (`restore_passives`). Over the player's
    /// `PARAGON_LOAD_TEST=<character>/<slot>` with `PARAGON_ADDINS` (Lyna/Slot_10: the game's own reading after the load,
    /// attack 90.5 and defense 89, in `PARAGON_LOAD_TEST_EXPECT="90.5,89"`).
    #[test]
    #[ignore = "reads the install and the player's save"]
    fn a_saved_dual_wielder_has_its_conditional_passives() {
        let Ok(name) = std::env::var("PARAGON_LOAD_TEST") else {
            return;
        };
        let path = daolib_sys::save::find_save(&name).expect("no such save");
        let save = daolib_sys::save::Save::open(&path).expect("save");
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        // The add-ins' plain copies (PARAGON_ADDINS) and the player's AddIns.xml, as main.rs builds the index: the hero's
        // weapons are an add-in's.
        let copies = std::env::var_os("PARAGON_ADDINS").map(std::path::PathBuf::from);
        let documents = daolib_sys::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
        let cache = std::env::temp_dir().join("paragon-index");
        let install =
            daolib_sys::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), copies.as_deref())
                .expect("index");
        let mut world = World::default();
        let hero = world.add_as(
            Some(save.hero.id),
            ObjectType::Creature,
            "player",
            &save.hero.template,
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::from_array(save.hero.position),
        );
        crate::scripting::install_data::with_install_data(&mut world, &install, |f| {
            apply_creature(f, hero, &save.hero)
        });
        let (attack, defense) = (
            paragon_core::world::properties::property(&world, hero, 9, 1),
            paragon_core::world::properties::property(&world, hero, 10, 1),
        );
        println!(
            "attack {attack} defense {defense}, condition {:?}",
            world.get(hero).unwrap().creature.passive_condition
        );
        if let Ok(expect) = std::env::var("PARAGON_LOAD_TEST_EXPECT") {
            let v: Vec<f32> = expect.split(',').filter_map(|t| t.parse().ok()).collect();
            assert_eq!((attack, defense), (v[0], v[1]));
        }
    }

    fn file_trigger(tag: &str, kind: i32, at: [f32; 3]) -> crate::world::area::Trigger {
        crate::world::area::Trigger {
            placed: placed_of(
                tag.into(),
                tag.into(),
                at,
                [0.0, 0.0, 0.0, 1.0],
                true,
                SavedObject::Waypoint(SavedWaypoint::default()),
            ),
            kind,
            class: paragon_core::world::area::trigger_type_of(kind),
            script: String::new(),
            outline: Vec::new(),
            geometry: Vec::new(),
            reverb: String::new(),
            sounds: Vec::new(),
            music: Default::default(),
            saved_music: None,
        }
    }

    fn file_area() -> Area {
        let mut area = Area {
            triggers: vec![
                file_trigger("trig_first", -1, [1.0, 1.0, 0.0]),
                file_trigger("trig_third_door", -1, [30.0, -48.0, 0.0]),
                file_trigger("reverb_hall", 4, [0.0, 0.0, 0.0]),
            ],
            waypoints: vec![
                file_trigger("wp_kept", -1, [2.0, 2.0, 0.0]).placed,
                file_trigger("wp_gone", -1, [3.0, 3.0, 0.0]).placed,
            ],
            sounds: vec![daolib_sys::AreaSound {
                event: "file_sound".into(),
                ..Default::default()
            }],
            ..Area::default()
        };
        for p in area
            .waypoints
            .iter_mut()
            .chain(area.triggers.iter_mut().map(|t| &mut t.placed))
        {
            p.saved = None;
        }
        area
    }

    fn saved_trigger_of(tag: &str, at: [f32; 3]) -> SavedTrigger {
        SavedTrigger {
            tag: tag.into(),
            template: tag.into(),
            position: at,
            orientation: [0.0, 0.0, 0.0, 1.0],
            active: true,
            ..Default::default()
        }
    }

    fn tags(triggers: &[crate::world::area::Trigger]) -> Vec<&str> {
        triggers.iter().map(|t| t.placed.tag.as_str()).collect()
    }

    /// A one-shot trigger that destroyed itself before the save is not made again by its load (#433): the area's triggers
    /// are the save's alone (`CCArea::ReadTriggerList` 0x00687AC0: with a struct, 0x00687B10 `JZ 0x00687d1a` is not taken,
    /// and the save's branch leaves at 0x00687D15 `JMP 0x00687e98`, the .are's TriggerList unread).
    #[test]
    fn a_trigger_destroyed_before_the_save_stays_destroyed() {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![saved_trigger_of("trig_first", [1.0, 1.0, 0.0])],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(tags(&area.triggers), ["trig_first"]);
        assert!(area.triggers[0].placed.saved.is_some());
    }

    /// A saved area's creatures are the save's, keyed as the exe keys them (#438): a save made at importance 1, loaded at
    /// the default graphics detail, keeps its detail creatures (`CCArea::ReadCreatureList` 0x00683820), and one saved
    /// without a tag takes its TemplateResRef (`CCObject::LoadFromStruct` 0x00698ED0 at 0x00699377), never the tag of
    /// the file's creature of that template.
    #[test]
    fn a_saved_areas_creatures_are_the_saves_tagged_by_their_template() {
        let mut area = Area {
            creatures: vec![placed_of(
                "pre200cr_wolf".into(),
                "pre200cr_wolf_t11".into(),
                [0.0; 3],
                [0.0, 0.0, 0.0, 1.0],
                true,
                SavedObject::Waypoint(SavedWaypoint::default()),
            )],
            ..Area::default()
        };
        area.creatures[0].saved = None;
        let saved_creature = |template: &str, importance| SavedCreature {
            template: template.into(),
            importance,
            ..Default::default()
        };
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            min_creature_importance: Some(1),
            creatures: vec![
                saved_creature("pre200cr_wolf", 0),
                saved_creature("pre200cr_squirrel", 1),
            ],
            ..Default::default()
        };
        // GraphicsDetailLevel's default, the 3 `CClientOptions::CClientOptions` (0x005E7DD0) stores at 0x005EBE00.
        overlay_area(&mut area, &saved, 3);
        let kept: Vec<(&str, &str)> = area
            .creatures
            .iter()
            .map(|c| (c.tag.as_str(), c.template.as_str()))
            .collect();
        assert_eq!(
            kept,
            [
                ("pre200cr_wolf", "pre200cr_wolf"),
                ("pre200cr_squirrel", "pre200cr_squirrel")
            ]
        );
    }

    /// The waypoints are the save's, where it left them (`CCArea::ReadWaypointList` 0x0067DE40: the save's branch past
    /// 0x0067DE9C and 0x0067DEC7 `JZ 0x0067df9a`, ending 0x0067DF95 `JMP 0x0067e0aa`): one the save lacks is gone, one it
    /// moved is where it moved it.
    #[test]
    fn the_waypoints_are_the_saves() {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            waypoints: vec![SavedWaypoint {
                id: 7,
                tag: "wp_kept".into(),
                position: [9.0, 9.0, 0.0],
                orientation: [0.0, 0.0, 0.0, 1.0],
                active: true,
                map_note: None,
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let wps: Vec<(&str, Vec3)> = area.waypoints.iter().map(|w| (w.tag.as_str(), w.at)).collect();
        assert_eq!(wps, [("wp_kept", Vec3::new(9.0, 9.0, 0.0))]);
    }

    /// The file's area with two stores of the .are's StoreList, `store_a` and `store_b`.
    fn area_with_file_stores() -> Area {
        let store = |tag: &str| {
            let mut p = file_trigger(tag, -1, [0.0, 0.0, 0.0]).placed;
            p.saved = None;
            p
        };
        Area {
            stores: vec![store("store_a"), store("store_b")],
            ..file_area()
        }
    }

    /// `CCArea::ReadStoreList` (0x0067AC00): with a save struct holding SavegameAreaStores (16017, `PUSH 0x3e91` at
    /// 0x0067AC62) the stores are the save's alone, in its order (0x0067AD2C), and the .are's StoreList is never read
    /// (0x0067AD39 `JMP 0x0067ae2c`).
    #[test]
    fn read_store_list_0x0067ac00_a_saved_area_takes_the_saves_stores_alone() {
        let mut area = area_with_file_stores();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            stores: vec![
                SavedStore {
                    template: "store_b".into(),
                    tag: "store_b".into(),
                    position: [4.0, 5.0, 0.0],
                    ..Default::default()
                },
                SavedStore {
                    template: "store_c".into(),
                    tag: "store_c".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let stores: Vec<(&str, Vec3, bool)> = area
            .stores
            .iter()
            .map(|s| (s.tag.as_str(), s.at, s.saved.is_some()))
            .collect();
        assert_eq!(
            stores,
            [
                ("store_b", Vec3::new(4.0, 5.0, 0.0), true),
                ("store_c", Vec3::ZERO, true)
            ]
        );
        // A stores field present but empty still takes the save's branch (the field's BlockRef is not null at 0x0067AC87,
        // the count 0 leaves at 0x0067AC9E `JBE 0x0067ae2c`): the area has no store, none of the .are's.
        let mut area = area_with_file_stores();
        let empty = daolib_sys::save::SavedArea {
            whole: true,
            ..Default::default()
        };
        overlay_area(&mut area, &empty, 1);
        assert!(area.stores.is_empty());
    }

    /// 0x0067AC00: a save struct without the stores field (0x0067AC87 `JZ 0x0067ad3e`; a save of Paragon's from before its
    /// lists were whole, which kept a count) reads the .are's StoreList: the file's stores stay, in their order.
    #[test]
    fn read_store_list_0x0067ac00_a_struct_without_the_field_reads_the_are_list() {
        let mut area = area_with_file_stores();
        let saved = daolib_sys::save::SavedArea {
            whole: false,
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let tags: Vec<(&str, bool)> = area
            .stores
            .iter()
            .map(|s| (s.tag.as_str(), s.saved.is_some()))
            .collect();
        assert_eq!(tags, [("store_a", false), ("store_b", false)]);
    }

    /// A saved region comes back as its class makes it (16112, `PUSH 0x3ef0` at 0x00687C26 into `CCTrigger::Create`
    /// 0x0067A690's cases 3 to 5): a music region with its states and delays, a sounds region with its preset and sounds, each
    /// outline its saved points laid at its place (`CCTrigger::LoadFromStruct` 0x0079A7E0); and the area's sound objects are
    /// the save's (`CCArea::ReadSoundList` 0x0067DA40, 0x0067DAC7 `JZ 0x0067db8c` passing on the field and 0x0067DB87 `JMP
    /// 0x0067dc81` past the .are's).
    #[test]
    fn a_saved_region_keeps_its_kind_and_shape() {
        let mut area = file_area();
        let music = daolib_sys::save::SavedMusic {
            enter_state: 4,
            exit_state: 2,
            enter_delay_s: 1.5,
            exit_delay_s: 0.0,
        };
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![
                SavedTrigger {
                    trigger_type: Some(5),
                    geometry: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                    music: Some(music),
                    ..saved_trigger_of("", [10.0, 20.0, 0.0])
                },
                SavedTrigger {
                    trigger_type: Some(4),
                    reverb: Some("hall".into()),
                    sounds: vec![daolib_sys::save::SavedSound::default()],
                    ..saved_trigger_of("", [0.0, 0.0, 0.0])
                },
            ],
            sound_objects: vec![daolib_sys::save::SavedSound {
                event: "saved_sound".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let (m, r) = (&area.triggers[0], &area.triggers[1]);
        assert_eq!((m.kind, m.saved_music), (5, Some(music)));
        assert_eq!(m.outline[0], Vec2::new(9.0, 19.0));
        assert_eq!((r.kind, r.reverb.as_str(), r.sounds.len()), (4, "hall", 1));
        assert_eq!(area.sounds[0].event, "saved_sound");
    }

    /// The file's reverb region (`reverb_hall`, preset "file_preset") and a whole save holding `region` in its place.
    fn reverb_region_loaded(region: SavedTrigger) -> crate::world::area::Trigger {
        let mut area = file_area();
        area.triggers[2].kind = paragon_core::world::area::REVERB_REGION;
        area.triggers[2].reverb = "file_preset".into();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(paragon_core::world::area::REVERB_REGION),
                ..region
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(area.triggers.len(), 1, "the save's region alone");
        area.triggers.remove(0)
    }

    /// `CCTriggerAudioReverb::LoadFromStruct` (0x0079A9D0) loads the plain trigger's struct first (`CCTrigger::LoadFromStruct`
    /// 0x0079A7E0, CALL at 0x0079AA01): a saved reverb region takes its tag, place, orientation, Active flag and points from
    /// the save.
    #[test]
    fn a_saved_reverb_region_takes_a_triggers_fields_from_its_struct() {
        let t = reverb_region_loaded(SavedTrigger {
            orientation: [0.0, 0.0, 1.0, 0.0],
            active: false,
            geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            reverb: Some("cave".into()),
            ..saved_trigger_of("reverb_hall", [5.0, 6.0, 0.0])
        });
        assert_eq!(t.kind, paragon_core::world::area::REVERB_REGION);
        assert_eq!(t.placed.tag, "reverb_hall");
        assert_eq!(t.placed.at, Vec3::new(5.0, 6.0, 0.0));
        assert!(!t.placed.active);
        assert_eq!(
            t.outline,
            [Vec2::new(5.0, 6.0), Vec2::new(7.0, 6.0), Vec2::new(5.0, 8.0)]
        );
    }

    /// Its preset (+0x510) is the struct's 16108 (GetStringById at 0x0079AA2D, assigned at 0x0079AA3E), not the file's.
    #[test]
    fn a_saved_reverb_regions_preset_is_the_saves() {
        let t = reverb_region_loaded(SavedTrigger {
            reverb: Some("cave".into()),
            ..saved_trigger_of("reverb_hall", [0.0, 0.0, 0.0])
        });
        assert_eq!(t.reverb, "cave");
    }

    /// A struct without 16108 leaves the preset empty, not the file's: GetStringById's default is L"" (0x00ADEF14, pushed at
    /// 0x0079AA06).
    #[test]
    fn a_saved_reverb_region_without_a_preset_has_none() {
        let t = reverb_region_loaded(saved_trigger_of("reverb_hall", [0.0, 0.0, 0.0]));
        assert_eq!(t.reverb, "");
    }

    /// The file's sounds region (`reverb_hall` at the origin, preset "file_preset", one sound "file_region_sound") and a
    /// whole save holding `region` in its place.
    fn sounds_region_loaded(region: SavedTrigger) -> crate::world::area::Trigger {
        use paragon_core::world::area::SOUNDS_REGION;
        let mut area = file_area();
        area.triggers[2].kind = SOUNDS_REGION;
        area.triggers[2].reverb = "file_preset".into();
        area.triggers[2].sounds = vec![daolib_sys::AreaSound {
            event: "file_region_sound".into(),
            ..Default::default()
        }];
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(SOUNDS_REGION),
                ..region
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(area.triggers.len(), 1, "the save's region alone");
        area.triggers.remove(0)
    }

    fn saved_sound(event: &str, at: [f32; 3]) -> daolib_sys::save::SavedSound {
        daolib_sys::save::SavedSound {
            event: event.into(),
            position: at,
            ..Default::default()
        }
    }

    /// `CCTriggerAudioVolume::LoadFromStruct` (0x0079AB40) first loads the reverb region's struct (CALL 0x0079A9D0 at
    /// 0x0079AB4E), which in turn loads the plain trigger's (0x0079A7E0): a saved sounds region takes its tag, place,
    /// Active flag and points from the save.
    #[test]
    fn a_saved_sounds_region_takes_a_triggers_fields_from_its_struct() {
        let t = sounds_region_loaded(SavedTrigger {
            active: false,
            geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            ..saved_trigger_of("sounds_room", [5.0, 6.0, 0.0])
        });
        assert_eq!(t.kind, paragon_core::world::area::SOUNDS_REGION);
        assert_eq!(t.placed.tag, "sounds_room");
        assert_eq!(t.placed.at, Vec3::new(5.0, 6.0, 0.0));
        assert!(!t.placed.active);
        assert_eq!(
            t.outline,
            [Vec2::new(5.0, 6.0), Vec2::new(7.0, 6.0), Vec2::new(5.0, 8.0)]
        );
    }

    /// Through the reverb load (0x0079A9D0), a sounds region's preset is the struct's 16108, not the file's. When the
    /// struct holds none, the preset is GetStringById's default L"" (0x00ADEF14).
    #[test]
    fn a_saved_sounds_regions_preset_is_the_saves_or_empty() {
        let t = sounds_region_loaded(SavedTrigger {
            reverb: Some("cave".into()),
            ..saved_trigger_of("sounds_room", [0.0, 0.0, 0.0])
        });
        assert_eq!(t.reverb, "cave");
        let t = sounds_region_loaded(saved_trigger_of("sounds_room", [0.0, 0.0, 0.0]));
        assert_eq!(t.reverb, "");
    }

    /// After the reverb load, the sound list is rebuilt from the save (CALL 0x0079A620 at 0x0079AB56). There is one
    /// object for each saved sound, in the saved order, and each is put at the region's position (SetPosition at
    /// 0x0079A708), not where the sound was saved. The file's sounds are not kept.
    #[test]
    fn a_saved_sounds_regions_sounds_are_the_saves_at_the_region() {
        let t = sounds_region_loaded(SavedTrigger {
            reverb: Some("cave".into()),
            sounds: vec![
                saved_sound("first", [1.0, 2.0, 3.0]),
                saved_sound("second", [7.0, 8.0, 9.0]),
            ],
            ..saved_trigger_of("sounds_room", [5.0, 6.0, 0.0])
        });
        let sounds: Vec<(&str, [f32; 3])> = t.sounds.iter().map(|s| (s.event.as_str(), s.at)).collect();
        assert_eq!(sounds, [("first", [5.0, 6.0, 0.0]), ("second", [5.0, 6.0, 0.0])]);
        assert_eq!(
            t.reverb, "cave",
            "the sound list's load leaves the preset the reverb's load set"
        );
    }

    /// A saved list with no sounds resizes the region's list to 0 (FixedArray Resize at 0x0079A67D): the region has no
    /// sounds, and the file's sounds are not kept.
    #[test]
    fn a_saved_sounds_region_with_no_sounds_has_none() {
        let t = sounds_region_loaded(saved_trigger_of("sounds_room", [0.0, 0.0, 0.0]));
        assert!(t.sounds.is_empty());
    }

    /// Only the sounds region's load reads the sound list: 0x0079AB40 is the one caller of 0x0079A620 (CALL at
    /// 0x0079AB56). A reverb region's struct loads through 0x0079A9D0 alone, which reads the preset (16108) and no 16111:
    /// it makes no sound objects, whatever list the struct holds, and still takes its preset.
    #[test]
    fn a_saved_reverb_region_loads_no_sound_list() {
        use paragon_core::world::area::REVERB_REGION;
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(REVERB_REGION),
                reverb: Some("cave".into()),
                sounds: vec![saved_sound("stray", [1.0, 2.0, 3.0])],
                ..saved_trigger_of("reverb_room", [5.0, 6.0, 0.0])
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(area.triggers.len(), 1, "the save's region alone");
        let t = &area.triggers[0];
        assert_eq!((t.kind, t.reverb.as_str()), (REVERB_REGION, "cave"));
        assert!(t.sounds.is_empty());
    }

    /// A save of Paragon's from before its lists were whole kept every trigger its script world had but no reverb or sounds
    /// region: the file's regions stand in, and a file trigger the save does not keep (destroyed) is not made again.
    #[test]
    fn an_older_save_of_paragons_keeps_the_file_regions_and_not_a_destroyed_trigger() {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            triggers: vec![saved_trigger_of("trig_first", [1.0, 1.0, 0.0])],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(tags(&area.triggers), ["trig_first", "reverb_hall"]);
        assert_eq!(area.sounds[0].event, "file_sound");
    }

    /// A whole save holding one sounds region (class 4) with these sound objects, the region at `at`.
    fn area_with_sounds_region(at: [f32; 3], sounds: Vec<daolib_sys::save::SavedSound>) -> Area {
        let mut area = file_area();
        area.triggers[2].sounds = vec![daolib_sys::AreaSound {
            event: "file_region_sound".into(),
            ..Default::default()
        }];
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(4),
                sounds,
                ..saved_trigger_of("reverb_hall", at)
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        area
    }

    fn sound_named(event: &str) -> daolib_sys::save::SavedSound {
        daolib_sys::save::SavedSound {
            event: event.into(),
            ..Default::default()
        }
    }

    /// Every entry of a sounds region's saved list (16111) becomes one of its sounds, in the saved order: the loop makes
    /// one object for each (0x0079A694 to 0x0079A73D), and none is dropped, since `CCSoundObject::LoadFromSaveStruct`
    /// 0x007C2BE0 always answers nonzero (0x007C2C28 `OR EBP,1`), so the delete at 0x0079A72C never runs.
    #[test]
    fn a_sounds_region_has_each_saved_sound_in_order() {
        let area = area_with_sounds_region([0.0; 3], vec![sound_named("a"), sound_named("b"), sound_named("c")]);
        let events: Vec<&str> = area.triggers[0].sounds.iter().map(|s| s.event.as_str()).collect();
        assert_eq!(events, ["a", "b", "c"]);
    }

    /// Each sound loaded with a sounds region is placed at the region's own position, not where the sound saved itself:
    /// `CCObject::SetPosition` 0x00695540 with the trigger's position (this+0x120, 0x0079A6FF) after the load.
    #[test]
    fn a_sounds_regions_sounds_are_put_at_the_region() {
        let sound = daolib_sys::save::SavedSound {
            position: [5.0, 6.0, 7.0],
            ..sound_named("a")
        };
        let area = area_with_sounds_region([10.0, 20.0, 3.0], vec![sound.clone(), sound]);
        let at: Vec<[f32; 3]> = area.triggers[0].sounds.iter().map(|s| s.at).collect();
        assert_eq!(at, [[10.0, 20.0, 3.0], [10.0, 20.0, 3.0]]);
    }

    /// Each sound keeps its saved object id (field 0x17, given to `CCSoundObjectPannable` 0x007C2B20 at 0x0079A6D6) and
    /// the fields its load reads (0x007C2BE0): tag, event, active flag, volume, pitch, fades, priority, occlusion.
    #[test]
    fn a_sounds_regions_sounds_keep_their_saved_id_and_fields() {
        let sound = daolib_sys::save::SavedSound {
            id: 0x7F00_0010,
            tag: "amb_drip".into(),
            event: "amb/drip".into(),
            orientation: [0.0, 0.0, 1.0, 0.0],
            active: false,
            volume: -6.0,
            pitch: 2.0,
            fade_in_ms: 300,
            fade_out_ms: 400,
            max_distance_mult: 1.5,
            cone_inside: 30.0,
            cone_outside: 90.0,
            cone_volume: -3.0,
            priority: 7,
            occludable: true,
            ..Default::default()
        };
        let area = area_with_sounds_region([0.0; 3], vec![sound]);
        let s = &area.triggers[0].sounds[0];
        assert_eq!(
            (s.id, s.tag.as_str(), s.event.as_str()),
            (0x7F00_0010, "amb_drip", "amb/drip")
        );
        assert_eq!(s.turn, [0.0, 0.0, 1.0, 0.0]);
        assert!(!s.active);
        assert_eq!((s.volume, s.pitch, s.fade_in_ms, s.fade_out_ms), (-6.0, 2.0, 300, 400));
        assert_eq!(
            (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume),
            (1.5, 30.0, 90.0, -3.0)
        );
        assert_eq!((s.priority, s.occludable), (7, true));
    }

    /// A sounds region saved with an empty list has no sounds: the list is resized to its count, 0 (0x0079A67D), and the
    /// loop is skipped (0x0079A686 `JBE`); the file's region's sounds do not stand in.
    #[test]
    fn a_sounds_region_saved_with_no_sounds_has_none() {
        let area = area_with_sounds_region([0.0; 3], Vec::new());
        assert_eq!(area.triggers[0].kind, 4);
        assert!(area.triggers[0].sounds.is_empty());
    }

    /// The file area (with its one sound object, "file_sound") loaded from a whole save holding these sound objects.
    fn area_with_saved_sounds(sounds: Vec<daolib_sys::save::SavedSound>) -> Area {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            sound_objects: sounds,
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        area
    }

    /// A saved sound object sits at its own saved position (0x4207-0x4209 stored at +0x120..+0x128, 0x007C2CCD to
    /// 0x007C2D03), over what the object's base load gave it.
    #[test]
    fn a_saved_sound_object_sits_at_its_saved_position() {
        let at = |p| daolib_sys::save::SavedSound {
            position: p,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![at([1.0, 2.0, 3.0]), at([-4.0, 5.5, 0.25])]);
        let at: Vec<[f32; 3]> = area.sounds.iter().map(|s| s.at).collect();
        assert_eq!(at, [[1.0, 2.0, 3.0], [-4.0, 5.5, 0.25]]);
    }

    /// A saved sound object's orientation is its four saved floats, w as saved (0x420A-0x420D at +0x130..+0x13C, 0x007C2D1E
    /// to 0x007C2D6F): nothing normalises or rebuilds it.
    #[test]
    fn a_saved_sound_objects_orientation_is_its_four_saved_floats() {
        let sound = daolib_sys::save::SavedSound {
            orientation: [0.1, 0.2, 0.3, 0.4],
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![sound]);
        assert_eq!(area.sounds[0].turn, [0.1, 0.2, 0.3, 0.4]);
    }

    /// A saved sound object's Active is the saved flag (0x4205 as a bool, 0x007C2C73 to 0x007C2C84), not reset by the load:
    /// one switched off stays off, one on stays on.
    #[test]
    fn a_saved_sound_objects_active_is_as_saved() {
        let active = |a| daolib_sys::save::SavedSound {
            active: a,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![active(false), active(true)]);
        let flags: Vec<bool> = area.sounds.iter().map(|s| s.active).collect();
        assert_eq!(flags, [false, true]);
    }

    /// A saved sound object's tag (SoundTag 0x4204) and event (SoundName 0x4206) are the saved strings (0x007C2C2F to
    /// 0x007C2CA2), the two kept apart.
    #[test]
    fn a_saved_sound_objects_tag_and_event_are_as_saved() {
        let sound = daolib_sys::save::SavedSound {
            tag: "amb_fire".into(),
            ..sound_named("amb/fire_loop")
        };
        let area = area_with_saved_sounds(vec![sound]);
        let s = &area.sounds[0];
        assert_eq!((s.tag.as_str(), s.event.as_str()), ("amb_fire", "amb/fire_loop"));
    }

    /// A saved sound object keeps its volume and pitch (0x420E, 0x420F), its fades in ms (0x4210, 0x4211), its priority
    /// (0x4216) and whether it is occludable (0x4217), as saved (0x007C2D85 to 0x007C2E85), and its saved object id.
    #[test]
    fn a_saved_sound_object_keeps_its_saved_playback_fields() {
        let sound = daolib_sys::save::SavedSound {
            id: 0x7F00_0020,
            volume: -12.0,
            pitch: 0.5,
            fade_in_ms: 250,
            fade_out_ms: 1000,
            priority: 3,
            occludable: true,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![sound]);
        let s = &area.sounds[0];
        assert_eq!(s.id, 0x7F00_0020);
        assert_eq!(
            (s.volume, s.pitch, s.fade_in_ms, s.fade_out_ms),
            (-12.0, 0.5, 250, 1000)
        );
        assert_eq!((s.priority, s.occludable), (3, true));
    }

    /// The four optional fields (MaxDistanceMult, ConeInside, ConeOutside, ConeVolume: 0x4212-0x4215) are read from the save
    /// with no check of whether it holds them (0x007C2DF1 to 0x007C2E47), so all four count as present (bits 0 to 3), zeros
    /// too.
    #[test]
    fn a_saved_sound_objects_cone_fields_are_always_taken() {
        let sound = daolib_sys::save::SavedSound {
            max_distance_mult: 2.0,
            cone_inside: 45.0,
            cone_outside: 0.0,
            cone_volume: -9.0,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![sound]);
        let s = &area.sounds[0];
        assert_eq!(
            (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume),
            (2.0, 45.0, 0.0, -9.0)
        );
        assert_eq!(s.present, 0x0F);
    }

    /// The load never fails (its answer ORed with 1, 0x007C2C28): every saved sound object is made, in the saved order.
    #[test]
    fn every_saved_sound_object_is_made_in_order() {
        let area = area_with_saved_sounds(vec![sound_named("a"), sound_named("b"), sound_named("c")]);
        let events: Vec<&str> = area.sounds.iter().map(|s| s.event.as_str()).collect();
        assert_eq!(events, ["a", "b", "c"]);
    }

    /// An area with a saved struct takes its sound objects from the save alone, an empty list too (`CCArea::ReadSoundList`
    /// 0x0067DA40: 0x0067DAC7 passes on the field and 0x0067DB87 jumps past the .are's SoundList): the file's do not stand in.
    #[test]
    fn a_whole_save_with_no_sound_objects_has_none() {
        let area = area_with_saved_sounds(Vec::new());
        assert!(area.sounds.is_empty());
    }

    /// What a save keeps of a trigger its object does not hold comes back from its own save: the class and the points survive
    /// a capture and a load (capture.rs `area_of`, `overlay_area`; 16112 and 16101).
    #[test]
    fn a_regions_shape_survives_a_save_of_paragons() {
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            ObjectType::Area,
            "area",
            "area",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let id = world.add(
            ObjectType::Trigger,
            "music",
            "",
            area,
            Vec3::new(10.0, 20.0, 0.0).core(),
        );
        let shape = crate::world::area::TriggerShape {
            trigger_type: 5,
            geometry: vec![[-1.0, -1.0, 0.5], [1.0, -1.0, 0.5], [0.0, 1.0, 0.5]],
        };
        let fixtures = crate::world::area::Fixtures {
            areas: [area].into(),
            triggers: [(id, shape.clone())].into(),
        };
        let saved = crate::save::capture::area_of(&world, area, &fixtures, &|_, _| None).expect("area");
        assert!(saved.whole);
        let mut again = Area::default();
        overlay_area(&mut again, &saved, 1);
        let t = &again.triggers[0];
        assert_eq!((t.kind, &t.geometry), (5, &shape.geometry));
        assert_eq!(t.outline[0], Vec2::new(9.0, 19.0));
    }

    /// An area struct whose ObjectID is -1 is ignored whole (`CCArea::Load` 0x0068B1B0, 0x0068B350 `CMP EAX,-0x1` /
    /// 0x0068B353 `JZ 0x0068b377`): the area is built from its .are.
    #[test]
    fn an_area_struct_of_no_id_is_not_taken() {
        let area = |tag: &str, id| daolib_sys::save::SavedArea {
            tag: tag.into(),
            id,
            ..Default::default()
        };
        let save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            vec![area("unused", u32::MAX), area("used", 5)],
            Vec::new(),
            0,
            0,
        );
        assert!(save.area("unused").is_none() && save.area("used").is_some());
    }

    /// The add-ins' quests still file with the text gate (#317): with the player's install, its AddIns.xml and the
    /// plain copies of the add-ins (PARAGON_ADDINS), Warden's Keep's main plot (dao_prc_nrx_1) and the Stone Prisoner's
    /// (Shale's offer) are read, have a flag whose journal text is a string of the add-in's table, and setting it files
    /// the quest; the load's filter keeps them. Skipped without the install or the copies.
    #[test]
    fn an_addins_quest_files_with_its_tables() {
        let game = std::env::var_os("PARAGON_GAME").map_or_else(
            || std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
            std::path::PathBuf::from,
        );
        let Some(copies) = std::env::var_os("PARAGON_ADDINS")
            .map(std::path::PathBuf::from)
            .filter(|d| d.is_dir() && game.join("bin_ship").exists())
        else {
            return;
        };
        let documents = daolib_sys::documents_folder()
            .map(|d| d.join("BioWare").join("Dragon Age"))
            .filter(|d| d.is_dir());
        let cache = std::env::temp_dir().join("paragon-index");
        let install = std::sync::Arc::new(
            daolib_sys::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), Some(&copies))
                .expect("index"),
        );
        let talks = crate::conversation::dialogue::Talks::new(install.clone());
        for plot in ["gwb000pt_main", "shl000pt_main"] {
            let data = crate::scripting::plots::plot(&install, plot).unwrap_or_else(|| panic!("{plot} read"));
            let flag = data
                .flags
                .iter()
                .find(|f| f.journal != u32::MAX && talks.string(f.journal).is_some_and(|t| !t.is_empty()))
                .unwrap_or_else(|| panic!("{plot}: a flag with journal text"));
            eprintln!(
                "{plot} flag {} ({}): {:?}",
                flag.id,
                flag.name,
                talks.string(flag.journal)
            );
            let mut world = crate::scripting::ScriptWorld(crate::scripting::world_of_campaign(&game, &install));
            let mut cache = crate::scripting::ScriptCache::default();
            let hero = world.0.hero();
            crate::scripting::plots::set_plot_flag(
                &mut world.0,
                &install,
                &mut cache,
                Some(&talks),
                plot,
                flag.id,
                true,
                hero,
            );
            assert!(
                world
                    .0
                    .journal
                    .active
                    .iter()
                    .chain(&world.0.journal.completed)
                    .any(|e| e.resref == plot),
                "{plot} filed"
            );
        }
    }

    /// A saved effect with every field its own value, so that a field put in another's place shows.
    fn saved_effect() -> SavedEffect {
        SavedEffect {
            id: 41,
            kind: 1014,
            duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
            duration: 12.0,
            time_index: 5.0,
            animation: 148,
            priority: 981,
            creator: 77,
            ability: 10_001,
            flags: 0x30,
            engine: daolib_sys::save::DataArrays {
                ints: vec![1, 2, 3],
                floats: vec![0.5],
                bools: vec![1],
                objects: vec![9],
                strings: vec!["engine".into()],
                vectors: vec![[1.0, 2.0, 3.0]],
                quaternions: vec![[0.0, 0.0, 0.0, 1.0]],
            },
            data: daolib_sys::save::DataArrays {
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

    /// `CGameEffect::ReadFromSave` (0x00A656F0): the id is the save's (0x40E5 into +0x20, 0x00A6574F), not one drawn
    /// anew, and the type the save's (0x40E6 into +0x24, 0x00A6575C).
    #[test]
    fn read_from_save_the_id_and_type_are_the_saves() {
        let e = effect_of(&saved_effect(), 100.0);
        assert_eq!((e.id, e.kind), (41, 1014));
        let again = effect_of(&saved_effect(), 100.0);
        assert_eq!(again.id, 41, "a second read draws no new id");
    }

    /// The duration type (0x40E7 into +0x28, 0x00A65775) and the duration (0x40E8 into +0x2C, 0x00A657A0) are the save's:
    /// +0x2C is stored as read, so the duration is not fitted to a visual again.
    #[test]
    fn read_from_save_the_duration_type_and_duration_are_the_saves() {
        let e = effect_of(&saved_effect(), 100.0);
        assert_eq!(e.duration_type, paragon_core::game::effects::DURATION_TEMPORARY);
        assert_eq!(e.duration, 12.0);
        assert!(e.visual_fitted, "the saved duration is kept as it is");
    }

    /// The time index (0x40EA into +0x30, 0x00A657AA) is how far into its duration the effect is: 5 into 12 leaves 7
    /// from the load; one that is not temporary has no end.
    #[test]
    fn read_from_save_the_time_index_is_how_far_into_the_duration_the_effect_is() {
        assert_eq!(effect_of(&saved_effect(), 100.0).ends, Some(107.0));
        let lasting = SavedEffect {
            duration_type: paragon_core::game::effects::DURATION_INNATE,
            ..saved_effect()
        };
        assert_eq!(effect_of(&lasting, 100.0).ends, None);
    }

    /// The animation (0x40EB into +0x34, 0x00A657C9) and the priority (0x40EC into +0x38, 0x00A657E9) are the save's,
    /// each in its own field.
    #[test]
    fn read_from_save_the_animation_and_priority_are_the_saves() {
        let e = effect_of(&saved_effect(), 100.0);
        assert_eq!((e.animation, e.priority), (148, 981));
    }

    /// The creator (0x40ED through `SetCreator` 0x00A65250 into +0x40, 0x00A65804) and the ability (0x40EE into +0x44,
    /// 0x00A65828) are the save's.
    #[test]
    fn read_from_save_the_creator_and_ability_are_the_saves() {
        let e = effect_of(&saved_effect(), 100.0);
        assert_eq!((e.creator, e.ability), (77, 10_001));
    }

    /// The flags word is the save's (0x40F3 into +0x3C, 0x00A6587B).
    #[test]
    fn read_from_save_the_flags_are_the_saves() {
        assert_eq!(effect_of(&saved_effect(), 100.0).flags, 0x30);
    }

    /// The script data comes from struct 0x4100 into the effect's own arrays (0x00A659A4) and the engine data from struct
    /// 0x40F0 into the second arrays at +0x54 (0x00A658E6): the two are kept apart, each array as saved.
    #[test]
    fn read_from_save_the_script_data_and_the_engine_data_are_kept_apart() {
        use paragon_core::math::Vec3;
        let e = effect_of(&saved_effect(), 100.0);
        assert_eq!(e.ints, [7, 8]);
        assert_eq!(e.floats, [1.5, 2.5]);
        assert_eq!(e.objects, [21, 22]);
        assert_eq!(e.strings, ["script"]);
        assert_eq!(
            e.vectors,
            [Vec3::from_array([4.0, 5.0, 6.0]), Vec3::from_array([0.25, 0.0, 0.0])]
        );
        assert_eq!(e.engine.ints, [1, 2, 3]);
        assert_eq!(e.engine.floats, [0.5]);
        assert_eq!(e.engine.objects, [9]);
        assert_eq!(e.engine.vectors, [Vec3::from_array([1.0, 2.0, 3.0])]);
        let kept = e.kept.expect("the arrays no command reads are kept");
        assert_eq!(kept.bools, [0, 1]);
        assert_eq!(kept.quaternions, [[1.0, 0.0, 0.0, 0.0]]);
        assert_eq!(e.marks, [1], "the engine set's bools are its flag list");
        assert_eq!(kept.engine_strings, ["engine"]);
        assert_eq!(kept.engine_quaternions, [[0.0, 0.0, 0.0, 1.0]]);
    }

    /// The read only fills the effect (the function calls field readers, `SetCreator` and `CDataArrays::ReadFromSave`
    /// alone): it comes back valid, its engine flags the save's and no other set, and nothing stopped or skipped.
    #[test]
    fn read_from_save_the_effect_is_only_filled() {
        let e = effect_of(&saved_effect(), 100.0);
        assert!(!e.invalid && !e.top_skipped && !e.visual_stopped);
        assert_eq!(e.marks, saved_effect().engine.bools);
    }

    /// The engine set's flags are one list (`CDataArrays` +0xC of the effect's second set at +0x54): `CDataArrays::ReadFromSave`
    /// fills the list `GetFlag` (0x00A5A280) reads, so after a load a rule sees the flag the save holds. A visual effect saved
    /// with its held flag (flag 5) is still held to `IsHeldOrNonVisualEffect` (0x0079F380).
    #[test]
    fn read_from_save_a_saved_engine_flag_is_the_one_the_rules_read() {
        use paragon_core::game::effects::{HELD, TYPE_VISUAL_EFFECT};
        let mut bools = vec![0; HELD + 1];
        bools[HELD] = 1;
        let saved = SavedEffect {
            kind: TYPE_VISUAL_EFFECT,
            engine: daolib_sys::save::DataArrays {
                bools,
                ..saved_effect().engine
            },
            ..saved_effect()
        };
        assert!(effect_of(&saved, 100.0).is_held_or_non_visual_effect());
        let unheld = SavedEffect {
            kind: TYPE_VISUAL_EFFECT,
            ..saved_effect()
        };
        assert!(!effect_of(&unheld, 100.0).is_held_or_non_visual_effect());
    }

    /// The same list is the one a save writes (`CDataArrays::WriteToSave` 0x00A5AA60 writes +0xC as the set's bools, and
    /// `SetFlag` 0x00A5B890 writes +0xC): a flag a rule sets after a load is in the next save, beside the flags loaded.
    #[test]
    fn write_to_save_a_flag_set_after_a_load_is_in_the_next_save() {
        const FLAG: usize = 3;
        let mut e = effect_of(&saved_effect(), 100.0);
        e.marks.resize(FLAG + 1, 0);
        e.marks[FLAG] = 1;
        let written = super::super::capture::effects_of(&vec![e].into(), 100.0);
        assert_eq!(written[0].engine.bools, [1, 0, 0, 1]);
    }

    /// The saved effects `ids` with the priorities `priorities`, read back onto a new area as the load does it, the
    /// effects at load time 100.
    fn read_effect_list(ids: &[i32], priorities: &[i32]) -> (World, u32) {
        let saved: Vec<SavedEffect> = ids
            .iter()
            .zip(priorities)
            .map(|(&id, &priority)| SavedEffect {
                id,
                priority,
                ..saved_effect()
            })
            .collect();
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
        apply_area_state(world.get_mut(area).unwrap(), &[], &saved, 100.0);
        (world, area)
    }

    /// `EffectList::ReadFromSave` (0x00A64B10): each element of the save's list (0x40EF) is one effect on the holder's
    /// list, in the save's order (index 0 up to the count, 0x00A64B80..0x00A64BFC; `AddEffect` 0x00A64900 pushes it last).
    #[test]
    fn effect_list_read_from_save_lists_every_saved_effect_in_order() {
        let (world, area) = read_effect_list(&[3, 1, 2], &[1, 1, 1]);
        let ids: Vec<i32> = world
            .get(area)
            .unwrap()
            .effects
            .with_invalid()
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(ids, [3, 1, 2]);
    }

    /// Each listed effect is filled by `CGameEffect::ReadFromSave` (0x00A64BDE): its id is the save's, and its fields
    /// come back as they were saved.
    #[test]
    fn effect_list_read_from_save_fills_each_effect_from_its_saved_struct() {
        let (world, area) = read_effect_list(&[41], &[981]);
        let e = &world.get(area).unwrap().effects.with_invalid()[0];
        assert_eq!(
            (e.id, e.kind, e.duration_type),
            (41, 1014, paragon_core::game::effects::DURATION_TEMPORARY)
        );
        assert_eq!((e.creator, e.ability, e.flags), (77, 10_001, 0x30));
        assert_eq!((e.animation, e.priority), (148, 981));
        assert_eq!(e.ints, [7, 8]);
        assert_eq!(e.engine.ints, [1, 2, 3]);
    }

    /// The loop only reads and lists (0x00A64BDE, 0x00A64BE6): an effect read back is not applied, and comes back valid
    /// (+0x48 left 0), so it can be the list's top.
    #[test]
    fn effect_list_read_from_save_lists_the_effects_valid_and_unapplied() {
        let (world, area) = read_effect_list(&[41], &[981]);
        let o = world.get(area).unwrap();
        let e = &o.effects.with_invalid()[0];
        assert!(!e.invalid && !e.top_skipped);
        assert_eq!(e.marks, [1], "its engine flags are the save's, none set by an apply");
        assert_eq!(
            paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
            Some(41)
        );
    }

    /// The top after the read is the one `AddEffect` (0x00A64900) leaves adding each in order: the highest priority above
    /// 0, the latest of equals (`JG` at 0x00A6493A: a new effect takes the top at a priority no lower).
    #[test]
    fn effect_list_read_from_save_leaves_the_latest_highest_priority_on_top() {
        let (world, area) = read_effect_list(&[1, 2, 3, 4], &[5, 9, 9, 3]);
        let o = world.get(area).unwrap();
        assert_eq!(
            paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
            Some(3)
        );
        let (world, area) = read_effect_list(&[1, 2], &[0, 0]);
        let o = world.get(area).unwrap();
        assert_eq!(
            paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
            None,
            "no top at priority 0"
        );
    }

    /// A save with no effects gives the holder none (`JZ` 0x00A64B71, `JBE` 0x00A64B88).
    #[test]
    fn effect_list_read_from_save_an_empty_list_gives_no_effects() {
        let (world, area) = read_effect_list(&[], &[]);
        assert!(world.get(area).unwrap().effects.with_invalid().is_empty());
    }
}
