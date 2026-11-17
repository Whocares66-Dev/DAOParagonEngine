//! An area's load as rules on plain data (issue #392), moved out of the app's world/area.rs and level.rs's `spawn_area`: how an
//! area's VarTables and instance fields become the script world's locals and states, and how the area, its triggers, waypoints and
//! stores and sound objects become objects of the script world. The app reads the files (`.are`, templates), draws what is
//! placed and applies a save's overlay; this is the script world's side of it.

use crate::gui::sound::{SOUND_ACTIVE, SOUND_PLAYING};
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::events::{EventData, Queued};
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::script_variables::Locals;

/// A VarTable text's type for a resource (`GetLocalResource`'s); any other is a string's (3).
pub const RESOURCE_TEXT: u8 = 12;

/// The changed flag `ScriptVariableTable::ReadFromGff3` (0x00704240) is given for an area's own VarTable: 0, pushed by
/// `CCArea::ReadFromSave` at 0x00688323 (the module's loader pushes the same at 0x00602451). No variable's changed byte is
/// set, so a save writes none of them until a script sets it.
pub const AREA_VARS_CHANGED: bool = false;

/// The changed flag `ScriptVariableTable::ReadFromGff3` (0x00704240) is given for an `.are` instance's VarTable.
/// `CCObject::ReadFields` passes `(flags & 1) != 1` (0x0069B1DC..0x0069B1E6), and every instance loader calls the field
/// reader with flags 2: a creature's at 0x006ABFBD, a placeable's at 0x0074F0F4, a trigger's at 0x0079A362, a store's at
/// 0x007EB948 and a waypoint's (`CCWayPoint::Load`, the call at 0x007C457E). So each variable the instance has is stored
/// with its changed byte set, and the next save writes it. A template's load passes flags 1 or 9 (`LEA [reg*8 + 1]`:
/// 0x0074C0BB, 0x006A286B, 0x00799DC5, 0x007EB4A3), which leaves the bytes clear: [`crate::world::state::script_variables::Vars::declare`].
pub const INSTANCE_VARS_CHANGED: bool = true;

/// `ScriptVariableTable::ReadFromGff3` (0x00704240) for an area file's or an `.are` instance's VarTable, laid over what
/// the locals have: each entry is stored through its type's setter with create 1 (pushed by every caller: 0x00688325,
/// 0x0069B1E7, 0x00602453), so a name the locals lack is made and one they have takes the value; `changed` is the
/// caller's flag ([`AREA_VARS_CHANGED`], [`INSTANCE_VARS_CHANGED`]), which sets the record's changed byte when it is 1 and
/// leaves the byte as it is when 0 (the setters' `CMP byte [ESP + 0x10], 0`, as 0x00703DC5). `texts` are (name, type,
/// text): type 12 a resource (0x0070473F), any other a string (type 3, 0x0070448A).
///
/// The entries come sorted by the kind of their `Value` field, not by `Type` (the jump table at 0x00704416): in the
/// shipped files the two agree, every Value an Int for Type 1, a Float for 2 and a String for 3 and 12 (DAOLib's
/// `core::area::Variables`, all 297 areas surveyed 2026-10-17).
///
/// Left: the other types the switch reads. An object (4, declared as -1 at 0x00704520) is declared for a template
/// (`daolib_sys::TemplateVar::Object`), and no `.are` VarTable holds one (the same survey). A location (5), an event (8),
/// a command (9), an effect (10) and an item property (11) read a `Value` struct: no template of the install has a
/// struct under a VarTable entry (DAOLib's dev/gff3_schema_ut{c,i,p,m,t}.csv list `VarTable[]` with Name, Type and Value
/// alone, where a struct's fields are listed under its own path), and no area has one. A player (6, a DWORD) is in no
/// area either; a template kind's `Type` takes at most five values in those tables, the five read here.
pub fn set_vars(
    locals: &mut Locals,
    ints: &[(String, i64)],
    floats: &[(String, f32)],
    texts: &[(String, u8, String)],
    changed: bool,
) {
    for (name, value) in ints {
        locals.ints.set_local(name.clone(), *value as i32, changed); // CALL 0x00703DB0 at 0x00704442
    }
    for (name, value) in floats {
        locals.floats.set_local(name.clone(), *value, changed); // CALL 0x00703DF0 at 0x00704480
    }
    for (name, kind, value) in texts {
        if *kind == RESOURCE_TEXT {
            locals.resources.set_local(name.clone(), value.clone(), changed); // CALL 0x00704200 at 0x007047CF
        } else {
            locals.strings.set_local(name.clone(), value.clone(), changed); // CALL 0x00703E30 at 0x00704511
        }
    }
}

/// The area object's variables as the area is made with them, before a save's are laid over: the `.are`'s whole VarTable
/// (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...) and AREA_ID (its row of areadata.gda, which the engine reads when the area loads,
/// 0x00688340).
pub fn declared_locals(
    ints: &[(String, i64)],
    floats: &[(String, f32)],
    texts: &[(String, u8, String)],
    area_id: Option<i32>,
) -> Locals {
    let mut l = Locals::default();
    set_vars(&mut l, ints, floats, texts, AREA_VARS_CHANGED);
    if let Some(n) = area_id {
        l.ints.declare("AREA_ID".into(), n);
    }
    l
}

/// An instance's own fields in an `.are`, those the engine reads over its template's (`instance_state`).
#[derive(Clone, Copy, Debug, Default)]
pub struct InstanceValues {
    pub treasure_category: Option<i32>,
    pub pick_lock: Option<i32>,
    pub trap_detection: Option<i32>,
    pub trap_disarm: Option<i32>,
    pub is_selectable: Option<bool>,
    /// A creature's Trackable (+0xB94), the int as the file has it.
    pub trackable: Option<i32>,
    pub useable: Option<bool>,
    pub team: Option<i32>,
    pub rank: Option<i32>,
}

/// The byte fields `CCCreature::ReadFields` (0x006C06F0) reads of a creature's template (`.utc`) which the typed view of
/// the template does not carry: none where the template lacks the field, which then keeps the creature's own value (each
/// is read with the current value as the default, `CResGFF::ReadFieldBYTE` 0x00A36E90).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreatureTemplateBytes {
    /// NoPermDeath (the string 0x00B1071C, read at 0x006C0A0E).
    pub no_perm_death: Option<u8>,
    /// IsSelectable (the string 0x00B10700, read at 0x006C0A63).
    pub is_selectable: Option<u8>,
}

/// A creature template's byte fields as script states (`CCCreature::ReadFields` 0x006C06F0), to be set with the template's
/// others: NoPermDeath widened as it is into +0xBD8 (`MOVZX EDX, AL` at 0x006C0A13, the store at 0x006C0A26), the state
/// `no_perm_death` the decay reads (`CanCorpseDecay` 0x006A3AD0); IsSelectable as whether it is not 0 (`TEST AL, AL` and
/// `SETNZ AL`, 0x006C0A68) through `CCObject::SetObjectInteractive` (0x0069BA70, the call at 0x006C0A70), the state
/// `interactive`. A field the template lacks gives no state.
///
/// The exe reads three more fields the same way, each with the creature's own value as its default: StealthMode, a byte
/// given to `SetStealthEnabled` (0x006A2400, the read at 0x006C0B08 and the call at 0x006C0B13); StealthRadius, a float
/// stored at +0x7F4 (0x006C0B2F, 0x006C0B36); and Trackable, an int stored at +0xB94 (0x006C0AB5, 0x006C0AC0). They have
/// no state here because no template of the install changes them (DAOLib dev/COMBAT.md, "Templates and monsters": of
/// 7,235 readable .utc files only `aluviandarkstar.utc` has StealthMode, and it is 0, the creature's own value; none has
/// StealthRadius or Trackable). An `.are` instance's Trackable is `instance_state`'s.
pub fn creature_template_state(f: &CreatureTemplateBytes) -> Vec<(&'static str, i32)> {
    [
        ("no_perm_death", f.no_perm_death.map(i32::from)),
        ("interactive", f.is_selectable.map(|v| i32::from(v != 0))),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|v| (key, v)))
    .collect()
}

/// A template's conversation as its load keeps it: a creature's DialogResRef (`CCCreature::ReadFields` 0x006C06F0, read at
/// 0x006C0B69) and a placeable's Conversation (`CCObject::ReadFields` 0x0069AAD0), each copied in lower case
/// (`CResRef::CopyLowered` 0x00A2A090, the calls at 0x006C0B87 and 0x0069B21F) into the object's dialog (+0x3D8), with
/// HasConversation's answer whether the name is set (`ForScript_HasConversation` 0x00A29F60 into +0x860, 0x006C0B98).
/// `dialog` is empty for a template without the field or with an empty one, which on an object just made are the same:
/// no dialog and no conversation.
pub fn load_template_dialog(o: &mut crate::world::state::object::Object, dialog: &str) {
    if dialog.is_empty() {
        return;
    }
    o.strings.insert("dialog", dialog.to_ascii_lowercase());
    o.state.insert("has_conversation", 1);
}

/// The state key of an object's last hostile actor (`CCObject` +0x3B4): its object id, absent until one is read or set.
pub const LAST_HOSTILE_ACTOR: &str = "last_hostile_actor";

/// What `CCObject::ReadFields` (0x0069AAD0) reads of an `.are` instance besides its template's fields: none where the instance
/// lacks the field, which then keeps the object's own value (each is read with the current value as the default).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstanceReactions {
    /// LastHostileActor (+0x3B4).
    pub last_hostile_actor: Option<u32>,
    /// GroupOverridden (+0x3B8).
    pub group_overridden: Option<i32>,
    /// GroupForceHsti (+0x3BC).
    pub group_force_hostile: Option<i32>,
    /// EventListeners (+0x298): each record's event type and the ids listening, in the file's order.
    pub listeners: Vec<(i32, Vec<u32>)>,
    /// EventScript, where written and not empty.
    pub event_script: Option<String>,
    /// IsDestroyable (+0x2BC).
    pub is_destroyable: Option<bool>,
    /// Plot.
    pub plot: Option<bool>,
    /// Immortal.
    pub immortal: Option<u8>,
    /// The EventScripts' EnabledEvents' EventIds, in the file's order.
    pub enabled_events: Vec<i32>,
    /// GroupId.
    pub group_id: Option<u32>,
    /// AILevel.
    pub ai_level: Option<i32>,
    /// Conversation.
    pub conversation: Option<String>,
}

impl crate::world::World {
    /// The instance block of `CCObject::ReadFields` (0x0069AAD0), in its order, each field read with the object's current value
    /// as the default (so one the instance lacks leaves the template's):
    /// - EventScript, only where written and not empty (`CResRef::GetLength` at 0x0069ADD4): the object's script (+0x26C,
    ///   0x0069AE13);
    /// - IsDestroyable (+0x2BC, 0x0069AE67), Plot (+0x2C4, 0x0069AE8C) and Immortal (+0x2C0, read at 0x0069AE92);
    /// - the EventScripts' EnabledEvents: each EventId inserted in the object's switched-off set (+0x28C, CALL 0x00600F00 at
    ///   0x0069AF5F, the set `SetEventEnabled` 0x00698C00 puts a type in to switch it off), added to what the template has;
    /// - the EventListeners appended to the object's list (0x0069B0B1 loops over the records, each pushed with its ids);
    /// - LastHostileActor, GroupOverridden and GroupForceHsti (the reads from 0x0069B0CB on). The override pair is one state,
    ///   `reaction_override` (`SetReactionOverride`: +0x3B8 = 1, +0x3BC = bHostile; present while overridden, its value the
    ///   hostility), so an instance's overridden byte of 0 takes it off and a nonzero one puts it on with GroupForceHsti (the
    ///   current hostility where the instance lacks it);
    /// - GroupId (+0x3C0, 0x0069B13C);
    /// - AILevel, only where written: the object's slot 0x150 (`CCObject::SetAILevel` 0x00699FC0, CALL at 0x0069B18B), which
    ///   stores the value as given in +0x2B0 and does not go through `AIMaster::SetAILevel`'s range check or level lists,
    ///   then the lock (+0x2B4 = 1 at 0x0069B18D) against later changes;
    /// - Conversation, lowered (`CResRef::CopyLowered`, CALL 0x00A2A090 at 0x0069B21F): the object's dialog.
    ///
    /// TeamId and InteractRadius, read between them, are `instance_state`'s.
    pub fn read_instance_reactions(&mut self, object: u32, r: &InstanceReactions) {
        let Some(o) = self.get_mut(object) else {
            return;
        };
        if let Some(script) = r.event_script.as_ref().filter(|s| !s.is_empty()) {
            o.script = script.clone();
        }
        if let Some(destroyable) = r.is_destroyable {
            o.state.insert("destroyable", i32::from(destroyable));
        }
        if let Some(plot) = r.plot {
            o.state.insert("plot", i32::from(plot));
        }
        if let Some(immortal) = r.immortal {
            o.state.insert("immortal", i32::from(immortal));
        }
        o.disabled_events.extend(r.enabled_events.iter().copied());
        for (kind, ids) in &r.listeners {
            for &listener in ids {
                self.listen(object, listener, *kind);
            }
        }
        let Some(o) = self.get_mut(object) else {
            return;
        };
        if let Some(actor) = r.last_hostile_actor {
            o.state.insert(LAST_HOSTILE_ACTOR, actor as i32);
        }
        let current = o.state.get("reaction_override").copied();
        let overridden = r.group_overridden.map_or(current.is_some(), |v| v != 0);
        let hostile = r.group_force_hostile.unwrap_or_else(|| current.unwrap_or(0));
        if overridden {
            o.state.insert("reaction_override", hostile);
        } else {
            o.state.remove("reaction_override");
        }
        if let Some(group) = r.group_id {
            o.state.insert("group", group as i32);
        }
        if let Some(level) = r.ai_level {
            crate::ai::ai_level::ccobject_set_ai_level(self, object, level); // CALL [EDX + 0x150] at 0x0069B18B
            if let Some(o) = self.get_mut(object) {
                o.state.insert(crate::ai::ai_level::AI_LOCK, 1);
            }
        }
        if let Some(dialog) = r.conversation.as_ref()
            && let Some(o) = self.get_mut(object)
        {
            // HasConversation answers the resref's being set (the template load's `has_conversation`, level.rs).
            o.state.insert("has_conversation", i32::from(!dialog.is_empty()));
            o.strings.insert("dialog", dialog.to_lowercase());
        }
    }
}

/// An instance's own fields as script states, those it has alone, to be set over its template's (#275). The engine loads the
/// template, then runs the object's field reader over the .are instance (a placeable: 0x0074EFE0 loads the .utp through slot +0x1C0
/// at 0x0074F0BE, then CCPlaceable::ReadFields 0x00750370 through slot +0x5C with flag 2 at 0x0074F0FA; a creature:
/// CCCreature::ReadFields 0x006C06F0), each field read with the current value as its default (0x00A37050), so a field the instance
/// has replaces the template's and one it lacks leaves it. The states are the getters' (objects.rs FIELDS and creature.rs STATES):
/// PickLock getter 157's, TrapDetection 411's and TrapDisarm 413's, TreasureCategory a placeable's 817's and a creature's 315's,
/// IsSelectable the interactive flag (SetObjectInteractive, getter 677), Useable a placeable's interactive flag (the same), TeamId
/// and Rank GetTeam's (807) and GetCreatureRank's (183), Trackable a creature's +0xB94 as the int the instance holds
/// (0x006C0AB5, the store at 0x006C0AC0), which the party's tracking and GetCreatureCanBeTracked (765) read. InteractRadius is the
/// host's (the object's own interaction radius).
pub fn instance_state(f: &InstanceValues) -> Vec<(&'static str, i32)> {
    [
        ("treasure_category", f.treasure_category),
        ("pick_lock_level", f.pick_lock),
        ("trap_detection_difficulty", f.trap_detection),
        ("trap_disarm_difficulty", f.trap_disarm),
        ("interactive", f.is_selectable.map(i32::from)),
        ("can_be_tracked", f.trackable),
        ("interactive", f.useable.map(i32::from)),
        ("team", f.team),
        ("rank", f.rank),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|v| (key, v)))
    .collect()
}

/// An object an area places has a template and a tag, each standing for the other where it has none: (template, tag).
pub fn names(template: &str, tag: &str) -> (String, String) {
    (
        if template.is_empty() { tag } else { template }.to_owned(),
        if tag.is_empty() { template } else { tag }.to_owned(),
    )
}

/// The gender byte `CAppearance::SizeFromAprBase` (0x00748A40) compares the appearance's +0x50 with: 2, a woman (the `CMP byte ptr [ESI + 0x50], 0x2` at 0x00748A7C).
pub const FEMALE_GENDER: i32 = 2;

/// The preset radius `CAppearance::SizeFromAprBase` (0x00748A40) starts with: the float 0x3F19999A (0.6), kept where its
/// `CRules::GetFloat` finds no cell (the call at 0x00748A77, the preset stored at 0x00748A51).
pub const PRESET_RADIUS: f32 = 0.6;
/// The preset height of the same function: the float 0x3FE66666 (1.8), kept where its second `CRules::GetFloat`
/// (the call at 0x00748AAA) finds no cell.
pub const PRESET_HEIGHT: f32 = 1.8;

/// Whether an appearance's gender byte (+0x50) is a woman's, which `CAppearance::SizeFromAprBase` (0x00748A7C) tests to read
/// the female height.
pub fn is_female(gender: i32) -> bool {
    gender == FEMALE_GENDER
}

/// The apr_base column `CAppearance::SizeFromAprBase` reads the height from (by its name's hash): `Height_F` for a woman
/// (0x00748A8B, `PUSH 0x1b23d645`), else `Height` (0x00748A9C, `PUSH 0xdd1f4c1`).
pub fn height_column(female: bool) -> &'static str {
    if female { "Height_F" } else { "Height" }
}

/// An appearance's size as `CAppearance::SizeFromAprBase` leaves it: its radius (+0x60), its height (+0x64).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AprBaseSize {
    pub radius: f32,
    pub height: f32,
}

impl AprBaseSize {
    /// The diagonal `SetRadius` (0x007484A0) and `SetHeight` (0x007484E0) keep at +0x68 once both are set:
    /// sqrt((2 radius)^2 + height^2).
    pub fn size(&self) -> f32 {
        ((2.0 * self.radius).powi(2) + self.height.powi(2)).sqrt()
    }
}

/// `CAppearance::SizeFromAprBase` (0x00748A40): an appearance sized from its apr_base row (`cell` reads a column of that row,
/// `None` where it has none, as `CRules::GetFloat` 0x00A2CC80 finds no cell or there are no rules). The radius is `PerSpace`
/// (0x00748A77) over [`PRESET_RADIUS`], the height [`height_column`] of `gender` (0x00748A7C, 0x00748AAA) over
/// [`PRESET_HEIGHT`]: a found cell is taken whatever it holds, 0 too. `SetRadius` (0x00748AB9), then `SetHeight` (0x00748AC8),
/// store them.
pub fn size_from_apr_base(cell: impl Fn(&str) -> Option<f32>, gender: i32) -> AprBaseSize {
    AprBaseSize {
        radius: cell("PerSpace").unwrap_or(PRESET_RADIUS),
        height: height_from_apr_base(cell, gender),
    }
}

/// The height `CAppearance::SizeFromAprBase` (0x00748A40) hands `SetHeight` (0x00748AC8), alone, for a reader of the
/// appearance's +0x64 that has no use for its radius: the row's [`height_column`] of `gender` (0x00748A7C, the `GetFloat` at
/// 0x00748AAA), a found cell whatever it holds, [`PRESET_HEIGHT`] (0x00748A5D) where `cell` finds none.
pub fn height_from_apr_base(cell: impl Fn(&str) -> Option<f32>, gender: i32) -> f32 {
    cell(height_column(is_female(gender))).unwrap_or(PRESET_HEIGHT)
}

/// A template's name as the files have it: a creature made from a pool is saved under the resource's name it was
/// pooled by, `arl101cr_undead.utc` (the siege night's save; `CreatePool` takes a resource, 0x006598D0), and a script's
/// `CreateObject` strips the extension the same way (`Functions::create_object`). Left on, its model and template are
/// not found: a body of no model, whose commands nothing carries out (#411).
pub fn template_name(saved: &str) -> &str {
    let stem = saved.len().saturating_sub(4);
    match saved.get(stem..) {
        Some(ext) if ext.eq_ignore_ascii_case(".utc") || ext.eq_ignore_ascii_case(".utp") => &saved[..stem],
        _ => saved,
    }
}

/// The tolerance a restored placeable's X and Y meet the .are's in: the float 1e-6 at 0x00B0D94C (Y, through
/// `Math::IsWithinTolerance` 0x004EDDE0), the same value widened as the double at 0x00AE09B0 (X, inline at 0x0068359F).
const ROOM_MATCH_TOLERANCE: f32 = 1e-6;

/// Whether `b` lies within `tolerance` of `a`, the ends included, as `Math::IsWithinTolerance` (0x004EDDE0) compares on the
/// x87 stack: `b <= a + tolerance` and `b >= a - tolerance`, the sums wider than a float.
pub(crate) fn within_tolerance(a: f32, b: f32, tolerance: f32) -> bool {
    let (a, b, t) = (f64::from(a), f64::from(b), f64::from(tolerance));
    b <= a + t && b >= a - t
}

/// A restored placeable's rooms (RoomID1, RoomID2), which a save does not keep: those of the first placeable of the .are's
/// PlaceableList (struct type 9) whose X and Y the restored one's are within tolerance of, whatever its template; (-1, -1)
/// where none is (`CCArea::ReadPlaceableList` 0x00683380, its save branch, 0x0068354F-0x00683633). `file` is the .are's
/// placeables' (X, Y) and rooms, in the list's order.
pub fn saved_placeable_rooms(at: Vec2, file: impl IntoIterator<Item = (Vec2, (i32, i32))>) -> (i32, i32) {
    file.into_iter()
        .find(|(p, _)| {
            within_tolerance(p.x, at.x, ROOM_MATCH_TOLERANCE) && within_tolerance(p.y, at.y, ROOM_MATCH_TOLERANCE)
        })
        .map_or((-1, -1), |(_, rooms)| rooms)
}

/// A reverb region's class (16112, TRAR): the constant its class's slot 115 answers, `MOV EAX, 0x3` at 0x004CE240.
pub const REVERB_REGION: i32 = 3;
/// A reverb region with sounds (TRAV): its slot 115, `MOV EAX, 0x4` at 0x00A11120.
pub const SOUNDS_REGION: i32 = 4;
/// A music region (TRAM): its slot 115, `MOV EAX, 0x5` at 0x0046E640.
pub const MUSIC_REGION: i32 = 5;

/// Whether a trigger of `kind` ([`trigger_kind`]) joins its area's trigger list (+0x1C0), the one a creature's regions are
/// sought among (`World::triggers`): `CCTrigger::SetLocation` (0x0079B6B0) pushes the trigger's id there (0x0079B716) only
/// when its class's slots 0x1D4 and 0x1D8 both answer 0 (0x0079B6ED, 0x0079B6FD). The plain trigger, the transition, the
/// trap and the music region inherit `Stub::ReturnZero` (0x004137B0) for both; the reverb and sounds regions answer
/// otherwise and stay off it (DAOLib dev/AUDIO.md).
pub fn on_area_trigger_list(kind: i32) -> bool {
    kind != REVERB_REGION && kind != SOUNDS_REGION
}

/// A trigger's class as the save keeps it (SavegameAreaTriggerType 16112, which `CCTrigger::Create` 0x0067A690 makes it by) in
/// the kinds an area's load knows: 3 a reverb region, 4 a reverb region with sounds, 5 a music region; the plain trigger, the
/// transition and the trap (0, 1, 2), and a value past 5 (core's `Trigger::KindOf`: a plain one), are -1, one made from its
/// template. A trigger of the .are with no Type is a plain one (`CCArea::ReadTriggerList` 0x00687AC0: `PUSH 0x0` at 0x00687D83
/// is ReadFieldINT's default), as is a save's with no 16112 (its default 0, `MOV [ESP + 0x30],EBP` at 0x00687B9D) and one
/// past 5 (`CCTrigger::Create` 0x0067A690's default case makes a `CCTrigger`).
pub fn trigger_kind(saved_type: Option<i32>) -> i32 {
    saved_type
        .filter(|kind| (REVERB_REGION..=MUSIC_REGION).contains(kind))
        .unwrap_or(-1)
}

/// The class a trigger of a kind is saved as (16112): a reverb, sounds or music region its own (3, 4, 5); one made from a
/// template the plain trigger's (0: the .are has no Type for it, which reads 0).
pub fn trigger_type_of(kind: i32) -> i32 {
    if (REVERB_REGION..=MUSIC_REGION).contains(&kind) {
        kind
    } else {
        0
    }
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

/// The area as an object of the script world: under the id a save gave it, its script, and the file's whole VarTable as its locals
/// (also kept as `declared_vars`, what the file declared before a save's variables go over them). The caller applies what the save
/// tree kept of the area object (its variables and effects) over these.
///
/// `name_strref` is the `.are`'s `Name` LocString, which the `.are` loader reads into the area's LocString member at +0x158
/// (DAOLib dev/GUI.md, "What it is filled from"); GetName of an area is that member's text (`GETNAME` 0x0066BBA0, at
/// 0x0066BC58), kept here as `state["name_strref"]`.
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
    if let Some(a) = world.get_mut(id) {
        a.script = script.to_owned();
        a.locals = declared.clone();
        if let Some(s) = name_strref {
            a.state.insert("name_strref", s);
        }
    }
    world.declared_vars.insert(id, declared);
    id
}

/// The hero is in the area, which becomes the current list the scripts' GetObjectByTag searches (`World::by_tag`).
pub fn enter_area(world: &mut World, area_object: u32) {
    let hero = world.hero();
    if let Some(h) = world.get_mut(hero) {
        h.area = area_object;
    }
    world.enter(area_object);
}

/// script.ldf's `EVENT_TYPE_AREALOAD_SPECIAL`: `CCArea::RaiseAreaLoadSpecialEvent`'s `ADD ECX, 0x28` (0x0067F24D), one more after a
/// saved game's load (AREALOADSAVE_SPECIAL).
pub const AREALOAD_SPECIAL: i32 = 0x28;

/// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0), the area load's step 3: the area's AREALOAD_SPECIAL, 40, or
/// AREALOADSAVE_SPECIAL, 41, after a saved game's load (`SETNZ` on the saved flag and `ADD ECX, 0x28` at 0x0067F246), handed to
/// the area's handler (`CCArea::EventHandler` 0x0067F180, CALL at 0x0067F275), which runs the area's script with no switched-off
/// test (the area's part of `events::deliver`). Its creator is the player's controlled creature (`GetControlledCreature`
/// 0x0069D2E0, its id stored at +0x24 by 0x0067F25F), left OBJECT_INVALID (the event's constructor's -1) where no object answers
/// the controlled id (the `JZ` at 0x0067F255): not the hero where another member is controlled. Only the type (+0x20) and
/// the creator are written: the event's target field (+0x28) stays the constructor's -1 (0x0069BB06), the area being the
/// object the event is handed to, not a field of it.
///
/// Left: the exe hands the event to the area's script at once; here it is a queued event due now, after what the load queued
/// before it (the area's ENTER, step 2's POSTTRANSITION), which the queue delivers first. When it runs against those is
/// the load steps' sequencing (`GameModeLoading::AreaLoadSteps` 0x006C8EF0), not this function's. Its null-player test
/// (0x0067F1EC) is never taken: that one caller passes the client's player, which the load always has.
pub fn raise_area_load_special_event(world: &mut World, area: u32, saved: bool) {
    let mut e = EventData::new(AREALOAD_SPECIAL + i32::from(saved)); // MOV [ESI+0x20], ECX at 0x0067F252
    let controlled = crate::game::party::selection::controlled(world);
    if world.get(controlled).is_some() {
        e.creator = controlled; // MOV [ESI+0x24], EAX at 0x0067F25F
    }
    let at = world.now;
    world.queue_to(
        area,
        Queued {
            at,
            event: e,
            script: None,
        },
    ); // CALL 0x0067F180 at 0x0067F275
}

/// script.ldf's `EVENT_TYPE_AREALOAD_PRELOADEXIT`: the area load's step 4, `LEA ECX, [ECX*0x4 + 0x26]` (0x006C90CA).
pub const AREALOAD_PRELOADEXIT: i32 = 0x26;
/// script.ldf's `EVENT_TYPE_AREALOAD_POSTLOADEXIT`: the area load's step 8, `LEA ECX, [ECX*0x4 + 0x27]` (0x006C92D9).
pub const AREALOAD_POSTLOADEXIT: i32 = 0x27;
/// The saved flag's scale in the types of steps 4 and 8, the `*0x4` of 0x006C90CA and 0x006C92D9: 42
/// (`EVENT_TYPE_AREALOADSAVE_PRELOADEXIT`) and 43 (`EVENT_TYPE_AREALOADSAVE_POSTLOADEXIT`) after a saved game's load.
pub const SAVED_LOAD_STEP: i32 = 4;

/// `GameModeLoading::AreaLoadSteps` (0x006C8EF0), the loading mode's routine of the kind 6 (`GameModeLoading::Update`
/// 0x006C9680, the CALL at 0x006C9705): the steps an area's load ends with, one a frame by the state's +0x74 (step 6 falls
/// into 7 and 7 into 8). `area` is the area loaded, which the controlled creature is in by then (the exe asks the creature
/// for it, slot +0xA0, at each step); `saved` is the loading state's byte +0x68, 1 after a saved game's load. The host calls
/// it once, when the load's routine is over ([`World::begin_area_load_steps`]): the steps' events are queued due now in the
/// steps' order, and the queue's drain stands for the frames between them.
/// - **Step 1** (0x006C8F5C): the world map's player pins are found again for the area entered (`WorldMap::RefreshPlayerPins`
///   0x00700A90, CALL 0x006C8F74).
/// - **Step 2** (0x006C8FBA): with the world map the load's screen (`GameModeLoading` +0x14C == 0x10,
///   [`World::loading_screen_is_world_map`]) and a travel in progress (`WorldMap::IsTravelInProgress` 0x006FFB20),
///   `WorldMap::RaisePostTransitionEvent` (0x007008D0, [`World::world_map_area_load`]).
/// - **Step 3** (0x006C8FF4): the area's AREALOAD_SPECIAL ([`raise_area_load_special_event`], CALL 0x006C9030).
/// - **Step 4** (0x006C9043): AREALOAD_PRELOADEXIT, 0x26, or 0x2A after a saved game's load (0x006C90B8..0x006C90D1), its
///   creator the controlled creature (its id stored at the event's +0x24, 0x006C90DC), queued to the creature's area
///   (`AIMaster::AddEventDeltaTime(0, 0, .., area, 10, event)` 0x0064ACE0 at 0x006C9110) and delivered in the step
///   (`AIMaster::Update` 0x0064AF00 at 0x006C9122). Only the type and the creator are written: the event's target field
///   stays its constructor's -1, the area being the object it is queued to.
/// - **Step 5** (0x006C9135) is the drain's, as PRELOADEXIT is taken: the world update with a new list's scripts
///   (`vm::list_scripts`, 0x006C915E) and `CCArea::CreatePoolCreatures` (0x006C9186, `World::pools_due`).
/// - **Steps 6 and 7** (0x006C9199, 0x006C91F2) are the queue's hold of POSTLOADEXIT (`World::world_map_holds`), the pause
///   they ask for (`World::load_step_pause`) and the LOD gate ([`World::set_loading_lod`]).
/// - **Step 8** (0x006C9250): AREALOAD_POSTLOADEXIT, 0x27, or 0x2B after a saved game's load (0x006C92C4..0x006C92D9), made
///   and queued as step 4's (0x006C9320, 0x006C9333).
///
/// Left:
/// - The tests for no player, no AI master, no controlled creature and no area of it (0x006C900E..0x006C9026,
///   0x006C904E..0x006C9086, 0x006C925C..0x006C9294): the load's routine before the steps has made the player and its hero,
///   and the hero joins the party, its selection, as it is made (`party::join_new_game`), in the area the routine put it in.
///   The creator is left the event's constructor's -1 where no object answers the controlled id, as step 3's is.
/// - Step 3's test of the game's own cutscene (`EclipseGame` +0x158, the length of the name at +0x144, 0x006C8FF9), step 5's
///   same test (0x006C9149) and step 8's play of it (`GameModeCutsceneData::Create` 0x00692150 at 0x006C94B0, staged by
///   +0x160): nothing in Paragon holds that name, so it is empty here.
/// - Step 1's `RegisterAreaToken` (0x006C6FD0: the GUI's "Area" token and the journal's plot givers and destinations, which
///   the host's map builds as it draws, `panels::map::rebuild_plot_destinations`), its request for the explore mode
///   (`SetGameMode(0, 1, 0)` 0x006414A0 at 0x006C8F91) and step 8's kind 1 through slot +0x38 (0x006C9357), which ends the
///   loading state so the request is taken: the host leaves the mode itself once the steps' events have run. The camera's
///   reset (0x006C8FA7) is [`World::begin_area_load_steps`]'s answer.
/// - Step 6's count of the rooms still loading (`IAreaLayout::CountPendingRooms` 0x005C84D0, 0x006C91C5): the host has
///   the area's rooms in before it calls this, so the count is 0 and the step falls through.
/// - Step 8's rest, each the host's or with no port: the module's byte +0x49C (0x006C9347), the area's scene, sounds and
///   effects turned on (0x006C9375..0x006C9385), the game's startup script run on the controlled creature (`EclipseGame`
///   +0x128, 0x006C93D6, with the shutdown where it fails), the rooms the party stands in marked seen (`CCArea::RoomsSeen`
///   0x006886F0 at 0x006C947D), the online telemetry of the area's name (0x006C959D, 0x006C95CE) and the two tick counts
///   (+0x144, +0x150).
pub fn area_load_steps(world: &mut World, area: u32, saved: bool) {
    world.refresh_player_pins(); // step 1, CALL 0x00700A90 at 0x006C8F74
    if world.loading_screen_is_world_map() {
        world.world_map_area_load(); // step 2, CALL 0x007008D0 at 0x006C8FE1
    }
    raise_area_load_special_event(world, area, saved); // step 3, CALL 0x0067F1C0 at 0x006C9030
    let saved_step = SAVED_LOAD_STEP * i32::from(saved);
    for kind in [AREALOAD_PRELOADEXIT + saved_step, AREALOAD_POSTLOADEXIT + saved_step] {
        let mut e = EventData::new(kind); // MOV [EDI+0x20], ECX at 0x006C90D1 and 0x006C92E0
        let controlled = crate::game::party::selection::controlled(world);
        if world.get(controlled).is_some() {
            e.creator = controlled; // MOV [EDI+0x24], EAX at 0x006C90DC and 0x006C92EB
        }
        let at = world.now;
        // AddEventDeltaTime(0, 0, ...): a queued event, which the load's own drains deliver.
        world.queue_delayed_to(
            area,
            Queued {
                at,
                event: e,
                script: None,
            },
        ); // CALL 0x0064ACE0 at 0x006C9110 (step 4) and 0x006C9320 (step 8)
    }
}

/// script.ldf's `EVENT_TYPE_MODULE_LOAD`: `CCModule::Load` builds it with 0x14 (0x006055FE's block).
pub const MODULE_LOAD: i32 = 20;
/// script.ldf's `EVENT_TYPE_MODULE_START`: `CCModule::Load` builds it with 0x13 (0x006056F8's block).
pub const MODULE_START: i32 = 19;
/// script.ldf's `EVENT_TYPE_MODULE_GETCHARSTAGE`: `CCModule::Load` builds it with 0x3F (0x0060576A's block).
pub const MODULE_GETCHARSTAGE: i32 = 63;

/// The module's load, as `CCModule::Load` (0x00605430) raises it (DAOLib dev/LOAD_EVENTS.md): MODULE_LOAD (20) and, for a new game
/// (`ReadFromSave` false), MODULE_START (19), each queued to the module (`AddEventDeltaTime`) only where the module's switched-off
/// set holds no entry for it (the `equal_range` count on +0x178 at 0x006055FE and 0x006056F8 must be 0; `EnablevEvent`'s set, the
/// module object's `disabled_events`). Then MODULE_GETCHARSTAGE (63), not queued but run at once on the module's script
/// (`RunEventScripts` 0x005FEB00, called at 0x0060576E), the module its creator and target: the event is answered for the caller
/// to run at once, after the two are queued.
pub fn send_module_events(world: &mut World, from_save: bool) -> EventData {
    let module = world.module();
    let kinds: &[i32] = if from_save {
        &[MODULE_LOAD]
    } else {
        &[MODULE_LOAD, MODULE_START]
    };
    let off = |world: &World, kind: i32| world.get(module).is_some_and(|m| m.disabled_events.contains(&kind));
    for &kind in kinds {
        if off(world, kind) {
            continue;
        }
        let mut e = EventData::new(kind);
        e.target = module;
        e.creator = module;
        let at = world.now;
        // AddEventDeltaTime(0, 0, module, module, 10, event): CALL 0x0064ACE0 at 0x00605653 (20) and 0x0060574D (19).
        world.queue_delayed(Queued {
            at,
            event: e,
            script: None,
        });
    }
    let mut stage = EventData::new(MODULE_GETCHARSTAGE);
    (stage.creator, stage.target) = (module, module);
    stage
}

/// The shared character stage's default area name, `Load::s_defaultCharStageName` (0x00C35E00).
pub const DEFAULT_CHAR_STAGE_NAME: &str = "char_stage";
/// The party picker's default table name, `g_partyPickerName` (0x00C35E1C).
pub const DEFAULT_PARTY_PICKER_NAME: &str = "partypicker";

/// `CCModule::Load` (0x00605430) after its MODULE_GETCHARSTAGE has run (0x006057DF): where the module's stage area name
/// (+0x350, whose length +0x364 is tested) is still empty, as no SetPartyPickerStage gave it one, the area and the party
/// picker's table (+0x36C) both take their defaults (0x006057F3, 0x00605803). A table given with an empty area is
/// overwritten too; an area given keeps its table as it is. The stage (`SharedCharacterStage` 0x007072E0, module +0x388) is
/// then built on the area's name: that building is the host's, which stands its stage on `char_stage`.
pub fn default_char_stage_names(world: &mut World) {
    let ui = &mut world.interface;
    if ui.party_picker_area.is_empty() {
        ui.party_picker_area = DEFAULT_CHAR_STAGE_NAME.into();
        ui.party_picker_table = DEFAULT_PARTY_PICKER_NAME.into();
    }
}

/// Whether the module's own load events are due as an area is shown: once, with the first area, and not while the start menu holds
/// the module unloaded (the engine's pregame mode: New Game's `LoadModule` sends them).
pub fn module_events_due(sent: bool, held: bool) -> bool {
    !sent && !held
}

/// A trigger an area places (any kind: one from a template, or a region), as an object of the area: with no SPAWN if a save
/// restored it (`World::mark_spawned`; `CCTrigger::LoadFromStruct` 0x0079A7E0 sets its first-entry flag +0x500), its script and
/// locals from its template (a `.utt`) where it has one, else its region's script, and its own VarTable over them (`vars`). It
/// takes a new id, a restored one too: `CCArea::ReadTriggerList` (0x00687AC0) reads no ObjectID for a trigger (its save branch
/// 0x00687B16-0x00687D15 reads the class, `PUSH 0x3ef0` at 0x00687C26, and no field 0x17, where the waypoints' reader pushes
/// 0x17 at 0x0067DF13 and the creatures' at 0x006839E0).
pub struct TriggerObject<'a> {
    pub restored: bool,
    pub tag: &'a str,
    pub template: &'a str,
    pub at: Vec3,
    pub active: bool,
    pub template_locals: Option<TemplateLocals>,
    pub region_script: &'a str,
    /// The instance's block of `CCObject::ReadFields` (0x0069AAD0, called by `CCTrigger::ReadFields` 0x007993C0); empty for
    /// one restored from a save.
    pub reactions: &'a InstanceReactions,
}

/// Makes the trigger an object under the area object; returns its id. Its fields are read before it joins the area, as its
/// load reads them (`CCTrigger::ReadFields` 0x007993C0 over the template's, then the add to the area, slot 62 at 0x00687C82):
/// an EventScript over the template's or region's script, and an EnabledEvents that switches SPAWN off sends it none.
pub fn add_trigger(world: &mut World, area_object: u32, t: TriggerObject, vars: impl FnOnce(&mut Locals)) -> u32 {
    let id = world.add_as(None, ObjectType::Trigger, t.tag, t.template, area_object, t.at);
    if let Some(o) = world.get_mut(id) {
        o.active = t.active;
        match t.template_locals {
            Some(tt) => {
                o.script = tt.script;
                o.locals = tt.locals;
            }
            None => o.script = t.region_script.to_owned(),
        }
        vars(&mut o.locals);
    }
    world.read_instance_reactions(id, t.reactions);
    // An object restored from a save sends no SPAWN (its first-entry flag set: World::mark_spawned).
    if !t.restored {
        world.add_to_area(id);
    } else {
        world.mark_spawned(id);
    }
    id
}

/// A waypoint of the area as an object the scripts find by tag (a transition's destination, a patrol's): its orientation
/// the loaded quaternion's y axis (`CCObject::ReadFields` 0x0069AC75, [`crate::math::angle::y_axis`]). The caller sets its map note (CCWayPoint load, exe 0x007C4522) and applies what a save kept of it.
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
    if let Some(o) = world.get_mut(id) {
        o.active = active;
        o.load_rotation(turn);
    }
    id
}

/// A sound object of the area's own list (`CCArea::ReadSoundList` 0x0067DA40) as it is made: under the id it is read
/// with, the `.are` entry's ObjectId (0x0067DBF2) or a save's field 0x17 (0x0067DB1C), which `CCSoundObject::CCSoundObject`
/// (0x007C1F10) hands to `CCObject` (none for an entry without one, which takes a new id); its tag, place and quaternion;
/// and its Active flag (+0x4A0) as read (the `.are`'s `SetActive`, a save's `LoadFromSaveStruct` 0x007C2BE0).
pub struct SoundObject<'a> {
    pub id: Option<u32>,
    pub tag: &'a str,
    pub at: Vec3,
    pub turn: crate::math::Quat,
    pub active: bool,
}

/// Makes a sound object of the area's own list an object of the area, which `ActivateSoundByTag` (`CCArea::ActivateSoundByTag`
/// 0x0067C230, over the area's list), `PlaySoundObject` and `StopSoundObject` reach and a save writes; returns its id. Each one
/// read is added to the area (`CCSoundObject::AddToArea` 0x007C3110, called at 0x0067DB6D and 0x0067DC65: `CCObject::SetLocation`
/// 0x00696F90 and so `CCArea::AddObject`). Its playing flag (+0x4A1) is clear, as the constructor leaves it (0x007C1F10) and
/// neither load sets it. It has no script and gets no SPAWN. A sounds region's objects are not made here:
/// `CCTriggerAudioVolume::LoadSoundListFromSave` (0x0079A620) only places them (`CCObject::SetPosition`), never adding
/// them to the area, so the area's list does not hold them.
pub fn add_sound(world: &mut World, area_object: u32, s: SoundObject) -> u32 {
    let id = world.add_as(s.id, ObjectType::Sound, s.tag, "", area_object, s.at);
    if let Some(o) = world.get_mut(id) {
        o.load_rotation(s.turn);
        o.state.insert(SOUND_ACTIVE, s.active.into());
        o.state.insert(SOUND_PLAYING, 0);
    }
    id
}

/// A store of the area as an object the merchants' plots find by tag (`store_` and the merchant's), with its template's script and
/// variables, active as the area has it, and its own VarTable over them. A store reads no ObjectID from a save: it gets a new id at
/// each load (SAVES.md). The caller gives it its mark-up, mark-down and stock.
///
/// `CCArea::ReadStoreList` (0x0067AC00) makes each store (`Store::Store` 0x007ED830, whose `CCObject::CCObject` 0x00699670 takes
/// its id from `CGameObjectArray::AddObject`) and then loads it (`Store::LoadFromStruct` 0x007EB7F0). The load reads the template
/// first (vtable +0x1C8, at 0x007EB8C0 for a save's store and 0x007EB939 for the .are's) and reads the area's fields over it
/// (+0x88 at 0x007EB8D5, +0x5C at 0x007EB94E) only when that worked, returning the template's answer (0x007EB997). A store whose
/// template does not load (`template_locals` `None`: no TemplateResRef, or no .utm by it) is deleted again (vtable slot 0 with 1,
/// 0x0067AD17 and 0x0067ADFA) and never joins the area, its id spent. Answers the store's id, `None` for one deleted so.
pub fn add_store(
    world: &mut World,
    area_object: u32,
    tag: &str,
    template: &str,
    at: Vec3,
    active: bool,
    template_locals: Option<TemplateLocals>,
    vars: impl FnOnce(&mut Locals),
) -> Option<u32> {
    let id = world.add_as(None, ObjectType::Store, tag, template, area_object, at);
    let Some(tt) = template_locals else {
        // Never in the area and nothing made of it yet: it leaves no trace but its spent id, which the pool's cursor keeps.
        world.objects.remove(&id);
        return None;
    };
    let o = world.get_mut(id)?;
    o.script = tt.script;
    o.locals = tt.locals;
    o.active = active;
    vars(&mut o.locals);
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world with one placed creature, the object whose listeners `EventListener::ReadFromGff3` (0x00706290) fills.
    fn listened() -> (crate::world::World, u32) {
        let mut world = crate::world::World::default();
        let id = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        (world, id)
    }

    /// script.ldf's `EVENT_TYPE_SPAWN`, the event `World::add_to_area` queues at an object's first entry.
    const SPAWN: i32 = 3;

    /// A trigger made from a template whose script is `template_core`, with the instance block `reactions`.
    fn trigger_with(w: &mut World, reactions: &InstanceReactions) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        add_trigger(
            w,
            area,
            TriggerObject {
                restored: false,
                tag: "t",
                template: "t",
                at: Vec3::ZERO,
                active: true,
                template_locals: Some(TemplateLocals {
                    script: "template_core".into(),
                    locals: Locals::default(),
                }),
                region_script: "",
                reactions,
            },
            |_| {},
        )
    }

    /// The kinds of the events queued to `to`.
    fn kinds_to(w: &mut World, to: u32) -> Vec<i32> {
        std::iter::from_fn(|| w.next_due_to())
            .filter(|(t, _)| *t == to)
            .map(|(_, q)| q.event.kind)
            .collect()
    }

    /// `CCTrigger::ReadFields` (0x007993C0) runs `CCObject::ReadFields` before the trigger joins the area (0x00687C82): an
    /// instance whose EnabledEvents lists SPAWN (inserted in +0x28C at 0x0069AF5F) is sent none at its first entry.
    #[test]
    fn read_fields_0x0069af5f_a_triggers_switched_off_spawn_is_not_sent() {
        let mut w = World::default();
        let t = trigger_with(
            &mut w,
            &InstanceReactions {
                enabled_events: vec![SPAWN],
                ..Default::default()
            },
        );
        assert!(!kinds_to(&mut w, t).contains(&SPAWN));
    }

    /// Without the instance switching it off, the trigger's first entry sends its SPAWN.
    #[test]
    fn read_fields_0x0069af5f_a_trigger_without_the_switch_is_sent_spawn() {
        let mut w = World::default();
        let t = trigger_with(&mut w, &InstanceReactions::default());
        assert!(kinds_to(&mut w, t).contains(&SPAWN));
    }

    /// `CCTrigger::SetLocation` (0x0079B6B0) pushes a trigger on its area's +0x1C0 (0x0079B716) only when its class's slots
    /// 0x1D4 and 0x1D8 answer 0: the plain trigger, the transition and the trap (read as -1) and the music region do; the
    /// reverb and sounds regions do not.
    #[test]
    fn set_location_0x0079b6b0_only_the_reverb_and_sounds_regions_stay_off_the_trigger_list() {
        assert!(!on_area_trigger_list(REVERB_REGION));
        assert!(!on_area_trigger_list(SOUNDS_REGION));
        assert!(on_area_trigger_list(MUSIC_REGION));
        for saved in [None, Some(0), Some(1), Some(2), Some(6)] {
            assert!(on_area_trigger_list(trigger_kind(saved)), "{saved:?}");
        }
    }

    /// `CCTrigger::SetLocation` (0x0079B6B0, 0x0079B71B-0x0079B78D): the first entry's SPAWN, its creator and target the
    /// trigger itself, due at once.
    #[test]
    fn set_location_0x0079b6b0_the_first_entry_queues_spawn_from_and_to_the_trigger_now() {
        let mut w = World::default();
        let t = trigger_with(&mut w, &InstanceReactions::default());
        let now = w.now;
        let spawns: Vec<_> = std::iter::from_fn(|| w.next_due_to())
            .filter(|(_, q)| q.event.kind == SPAWN)
            .collect();
        assert_eq!(spawns.len(), 1);
        let (to, q) = &spawns[0];
        assert_eq!((*to, q.event.target, q.event.creator), (t, t, t));
        assert_eq!(q.at, now);
    }

    /// `CCTrigger::SetLocation` (0x0079B6B0): +0x500 is set at 0x0079B79F whether or not SPAWN was enabled (the `JNZ` at
    /// 0x0079B731 skips only the event): a trigger whose SPAWN was off gets none later, its SPAWN switched on again.
    #[test]
    fn set_location_0x0079b6b0_a_disabled_spawn_still_sets_the_first_entry_flag() {
        let mut w = World::default();
        let t = trigger_with(
            &mut w,
            &InstanceReactions {
                enabled_events: vec![SPAWN],
                ..Default::default()
            },
        );
        assert!(!kinds_to(&mut w, t).contains(&SPAWN));
        w.get_mut(t).unwrap().disabled_events.clear();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        crate::scripting::commands::Functions::new(&mut w).set_location(t, other, Vec3::ZERO, None);
        assert!(!kinds_to(&mut w, t).contains(&SPAWN));
    }

    /// `CCTrigger::SetLocation` (0x0079B6B0): the flag +0x500 set (`TEST EAX, EAX; JNZ` at 0x0079B723), a trigger set into
    /// another area is sent no second SPAWN.
    #[test]
    fn set_location_0x0079b6b0_a_second_entry_sends_no_spawn() {
        let mut w = World::default();
        let t = trigger_with(&mut w, &InstanceReactions::default());
        assert!(kinds_to(&mut w, t).contains(&SPAWN));
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        crate::scripting::commands::Functions::new(&mut w).set_location(t, other, Vec3::ZERO, None);
        assert!(!kinds_to(&mut w, t).contains(&SPAWN));
    }

    /// `CCTrigger::SetLocation` (0x0079B6B0): after its SPAWN the base `CCObject::SetLocation` (CALL 0x00696F90 at
    /// 0x0079B7A9) puts the trigger in the area at the position given.
    #[test]
    fn set_location_0x0079b6b0_then_the_base_set_location_places_the_trigger() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let t = w.add(
            ObjectType::Trigger,
            "t",
            "t",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let at = Vec3::new(3.0, 4.0, 0.0);
        crate::scripting::commands::Functions::new(&mut w).set_location(t, area, at, None);
        let o = w.get(t).unwrap();
        assert_eq!((o.area, o.position), (area, at));
        assert!(kinds_to(&mut w, t).contains(&SPAWN), "the first entry's SPAWN queued");
    }

    /// 0x0069AE13: a trigger instance's EventScript replaces its template's script.
    #[test]
    fn read_fields_0x0069ae13_a_triggers_event_script_replaces_its_templates() {
        let mut w = World::default();
        let t = trigger_with(
            &mut w,
            &InstanceReactions {
                event_script: Some("instance_core".into()),
                ..Default::default()
            },
        );
        assert_eq!(w.get(t).unwrap().script, "instance_core");
    }

    /// 0x0069ADCB: a trigger instance without an EventScript keeps its template's script.
    #[test]
    fn read_fields_0x0069adcb_a_trigger_without_an_event_script_keeps_its_templates() {
        let mut w = World::default();
        let t = trigger_with(&mut w, &InstanceReactions::default());
        assert_eq!(w.get(t).unwrap().script, "template_core");
    }

    /// 0x0069B0EB, 0x0069B10E: GroupOverridden and GroupForceHsti are each read with the current value as the default, so
    /// an override put on without GroupForceHsti keeps the hostility the object has, and a GroupForceHsti alone changes
    /// the hostility of an override already on.
    #[test]
    fn read_fields_0x0069b10e_the_override_pair_defaults_each_to_its_current_value() {
        let (mut w, c) = listened();
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                group_overridden: Some(1),
                group_force_hostile: Some(1),
                ..Default::default()
            },
        );
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                group_overridden: Some(1),
                ..Default::default()
            },
        );
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                group_force_hostile: Some(0),
                ..Default::default()
            },
        );
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&0));
    }

    /// `CCArea::ReadPlaceableList` (0x00683380) loads a placeable (0x0074EFE0, its ReadFields at 0x0074F0FA) before adding it to
    /// the area (0x006834DA): the instance's switched-off SPAWN, read first, holds back the add's SPAWN.
    #[test]
    fn read_fields_0x0069af5f_a_placeables_switched_off_spawn_read_before_the_add_is_not_sent() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        w.read_instance_reactions(
            p,
            &InstanceReactions {
                enabled_events: vec![SPAWN],
                ..Default::default()
            },
        );
        w.add_to_area(p);
        assert!(!kinds_to(&mut w, p).contains(&SPAWN));
    }

    /// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0): the template first (0x0074F0BE), then the instance's fields over it
    /// (`ReadFields` 0x00750370 at 0x0074F0FA), each read with the current value as its default: a field the instance has
    /// replaces the template's, one it lacks leaves it.
    #[test]
    fn load_from_area_instance_0x0074f0fa_the_instances_fields_go_over_the_templates() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let o = w.get_mut(p).unwrap();
        // The template's.
        o.state
            .extend([("team", -1), ("rank", 1), ("pick_lock_level", 30), ("interactive", 1)]);
        // The instance's.
        o.state.extend(instance_state(&InstanceValues {
            team: Some(134),
            useable: Some(false),
            ..Default::default()
        }));
        assert_eq!(o.state.get("team"), Some(&134));
        assert_eq!(o.state.get("interactive"), Some(&0));
        assert_eq!(o.state.get("rank"), Some(&1));
        assert_eq!(o.state.get("pick_lock_level"), Some(&30));
    }

    /// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0): an instance with no TemplateResRef loads no template (the `JZ` at
    /// 0x0074F0A7), but its own fields are still read (0x0074F0FA) and the add still follows the load.
    #[test]
    fn load_from_area_instance_0x0074f0a7_an_instance_without_a_template_still_reads_its_fields() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let fields = instance_state(&InstanceValues {
            team: Some(134),
            pick_lock: Some(20),
            ..Default::default()
        });
        w.get_mut(p).unwrap().state.extend(fields);
        w.read_instance_reactions(
            p,
            &InstanceReactions {
                plot: Some(true),
                ..Default::default()
            },
        );
        w.add_to_area(p);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get("team"), Some(&134));
        assert_eq!(o.state.get("pick_lock_level"), Some(&20));
        assert_eq!(o.state.get("plot"), Some(&1));
        assert!(kinds_to(&mut w, p).contains(&SPAWN));
    }

    /// `CCArea::ReadPlaceableList` (0x00683380) adds the placeable once `LoadFromAreaInstance` (0x0074EFE0) has returned: one a
    /// save restored (its first-entry flag set by its load) is sent no SPAWN, one placed fresh is sent one.
    #[test]
    fn load_from_area_instance_0x0074efe0_the_add_follows_the_load_and_a_restored_one_gets_no_spawn() {
        let mut w = World::default();
        let fresh = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let restored = w.add(ObjectType::Placeable, "q", "q", 0, Vec3::ZERO);
        w.read_instance_reactions(fresh, &InstanceReactions::default());
        w.add_to_area(fresh);
        w.mark_spawned(restored);
        w.add_to_area(restored);
        assert!(kinds_to(&mut w, fresh).contains(&SPAWN));
        assert!(!kinds_to(&mut w, restored).contains(&SPAWN));
    }

    /// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0): the CCObject part of the placeable's reader (0x0069AAD0, from
    /// `ReadFields` at 0x007503C9) reads the instance's EventScript and Plot over the template's before the add.
    #[test]
    fn load_from_area_instance_0x007503c9_the_instances_object_block_goes_over_the_templates() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let o = w.get_mut(p).unwrap();
        o.script = "template_core".into();
        o.state.insert("plot", 0);
        w.read_instance_reactions(
            p,
            &InstanceReactions {
                event_script: Some("instance_core".into()),
                plot: Some(true),
                ..Default::default()
            },
        );
        let o = w.get(p).unwrap();
        assert_eq!(o.script, "instance_core");
        assert_eq!(o.state.get("plot"), Some(&1));
        // An instance without the block keeps the template's.
        let q = w.add(ObjectType::Placeable, "q", "q", 0, Vec3::ZERO);
        w.get_mut(q).unwrap().script = "template_core".into();
        w.read_instance_reactions(q, &InstanceReactions::default());
        assert_eq!(w.get(q).unwrap().script, "template_core");
    }

    /// `CCWayPoint::Load` (0x007C4520) calls `CCObject::ReadFields`: a waypoint takes its instance's EventScript, Plot and
    /// EnabledEvents.
    #[test]
    fn read_fields_0x0069aad0_a_waypoint_takes_its_instance_block() {
        let mut w = World::default();
        let wp = add_waypoint(
            &mut w,
            0,
            None,
            "wp",
            "wp",
            Vec3::ZERO,
            true,
            crate::math::Quat::IDENTITY,
        );
        w.read_instance_reactions(
            wp,
            &InstanceReactions {
                event_script: Some("wp_core".into()),
                plot: Some(true),
                enabled_events: vec![SPAWN],
                ..Default::default()
            },
        );
        let o = w.get(wp).unwrap();
        assert_eq!(o.script, "wp_core");
        assert_eq!(o.state.get("plot"), Some(&1));
        assert!(o.disabled_events.contains(&SPAWN));
    }

    /// `Store::ReadFields` (0x007EBDD0) calls `CCObject::ReadFields`: a store instance's EventScript replaces its template's
    /// and its GroupId is taken.
    #[test]
    fn read_fields_0x0069aad0_a_store_takes_its_instance_block_over_its_template() {
        let mut w = World::default();
        let tt = TemplateLocals {
            script: "store_core".into(),
            locals: Locals::default(),
        };
        let s = add_store(&mut w, 0, "s", "s", Vec3::ZERO, true, Some(tt), |_| {}).unwrap();
        w.read_instance_reactions(
            s,
            &InstanceReactions {
                event_script: Some("instance_store".into()),
                group_id: Some(4),
                ..Default::default()
            },
        );
        let o = w.get(s).unwrap();
        assert_eq!(o.script, "instance_store");
        assert_eq!(o.state.get("group"), Some(&4));
    }

    /// 0x0069B154: TeamId is read into the current team (+0x3C4) and the original (+0x3C8) alike; the instance's team is its
    /// state's `team`, and no separate original is recorded, so the original is that team.
    #[test]
    fn read_fields_0x0069b154_team_id_is_the_current_and_original_team() {
        let state = instance_state(&InstanceValues {
            team: Some(4),
            ..Default::default()
        });
        assert_eq!(state, [("team", 4)]);
        assert!(state.iter().all(|(k, _)| *k != "team_original"));
    }

    /// 0x0069B179: an AILevel the instance lacks neither sets the level nor locks it.
    #[test]
    fn read_fields_0x0069b179_no_ai_level_leaves_it_unlocked() {
        let (mut w, c) = listened();
        let before = crate::ai::ai_level::ai_level(&w, c);
        w.read_instance_reactions(c, &InstanceReactions::default());
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), before);
        assert!(!w.get(c).unwrap().state.contains_key(crate::ai::ai_level::AI_LOCK));
    }

    /// The instance's AILevel with nothing else written.
    fn ai_level_only(level: i32) -> InstanceReactions {
        InstanceReactions {
            ai_level: Some(level),
            ..Default::default()
        }
    }

    /// `CCObject::SetAILevel` 0x00699FC0 (slot 0x150, CALL at 0x0069B18B): the level given replaces the one held.
    #[test]
    fn set_ai_level_0x00699fc0_stores_the_level_over_the_one_held() {
        let (mut w, c) = listened();
        w.get_mut(c).unwrap().state.insert("ai_level", 2);
        w.read_instance_reactions(c, &ai_level_only(3));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 3);
    }

    /// 0x00699FC4: the value is stored as given, with none of `AIMaster::SetAILevel`'s 0..=4 guard (0x0064B40C): a level
    /// past 4 and -1 are held as they are.
    #[test]
    fn set_ai_level_0x00699fc0_stores_any_value_with_no_range_check() {
        let (mut w, c) = listened();
        w.get_mut(c).unwrap().state.insert("ai_level", 2);
        w.read_instance_reactions(c, &ai_level_only(7));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 7);
        let (mut w, c) = listened();
        w.get_mut(c).unwrap().state.insert("ai_level", 2);
        w.read_instance_reactions(c, &ai_level_only(-1));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), -1);
    }

    /// 0x00699FC0 reads no lock (+0x2B4): an object already locked still takes the level, and stays locked (0x0069B18D).
    #[test]
    fn set_ai_level_0x00699fc0_stores_through_a_lock() {
        let (mut w, c) = listened();
        {
            let o = w.get_mut(c).unwrap();
            o.state.insert("ai_level", 1);
            o.state.insert(crate::ai::ai_level::AI_LOCK, 1);
        }
        w.read_instance_reactions(c, &ai_level_only(3));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 3);
        assert_eq!(w.get(c).unwrap().state.get(crate::ai::ai_level::AI_LOCK), Some(&1));
    }

    /// 0x00699FC0 has no test of the level held (unlike ForScript_SetAILevel's at 0x0064B491): the same level is stored
    /// again and the lock is still set after it.
    #[test]
    fn set_ai_level_0x00699fc0_the_level_held_is_stored_again() {
        let (mut w, c) = listened();
        w.get_mut(c).unwrap().state.insert("ai_level", 2);
        w.read_instance_reactions(c, &ai_level_only(2));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 2);
        assert_eq!(w.get(c).unwrap().state.get(crate::ai::ai_level::AI_LOCK), Some(&1));
    }

    /// The object's instance block with these EventListeners records, in the file's order.
    fn records(listeners: Vec<(i32, Vec<u32>)>) -> InstanceReactions {
        InstanceReactions {
            listeners,
            ..Default::default()
        }
    }

    /// 0x00706290: the record's event type is its EventType, 0 where the struct has none (default `PUSH 0x0` at 0x007062A9,
    /// stored to +0 at 0x007062CC); its ids listen under that type.
    #[test]
    fn read_from_gff3_0x00706290_ids_listen_under_the_event_type() {
        let (mut w, c) = listened();
        w.read_instance_reactions(c, &records(vec![(0, vec![5]), (1003, vec![6])]));
        assert_eq!(w.listeners_of(c, 0), [5]);
        assert_eq!(w.listeners_of(c, 1003), [6]);
    }

    /// 0x007062D6: a record without OjbectList gets no ids (GetList's answer other than 1 jumps past the loop), and the
    /// records after it are still read.
    #[test]
    fn read_from_gff3_0x007062d6_a_record_without_a_list_registers_nothing() {
        let (mut w, c) = listened();
        w.read_instance_reactions(c, &records(vec![(3, vec![]), (4, vec![8])]));
        assert!(w.listeners_of(c, 3).is_empty());
        assert_eq!(w.listeners_of(c, 4), [8]);
    }

    /// 0x007062E8: an empty OjbectList gets no ids (count <= 0, JLE past the loop).
    #[test]
    fn read_from_gff3_0x007062e8_an_empty_list_registers_nothing() {
        let (mut w, c) = listened();
        w.read_instance_reactions(c, &records(vec![(3, vec![])]));
        assert!(w.listeners_of(c, 3).is_empty());
    }

    /// 0x007062F0-0x0070633B: each element's ObjectId is appended, one per element, from index 0 up (push_back at
    /// 0x00706325), so the ids keep the list's order.
    #[test]
    fn read_from_gff3_0x007062f0_ids_are_appended_in_list_order() {
        let (mut w, c) = listened();
        w.read_instance_reactions(c, &records(vec![(3, vec![12, 11, 13])]));
        assert_eq!(w.listeners_of(c, 3), [12, 11, 13]);
    }

    /// 0x00706302: an element without ObjectId reads 0 (ReadFieldINT's default) and still takes its place in the list.
    #[test]
    fn read_from_gff3_0x00706302_an_element_without_an_id_is_id_0_in_its_place() {
        let (mut w, c) = listened();
        w.read_instance_reactions(c, &records(vec![(3, vec![4, 0, 6])]));
        assert_eq!(w.listeners_of(c, 3), [4, 0, 6]);
    }

    /// 0x00706325: the ids are pushed onto the vector at +4, never cleared, so they follow those already registered.
    #[test]
    fn read_from_gff3_0x00706325_ids_follow_those_already_registered() {
        let (mut w, c) = listened();
        w.listen(c, 9, 3);
        w.read_instance_reactions(c, &records(vec![(3, vec![10])]));
        assert_eq!(w.listeners_of(c, 3), [9, 10]);
    }

    /// Fixture: a VarTable text entry's `Type` for a string, case 3 of the reader's switch (0x0070448A).
    const STRING_TEXT: u8 = 3;

    /// `ScriptVariableTable::ReadFromGff3` (0x00704240) with no VarTable, or an empty one (the jumps at 0x00704314 and
    /// 0x00704333), stores nothing: the table is as it was, its changed bytes too.
    #[test]
    fn read_from_gff3_0x00704333_an_empty_vartable_leaves_the_table_as_it_was() {
        let mut l = Locals::default();
        l.ints.insert("SET".into(), 1);
        l.floats.declare("DECLARED".into(), 2.0);
        set_vars(&mut l, &[], &[], &[], INSTANCE_VARS_CHANGED);
        assert_eq!(
            (l.ints.len(), l.floats.len(), l.strings.len(), l.resources.len()),
            (1, 1, 0, 0)
        );
        assert_eq!((l.ints["SET"], l.floats["DECLARED"]), (1, 2.0));
        assert!(l.ints.is_changed("SET") && !l.floats.is_changed("DECLARED"));
    }

    /// A type 1 entry goes through `ForScript_SetLocalInt` with create 1 (0x00704442): a name the table lacks is made,
    /// one it has takes the entry's value.
    #[test]
    fn read_from_gff3_0x00704442_an_int_entry_is_made_or_takes_the_value() {
        let mut l = Locals::default();
        l.ints.declare("A".into(), 1);
        set_vars(&mut l, &[("A".into(), 5), ("B".into(), 2)], &[], &[], AREA_VARS_CHANGED);
        assert_eq!((l.ints["A"], l.ints["B"]), (5, 2));
    }

    /// A type 2 entry goes through `ForScript_SetLocalFloat` with create 1 (0x00704480).
    #[test]
    fn read_from_gff3_0x00704480_a_float_entry_is_made_or_takes_the_value() {
        let mut l = Locals::default();
        l.floats.declare("F".into(), 0.5);
        set_vars(
            &mut l,
            &[],
            &[("F".into(), 1.5), ("G".into(), -2.0)],
            &[],
            AREA_VARS_CHANGED,
        );
        assert_eq!((l.floats["F"], l.floats["G"]), (1.5, -2.0));
        assert!(!l.ints.contains_key("F"));
    }

    /// A type 3 entry goes through `ForScript_SetLocalString` (0x00704511): a string, and no resource of that name.
    #[test]
    fn read_from_gff3_0x00704511_a_string_entry_is_a_string_and_no_resource() {
        let mut l = Locals::default();
        set_vars(
            &mut l,
            &[],
            &[],
            &[("S".into(), STRING_TEXT, "text".into())],
            AREA_VARS_CHANGED,
        );
        assert_eq!(l.strings["S"], "text");
        assert!(!l.resources.contains_key("S"));
    }

    /// A type 12 entry goes through `ForScript_SetLocalResource` (0x007047CF): a resource, and no string of that name.
    #[test]
    fn read_from_gff3_0x007047cf_a_resource_entry_is_a_resource_and_no_string() {
        let mut l = Locals::default();
        set_vars(
            &mut l,
            &[],
            &[],
            &[("R".into(), RESOURCE_TEXT, "res".into())],
            AREA_VARS_CHANGED,
        );
        assert_eq!(l.resources["R"], "res");
        assert!(!l.strings.contains_key("R"));
    }

    /// The entries are stored in the list's order (the loop 0x00704340..0x00704800), each by a setter that overwrites:
    /// of two of one name and type the later's value is kept.
    #[test]
    fn read_from_gff3_0x00704800_a_later_entry_of_the_same_name_wins() {
        let mut l = Locals::default();
        set_vars(
            &mut l,
            &[("A".into(), 1), ("A".into(), 9)],
            &[("F".into(), 1.0), ("F".into(), 3.0)],
            &[
                ("S".into(), STRING_TEXT, "first".into()),
                ("S".into(), STRING_TEXT, "last".into()),
            ],
            AREA_VARS_CHANGED,
        );
        assert_eq!((l.ints["A"], l.floats["F"], l.strings["S"].as_str()), (9, 3.0, "last"));
        assert_eq!((l.ints.len(), l.floats.len(), l.strings.len()), (1, 1, 1));
    }

    /// An area's own VarTable is read with the changed flag 0 (0x00688323): the setters store the value and skip the
    /// changed byte (the `JZ` at 0x00703DD1), so none is set, one a script set before stays set, and a save writes only
    /// that one.
    #[test]
    fn read_from_gff3_0x00688323_the_areas_own_variables_are_stored_unchanged() {
        let mut l = Locals::default();
        l.ints.insert("SCRIPT_SET".into(), 1);
        set_vars(
            &mut l,
            &[("SCRIPT_SET".into(), 4), ("I".into(), 2)],
            &[("F".into(), 1.5)],
            &[
                ("S".into(), STRING_TEXT, "text".into()),
                ("R".into(), RESOURCE_TEXT, "res".into()),
            ],
            AREA_VARS_CHANGED,
        );
        assert!(!l.ints.is_changed("I") && !l.floats.is_changed("F"));
        assert!(!l.strings.is_changed("S") && !l.resources.is_changed("R"));
        assert!(l.ints.is_changed("SCRIPT_SET"));
        assert_eq!(
            l.write_to_save(),
            [(
                "SCRIPT_SET".to_owned(),
                crate::world::state::script_variables::SavedVar::Int(4)
            )]
        );
    }

    /// An `.are` instance's VarTable is read with the changed flag 1 (`CCObject::ReadFields`' `(flags & 1) != 1` at
    /// 0x0069B1DC with the instance loaders' flags 2): every variable stored has its changed byte set (0x00703DD3), a
    /// template's declared one it overwrites too, and `ScriptVariableTable::WriteToSave` (0x00705A70) writes them all;
    /// a template's variable the instance does not name stays unchanged and unwritten.
    #[test]
    fn read_from_gff3_0x0069b1e3_an_instances_variables_are_stored_changed_and_saved() {
        use crate::world::state::script_variables::SavedVar;
        let mut l = Locals::default();
        l.ints.declare("TEMPLATE_ONLY".into(), 7);
        l.ints.declare("I".into(), 0);
        set_vars(
            &mut l,
            &[("I".into(), 2)],
            &[("F".into(), 1.5)],
            &[
                ("S".into(), STRING_TEXT, "text".into()),
                ("R".into(), RESOURCE_TEXT, "res".into()),
            ],
            INSTANCE_VARS_CHANGED,
        );
        assert!(l.ints.is_changed("I") && l.floats.is_changed("F"));
        assert!(l.strings.is_changed("S") && l.resources.is_changed("R"));
        assert!(!l.ints.is_changed("TEMPLATE_ONLY"));
        assert_eq!(
            l.write_to_save(),
            [
                ("F".to_owned(), SavedVar::Float(1.5)),
                ("I".to_owned(), SavedVar::Int(2)),
                ("R".to_owned(), SavedVar::Resource("res".into())),
                ("S".to_owned(), SavedVar::Text("text".into())),
            ]
        );
    }

    /// `ForScript_SetLocalResource` (0x00704200) with the changed flag 0 (an area's own VarTable, 0x00688323): the text is
    /// assigned over what the variable held (0x00704220), and the changed byte is left as it was (the `JZ` at 0x0070422A):
    /// a declared resource stays unchanged, one a script set before stays changed.
    #[test]
    fn for_script_set_local_resource_0x00704200_changed_0_keeps_the_changed_byte() {
        let mut l = Locals::default();
        l.resources.declare("DECLARED".into(), "old.ncs".into());
        l.resources.insert("SCRIPT_SET".into(), "old.dlg".into());
        set_vars(
            &mut l,
            &[],
            &[],
            &[
                ("DECLARED".into(), RESOURCE_TEXT, "new.ncs".into()),
                ("SCRIPT_SET".into(), RESOURCE_TEXT, "new.dlg".into()),
            ],
            AREA_VARS_CHANGED,
        );
        assert_eq!(
            (l.resources["DECLARED"].as_str(), l.resources["SCRIPT_SET"].as_str()),
            ("new.ncs", "new.dlg")
        );
        assert!(!l.resources.is_changed("DECLARED"));
        assert!(l.resources.is_changed("SCRIPT_SET"));
    }

    /// The area object's variables are its file's, read with the changed flag 0 (0x00688323), and AREA_ID beside them:
    /// a fresh area's save writes no variable.
    #[test]
    fn read_from_gff3_0x00688323_a_fresh_areas_declared_locals_write_nothing_to_a_save() {
        let l = declared_locals(
            &[("AREA_PARTY_CAMP".into(), 1)],
            &[("F".into(), 0.5)],
            &[("S".into(), STRING_TEXT, "t".into())],
            Some(54),
        );
        assert_eq!(l.ints["AREA_PARTY_CAMP"], 1);
        assert!(l.write_to_save().is_empty());
    }

    #[test]
    fn the_area_declares_its_id_with_its_vartable() {
        let l = declared_locals(&[("AREA_PARTY_CAMP".into(), 1)], &[], &[], Some(54));
        assert_eq!((l.ints["AREA_PARTY_CAMP"], l.ints["AREA_ID"]), (1, 54));
        assert!(!declared_locals(&[], &[], &[], None).ints.contains_key("AREA_ID"));
    }

    #[test]
    fn an_instance_gives_only_the_fields_it_has() {
        assert!(instance_state(&InstanceValues::default()).is_empty());
        let f = InstanceValues {
            pick_lock: Some(30),
            useable: Some(false),
            team: Some(4),
            ..InstanceValues::default()
        };
        assert_eq!(
            instance_state(&f),
            vec![("pick_lock_level", 30), ("interactive", 0), ("team", 4)]
        );
    }

    /// 0x006C0A13 (`MOVZX EDX, AL`) and 0x006C0A26: the template's NoPermDeath byte is +0xBD8 as it is, widened.
    #[test]
    fn read_fields_0x006c06f0_no_perm_death_is_the_templates_byte_widened() {
        let state = |v: u8| {
            creature_template_state(&CreatureTemplateBytes {
                no_perm_death: Some(v),
                ..Default::default()
            })
        };
        assert_eq!(state(1), [("no_perm_death", 1)]);
        assert_eq!(state(0), [("no_perm_death", 0)]);
        assert_eq!(state(200), [("no_perm_death", 200)], "the byte, not its truth");
    }

    /// 0x006C0A68 (`TEST AL, AL`, `SETNZ AL`) and 0x006C0A70: SetObjectInteractive is given whether IsSelectable is not 0.
    #[test]
    fn read_fields_0x006c06f0_is_selectable_sets_interactive_to_its_truth() {
        let state = |v: u8| {
            creature_template_state(&CreatureTemplateBytes {
                is_selectable: Some(v),
                ..Default::default()
            })
        };
        assert_eq!(state(1), [("interactive", 1)]);
        assert_eq!(state(7), [("interactive", 1)]);
        assert_eq!(state(0), [("interactive", 0)]);
    }

    /// Each byte is read with the creature's own as its default (0x006C09FA, 0x006C0A46): a template without the field
    /// writes nothing of it, and the one it has does not write the other.
    #[test]
    fn read_fields_0x006c06f0_a_template_without_a_byte_leaves_the_creatures_own() {
        assert!(creature_template_state(&CreatureTemplateBytes::default()).is_empty());
        let mut state: std::collections::HashMap<&str, i32> = [("no_perm_death", 1), ("interactive", 0)].into();
        state.extend(creature_template_state(&CreatureTemplateBytes {
            is_selectable: Some(1),
            ..Default::default()
        }));
        assert_eq!((state["no_perm_death"], state["interactive"]), (1, 1));
        state.extend(creature_template_state(&CreatureTemplateBytes {
            no_perm_death: Some(0),
            ..Default::default()
        }));
        assert_eq!((state["no_perm_death"], state["interactive"]), (0, 1));
    }

    /// 0x006C0AB5 and 0x006C0AC0: the instance's Trackable is +0xB94 as the int it holds; an instance without it writes
    /// nothing.
    #[test]
    fn read_fields_0x006c06f0_an_instances_trackable_is_stored_as_its_int() {
        let state = |trackable| {
            instance_state(&InstanceValues {
                trackable,
                ..Default::default()
            })
        };
        assert_eq!(state(Some(0)), [("can_be_tracked", 0)]);
        assert_eq!(state(Some(1)), [("can_be_tracked", 1)]);
        assert_eq!(state(Some(-3)), [("can_be_tracked", -3)]);
        assert!(state(None).is_empty());
    }

    /// The instance's read follows the template's with the flag as it then stands for its default (0x006C0A46): its
    /// IsSelectable stands over the template's, and an instance without one leaves the template's.
    #[test]
    fn read_fields_0x006c06f0_an_instances_is_selectable_stands_over_its_templates() {
        let template = creature_template_state(&CreatureTemplateBytes {
            is_selectable: Some(1),
            ..Default::default()
        });
        let mut state: std::collections::HashMap<&str, i32> = template.iter().copied().collect();
        state.extend(instance_state(&InstanceValues {
            is_selectable: Some(false),
            ..Default::default()
        }));
        assert_eq!(state["interactive"], 0);
        let mut state: std::collections::HashMap<&str, i32> = template.into_iter().collect();
        state.extend(instance_state(&InstanceValues::default()));
        assert_eq!(state["interactive"], 1);
    }

    /// 0x006C0B87 (`CResRef::CopyLowered`) and 0x006C0B98: a found DialogResRef is the creature's dialog in lower case, and
    /// HasConversation is then 1.
    #[test]
    fn read_fields_0x006c06f0_the_dialog_is_kept_in_lower_case_with_has_conversation() {
        let (mut world, id) = listened();
        load_template_dialog(world.get_mut(id).unwrap(), "PRE100_Duncan_Talk");
        let o = world.get(id).unwrap();
        assert_eq!(o.strings.get("dialog").map(String::as_str), Some("pre100_duncan_talk"));
        assert_eq!(o.state.get("has_conversation"), Some(&1));
    }

    /// 0x006C0B6E: with no DialogResRef the copy and the HasConversation byte are both jumped past.
    #[test]
    fn read_fields_0x006c06f0_no_dialog_writes_neither_the_name_nor_has_conversation() {
        let (mut world, id) = listened();
        load_template_dialog(world.get_mut(id).unwrap(), "");
        let o = world.get(id).unwrap();
        assert!(!o.strings.contains_key("dialog"));
        assert!(!o.state.contains_key("has_conversation"));
    }

    /// `CResRef::IsNotEmpty` (0x00A29F60) tests only the name's first byte (+0x21, `SETNZ` at 0x00A29F65): a name of one
    /// character is set.
    #[test]
    fn is_not_empty_0x00a29f60_a_name_of_one_character_is_set() {
        let (mut world, id) = listened();
        load_template_dialog(world.get_mut(id).unwrap(), "X");
        let o = world.get(id).unwrap();
        assert_eq!(o.strings.get("dialog").map(String::as_str), Some("x"));
        assert_eq!(o.state.get("has_conversation"), Some(&1));
    }

    /// `CResRef::IsNotEmpty` (0x00A29F60): an instance's empty Conversation over a template's set one is an empty resref,
    /// and HasConversation's byte becomes 0.
    #[test]
    fn is_not_empty_0x00a29f60_an_empty_instance_conversation_is_no_conversation() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, crate::math::Vec3::ZERO);
        load_template_dialog(w.get_mut(c).unwrap(), "template_dlg");
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                conversation: Some(String::new()),
                ..Default::default()
            },
        );
        assert_eq!(w.get(c).unwrap().state.get("has_conversation"), Some(&0));
    }

    #[test]
    fn a_template_and_a_tag_stand_for_each_other() {
        assert_eq!(names("", "wp"), ("wp".to_owned(), "wp".to_owned()));
        assert_eq!(names("utc", ""), ("utc".to_owned(), "utc".to_owned()));
        assert_eq!(names("utc", "tag"), ("utc".to_owned(), "tag".to_owned()));
    }

    /// A restored placeable stands between the rooms of the file's placeable at its place, whatever that one's template, and
    /// between none when it has been moved (`CCArea::ReadPlaceableList` 0x00683380: X failing 0x006835B4 `JZ 0x0068369c` or
    /// 0x006835C3 `JNZ 0x006836a2`, Y failing `Math::IsWithinTolerance` 0x004EDDE0 at 0x006835F1 `JZ 0x006836a2`).
    #[test]
    fn a_restored_placeables_rooms_are_the_file_placeables_at_its_place() {
        let file = [(Vec2::new(1.0, 2.0), (3, 4)), (Vec2::new(5.0, 6.0), (7, -1))];
        assert_eq!(saved_placeable_rooms(Vec2::new(5.0, 6.0), file), (7, -1));
        assert_eq!(saved_placeable_rooms(Vec2::new(5.0, 6.001), file), (-1, -1));
        assert_eq!(saved_placeable_rooms(Vec2::new(5.001, 6.0), file), (-1, -1));
        // The ends are inside: the tolerance itself still matches (the float 1e-6 at 0x00B0D94C).
        assert_eq!(
            saved_placeable_rooms(Vec2::new(1e-6, 0.0), [(Vec2::new(0.0, 0.0), (2, 2))]),
            (2, 2)
        );
    }

    /// The kinds a save keeps come back as the area's load makes them: the regions as themselves (`CCTrigger::Create` 0x0067A690
    /// cases 3 to 5), the template triggers as template triggers, and a class past 5 or none as a plain one (Create's default
    /// case; 16112's default 0 at 0x00687B9D).
    #[test]
    fn a_triggers_kind_survives_its_save() {
        for kind in [-1, 3, 4, 5] {
            assert_eq!(trigger_kind(Some(trigger_type_of(kind))), kind);
        }
        assert_eq!(
            [
                trigger_kind(Some(1)),
                trigger_kind(Some(2)),
                trigger_kind(Some(9)),
                trigger_kind(None)
            ],
            [-1; 4]
        );
    }

    #[test]
    fn the_module_events_are_due_once_and_not_while_held() {
        assert!(module_events_due(false, false));
        assert!(!module_events_due(true, false));
        assert!(!module_events_due(false, true));
    }

    #[test]
    fn a_new_games_module_load_queues_load_and_start_and_a_saves_load_alone() {
        let mut world = World::default();
        send_module_events(&mut world, false);
        let both = (world.has_queued(MODULE_LOAD), world.has_queued(MODULE_START));
        let mut world = World::default();
        send_module_events(&mut world, true);
        assert_eq!(both, (true, true));
        assert_eq!(
            (world.has_queued(MODULE_LOAD), world.has_queued(MODULE_START)),
            (true, false)
        );
    }

    /// `CCModule::Load` (0x00605430): an event the module has switched off is not queued (the `equal_range` count at 0x006055FE),
    /// and GETCHARSTAGE is answered to run at once on the module, never queued (0x0060576E).
    #[test]
    fn module_load_0x00605430_skips_a_switched_off_event_and_runs_getcharstage_at_once() {
        let mut world = World::default();
        let module = world.module();
        world.get_mut(module).unwrap().disabled_events.insert(MODULE_START);
        let stage = send_module_events(&mut world, false);
        assert!(world.has_queued(MODULE_LOAD));
        assert!(!world.has_queued(MODULE_START));
        assert!(!world.has_queued(MODULE_GETCHARSTAGE));
        assert_eq!(
            (stage.kind, stage.creator, stage.target),
            (MODULE_GETCHARSTAGE, module, module)
        );
    }

    /// An area of the module with the hero in it and one more creature of the party, `a`: (hero, a, area).
    fn area_with_two() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
        crate::world::area_objects::add_to_object_lists(&mut w, hero, area);
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        (w, hero, a, area)
    }

    /// Every event the queue hands on: (delivered to, kind, creator).
    fn drained(w: &mut World) -> Vec<(u32, i32, u32)> {
        std::iter::from_fn(|| w.next_due_to())
            .map(|(to, q)| (to, q.event.kind, q.event.creator))
            .collect()
    }

    /// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0): a load that is no save's raises AREALOAD_SPECIAL, 0x28 plus the
    /// saved flag's `SETNZ` of 0 (0x0067F246-0x0067F24D), to the area.
    #[test]
    fn raise_area_load_special_event_0x0067f1c0_is_40_after_a_fresh_load() {
        let (mut w, hero, _, area) = area_with_two();
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
        raise_area_load_special_event(&mut w, area, false);
        assert_eq!(drained(&mut w), [(area, AREALOAD_SPECIAL, hero)]);
        assert_eq!(AREALOAD_SPECIAL, 40);
    }

    /// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0): after a saved game's load the flag adds one, AREALOADSAVE_SPECIAL 41.
    #[test]
    fn raise_area_load_special_event_0x0067f1c0_is_41_after_a_saves_load() {
        let (mut w, hero, _, area) = area_with_two();
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
        raise_area_load_special_event(&mut w, area, true);
        assert_eq!(drained(&mut w), [(area, AREALOAD_SPECIAL + 1, hero)]);
    }

    /// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0): the creator is the controlled creature (`GetControlledCreature`
    /// 0x0069D2E0, its id stored at +0x24 at 0x0067F25F), the member controlled and not the hero.
    #[test]
    fn raise_area_load_special_event_0x0067f1c0_its_creator_is_the_controlled_creature() {
        let (mut w, hero, a, area) = area_with_two();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[a, hero],
            true
        ));
        raise_area_load_special_event(&mut w, area, false);
        assert_eq!(drained(&mut w), [(area, AREALOAD_SPECIAL, a)]);
    }

    /// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0): where no object answers the controlled id (the `JZ` at 0x0067F255),
    /// the creator stays the constructor's -1 (0x0069BB03), OBJECT_INVALID; with none selected too. The event is raised
    /// either way.
    #[test]
    fn raise_area_load_special_event_0x0067f1c0_with_no_controlled_object_its_creator_is_invalid() {
        let (mut w, _, _, area) = area_with_two();
        w.party_state.selection.clear();
        w.party_state.selection.push(0x7fff_0000);
        raise_area_load_special_event(&mut w, area, false);
        assert_eq!(
            drained(&mut w),
            [(area, AREALOAD_SPECIAL, crate::scripting::value::OBJECT_INVALID)]
        );
        w.party_state.selection.clear();
        raise_area_load_special_event(&mut w, area, true);
        assert_eq!(
            drained(&mut w),
            [(area, AREALOAD_SPECIAL + 1, crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0) writes the event's type (+0x20, 0x0067F252) and creator (+0x24,
    /// 0x0067F25F) alone: its target field (+0x28) stays the constructor's -1 (0x0069BB06), the area being the object it is
    /// handed to (ECX at 0x0067F273).
    #[test]
    fn raise_area_load_special_event_0x0067f1c0_leaves_the_events_target_unset() {
        let (mut w, hero, _, area) = area_with_two();
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
        raise_area_load_special_event(&mut w, area, false);
        let (to, q) = w.next_due_to().unwrap();
        assert_eq!(to, area);
        assert_eq!(q.event.target, crate::scripting::value::OBJECT_INVALID);
        assert!(w.next_due_to().is_none());
    }

    /// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0) hands the event to `CCArea::EventHandler` with 10 (0x0067F275), whose
    /// branch runs the area's script (`RunAreaEventScript` 0x0067D6D0) asking no switched-off set: the area's script runs
    /// with the type switched off on it, and nothing else runs.
    #[test]
    fn raise_area_load_special_event_0x0067f1c0_runs_the_areas_script_though_switched_off() {
        struct Table(std::collections::HashMap<String, std::sync::Arc<crate::scripting::machine::Script>>);
        impl crate::scripting::events::Scripts for Table {
            fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                self.0.get(name).cloned()
            }
        }
        let (mut w, hero, a, area) = area_with_two();
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
        let a_script = w.get_mut(area).unwrap();
        a_script.script = "rec".into();
        a_script.disabled_events.insert(AREALOAD_SPECIAL);
        w.get_mut(a).unwrap().script = "rec".into();
        w.get_mut(hero).unwrap().script = "rec".into();
        let rec = std::sync::Arc::new(crate::scripting::machine::Script::assemble(
            "rec",
            vec![crate::scripting::machine::Op::Retn],
        ));
        let mut table = Table([("rec".to_owned(), rec)].into_iter().collect());
        raise_area_load_special_event(&mut w, area, false);
        let done = crate::scripting::events::dispatch(&mut w, &mut table, None);
        assert_eq!(
            done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(),
            [(area, AREALOAD_SPECIAL)]
        );
    }

    /// An area load come to its steps: the loading mode entered for a request of `kind` (2 a saved game's load, 7 an area
    /// transition), what that queued taken off, and the hero controlled in `area`.
    fn at_the_load_steps(kind: i32) -> (World, u32, u32, u32) {
        let (mut w, hero, a, area) = area_with_two();
        w.get_mut(hero).unwrap().area = area;
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
        w.begin_loading(kind);
        drained(&mut w);
        (w, hero, a, area)
    }

    /// `GameModeLoading::AreaLoadSteps` (0x006C8EF0) step 1: `WorldMap::RefreshPlayerPins` (CALL 0x00700A90 at 0x006C8F74)
    /// makes the pin of the area entered the primary map's player pin.
    #[test]
    fn area_load_steps_0x006c8ef0_refreshes_the_world_maps_player_pins() {
        use crate::gui::worldmap::{MapDef, PinDef};
        let (mut w, _, _, area) = at_the_load_steps(7);
        let pin = |tag: &str, area: &str| PinDef {
            tag: tag.into(),
            name: 1,
            tooltip: 2,
            area: area.into(),
            waypoint: String::new(),
            terrain: 0,
            icon: 0,
            state: 2,
            x: 0,
            y: 0,
        };
        w.add_world_maps(vec![MapDef {
            name: "wm.map".into(),
            parent: String::new(),
            tag: "wm".into(),
            kind: 1,
            pins: vec![pin("p_other", "elsewhere"), pin("p_here", "x")],
            trails: Vec::new(),
        }]);
        let map = w.by_tag("wm", 0).unwrap();
        let here = w.by_tag("p_here", 0).unwrap();
        w.interface.world_map.primary = map;
        assert_ne!(w.interface.world_map.maps[&map].player, here);
        area_load_steps(&mut w, area, false);
        assert_eq!(w.interface.world_map.maps[&map].player, here);
    }

    /// Step 2 (0x006C8FBA..0x006C8FE1): with the world map the load's screen (+0x14C == 0x10: a transition's load with a
    /// travel state) and a travel in progress (`WorldMap` +0x100), POSTTRANSITION (103) goes to the module.
    #[test]
    fn area_load_steps_0x006c8ef0_raises_posttransition_under_the_world_map_while_travelling() {
        use crate::gui::worldmap::POST_TRANSITION;
        let (mut w, _, _, area) = at_the_load_steps(7);
        w.interface.world_map.travel.state = 1;
        w.interface.world_map.travelling = true;
        area_load_steps(&mut w, area, false);
        let module = w.module();
        assert_eq!(
            drained(&mut w).first(),
            Some(&(module, POST_TRANSITION, crate::scripting::value::OBJECT_INVALID))
        );
    }

    /// Step 2's `JNZ` at 0x006C8FC1: a load whose screen is not the world map (a saved game's, whose kind sets the Loading
    /// scene; a transition with no travel state, which `UseWorldMapAsScreen` 0x006C6092 refuses) raises no POSTTRANSITION,
    /// though +0x100 is set.
    #[test]
    fn area_load_steps_0x006c8ef0_raises_no_posttransition_under_another_screen() {
        use crate::gui::worldmap::POST_TRANSITION;
        let (mut w, _, _, area) = at_the_load_steps(2);
        w.interface.world_map.travel.state = 1;
        w.interface.world_map.travelling = true;
        area_load_steps(&mut w, area, true);
        assert!(drained(&mut w).iter().all(|e| e.1 != POST_TRANSITION), "a save's load");
        let (mut w, _, _, area) = at_the_load_steps(7);
        w.interface.world_map.travel.state = 0;
        w.interface.world_map.travelling = true;
        area_load_steps(&mut w, area, false);
        assert!(
            drained(&mut w).iter().all(|e| e.1 != POST_TRANSITION),
            "no travel state"
        );
    }

    /// Step 2's `JZ` at 0x006C8FDD: the world map the screen but `IsTravelInProgress` (0x006FFB20) false, no POSTTRANSITION.
    #[test]
    fn area_load_steps_0x006c8ef0_raises_no_posttransition_with_no_travel_in_progress() {
        use crate::gui::worldmap::POST_TRANSITION;
        let (mut w, _, _, area) = at_the_load_steps(7);
        w.interface.world_map.travel.state = 2;
        w.interface.world_map.travelling = false;
        area_load_steps(&mut w, area, false);
        assert!(drained(&mut w).iter().all(|e| e.1 != POST_TRANSITION));
    }

    /// Step 3 (CALL 0x0067F1C0 at 0x006C9030): the area's AREALOAD_SPECIAL with the saved flag, 40 or 41, its creator the
    /// controlled creature.
    #[test]
    fn area_load_steps_0x006c8ef0_raises_the_areas_special_with_the_saved_flag() {
        for (saved, kind) in [(false, 40), (true, 41)] {
            let (mut w, hero, _, area) = at_the_load_steps(7);
            area_load_steps(&mut w, area, saved);
            let special: Vec<_> = drained(&mut w)
                .into_iter()
                .filter(|e| e.1 == AREALOAD_SPECIAL + i32::from(saved))
                .collect();
            assert_eq!(special, [(area, kind, hero)]);
        }
    }

    /// Step 4 (0x006C90B8..0x006C9110): PRELOADEXIT, 0x26, or 0x2A where the saved flag (+0x68) is 1, queued to the
    /// controlled creature's area.
    #[test]
    fn area_load_steps_0x006c8ef0_queues_preloadexit_38_or_42_to_the_area() {
        assert_eq!((AREALOAD_PRELOADEXIT, SAVED_LOAD_STEP), (0x26, 4));
        for (saved, kind) in [(false, 38), (true, 42)] {
            let (mut w, hero, _, area) = at_the_load_steps(7);
            area_load_steps(&mut w, area, saved);
            let got: Vec<_> = drained(&mut w).into_iter().filter(|e| matches!(e.1, 38 | 42)).collect();
            assert_eq!(got, [(area, kind, hero)]);
        }
    }

    /// Step 8 (0x006C92C4..0x006C9320): POSTLOADEXIT, 0x27, or 0x2B where the saved flag is 1, queued to the controlled
    /// creature's area.
    #[test]
    fn area_load_steps_0x006c8ef0_queues_postloadexit_39_or_43_to_the_area() {
        assert_eq!(AREALOAD_POSTLOADEXIT, 0x27);
        for (saved, kind) in [(false, 39), (true, 43)] {
            let (mut w, hero, _, area) = at_the_load_steps(7);
            area_load_steps(&mut w, area, saved);
            let got: Vec<_> = drained(&mut w).into_iter().filter(|e| matches!(e.1, 39 | 43)).collect();
            assert_eq!(got, [(area, kind, hero)]);
        }
    }

    /// 0x006C90DC and 0x006C92EB store the controlled creature's id (`CCPlayer::GetControlledCreature` 0x0069D2E0) at the
    /// events' +0x24: the member controlled, not the hero.
    #[test]
    fn area_load_steps_0x006c8ef0_the_load_exits_creator_is_the_controlled_creature() {
        let (mut w, hero, a, area) = at_the_load_steps(7);
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[a, hero],
            true
        ));
        area_load_steps(&mut w, area, false);
        let got: Vec<_> = drained(&mut w).into_iter().filter(|e| matches!(e.1, 38 | 39)).collect();
        assert_eq!(got, [(area, 38, a), (area, 39, a)]);
    }

    /// Steps 4 and 8 write the event's type (+0x20) and creator (+0x24) alone: the target field stays the constructor's -1,
    /// the area being `AddEventDeltaTime`'s addressee (0x006C90F6, 0x006C931A), and the event has no arguments.
    #[test]
    fn area_load_steps_0x006c8ef0_the_load_exits_have_no_target_field_and_no_arguments() {
        let (mut w, _, _, area) = at_the_load_steps(7);
        area_load_steps(&mut w, area, false);
        let mut seen = 0;
        while let Some((to, q)) = w.next_due_to() {
            if matches!(q.event.kind, 38 | 39) {
                seen += 1;
                assert_eq!(to, area);
                assert_eq!(q.event.target, crate::scripting::value::OBJECT_INVALID);
                assert!(q.event.ints.is_empty() && q.event.strings.is_empty() && q.event.objects.is_empty());
            }
        }
        assert_eq!(seen, 2);
    }

    /// The steps' order: step 2's POSTTRANSITION, step 3's SPECIAL, step 4's PRELOADEXIT, step 8's POSTLOADEXIT, each
    /// once a load.
    #[test]
    fn area_load_steps_0x006c8ef0_raises_its_events_in_the_steps_order_once_each() {
        use crate::gui::worldmap::POST_TRANSITION;
        let (mut w, hero, _, area) = at_the_load_steps(7);
        w.interface.world_map.travel.state = 2;
        w.interface.world_map.travelling = true;
        area_load_steps(&mut w, area, false);
        let module = w.module();
        assert_eq!(
            drained(&mut w),
            [
                (module, POST_TRANSITION, crate::scripting::value::OBJECT_INVALID),
                (area, AREALOAD_SPECIAL, hero),
                (area, AREALOAD_PRELOADEXIT, hero),
                (area, AREALOAD_POSTLOADEXIT, hero),
            ]
        );
    }

    /// Step 4's PRELOADEXIT is delivered in its step (`AIMaster::Update` at 0x006C9122) before step 5's world update runs a
    /// new list's scripts (0x006C915E), and step 8's POSTLOADEXIT only after: the list's script runs between the two.
    #[test]
    fn area_load_steps_0x006c8ef0_step_5s_list_scripts_run_between_the_load_exits() {
        struct Table;
        impl crate::world::game::Data for Table {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn list_scripts(&self) -> Vec<(i32, String, String)> {
                vec![(50, "any".into(), "list_script".into())]
            }
        }
        struct Scripted(std::sync::Arc<crate::scripting::machine::Script>);
        impl crate::scripting::events::Scripts for Scripted {
            fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                Some(self.0.clone())
            }
        }
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        w.get_mut(area).unwrap().list = "list_one".into();
        w.get_mut(area).unwrap().script = "area_script".into();
        crate::game::party::membership::join_new_game(&mut w);
        enter_area(&mut w, area);
        area_load_steps(&mut w, area, false);
        let mut scripts = Scripted(std::sync::Arc::new(crate::scripting::machine::Script::assemble(
            "rec",
            vec![crate::scripting::machine::Op::Retn],
        )));
        let done = crate::scripting::events::dispatch(&mut w, &mut scripts, Some(&Table));
        let ran: Vec<(u32, i32)> = done
            .ran
            .iter()
            .map(|r| (r.1, r.2))
            .filter(|r| matches!(r.1, 38..=40 | 0x50))
            .collect();
        assert_eq!(ran, [(area, 40), (area, 38), (hero, 0x50), (area, 39)]);
    }

    /// `CCModule::Load` (0x00605430): MODULE_LOAD is queued (0x00605653) before MODULE_START (0x0060574D), each delivered to the
    /// module with the module as its creator and target.
    #[test]
    fn module_load_0x00605430_queues_load_then_start_to_the_module() {
        let mut world = World::default();
        let module = world.module();
        send_module_events(&mut world, false);
        let mut got = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            got.push((to, q.event.kind, q.event.creator, q.event.target));
        }
        assert_eq!(
            got,
            [
                (module, MODULE_LOAD, module, module),
                (module, MODULE_START, module, module)
            ]
        );
    }

    /// `CCModule::Load` (0x00605430): a saved game's load (ReadFromSave true, 0x006056A4) with MODULE_LOAD switched off
    /// (0x006055FE) queues nothing, and GETCHARSTAGE is still answered for the module (0x00605752 is reached either way).
    #[test]
    fn module_load_0x00605430_with_every_event_off_still_runs_getcharstage() {
        let mut world = World::default();
        let module = world.module();
        let m = world.get_mut(module).unwrap();
        m.disabled_events.insert(MODULE_LOAD);
        m.disabled_events.insert(MODULE_START);
        let stage = send_module_events(&mut world, false);
        assert!(!world.has_queued(MODULE_LOAD));
        assert!(!world.has_queued(MODULE_START));
        assert_eq!(
            (stage.kind, stage.creator, stage.target),
            (MODULE_GETCHARSTAGE, module, module)
        );
        let mut world = World::default();
        world.get_mut(module).unwrap().disabled_events.insert(MODULE_LOAD);
        let stage = send_module_events(&mut world, true);
        assert!(world.next_due_to().is_none());
        assert_eq!(stage.kind, MODULE_GETCHARSTAGE);
    }

    /// `CCModule::Load` (0x00605430): a stage area left empty after GETCHARSTAGE (+0x364 == 0, 0x006057DF) takes the default
    /// area and table (0x006057F3, 0x00605803), the table overwritten even where one was given.
    #[test]
    fn module_load_0x00605430_an_empty_stage_area_takes_both_defaults() {
        let mut world = World::default();
        world.interface.party_picker_area = String::new();
        world.interface.party_picker_table = "my_table".into();
        default_char_stage_names(&mut world);
        assert_eq!(
            (
                world.interface.party_picker_area.as_str(),
                world.interface.party_picker_table.as_str()
            ),
            (DEFAULT_CHAR_STAGE_NAME, DEFAULT_PARTY_PICKER_NAME)
        );
        world.interface.party_picker_table = String::new();
        world.interface.party_picker_area = String::new();
        default_char_stage_names(&mut world);
        assert_eq!(world.interface.party_picker_table, DEFAULT_PARTY_PICKER_NAME);
    }

    /// `CCModule::Load` (0x00605430): a stage area given (0x006057E6 jumps past the defaults) keeps its name and its table,
    /// an empty table included.
    #[test]
    fn module_load_0x00605430_a_given_stage_area_keeps_its_names() {
        let mut world = World::default();
        world.interface.party_picker_area = "my_stage".into();
        world.interface.party_picker_table = "my_table".into();
        default_char_stage_names(&mut world);
        assert_eq!(
            (
                world.interface.party_picker_area.as_str(),
                world.interface.party_picker_table.as_str()
            ),
            ("my_stage", "my_table")
        );
        world.interface.party_picker_table = String::new();
        default_char_stage_names(&mut world);
        assert_eq!(
            (
                world.interface.party_picker_area.as_str(),
                world.interface.party_picker_table.as_str()
            ),
            ("my_stage", "")
        );
    }

    #[test]
    fn the_area_object_keeps_what_the_file_declared() {
        let mut world = World::default();
        let declared = declared_locals(&[("X".into(), 7)], &[], &[], Some(1));
        let id = add_area_object(&mut world, None, "area", "script", declared, None);
        enter_area(&mut world, id);
        assert_eq!(world.get(id).unwrap().script, "script");
        assert_eq!(world.declared_vars[&id].ints["X"], 7);
        assert_eq!(world.get(world.hero()).unwrap().area, id);
    }

    /// A row of apr_base as `cell` reads it: the columns given, none other.
    fn row(cells: &'static [(&'static str, f32)]) -> impl Fn(&str) -> Option<f32> {
        move |column| cells.iter().find(|(c, _)| *c == column).map(|(_, v)| *v)
    }

    /// `CAppearance::SizeFromAprBase` (0x00748A40, the GetFloat at 0x00748A77): the radius is the row's PerSpace, whatever the
    /// gender.
    #[test]
    fn size_from_apr_base_0x00748a40_radius_is_per_space() {
        let cells = row(&[("PerSpace", 0.45), ("Height", 1.7), ("Height_F", 1.5)]);
        for gender in [0, 1, FEMALE_GENDER, 3] {
            assert_eq!(size_from_apr_base(&cells, gender).radius, 0.45, "{gender}");
        }
    }

    /// A row with no PerSpace keeps the preset radius 0.6 (0x00748A4D): GetFloat writes only a cell it finds.
    #[test]
    fn size_from_apr_base_0x00748a40_missing_per_space_keeps_the_preset() {
        let size = size_from_apr_base(row(&[("Height", 1.7)]), 1);
        assert_eq!(size.radius, PRESET_RADIUS);
        assert_eq!(size.height, 1.7);
    }

    /// The gender byte 2 reads Height_F (0x00748A7C-0x00748A8B), any other gender Height (0x00748A9C).
    #[test]
    fn size_from_apr_base_0x00748a40_a_woman_reads_height_f() {
        let cells = row(&[("PerSpace", 0.4), ("Height", 1.75), ("Height_F", 1.55)]);
        assert_eq!(size_from_apr_base(&cells, FEMALE_GENDER).height, 1.55);
        for gender in [0, 1, 3] {
            assert_eq!(size_from_apr_base(&cells, gender).height, 1.75, "{gender}");
        }
        // A woman's row without Height_F keeps the preset, not the man's Height.
        let male_only = row(&[("Height", 1.75)]);
        assert_eq!(size_from_apr_base(&male_only, FEMALE_GENDER).height, PRESET_HEIGHT);
    }

    /// A row with no cell in the height column keeps the preset height 1.8 (0x00748A5D).
    #[test]
    fn size_from_apr_base_0x00748a40_missing_height_keeps_the_preset() {
        let size = size_from_apr_base(row(&[("PerSpace", 0.4)]), 1);
        assert_eq!(size.height, PRESET_HEIGHT);
        let none = size_from_apr_base(row(&[]), FEMALE_GENDER);
        assert_eq!(
            none,
            AprBaseSize {
                radius: PRESET_RADIUS,
                height: PRESET_HEIGHT
            }
        );
    }

    /// A cell found holding 0 is stored as 0, the radius's and the height's: only a missing cell takes the preset.
    #[test]
    fn size_from_apr_base_0x00748a40_a_found_zero_is_kept() {
        let size = size_from_apr_base(row(&[("PerSpace", 0.0), ("Height_F", 0.0)]), FEMALE_GENDER);
        assert_eq!(
            size,
            AprBaseSize {
                radius: 0.0,
                height: 0.0
            }
        );
        assert_eq!(size.size(), 0.0);
    }

    /// Once `SetRadius` (0x00748AB9) and `SetHeight` (0x00748AC8) have run, +0x68 is sqrt((2 radius)^2 + height^2).
    #[test]
    fn size_from_apr_base_0x00748a40_size_is_the_diagonal() {
        let size = size_from_apr_base(row(&[("PerSpace", 0.5), ("Height", 1.5)]), 1);
        assert!((size.size() - (1.0f32 + 1.5 * 1.5).sqrt()).abs() < 1e-6);
        let preset = size_from_apr_base(row(&[]), 1);
        assert!((preset.size() - (1.2f32 * 1.2 + 1.8 * 1.8).sqrt()).abs() < 1e-6);
    }

    /// The height handed to `SetHeight` (0x00748AC8) is the gender's column over the 1.8 preset, the PerSpace cell having
    /// no part in it: a reader of the height alone gets what the whole size holds.
    #[test]
    fn size_from_apr_base_0x00748a40_height_alone_matches_the_size() {
        let full = row(&[("PerSpace", 0.4), ("Height", 1.75), ("Height_F", 1.55)]);
        let no_space = row(&[("Height", 1.75), ("Height_F", 1.55)]);
        for gender in [0, 1, FEMALE_GENDER, 3] {
            let height = height_from_apr_base(&full, gender);
            assert_eq!(height, size_from_apr_base(&full, gender).height, "{gender}");
            assert_eq!(height, height_from_apr_base(&no_space, gender), "{gender}");
        }
        assert_eq!(height_from_apr_base(&full, FEMALE_GENDER), 1.55);
        assert_eq!(height_from_apr_base(&full, 1), 1.75);
        assert_eq!(height_from_apr_base(row(&[("PerSpace", 0.4)]), 1), PRESET_HEIGHT);
        assert_eq!(height_from_apr_base(row(&[("Height", 0.0)]), 1), 0.0);
    }

    /// A creature the siege's pool made is saved under its resource's name, and must come back under its template's: with
    /// the extension on, no model or template is found and the creature stands bodiless, its commands never carried out
    /// (#411; `CreatePool` 0x006598D0 takes a resource, `create_object` strips the extension).
    #[test]
    fn a_pooled_creature_comes_back_under_its_templates_name() {
        assert_eq!(template_name("arl101cr_undead.utc"), "arl101cr_undead");
        assert_eq!(template_name("ARL101CR_UNDEAD.UTC"), "ARL101CR_UNDEAD");
        assert_eq!(template_name("arl101cr_undead"), "arl101cr_undead");
        assert_eq!(template_name("é"), "é");
    }
}

#[cfg(test)]
// Contracts of `CCObject::ReadFields` 0x0069AAD0 on an `.are` instance's reaction block, through core's public API.
mod object_read_fields {
    use crate::math::Vec3;
    use crate::world::area::{InstanceReactions, LAST_HOSTILE_ACTOR};

    /// 0x0069B0CB: a field the instance has replaces the object's value; one it lacks leaves it. The override pair is the
    /// `reaction_override` state (present while overridden, its value the hostility).
    #[test]
    fn read_fields_0x0069b0cb_reaction_override_and_last_hostile_actor() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        w.read_instance_reactions(c, &InstanceReactions::default());
        assert!(!w.get(c).unwrap().state.contains_key("reaction_override"));
        assert!(!w.get(c).unwrap().state.contains_key(LAST_HOSTILE_ACTOR));

        w.read_instance_reactions(
            c,
            &InstanceReactions {
                last_hostile_actor: Some(7),
                group_overridden: Some(1),
                group_force_hostile: Some(1),
                ..Default::default()
            },
        );
        let o = w.get(c).unwrap();
        assert_eq!(o.state.get(LAST_HOSTILE_ACTOR), Some(&7));
        assert_eq!(o.state.get("reaction_override"), Some(&1));

        // An instance without the three leaves them.
        w.read_instance_reactions(c, &InstanceReactions::default());
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));

        // Overridden 0 takes the override off.
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                group_overridden: Some(0),
                ..Default::default()
            },
        );
        assert!(!w.get(c).unwrap().state.contains_key("reaction_override"));
    }

    /// 0x0069B0B1: each EventListeners record is appended with its ids.
    #[test]
    fn read_fields_0x0069b0b1_event_listeners_are_registered() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                listeners: vec![(3, vec![11, 12]), (4, vec![13])],
                ..Default::default()
            },
        );
        assert_eq!(w.listeners_of(c, 3), [11, 12]);
        assert_eq!(w.listeners_of(c, 4), [13]);
    }

    /// Fixture: the template's own event script, the value an instance may override.
    const TEMPLATE_SCRIPT: &str = "template_core";
    /// Fixture: the instance's event script.
    const INSTANCE_SCRIPT: &str = "instance_core";
    /// Fixture: the template's group.
    const TEMPLATE_GROUP: i32 = 3;
    /// Fixture: the instance's group.
    const INSTANCE_GROUP: u32 = 5;
    /// Fixture: an event type the template has switched off.
    const TEMPLATE_OFF: i32 = 7;
    /// Fixture: an event type the instance's EnabledEvents adds.
    const INSTANCE_OFF: i32 = 9;
    /// Fixture: the instance's AI level.
    const INSTANCE_AI_LEVEL: i32 = 2;

    /// `CCObject::ReadFields` 0x0069AAD0 over a loaded template: a field the instance lacks keeps the template's; one it has
    /// replaces it (EventScript only where not empty, 0x0069ADD4; IsDestroyable, Plot, Immortal, GroupId); the EnabledEvents
    /// are inserted in the object's switched-off set beside the template's (CALL 0x00600F00 at 0x0069AF5F); a written
    /// AILevel is stored and locked (0x0069B18B, 0x0069B18D); the Conversation is lowered (0x0069B21F).
    #[test]
    fn read_fields_0x0069aad0_instance_values_override_the_templates() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        {
            let o = w.get_mut(c).unwrap();
            o.script = TEMPLATE_SCRIPT.into();
            o.state.insert("plot", 1);
            o.state.insert("group", TEMPLATE_GROUP);
            o.disabled_events.insert(TEMPLATE_OFF);
            o.strings.insert("dialog", "template_dlg".into());
        }
        // An instance with none of the fields leaves every one the template's.
        w.read_instance_reactions(c, &InstanceReactions::default());
        let o = w.get(c).unwrap();
        assert_eq!(o.script, TEMPLATE_SCRIPT);
        assert_eq!(o.state.get("plot"), Some(&1));
        assert_eq!(o.state.get("group"), Some(&TEMPLATE_GROUP));
        assert_eq!(o.strings.get("dialog").map(String::as_str), Some("template_dlg"));
        assert!(!o.state.contains_key("ai_level_lock"));

        // An empty EventScript is no override.
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                event_script: Some(String::new()),
                ..Default::default()
            },
        );
        assert_eq!(w.get(c).unwrap().script, TEMPLATE_SCRIPT);

        w.read_instance_reactions(
            c,
            &InstanceReactions {
                event_script: Some(INSTANCE_SCRIPT.into()),
                is_destroyable: Some(false),
                plot: Some(false),
                immortal: Some(1),
                enabled_events: vec![INSTANCE_OFF],
                group_id: Some(INSTANCE_GROUP),
                ai_level: Some(INSTANCE_AI_LEVEL),
                conversation: Some("Instance_DLG".into()),
                ..Default::default()
            },
        );
        let o = w.get(c).unwrap();
        assert_eq!(o.script, INSTANCE_SCRIPT);
        assert!(!o.destroyable());
        assert_eq!(o.state.get("plot"), Some(&0));
        assert_eq!(o.state.get("immortal"), Some(&1));
        assert!(o.disabled_events.contains(&TEMPLATE_OFF) && o.disabled_events.contains(&INSTANCE_OFF));
        assert_eq!(o.state.get("group"), Some(&(INSTANCE_GROUP as i32)));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), INSTANCE_AI_LEVEL);
        assert_eq!(o.state.get("ai_level_lock"), Some(&1));
        assert_eq!(o.strings.get("dialog").map(String::as_str), Some("instance_dlg"));
        assert_eq!(o.state.get("has_conversation"), Some(&1));
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;

    /// Each class has its struct; none, a negative one and one past the music region are the plain trigger's.
    #[test]
    fn a_trigger_is_saved_as_its_classs_struct() {
        assert_eq!(trigger_save_label(Some(0)), "TRGR");
        assert_eq!(trigger_save_label(Some(MUSIC_REGION)), "TRAM");
        assert_eq!(trigger_save_label(Some(REVERB_REGION)), "TRAR");
        assert_eq!([None, Some(-1), Some(6)].map(trigger_save_label), ["TRGR"; 3]);
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;

    /// `Store::LoadFromStruct` (0x007EB7F0) reads the area's fields only over a loaded template: the store is active as
    /// the area has it and the area's variables lie over the template's.
    #[test]
    fn a_store_with_its_template_takes_the_areas_active_flag_and_variables() {
        let mut world = World::default();
        let mut locals = Locals::default();
        locals.set_int("TEMPLATE_VAR", 1);
        let tt = TemplateLocals {
            script: "store_core".to_owned(),
            locals,
        };
        let area_vars = |l: &mut Locals| l.set_int("AREA_VAR", 2);
        let placed = add_store(
            &mut world,
            0,
            "store_x",
            "store_x",
            Vec3::ZERO,
            false,
            Some(tt),
            area_vars,
        );
        let id = placed.expect("a store whose template loads is placed");
        let o = world.get(id).expect("the store is in the world");
        assert_eq!(o.kind, ObjectType::Store);
        assert!(!o.active);
        assert_eq!(o.script, "store_core");
        assert_eq!(o.locals.ints.get("TEMPLATE_VAR"), Some(&1));
        assert_eq!(o.locals.ints.get("AREA_VAR"), Some(&2));
    }

    /// A store whose template does not load fails `Store::LoadFromStruct` (0x007EB997 answers the template's load) and
    /// `CCArea::ReadStoreList` deletes it (0x0067AD17, 0x0067ADFA): no store is placed, but the id its constructor took
    /// (`CCObject::CCObject` 0x00699670, `CGameObjectArray::AddObject`) stays spent, so what comes after numbers on past it.
    #[test]
    fn a_store_whose_template_does_not_load_is_not_placed_but_spends_its_id() {
        let mut world = World::default();
        let before = world.add(ObjectType::Waypoint, "w0", "w0", 0, Vec3::ZERO);
        let mut read = false;
        let area_vars = |_: &mut Locals| read = true;
        let store = add_store(&mut world, 0, "store_x", "store_x", Vec3::ZERO, true, None, area_vars);
        assert_eq!(store, None);
        assert!(
            !read,
            "the area's fields (+0x5C) are skipped when the template fails (JZ at 0x007EB941)"
        );
        assert!(world.get(before + 1).is_none());
        assert_eq!(world.add(ObjectType::Waypoint, "w1", "w1", 0, Vec3::ZERO), before + 2);
    }

    fn loads() -> Option<TemplateLocals> {
        Some(TemplateLocals {
            script: "store_core".to_owned(),
            locals: Locals::default(),
        })
    }

    /// `CCArea::ReadStoreList` (0x0067AC00): a store that loads joins the area, the add-to-area slot +0xF8 called with the
    /// area and the store's location (`PUSH EBX` / `LEA EAX,[ESI + 0x120]` at 0x0067AD22, 0x0067AE09): it is the area's
    /// object, where it was read, under its tag and template.
    #[test]
    fn read_store_list_0x0067ac00_a_loaded_store_joins_the_area_at_its_place() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "area", 0, Vec3::ZERO);
        let at = Vec3::new(3.0, 4.0, 1.0);
        let id = add_store(&mut world, area, "store_x", "store_tpl", at, true, loads(), |_| {})
            .expect("a store whose template loads is placed");
        let o = world.get(id).expect("the store is in the world");
        assert_eq!((o.area, o.position), (area, at));
        assert_eq!((o.tag.as_str(), o.resref.as_str()), ("store_x", "store_tpl"));
        assert!(o.active);
    }

    /// 0x0067AC00: the stores are made one after another in the list's order (0x0067AD2C, 0x0067AE1C), each taking its id at
    /// its construction: their ids rise in that order, and one deleted between two (0x0067AD17) keeps its id spent.
    #[test]
    fn read_store_list_0x0067ac00_stores_take_ids_in_list_order_past_a_failed_one() {
        let mut world = World::default();
        let first = add_store(&mut world, 0, "s1", "s1", Vec3::ZERO, true, loads(), |_| {}).unwrap();
        let failed = add_store(&mut world, 0, "s2", "s2", Vec3::ZERO, true, None, |_| {});
        let third = add_store(&mut world, 0, "s3", "s3", Vec3::ZERO, true, loads(), |_| {}).unwrap();
        assert_eq!(failed, None);
        assert_eq!(third, first + 2);
        assert!(world.get(first + 1).is_none());
        assert_eq!(world.get(third).map(|o| o.tag.as_str()), Some("s3"));
    }
}
