//! Creation of area objects and the objects placed directly by an area.

use super::InstanceReactions;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::objects::sound::Sound;
use crate::world::objects::trigger::TriggerClass;
use crate::world::state::activity::Activity;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::record::Source;
use crate::world::state::script_variables::{DeclaredVars, Locals, ScriptState};

/// A reverb region's class (16112, TRAR): the constant its class's slot 115 answers, `MOV EAX, 0x3` at 0x004CE240.
pub const REVERB_REGION: i32 = 3;
/// A reverb region with sounds (TRAV): its slot 115, `MOV EAX, 0x4` at 0x00A11120.
pub const SOUNDS_REGION: i32 = 4;
/// A music region (TRAM): its slot 115, `MOV EAX, 0x5` at 0x0046E640.
pub const MUSIC_REGION: i32 = 5;

/// Whether a trigger of `kind` ([`trigger_kind`]) joins its area's trigger list (+0x1C0), the one a creature's regions
/// are sought among (`World::trigger_outline`): `CCTrigger::SetLocation` (0x0079B6B0) pushes the trigger's id there
/// (0x0079B716) only when its class's slots 0x1D4 and 0x1D8 both answer 0 (0x0079B6ED, 0x0079B6FD). The plain trigger,
/// the transition, the trap and the music region inherit `Stub::ReturnZero` (0x004137B0) for both; the reverb and
/// sounds regions answer otherwise and stay off it (DAOLib dev/AUDIO.md).
pub fn on_area_trigger_list(kind: i32) -> bool {
    kind != REVERB_REGION && kind != SOUNDS_REGION
}

/// A trigger's class as the save keeps it (SavegameAreaTriggerType 16112, which `CCTrigger::Create` 0x0067A690 makes it
/// by) in the kinds an area's load knows: 3 a reverb region, 4 a reverb region with sounds, 5 a music region; the plain
/// trigger, the transition and the trap (0, 1, 2), and a value past 5 (core's `Trigger::KindOf`: a plain one), are -1,
/// one made from its template. A trigger of the .are with no Type is a plain one (`CCArea::ReadTriggerList` 0x00687AC0:
/// `PUSH 0x0` at 0x00687D83 is ReadFieldINT's default), as is a save's with no 16112 (its default 0, `MOV [ESP +
/// 0x30],EBP` at 0x00687B9D) and one past 5 (`CCTrigger::Create` 0x0067A690's default case makes a `CCTrigger`).
pub fn trigger_kind(saved_type: Option<i32>) -> i32 {
    saved_type
        .filter(|kind| (REVERB_REGION..=MUSIC_REGION).contains(kind))
        .unwrap_or(-1)
}

/// The class a trigger of a kind is made by and saved as (16112), as `CCTrigger::Create` (0x0067A690) makes it from the
/// .are's Type: a plain trigger, a transition, a trap, a reverb, sounds or music region its own (0 to 5); one with no
/// Type (-1, which reads 0) or past 5 the plain trigger's.
pub fn trigger_type_of(kind: i32) -> i32 {
    if (0..=MUSIC_REGION).contains(&kind) { kind } else { 0 }
}

/// A trigger's struct label in a save, by its class (16112; DAOLib dev/SAVE_WRITER.md, "The trigger base"): the plain
/// trigger, the transition, the trap, the reverb, sounds and music regions.
const TRIGGER_SAVE_LABELS: [&str; 6] = ["TRGR", "TRAT", "TRTP", "TRAR", "TRAV", "TRAM"];

/// The struct a trigger of `class` is saved as: its class's label, the plain trigger's for none or one outside the six.
pub fn trigger_save_label(class: Option<i32>) -> &'static str {
    class
        .and_then(|c| usize::try_from(c).ok())
        .and_then(|i| TRIGGER_SAVE_LABELS.get(i))
        .unwrap_or(&TRIGGER_SAVE_LABELS[0])
}

/// What a creature's script, state and VarTable a template gives (a placed object's, then its instance's over it).
pub struct TemplateLocals {
    pub script: String,
    pub locals: Locals,
}

/// The area as an object of the script world: under the id a save gave it, its script, and the file's whole VarTable as
/// its locals (also kept as `declared_vars`, what the file declared before a save's variables go over them). The caller
/// applies what the save tree kept of the area object (its variables and effects) over these.
///
/// `name_strref` is the `.are`'s `Name` LocString, which the `.are` loader reads into the area's LocString member at
/// +0x158 (DAOLib dev/GUI.md, "What it is filled from"); GetName of an area is that member's text (`GETNAME`
/// 0x0066BBA0, at 0x0066BC58), kept here as the object's `name.strref`.
pub fn add_area_object(
    world: &mut World,
    saved_id: Option<u32>,
    tag: &str,
    script: &str,
    declared: Locals,
    name_strref: Option<i32>,
) -> u32 {
    let module = world.module();
    let id = world.add_as(saved_id, ObjectType::Area, tag, tag, module, Vec3::ZERO);
    if let Some(entity) = world.entity_of(id) {
        let ecs = world.ecs_mut();
        if let Some(mut a) = ecs.get_mut::<ScriptState>(entity) {
            a.script = script.to_owned();
            a.locals = declared.clone();
        }
        if let Some(s) = name_strref
            && let Some(mut a) = ecs.get_mut::<Object>(entity)
        {
            a.name.strref = Some(s);
        }
        ecs.entity_mut(entity).insert(DeclaredVars(declared));
    }
    id
}

/// A trigger an area places (any kind: one from a template, or a region), as an object of the area: with no SPAWN if a
/// save restored it (`World::mark_spawned`; `CCTrigger::LoadFromStruct` 0x0079A7E0 sets its first-entry flag +0x500),
/// its script and locals from its template (a `.utt`) where it has one, else its region's script, and its own VarTable
/// over them (its instance block's). It takes a new id, a restored one too: `CCArea::ReadTriggerList` (0x00687AC0) reads no ObjectID
/// for a trigger (its save branch 0x00687B16-0x00687D15 reads the class, `PUSH 0x3ef0` at 0x00687C26, and no field
/// 0x17, where the waypoints' reader pushes 0x17 at 0x0067DF13 and the creatures' at 0x006839E0).
pub struct TriggerObject<'a> {
    pub restored: bool,
    /// The type its class is made by (the .are's Type, a save's SavegameAreaTriggerType 16112: `CCTrigger::Create`
    /// 0x0067A690), which gives it its class's own fields ([`crate::world::objects::trigger::TriggerClass::made`]).
    pub class: i32,
    pub tag: &'a str,
    pub template: &'a str,
    pub at: Vec3,
    pub active: bool,
    pub template_locals: Option<TemplateLocals>,
    pub region_script: &'a str,
    /// The instance's block of `CCObject::ReadFields` (0x0069AAD0, called by `CCTrigger::ReadFields` 0x007993C0); empty
    /// for one restored from a save.
    pub reactions: &'a InstanceReactions,
    /// A music region's states and delays as its load reads them, the file's or a save's (its class's fields).
    pub music: Option<crate::world::objects::trigger::MusicVolume>,
}

/// Makes the trigger an object under the area object; returns its id. Its fields are read before it joins the area, as
/// its load reads them (`CCTrigger::ReadFields` 0x007993C0 over the template's, then the add to the area, slot 62 at
/// 0x00687C82): an EventScript over the template's or region's script, and an EnabledEvents that switches SPAWN off
/// sends it none. `template_fields` hands the template's fields by name to the read it is given, where the trigger has
/// a template: the class's read begins with CCObject's (`CCObject::ReadFields` 0x0069AAD0 from 0x007993C0: GroupId,
/// TeamId, Plot, Immortal, IsDestroyable, the name, InteractRadius), before the instance's.
pub fn add_trigger(
    world: &mut World,
    area_object: u32,
    t: TriggerObject,
    template_fields: impl FnOnce(&mut dyn FnMut(&dyn Source)),
) -> u32 {
    let id = world.add_as(None, ObjectType::Trigger, t.tag, t.template, area_object, t.at);
    if let Some(entity) = world.entity_of(id) {
        let ecs = world.ecs_mut();
        if let Some(mut a) = ecs.get_mut::<Activity>(entity) {
            a.active = t.active;
        }
        if ecs.get::<Object>(entity).is_some() {
            let mut trigger = crate::world::objects::trigger::Trigger::made(t.class);
            if let (TriggerClass::MusicVolume(made), Some(music)) = (&mut trigger.class, t.music) {
                *made = music;
            }
            ecs.entity_mut(entity).insert(trigger);
        }
    }
    template_fields(&mut |s| crate::world::state::object::saved::read_fields(world, id, s));
    if let Some(s) = world.script_state_mut(id) {
        match t.template_locals {
            Some(tt) => {
                s.script = tt.script;
                s.locals = tt.locals;
            }
            None => s.script = t.region_script.to_owned(),
        }
    }
    world.read_instance_reactions(id, t.reactions);
    // An object restored from a save sends no SPAWN (its first-entry flag set: World::mark_spawned).
    if t.restored {
        world.mark_spawned(id);
    } else {
        world.add_to_area(id);
    }
    id
}

/// A waypoint of the area as an object the scripts find by tag (a transition's destination, a patrol's): its
/// orientation the loaded quaternion's y axis (`CCObject::ReadFields` 0x0069AC75, `crate::math::angle::y_axis`). The
/// caller sets its map note (CCWayPoint load, exe 0x007C4522) and applies what a save kept of it.
pub fn add_waypoint(
    world: &mut World,
    area_object: u32,
    saved_id: Option<u32>,
    tag: &str,
    template: &str,
    at: Vec3,
    active: bool,
    turn: crate::math::Quat,
) -> u32 {
    let id = world.add_as(saved_id, ObjectType::Waypoint, tag, template, area_object, at);
    if let Some(entity) = world.entity_of(id) {
        let ecs = world.ecs_mut();
        if let Some(mut a) = ecs.get_mut::<Activity>(entity) {
            a.active = active;
        }
        if let Some(mut o) = ecs.get_mut::<Place>(entity) {
            o.load_rotation(turn);
        }
    }
    id
}

/// A sound object of the area's own list (`CCArea::ReadSoundList` 0x0067DA40) as it is made: under the id it is read
/// with, the `.are` entry's ObjectId (0x0067DBF2) or a save's field 0x17 (0x0067DB1C), which
/// `CCSoundObject::CCSoundObject` (0x007C1F10) hands to `CCObject` (none for an entry without one, which takes a new
/// id); its tag, place and quaternion; and its Active flag (+0x4A0) as read (the `.are`'s `SetActive`, a save's
/// `LoadFromSaveStruct` 0x007C2BE0).
pub struct SoundObject<'a> {
    pub id: Option<u32>,
    pub tag: &'a str,
    pub at: Vec3,
    pub turn: crate::math::Quat,
    pub active: bool,
}

/// Makes a sound object of the area's own list an object of the area, which `ActivateSoundByTag`
/// (`CCArea::ActivateSoundByTag` 0x0067C230, over the area's list), `PlaySoundObject` and `StopSoundObject` reach and a
/// save writes; returns its id. Each one read is added to the area (`CCSoundObject::AddToArea` 0x007C3110, called at
/// 0x0067DB6D and 0x0067DC65: `CCObject::SetLocation` 0x00696F90 and so `CCArea::AddObject`). Its playing flag (+0x4A1)
/// is clear, as the constructor leaves it (0x007C1F10) and neither load sets it. It has no script and gets no SPAWN. A
/// sounds region's objects are not made here: `CCTriggerAudioVolume::LoadSoundListFromSave` (0x0079A620) only places
/// them (`CCObject::SetPosition`), never adding them to the area, so the area's list does not hold them.
pub fn add_sound(world: &mut World, area_object: u32, s: SoundObject) -> u32 {
    let id = world.add_as(s.id, ObjectType::Sound, s.tag, "", area_object, s.at);
    if let Some(entity) = world.entity_of(id) {
        let ecs = world.ecs_mut();
        if let Some(mut o) = ecs.get_mut::<Place>(entity) {
            o.load_rotation(s.turn);
        }
        if let Some(mut sound) = ecs.get_mut::<Sound>(entity) {
            sound.set_active(s.active);
        }
    }
    id
}

/// A store of the area as an object the merchants' plots find by tag (`store_` and the merchant's), with its template's
/// script and variables, active as the area has it, and its own VarTable over them. A store reads no ObjectID from a
/// save: it gets a new id at each load (SAVES.md). The caller gives it its mark-up, mark-down and stock.
///
/// `CCArea::ReadStoreList` (0x0067AC00) makes each store (`Store::Store` 0x007ED830, whose `CCObject::CCObject`
/// 0x00699670 takes its id from `CGameObjectArray::AddObject`) and then loads it (`Store::LoadFromStruct` 0x007EB7F0).
/// The load reads the template first (vtable +0x1C8, at 0x007EB8C0 for a save's store and 0x007EB939 for the .are's)
/// and reads the area's fields over it (+0x88 at 0x007EB8D5, +0x5C at 0x007EB94E) only when that worked, returning the
/// template's answer (0x007EB997). A store whose template does not load (`template_locals` `None`: no TemplateResRef,
/// or no .utm by it) is deleted again (vtable slot 0 with 1, 0x0067AD17 and 0x0067ADFA) and never joins the area, its
/// id spent. Answers the store's id, `None` for one deleted so. `template_fields` hands the template's fields by name
/// to the read it is given: `Store::ReadFields` (0x007EBDD0) begins with CCObject's (`CCObject::ReadFields` 0x0069AAD0:
/// GroupId, TeamId, Plot, Immortal, IsDestroyable, the name, InteractRadius).
pub fn add_store(
    world: &mut World,
    area_object: u32,
    tag: &str,
    template: &str,
    at: Vec3,
    active: bool,
    template_locals: Option<TemplateLocals>,
    template_fields: impl FnOnce(&mut dyn FnMut(&dyn Source)),
) -> Option<u32> {
    let id = world.add_as(None, ObjectType::Store, tag, template, OBJECT_INVALID, at);
    let Some(tt) = template_locals else {
        // Never in the area and nothing made of it yet: it leaves no trace but its spent id, which the pool's cursor
        // keeps.
        world.despawn_object(id);
        return None;
    };
    template_fields(&mut |s| crate::world::state::object::saved::read_fields(world, id, s));
    world.put_in_area(id, area_object);
    world.activity_mut(id)?.active = active;
    let s = world.script_state_mut(id)?;
    s.script = tt.script;
    s.locals = tt.locals;
    Some(id)
}
