//! The explore mode's script-requested targeting and the party's auto level-up on entering it (read 2026-11-06 in the GOG exe):
//!
//! - **`RequestTarget`** (`ScriptCommand::REQUESTTARGET` 0x00664840) pops, in this order, an int `A`, two floats `B` and `C`, an
//!   int `D`, an object `E` and, with more than four arguments, a string, and asks the mode of the game (explore 0 or combat 1; any
//!   other mode nothing) to `BeginScriptTargeting` (0x0070BB70). That keeps `A` (+0x54, the target-type mask the aim is
//!   judged by in place of an ability's), `D` (+0x5C, the event number), the calling object (+0x60), `E` (+0x64, the event's
//!   recipient) and the string (+0x68); the aim's size is `B` (0x00C35F78) and its length 0, a circle where `B` is not 0. `C` is
//!   not used. [`ScriptTarget`] is that record and [`Interface::request_target`](crate::gui::Interface::request_target) the command's side of it.
//! - **`DeliverTargetEvent`** (0x0070D8D0): when the player picks, the aim ends with an event of number `D` made by the controlled
//!   creature, object 0 the target (or none), vector 0 the point, the string (where it has one) its own script, delivered at once
//!   (`AIMaster::DeliverNow(caller, E, 10, event)`): [`ScriptTarget::event`].
//! - **`AutoLevelUpParty`** (0x0070D760): `GameModeExplore::Enter` (0x0070E820, 0x0070E966; not the combat mode's, whose +0x5C is 1)
//!   sends each party member that can level up and has auto level-up on (`GetAutoLevelUp` not 0) an `AutoLevelUpMessage` to the
//!   level-up scene, whose handler (`GUICharGenBase` 0x007FCF60) raises the chargen event 56 ([`auto_level_up_party`]).
//!
//! The string goes to the event's own script, the wstring at +0x2C (0x0070D959-0x0070D966: where the string's length, +0x7C, is not
//! 0, `LEA ECX,[ESI+0x2C]`), which delivery runs in place of the receiver's own (DAOLib
//! dev/script_commands/events.md), not string 0 of the data arrays; the calling object (+0x60) is `DeliverNow`'s sender
//! (0x0070D97A, the argument pushed first), which the script event does not carry.

use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::game::Data;

/// A script's request for a target (`BeginScriptTargeting`), kept while the player aims.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptTarget {
    /// The target-type mask the aim is judged by, `ValidTarget`'s bits (`GetAimTargetType` answers it while no ability is aimed).
    pub target_type: i32,
    /// The event number delivered on a pick.
    pub event: i32,
    /// The object that asked (`OBJECT_SELF`).
    pub caller: u32,
    /// The object that gets the event.
    pub receiver: u32,
    /// The event's own script (+0x2C), empty for none.
    pub text: String,
    /// The aim's size: the radius of a circle, 0 for a creature's shape (0x00C35F78).
    pub size: f32,
}

impl ScriptTarget {
    /// Part of `GameModeExplore::DeliverTargetEvent` (0x0070D8D0): the event for a pick of `target` (an object, or none for
    /// the ground) at `point`. Its number is the request's (+0x5C, 0x0070D943), its creator the controlled creature
    /// (`GetControlledCreature` 0x00694990, its id at 0x0070D939), its target the receiver (`DeliverNow`'s, +0x64), object
    /// 0 `target` as given (`SetObject(0)` 0x00A5B950 at 0x0070D946) and vector 0 `point` (`SetVector(0)` 0x00A5A9B0 at
    /// 0x0070D954): a position alone, no area or facing, as an event's vector is (`GetEventLocation` 0x00658470 puts the
    /// creator's area to it). No ints, floats or strings; the request's string is the event's own script
    /// ([`Self::own_script`], 0x0070D966), which the host delivers with it at once.
    pub fn build_target_event(&self, world: &World, target: u32, point: Vec3) -> EventData {
        let mut e = EventData::new(self.event);
        e.creator = crate::game::party::selection::controlled(world);
        e.target = self.receiver;
        e.data.set_objects(vec![target]);
        e.data.set_vectors(vec![point]);
        e
    }

    /// `GameModeExplore::BeginScriptTargeting` (0x0070BB70): the shape, size and length of the aim the request begins. The
    /// size is the radius (0x00C35F78, 0x0070BBEF) and the length 0 (0x00C35F7C, 0x0070BBF7); the shape is a circle
    /// (0x00C35F74 = 1, 0x0070BC06) unless the radius compares equal to 0 (the `JNP` at 0x0070BC04 skips the store on equal
    /// alone, so a NaN is a circle too), where it stays the creature's that `ResetAbilityTargeting` (0x0070AB60, called
    /// first at 0x0070BBA0) set. The request itself is what the aim keeps of the rest: the mask (+0x54), the event
    /// (+0x5C), the caller (+0x60), the receiver (+0x64) and the string (+0x68); the reset leaves the aim no ability
    /// (+0x40) and no caster (+0x50, -1), and nothing here writes either.
    pub fn begin_script_targeting(&self) -> (AimShape, f32, f32) {
        let shape = if self.size != 0.0 {
            AimShape::Circle
        } else {
            AimShape::Creature
        };
        (shape, self.size, 0.0)
    }

    /// The event's own script (+0x2C), where the request gave a string.
    pub fn own_script(&self) -> Option<&str> {
        Some(self.text.as_str()).filter(|s| !s.is_empty())
    }
}

impl super::Interface {
    /// `ScriptCommand::REQUESTTARGET`'s call of `BeginScriptTargeting` (0x00664840): the request is taken only in the explore and
    /// combat modes (the command's own test, 0x00664933); the host begins the aim from it.
    pub fn request_target(
        &mut self,
        mode: super::GameMode,
        caller: u32,
        target_type: i32,
        radius: f32,
        event: i32,
        receiver: u32,
        text: String,
    ) -> bool {
        if !mode.is_explore_or_combat() {
            return false;
        }
        self.target_request = Some(ScriptTarget {
            target_type,
            event,
            caller,
            receiver,
            text,
            size: radius,
        });
        true
    }
}

/// `GameModeExplore::AutoLevelUpParty` (0x0070D760): the party members, in the party's order, that the mode's enter sends the
/// auto level-up to: one that can level up (+0xB84) and whose auto level-up setting (the party data's, `GetAutoLevelUp`) is not 0.
pub fn auto_level_up_party(world: &World) -> Vec<u32> {
    crate::game::party::membership::members(world)
        .into_iter()
        .filter(|&o| auto_levels_up(world, o))
        .collect()
}

/// The walk's test of one member (0x0070D760's loop body): it can level up (+0xB84) and its auto level-up setting (the
/// party data's, `GetAutoLevelUp`) is not 0.
pub fn auto_levels_up(world: &World, o: u32) -> bool {
    world.interface.can_level_up.contains(&o) && world.interface.auto_level_up.get(&o).is_some_and(|a| *a != 0)
}

/// `GameModeExplore::AutoLevelUpParty` (0x0070D760) as a walk the host steps: the next member to send the auto level-up
/// to, among the active party's places `from` up to `count` (the party's size as the walk began, read once at its head),
/// with the place to go on from. Each member is tested when its turn comes, after the member before it was sent its
/// message: `Messages::Send` is synchronous and the handler (`GUICharGenBase::HandleMessage` 0x007FCF60) delivers
/// CHARGEN_AUTOLEVEL at once, so a level-up script that changes a later member's flag or setting changes whether that
/// member is sent.
pub fn auto_level_up_next(world: &World, from: usize, count: usize) -> Option<(usize, u32)> {
    let members = crate::game::party::membership::members(world);
    (from..count.min(members.len())).find_map(|at| {
        let o = members[at];
        auto_levels_up(world, o).then_some((at + 1, o))
    })
}

/// TargetType's bits the aim reads (0x0070D550, 0x0070F030).
pub const TARGET_SELF: i32 = 0x01;

pub const TARGET_FRIENDLY: i32 = 0x02;

pub const TARGET_HOSTILE: i32 = 0x04;

pub const TARGET_PLACEABLE: i32 = 0x08;

/// The bit an area of effect object needs (type 0xC): `GameModeExplore::ValidTarget` 0x0070D550 tests it at 0x0070D63C.
pub const TARGET_AREA_OF_EFFECT: i32 = 0x10;

pub const TARGET_BODY: i32 = 0x40;

pub const TARGET_PARTY_HOSTILE: i32 = 0x80;

/// `GameModeExplore::ValidTarget` (0x0070D550): whether an ability of `target_type` may be aimed at `id`. A creature: the
/// controlled one needs the self bit; a dead one (slot 0x1D0, 0x0070D599) the body bit; one whose cached IsHostile byte
/// (+0x4E8, [`crate::gui::explore_actions::is_hostile`], read at 0x0070D5B9 as stored, not the groups' hostility now) is clear the friendly
/// bit; a hostile member of the party (`CCParty::IsInParty` 0x00631830) 0x80; any other hostile the hostile bit. A
/// placeable needs the placeable bit and an area of effect (type 0xC, 0x0070D63C) the 0x10 bit; anything else is taken.
pub fn valid_target(w: &World, id: u32, target_type: i32) -> bool {
    let Some(o) = w.get(id) else { return false };
    let bit = |b: i32| target_type & b != 0;
    match o.kind {
        crate::world::state::object::ObjectType::Creature => {
            let controlled = crate::game::party::selection::controlled(w);
            if id == controlled {
                bit(TARGET_SELF)
            } else if w.creature_dead(id) {
                bit(TARGET_BODY)
            } else if !crate::gui::explore_actions::is_hostile(w, id) {
                bit(TARGET_FRIENDLY)
            } else if crate::game::party::membership::members(w).contains(&id) {
                bit(TARGET_PARTY_HOSTILE)
            } else {
                bit(TARGET_HOSTILE)
            }
        }
        crate::world::state::object::ObjectType::Placeable => bit(TARGET_PLACEABLE),
        crate::world::state::object::ObjectType::AreaOfEffect => bit(TARGET_AREA_OF_EFFECT),
        _ => true,
    }
}

/// What the order does when it is not for the caster (0x00711D0C to 0x00711DFA): the target the cycling messages selected
/// (`GetObjectById(g_selectedTarget)`, 0x00711D3A; set by `SelectTarget` 0x0070D030 alone) is used on if `ValidTarget` takes it,
/// else the aim begins (0x00711D60), and AutoTarget is not asked; with none, no AutoTarget begins the aim (0x00711D97); a
/// caster that is no creature does nothing (0x00711DAA); else the caster's attack target (`AttackTarget` 0x0070B980: none for
/// a dead caster) is used on if `ValidTarget` takes it, else the aim begins (0x00711DC6, 0x00711DD7).
pub fn order_off_caster(w: &World, caster: u32, selected: Option<u32>, auto_target: bool, target_type: i32) -> Order {
    let valid = |id: u32| w.get(id).is_some() && valid_target(w, id, target_type);
    if let Some(selected) = selected.filter(|id| w.get(*id).is_some()) {
        if valid(selected) {
            Order::Use(selected)
        } else {
            Order::Begin
        }
    } else if !auto_target {
        Order::Begin
    } else if !w
        .get(caster)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
    {
        Order::Nothing
    } else {
        let target = crate::gui::explore_target_marker::attack_target(w, caster).filter(|t| valid(*t));
        target.map_or(Order::Begin, Order::Use)
    }
}

/// What `PerformAbilityMessage` (0x00711B50) does once the ability is allowed.
pub enum Order {
    /// `UseAbility` on this object (0x00711680).
    Use(u32),
    /// `BeginTargeting` (0x0070BA30).
    Begin,
    /// Neither (0x00711DAA).
    Nothing,
}

/// Whether the order is for the caster itself (0x00711B50): the ability's `TargetType` is the self bit alone, or
/// `ForceSelfTarget` is held and the self bit is among them, or it is a mode the caster has on.
pub fn on_caster(target_type: i32, force_self: bool, mode_on: bool) -> bool {
    target_type == TARGET_SELF || (force_self && target_type & TARGET_SELF != 0) || mode_on
}

/// abi_base's `UseType` of a mode, switched on and off (compared at 0x00711CCC).
pub const USE_TYPE_MODE: i32 = 2;

/// What the player's order to use an ability ([`handle_message_perform_ability_message`]) comes to.
pub enum PerformAbility {
    /// The ability's `TargetType` is 0 (0x00711B86): nothing at all.
    NoTargetType,
    /// `CanUseAbility` refused it (0x00711C3F): nothing done, the refusal for the host to tell.
    Refused(crate::game::abilities::gate::Refusal),
    /// It is allowed: what is done, and the `TargetType` the aim keeps where it begins.
    Allowed { order: Order, target_type: i32 },
}

/// `GameModeExplore::HandleMessage_PerformAbilityMessage` (0x00711B50): the player's order to use `ability` by `caster`, from
/// `item` (`OBJECT_INVALID` for none). abi_base's `TargetType` 0 does nothing (0x00711B86). A caster that is a creature
/// (`GetCreatureById` 0x00711BC4) must be let by `CanUseAbility` with the item's tag (`item + 0xB8`, empty without an
/// item, 0x00711C13; [`crate::game::abilities::gate::can_use_ability`] with `conjuring`, the ability the caster's use is
/// conjuring). Then it is used on the caster ([`on_caster`]): `TargetType` the self bit alone (0x00711C4A), input 0x2F
/// `ForceSelfTarget` held (`force_self`, `Input::IsDown` 0x00711C90) with the self bit (0x00711C99), or `UseType`
/// [`USE_TYPE_MODE`] with `IsModeOn` 1 ([`crate::game::combat::modal::order_sees_mode_on`], 0x00711CCC, 0x00711CD3); else
/// [`order_off_caster`] with `AutoTarget` (0x00711D22) and `selected` (`g_selectedTarget` 0x00C06794).
///
/// The shape the order sets after ([`ability_target_shape`], 0x00711E0D) is read for the aim's ability
/// (`g_abilityTargeting_ability` 0x00C35FA0), so it is the begun aim's own, which the host's aim keeps.
///
/// Left: `g_aimRemake` (0x00C35E74, set at 0x00711B97 by every order past `TargetType` 0) is the host's count of aims
/// begun, so an order that begins none does not remake the mark of the aim already up, which looks the same; the stats
/// attribute's null test (0x00711BDC) has no case, every creature having its stats; the answer (AL 1 on every path,
/// 0x00711E3E, 0x00711E68) has no reader, the host calling the order with no message dispatcher.
pub fn handle_message_perform_ability_message(
    f: &mut crate::scripting::commands::Functions<'_>,
    ability: i32,
    caster: u32,
    item: u32,
    force_self: bool,
    selected: Option<u32>,
) -> PerformAbility {
    let data = f.game.tables;
    let row = |column: &str| {
        data.and_then(|d| d.m2da_int(crate::TABLE_ABILITIES, column, ability, ""))
            .unwrap_or(0)
    };
    let target_type = row("TargetType");
    if target_type == 0 {
        return PerformAbility::NoTargetType;
    }
    let is_creature = f
        .game
        .world
        .get(caster)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    if is_creature {
        let tag = f.game.world.get(item).map(|o| o.tag.clone()).unwrap_or_default();
        if let Err(refusal) = crate::game::abilities::gate::can_use_ability(&mut f.game, caster, ability, &tag) {
            return PerformAbility::Refused(refusal);
        }
    }
    let w = &*f.game.world;
    let mode_on = row("UseType") == USE_TYPE_MODE
        && crate::game::combat::modal::order_sees_mode_on(w, data.unwrap_or(&crate::game::NoTables), caster, ability);
    let order = if on_caster(target_type, force_self, mode_on) {
        Order::Use(caster)
    } else {
        order_off_caster(w, caster, selected, row("AutoTarget") != 0, target_type)
    };
    PerformAbility::Allowed { order, target_type }
}

/// `GameModeGUI::HandleMessage_PerformAbilityMessage` (0x00718110): the GUI mode sends the order on to the base mode
/// (`Messages::Send` at 0x00718160, the explore handler [`handle_message_perform_ability_message`]); `in_targeting_mode` is
/// what the base mode then answers to `IsInTargetingMode` (slot 0x64, 0x0071817F). Where it aims, the screens' character
/// (`GUI.SelectedChar`, the GUI system's +0x15C read at 0x0071819E; `selected_char`, the controlled creature where the tree
/// holds none, as `OnSelectionChanged` sets it) is selected as a click selects it (`CCParty::Select(id, 0)`, 0x007181AD), and
/// the answer is whether a `HideFullScreenGUIMessage` goes to the controller (0x007181DD): back to the world to pick the
/// target. The message is handled either way (`MOV AL,0x1` at 0x007181F6).
///
/// Not made: the JZ at 0x00718148 for a controller with no current mode (its +0x74, the pointer `TakeRequest` 0x00640C60
/// and the controller's update test), which the GUI mode handling this message is; the JZ at 0x00718194 past the select
/// for a null GUI system (the app's +0x158), which lives as long as the app and whose `SelectDefaultCharacter` the GUI
/// mode's enter has called (0x007188A3); and a base mode (+0x8C) other than explore or combat, whose own slot 0x64 and
/// handler would answer: the fly and fixed cameras are the console's, and the dead mode's input group lets through only
/// the Escape menu (`PopGUIScreenMessage`, input/tables.rs), no screen with an ability to use.
pub fn handle_message_perform_ability_message_gui(
    f: &mut crate::scripting::commands::Functions<'_>,
    in_targeting_mode: bool,
    selected_char: Option<u32>,
) -> bool {
    if !in_targeting_mode {
        return false;
    }
    let selected = selected_char.unwrap_or_else(|| crate::game::party::selection::controlled(f.game.world));
    crate::game::party::selection::select(&mut f.game, selected, false);
    true
}

/// The ability's shape (`g_abilityTargetShape` 0x00C35F74).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AimShape {
    Creature,
    Circle,
    Cone,
}

/// abi_base's `AOE_Type` of a circle and of a cone, as `g_abilityTargetShape` (0x00C35F74) holds them; the order writes 1
/// itself for an ability with an `AOE_Idx` (0x00711E34).
pub const AOE_TYPE_CIRCLE: i32 = 1;
pub const AOE_TYPE_CONE: i32 = 2;

/// The shape `HandleMessage_PerformAbilityMessage` (0x00711B50) sets for the aim's ability once the order is done
/// (0x00711E0D to 0x00711E61): a circle where abi_base's `AOE_Idx` (read into 0x00C35F70) is above 0 (0x00711E32), else
/// the row's `AOE_Type` (read into 0x00C35F74 at 0x00711E61): [`AOE_TYPE_CIRCLE`], [`AOE_TYPE_CONE`], any other a creature's.
pub fn ability_target_shape(aoe_idx: i32, aoe_type: i32) -> AimShape {
    if aoe_idx > 0 {
        return AimShape::Circle;
    }
    match aoe_type {
        AOE_TYPE_CIRCLE => AimShape::Circle,
        AOE_TYPE_CONE => AimShape::Cone,
        _ => AimShape::Creature,
    }
}

/// What the cursor's pick answered, as the aim's cursor reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointed {
    Nothing,
    Object(u32),
    Ground { walkable: bool },
}

/// `GameModeExplore::AimRecordValid` (0x0070F030): the pick's record (+0xD0) is good for the aim. Ground the cursor may
/// walk to (record type 1 with +0x18 set) is good when `target_type` has the ground bit; an object (type 2) when
/// [`valid_target`] takes it; anything else, or no record, is not. A portrait's creature (`portrait`) stands for the
/// cursor object, not the record, so it is never the record's object.
pub fn aim_record_valid(w: &World, target_type: i32, pointed: Pointed, portrait: Option<u32>) -> bool {
    match pointed {
        Pointed::Ground { walkable: true } => target_type & crate::game::combat::ability::TARGET_GROUND != 0,
        Pointed::Object(id) if portrait != Some(id) => valid_target(w, id, target_type),
        _ => false,
    }
}

/// The cursor's name while aiming (0x0070F600, 0x0070F7F0-0x007100E6), the pointer not over the interface: the shape's
/// own where the record is good ([`aim_record_valid`]; a cone's the creature's when there is a cursor object),
/// `target_creatureLock` where only the cursor object is, else the shape's `_invalid`; `_pressed` put on while the
/// select button is held (input 0x4A `Pre_PerformAbility`, button 0xC at 0x006E6773).
pub fn aim_cursor_name(
    w: &World,
    shape: AimShape,
    target_type: i32,
    pointed: Pointed,
    portrait: Option<u32>,
    pressed: bool,
) -> String {
    let record = aim_record_valid(w, target_type, pointed, portrait);
    let object = match pointed {
        Pointed::Object(id) => Some(id),
        _ => None,
    };
    let base = if record {
        match shape {
            AimShape::Creature => "target_creature",
            AimShape::Circle => "target_circle",
            AimShape::Cone if object.is_some() => "target_creature",
            AimShape::Cone => "target_cone",
        }
    } else if object.is_some_and(|id| valid_target(w, id, target_type)) {
        "target_creatureLock"
    } else {
        match shape {
            AimShape::Creature => "target_creature_invalid",
            AimShape::Circle => "target_circle_invalid",
            AimShape::Cone => "target_cone_invalid",
        }
    };
    if pressed {
        format!("{base}_pressed")
    } else {
        base.to_owned()
    }
}

/// The aim mark's row in visual effects for a circle in reach, and any shape not a circle or cone ("AOE Selection").
pub const RING_CIRCLE: i64 = 30017;
/// The aim mark's row for a cone ("Cone Selection").
pub const RING_CONE: i64 = 30018;
/// The aim mark's row for a circle out of the controlled creature's reach ("AOE No Selection").
pub const RING_OUT_OF_REACH: i64 = 30019;

/// `GameModeExplore::AimRingEffect` (0x0070AB20): the aim mark's visual-effect row for the shape. A circle's is
/// [`RING_OUT_OF_REACH`] when `far`, else [`RING_CIRCLE`]; a cone's [`RING_CONE`], `far` unread; any other shape's
/// [`RING_CIRCLE`].
pub fn aim_ring_effect(shape: AimShape, far: bool) -> i64 {
    match shape {
        AimShape::Circle if far => RING_OUT_OF_REACH,
        AimShape::Cone => RING_CONE,
        _ => RING_CIRCLE,
    }
}

/// The aim's judgement of what is under the cursor, as `MarkAimedArea` (0x00710BD7 to 0x00710C1F) makes it: the cursor object
/// (+0xCC) taken by `AimObjectValid` (0x0070F090, [`valid_target`]), else the pick's record by [`aim_record_valid`]
/// (0x0070F030), both with the aim's target type (`GetAimTargetType` 0x0070ABE0).
pub fn aim_good(w: &World, target_type: i32, cursor: Option<u32>, pointed: Pointed, portrait: Option<u32>) -> bool {
    cursor.is_some_and(|id| valid_target(w, id, target_type)) || aim_record_valid(w, target_type, pointed, portrait)
}

/// `GameModeExplore::EndTargeting` (0x007113F0): the aim ended. `ResetAbilityTargeting` (0x0070AB60, at 0x0071141B, on
/// the global 0x00C35F60 whichever mode calls) leaves no aim up, an ability's or a script's request alike; `UpdateAim`
/// (0x00710F80, at 0x00711422) then finds none and takes the mark away ([`update_aim`] with no good aim, which the host's
/// mark follows from the aim being none); and the GUI system's cursor is set (`GUISystem::SetCursor`, the slot 0x110 of
/// the app's +0x158, at 0x00711455, as `ClearCursorLookTarget` 0x0070BF64 calls it) to the name returned, "standard"
/// (the wstring built from 0x00AE01F0 at 0x00711430), whether or not an aim was up: there is no test in the function.
///
/// `aim` is the host's aim (`g_abilityTargeting`), whatever it keeps of it.
///
/// Left: the SEH frame, security cookie and saved registers (0x007113F0 to 0x00711414, 0x00711468 to 0x00711478), the
/// compiler's; the wstring's making and destroying (0x00711430, 0x00711463), how the name is passed.
pub fn end_targeting<A>(aim: &mut Option<A>) -> &'static str {
    *aim = None;
    crate::input::cursor::STANDARD
}

/// `GameModeExplore::CheckTargeting` (0x00711E80), the explore mode's update's check of the aim (0x00712F90): the cursor
/// [`end_targeting`] set where it ended the aim, none where it left it. `key` reads the aim's caster
/// (`g_abilityTargeting_caster` 0x00C35FB0) and ability (`g_abilityTargeting_ability` 0x00C35FA0).
///
/// No aim up (the attribute 0x00C35F60 off, 0x00711E8F) and an aim with no ability (a script's request, 0x00711E98) are
/// left alone. Any other aim ends where the controlled creature (`GetControlledCreatureId` 0x005D5CA0, -1 with no party
/// or app, 0x00711EA7 and 0x00711EB3) is not its caster (0x00711EC3), where `GetCreatureById` finds no caster
/// (0x00711EDF), or where the caster's `CanUseAbility(ability, 0, 0)` (0x00711EF9: no reason kept and no tag,
/// [`crate::game::combat::ability::usable`]) refuses it (0x00711F05).
///
/// Left: the exe's second `EndTargeting` (0x00711F05) after a first (0x00711EC7) for a caster no longer controlled, which
/// finds the aim already gone and sets the same cursor again; the stats attribute's read (+0x7C4, 0x00711EE7), how the exe
/// reaches the creature's stats; the saved register (ESI), the compiler's.
pub fn check_targeting<A>(
    f: &mut crate::scripting::commands::Functions<'_>,
    aim: &mut Option<A>,
    key: impl Fn(&A) -> (u32, i32),
) -> Option<&'static str> {
    let (caster, ability) = key(aim.as_ref()?);
    if ability == 0 {
        return None;
    }
    let keeps = crate::game::party::selection::controlled(&*f.game.world) == caster
        && f.game.world.get(caster).is_some()
        && crate::game::combat::ability::usable(&mut f.game, caster, ability).is_ok();
    (!keeps).then(|| end_targeting(aim))
}

/// What the cancel ([`handle_message_cancel_ability_targeting_message`]) has the host do: the interface sound played and
/// the cursor given to the GUI system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CancelledAim {
    /// `sound_gui`'s row and the column's name played (`GUISystem` slot 0x124).
    pub sound: (i32, &'static str),
    /// The cursor [`end_targeting`] sets.
    pub cursor: &'static str,
}

/// `GameModeExplore::HandleMessage_CancelAbilityTargetingMessage` (0x00711AC0): the interface's "Click" played (the GUI
/// system, the app's +0x158, slot 0x124 at 0x00711B16 with row 3 pushed at 0x00711B0C and the wstring of 0x00B05DAC,
/// [`crate::game::party::follow::CLICK_SOUND_INDEX`] and [`crate::game::party::follow::CLICK_SOUND`]), then the aim ended ([`end_targeting`] at 0x00711B2B). There
/// is no test: the sound is played and the aim ended whether or not one was up; the input contexts that bind the
/// message are the targeting ones alone (0x00710120). The message is always taken (`MOV AL, 1` at 0x00711B30).
///
/// Left: the answer itself (AL 1 at 0x00711B30, on the one path there is), which no host reads: the app calls the cancel
/// straight from Escape's press and the act button's release, with no dispatcher to tell the message was taken; the SEH
/// frame, security cookie and saved registers (0x00711AC0 to 0x00711AE4, 0x00711B32 to 0x00711B42), the compiler's; the
/// wstring's making and destroying (0x00711AEF, 0x00711B24), how the name is passed.
pub fn handle_message_cancel_ability_targeting_message<A>(aim: &mut Option<A>) -> CancelledAim {
    let sound = (
        crate::game::party::follow::CLICK_SOUND_INDEX,
        crate::game::party::follow::CLICK_SOUND,
    );
    CancelledAim {
        sound,
        cursor: end_targeting(aim),
    }
}

/// What the aim's click picks ([`perform_ability_on_target_under_cursor_message`]): an object, which the ability is used on
/// (its point the zero vector) or the script's event is delivered with (its position, +0x120); or a point on nothing,
/// target -1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CursorPick {
    Object(u32),
    Point(Vec3),
}

/// `GameModeExplore::HandleMessage_PerformAbilityOnTargetUnderCursorMessage` (0x007116C0): what the aim's click picks,
/// which the host then uses (`UseAbility` 0x00711680) or delivers (`DeliverTargetEvent` 0x0070D8D0, then `EndTargeting`).
///
/// - A portrait's creature (`GUITargetedPlayer` 0x00C35FF0) that `GetObjectById` finds decides alone: picked where
///   [`valid_target`] (0x0070D550) takes it for `target_type` (`GetAimTargetType` 0x0070ABE0), else nothing (0x00711703).
/// - Else the cursor object (+0xCC) where `AimObjectValid` (0x0070F090, [`valid_target`]) takes it. The exe goes on to the
///   point after (0x00711800), but the use's or the delivery's end has reset the aim (`ResetAbilityTargeting` 0x0070AB60
///   zeroes the ability +0x40, the request +0x54 and the shape +0x14), so the point is used for nothing.
/// - Else the pick's point (+0xD0), none with nothing under the cursor (0x00711802). A cone's (`shape` 2, 0x00711808) is
///   brought back to `reach` (abi_base `Range`'s ranges.gda `PrimaryRange`, 0x00711841 and 0x00711860) from the caster
///   where its ground distance (`Distance2D` 0x0067A000) is above it (`FCOM`, `TEST AH,5` / `JP` at 0x00711898: not on
///   equal nor on a NaN): the caster's position plus the 3D way to the point made unit (`Vector3::Normalized` 0x00451A30)
///   and scaled (`Vector3::Scale3` 0x008D8B00) to the reach (0x0071189D to 0x007118DA). A caster `GetObjectById` does
///   not find: the point as picked (0x00711878). A script's request is never a cone (`BeginScriptTargeting` 0x0070BB70
///   makes a circle or leaves the creature's shape), so its point is always as picked.
///
/// Left: the handled answer (`MOV AL, 1` at 0x00711745, 0x00711909 and 0x00711937 on every path), which only stops the
/// message being passed on, the host's click being its one binding; the zero vector pushed as an object's point
/// (0x00711713, 0x007117A9), which the host gives as no point and the command reads as zero; the table reads and the
/// second `UseAbility` test after a cursor object's use (0x00711829 to 0x007118EA), which find the aim reset; the
/// `GetObjectById` null at 0x007117E6, which `AimObjectValid` has already refused (0x0070F0A3); the aligned frame and
/// saved registers, the compiler's.
pub fn perform_ability_on_target_under_cursor_message(
    w: &World,
    target_type: i32,
    shape: AimShape,
    caster: u32,
    reach: f32,
    portrait: Option<u32>,
    cursor: Option<u32>,
    point: Option<Vec3>,
) -> Option<CursorPick> {
    if let Some(id) = portrait.filter(|id| w.get(*id).is_some()) {
        return valid_target(w, id, target_type).then_some(CursorPick::Object(id));
    }
    if let Some(id) = cursor.filter(|id| valid_target(w, *id, target_type)) {
        return Some(CursorPick::Object(id));
    }
    let point = point?;
    let from = (shape == AimShape::Cone)
        .then(|| w.place(caster).map(|o| o.position))
        .flatten();
    Some(CursorPick::Point(match from {
        Some(from) if crate::game::combat::perception::distance_2d(point, from) > reach => {
            from + (point - from).normalized() * reach
        }
        _ => point,
    }))
}

/// `GameModeExplore::HandleMessage_PerformAbilityOnPlayerMessage` (0x00711940): the party member `id` (a portrait's) the aim
/// picks, which the host then uses (`UseAbility` 0x00711680, the zero vector its point) or delivers with its position
/// (`DeliverTargetEvent` 0x0070D8D0, then `EndTargeting`). `target_type` is the aim's (`GetAimTargetType` 0x0070ABE0), none
/// with no aim up: the reset aim has neither ability (+0x40) nor request (+0x54), so nothing is done (0x00711981,
/// 0x007119C6). Picked where `ValidTarget` (0x0070D550, [`valid_target`]) takes it, which an id that finds no object it
/// does not (0x00711977: `ValidTarget` refuses a null at 0x0070D555).
///
/// Left: the handled answer (`MOV AL, 1` at 0x007119B4 and 0x007119EB on every path), which only stops the message
/// being passed on, the host's message loop giving it its one branch; the zero vector pushed as the member's point (0x00711983), which
/// the host gives as no point and the command reads as zero; the id read back from the object (+4, 0x00711999 and
/// 0x007119D2), the one `GetObjectById` found it by (0x0071195B); the aligned frame and saved registers, the compiler's.
pub fn perform_ability_on_player_message(w: &World, target_type: Option<i32>, id: u32) -> Option<u32> {
    target_type.filter(|t| valid_target(w, id, *t)).map(|_| id)
}

/// Where `UpdateAim` (0x00710F80) puts the aim's mark (`g_aimRing` 0x00C0679C): its visual-effect row, its centre
/// (0x00C35F80) and, a cone's, its direction (0x00C35F90).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimPlacement {
    pub row: i64,
    pub centre: Vec3,
    pub direction: Option<Vec3>,
}

/// `GameModeExplore::UpdateAim` (0x00710F80): the aim's mark, none (the ring removed, 0x007113B5) with no good aim
/// ([`aim_good`]) or the creature's shape. `at` is the cursor object's position where there is one, else the pick's point,
/// else the origin (0x00711028 to 0x0071103A); `caster_at` the controlled creature's position; `reach` the ability's
/// `PrimaryRange` (ranges.gda at its `Range`), none for a script's request, which has no ability (0x0071105B, 0x007110E9).
///
/// A circle is centred at `at`, out of reach (`AimRingEffect` 0x0070AB20's `far`) when its ground distance from the caster
/// (`Distance2D` 0x0067A000) is above the reach capped by `ClampReach60` (0x0069F330, [`crate::game::combat::ability::MAX_RANGE`]);
/// its direction is not set (the `Vector3::Zero` at 0x00711106 is thrown away). A cone is centred at the caster, never out
/// of reach, its direction the level one from `at` to the caster (`at` given the caster's height, 0x00711138), made unit by
/// `Vector3::Normalized` (0x00451A30): (1, 0, 0) where the two are within a millimetre.
///
/// Left, as the game cannot reach them or they change nothing here: the ring removed for a cone out of reach (0x00711119;
/// the flag is set only for a circle, 0x00711061); no controlled creature or area (0x0071104E, 0x0071130C; the callers,
/// the mode's update 0x00712F90 and `EndTargeting` 0x007113F0, have both); the size, length and scale read again on a
/// remake (0x007111C5), the cells `BeginTargeting` read; when the ring is remade or moved (0x007111A0) and its owner
/// (0x00711322), which the app's effect does (`aim_ring`); `MarkAimedArea` not called with no ring already (0x007113B3),
/// when the marks are already clear.
pub fn update_aim(good: bool, shape: AimShape, at: Vec3, caster_at: Vec3, reach: Option<f32>) -> Option<AimPlacement> {
    match shape {
        _ if !good => None,
        AimShape::Creature => None,
        AimShape::Circle => {
            let far = reach.is_some_and(|r| {
                crate::game::combat::perception::distance_2d(at, caster_at)
                    > r.min(crate::game::combat::ability::MAX_RANGE) // 0x007110CF
            });
            Some(AimPlacement {
                row: aim_ring_effect(shape, far),
                centre: at,
                direction: None,
            })
        }
        AimShape::Cone => Some(AimPlacement {
            row: aim_ring_effect(shape, false),
            centre: caster_at,
            // SUBPS at 0x00711150, CALL 0x00451A30 at 0x00711159.
            direction: Some(Vec3::new(caster_at.x - at.x, caster_at.y - at.y, 0.0).normalized()),
        }),
    }
}

/// The room query for creatures reaches this past the circle's radius or the cone's length (0x00710DBE: the sphere's radius
/// + 5, the double 0x00B02CD0).
pub const AIM_QUERY_MARGIN: f32 = 5.0;

/// The aimed area as `UpdateAim` (0x00710F80) leaves it for [`mark_aimed_area`]: the shape (0x00C35F74), the circle's
/// radius or the cone's angle in degrees (0x00C35F78), the cone's length (0x00C35F7C), the centre (0x00C35F80) and the
/// direction (0x00C35F90, from the point to the caster; the cone opens along its opposite).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimedArea {
    pub shape: AimShape,
    pub size: f32,
    pub length: f32,
    pub centre: Vec3,
    pub direction: Vec3,
}

/// `GameModeExplore::MarkAimedArea` (0x00710B90): what is inside the aimed area, the objects whose +0x42E it sets (the rest
/// it clears), for `UpdateGlow`. `good` is the aim's judgement of what is under the cursor (`AimObjectValid` 0x0070F090 or
/// `AimRecordValid` 0x0070F030, [`aim_good`]); `query` the room mask of the room at the centre (`CCArea::RoomAt`
/// 0x0067B3A0, its +0x278), `None` for no room; `data` the tables a creature's slot 0x9C reads
/// (`CCCreature::PersonalSpace` 0x006A21A0, [`crate::game::combat::attack::reach::per_space_of`]).
///
/// Nothing with no good aim, or a creature's shape (0x00710BEA: the shape 0 is no good aim). Else, first, every placeable
/// of the controlled creature's area (the exe tests every object that is no creature, 0x00710C83; only a placeable can
/// glow), active or not, by its position alone (slot 0x9C is `Stub::ReturnZeroFloat` 0x0083A430 for those); then the
/// creatures of the room query about the centre (`SpatialQuerySphere` 0x00686F70, the radius or length and
/// [`AIM_QUERY_MARGIN`]), by their personal space, interactive (+0x42C) and not the controlled creature. A circle takes what
/// its disc meets on the ground (`WithinRadius2D` 0x004EB340), a cone what [`crate::world::objects::shapes::in_cone_2d`] takes (0x004EB3B0).
///
/// Left, as the game cannot reach them or they change nothing here: with no controlled creature's area the exe returns
/// with the old marks kept (0x00710BD1; `UpdateAim` 0x00710F80 runs only in the explore and combat modes, which have one),
/// where this marks nothing; the writes skipped where the byte already holds the value (0x00710D4F, 0x00710D61,
/// 0x00710F3E), which only spare `UpdateGlow` a call; the checked iterator's guards (0x00710E42) and a null in the query's
/// result (0x00710E74), which the tree's leaves never hold; an index past the object list (0x00710C45), bounded by its
/// own size.
pub fn mark_aimed_area(
    w: &World,
    good: bool,
    area: &AimedArea,
    query: Option<crate::world::rooms::RoomMask>,
    data: Option<&dyn Data>,
) -> Vec<u32> {
    if !good || area.shape == AimShape::Creature {
        return Vec::new();
    }
    let controlled = crate::game::party::selection::controlled(w);
    let Some(home) = w.place(controlled).map(|o| o.area) else {
        return Vec::new();
    };
    let hit = |o: &crate::world::state::object::place::Place, radius: f32| match area.shape {
        AimShape::Cone => crate::world::objects::shapes::in_cone_2d(
            o.position,
            radius,
            area.centre,
            -area.direction,
            area.size,
            area.length,
        ),
        _ => crate::math::Vec2::new(o.position.x, o.position.y).within_radius(
            radius,
            crate::math::Vec2::new(area.centre.x, area.centre.y),
            area.size,
        ),
    };
    // Pass 1 (0x00710C40): the area's objects that are no creature (0x00710C83); of those only a placeable ever glows
    // (`UpdateGlow` 0x006965E0: slot 0x19C answers false for every other kind).
    let mut inside: Vec<u32> = w
        .ids()
        .into_iter()
        .filter(|&id| {
            w.get(id).zip(w.place(id)).is_some_and(|(o, place)| {
                place.area == home && o.kind == crate::world::state::object::ObjectType::Placeable && hit(place, 0.0)
            })
        })
        .collect();
    // Pass 2 (0x00710DD7 to 0x00710F55): the room query's creatures.
    let reach = match area.shape {
        AimShape::Cone => area.length,
        _ => area.size,
    } + AIM_QUERY_MARGIN;
    let queried = query.map_or_else(Vec::new, |q| {
        crate::world::area::creature_tree::creatures_near(w, home, q, area.centre, reach)
    });
    for id in queried {
        let (Some(o), Some(place), Some(model)) = (w.get(id), w.place(id), w.model_state(id)) else {
            continue;
        };
        let interactive = w.standing(id).is_some_and(crate::world::interact::interactive);
        if id != controlled
            && interactive
            && hit(
                place,
                crate::game::combat::attack::reach::per_space_of(
                    data.unwrap_or(&crate::game::NoTables),
                    model.appearance,
                ),
            )
            && !inside.contains(&id)
        {
            inside.push(id);
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0070AB3E: a circle whose target is in reach is marked "AOE Selection".
    #[test]
    fn a_circle_in_reach_is_marked_aoe_selection() {
        assert_eq!(aim_ring_effect(AimShape::Circle, false), RING_CIRCLE);
        assert_eq!(RING_CIRCLE, 30017);
    }

    /// 0x0070AB44: a circle out of reach is marked "AOE No Selection", two rows past it.
    #[test]
    fn a_circle_out_of_reach_is_marked_aoe_no_selection() {
        assert_eq!(aim_ring_effect(AimShape::Circle, true), RING_OUT_OF_REACH);
        assert_eq!(RING_OUT_OF_REACH, 30019);
    }

    /// 0x0070AB36: a cone is marked "Cone Selection", in reach or not.
    #[test]
    fn a_cone_is_marked_cone_selection_whatever_its_reach() {
        assert_eq!(aim_ring_effect(AimShape::Cone, false), RING_CONE);
        assert_eq!(aim_ring_effect(AimShape::Cone, true), RING_CONE);
        assert_eq!(RING_CONE, 30018);
    }

    /// 0x0070AB2E: a shape that is neither circle nor cone is marked "AOE Selection", in reach or not.
    #[test]
    fn a_shape_not_circle_or_cone_is_marked_aoe_selection_whatever_its_reach() {
        assert_eq!(aim_ring_effect(AimShape::Creature, false), 30017);
        assert_eq!(aim_ring_effect(AimShape::Creature, true), 30017);
    }

    /// 0x0070F600: the names are the exe's strings (`target_circle`, `target_cone_invalid`, ...). Over walkable ground an
    /// ability with the ground bit has its shape's own cursor, `_pressed` with the select button held; over ground that is
    /// not walkable, or over nothing, the shape's `_invalid`.
    #[test]
    fn the_aims_cursor_is_its_shapes_by_the_record_under_it() {
        let w = World::default();
        let ground = crate::game::combat::ability::TARGET_GROUND;
        let over = |walkable| Pointed::Ground { walkable };
        let name =
            |shape, target_type, pointed, pressed| aim_cursor_name(&w, shape, target_type, pointed, None, pressed);
        assert_eq!(name(AimShape::Circle, ground, over(true), false), "target_circle");
        assert_eq!(
            name(AimShape::Circle, ground, over(true), true),
            "target_circle_pressed"
        );
        assert_eq!(name(AimShape::Cone, ground, over(true), false), "target_cone");
        assert_eq!(
            name(AimShape::Circle, ground, over(false), false),
            "target_circle_invalid"
        );
        assert_eq!(
            name(AimShape::Circle, 0, over(true), false),
            "target_circle_invalid",
            "no ground bit"
        );
        assert_eq!(
            name(AimShape::Cone, ground, Pointed::Nothing, false),
            "target_cone_invalid"
        );
        assert_eq!(
            name(AimShape::Creature, ground, Pointed::Nothing, true),
            "target_creature_invalid_pressed"
        );
    }
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// A world with one placeable, which [`TARGET_PLACEABLE`] takes and [`TARGET_HOSTILE`] does not.
    fn with_placeable() -> (World, u32) {
        let mut w = World::default();
        let area = w.module();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        (w, p)
    }

    /// 0x0070F814-0x0070FA9E: with a good record a creature's shape is "target_creature", a circle's "target_circle", a
    /// cone's "target_creature" over a cursor object and "target_cone" over the ground; "_pressed" with input 0x4A down.
    #[test]
    fn update_cursor_shape_0x0070f600_a_good_record_shows_the_shapes_own() {
        let (w, p) = with_placeable();
        let on = Pointed::Object(p);
        let ground = Pointed::Ground { walkable: true };
        let g = crate::game::combat::ability::TARGET_GROUND;
        let name = |shape, t, pointed, pressed| aim_cursor_name(&w, shape, t, pointed, None, pressed);
        assert_eq!(name(AimShape::Creature, TARGET_PLACEABLE, on, false), "target_creature");
        assert_eq!(name(AimShape::Creature, g, ground, true), "target_creature_pressed");
        assert_eq!(name(AimShape::Circle, TARGET_PLACEABLE, on, false), "target_circle");
        assert_eq!(
            name(AimShape::Circle, TARGET_PLACEABLE, on, true),
            "target_circle_pressed"
        );
        assert_eq!(name(AimShape::Cone, TARGET_PLACEABLE, on, false), "target_creature");
        assert_eq!(
            name(AimShape::Cone, TARGET_PLACEABLE, on, true),
            "target_creature_pressed"
        );
        assert_eq!(name(AimShape::Cone, g, ground, false), "target_cone");
        assert_eq!(name(AimShape::Cone, g, ground, true), "target_cone_pressed");
    }

    /// 0x0070FAB1-0x0070FCAC: the record bad but the cursor object valid (here a portrait's, which is no record) is
    /// "target_creatureLock" for every shape, "_pressed" with input 0x4A down.
    #[test]
    fn update_cursor_shape_0x0070f600_a_valid_object_alone_is_the_lock() {
        let (w, p) = with_placeable();
        for shape in [AimShape::Creature, AimShape::Circle, AimShape::Cone] {
            let name = |pressed| aim_cursor_name(&w, shape, TARGET_PLACEABLE, Pointed::Object(p), Some(p), pressed);
            assert_eq!(name(false), "target_creatureLock", "{shape:?}");
            assert_eq!(name(true), "target_creatureLock_pressed", "{shape:?}");
        }
    }

    /// 0x0070FCB1-0x0070FE1C: neither good is the shape's own "_invalid", "_pressed" with input 0x4A down, over an object
    /// not taken and over nothing alike.
    #[test]
    fn update_cursor_shape_0x0070f600_neither_good_is_the_shapes_invalid() {
        let (w, p) = with_placeable();
        for (shape, invalid) in [
            (AimShape::Creature, "target_creature_invalid"),
            (AimShape::Circle, "target_circle_invalid"),
            (AimShape::Cone, "target_cone_invalid"),
        ] {
            for pointed in [
                Pointed::Object(p),
                Pointed::Nothing,
                Pointed::Ground { walkable: false },
            ] {
                assert_eq!(
                    aim_cursor_name(&w, shape, TARGET_HOSTILE, pointed, None, false),
                    invalid
                );
                assert_eq!(
                    aim_cursor_name(&w, shape, TARGET_HOSTILE, pointed, None, true),
                    format!("{invalid}_pressed")
                );
            }
        }
    }

    /// A script's request of `radius`, as `request_target` records it.
    fn request_of(radius: f32) -> ScriptTarget {
        let mut interface = super::super::Interface::default();
        assert!(interface.request_target(
            super::super::GameMode::Explore,
            1,
            crate::game::combat::ability::TARGET_GROUND,
            radius,
            1001,
            2,
            String::new()
        ));
        interface.target_request.unwrap()
    }

    /// `BeginScriptTargeting` 0x0070BB70: the aim's size is the request's radius (0x00C35F78, FST at 0x0070BBEF) and its
    /// length 0 (0x00C35F7C, FST at 0x0070BBF7), whatever the radius.
    #[test]
    fn begin_script_targeting_0x0070bb70_sizes_by_the_radius_with_no_length() {
        for radius in [6.0, 0.5, 0.0] {
            let (_, size, length) = request_of(radius).begin_script_targeting();
            assert_eq!(size, radius);
            assert_eq!(length, 0.0);
        }
    }

    /// 0x0070BB70: the shape is set to a circle (0x00C35F74 = 1 at 0x0070BC06) where the radius does not compare equal to
    /// 0: the `JNP` at 0x0070BC04 skips the store on equal alone, so a negative radius and a NaN are circles too.
    #[test]
    fn begin_script_targeting_0x0070bb70_is_a_circle_for_a_radius_not_equal_to_0() {
        for radius in [6.0, -1.0, f32::NAN] {
            assert_eq!(
                request_of(radius).begin_script_targeting().0,
                AimShape::Circle,
                "{radius}"
            );
        }
    }

    /// 0x0070BB70: a radius equal to 0 (-0 too) leaves the shape unwritten, the creature's (0) that `ResetAbilityTargeting`
    /// set at 0x0070AB9A.
    #[test]
    fn begin_script_targeting_0x0070bb70_keeps_the_creatures_shape_for_a_radius_of_0() {
        for radius in [0.0, -0.0] {
            assert_eq!(request_of(radius).begin_script_targeting().0, AimShape::Creature);
        }
    }

    /// A request is taken in explore and combat alone, as the script command tests the mode before it begins the aim.
    #[test]
    fn a_target_is_requested_only_in_explore_or_combat() {
        let mut w = World::default();
        for (mode, taken) in [
            (super::super::GameMode::Explore, true),
            (super::super::GameMode::Combat, true),
            (super::super::GameMode::Dialog, false),
            (super::super::GameMode::Gui, false),
        ] {
            w.game_mode_controller.set_mode_for_test(mode);
            w.interface.target_request = None;
            let current = w.game_mode_controller.mode();
            assert_eq!(
                w.interface.request_target(current, 1, 4, 0.0, 1001, 2, String::new()),
                taken,
                "{mode:?}"
            );
            assert_eq!(w.interface.target_request.is_some(), taken);
        }
    }

    /// A world with two creatures in the party, the first selected (controlled), a foe outside it, and a request by the
    /// second member (the caller) for event 1001 to the module with the string "tag".
    fn with_request() -> (World, u32, u32, u32, ScriptTarget) {
        let mut w = World::default();
        let area = w.module();
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, hero, 1);
        crate::game::party::membership::set_follower_state(&mut w, other, 1);
        crate::game::party::selection::set_selection_list(&mut w, &[hero], true);
        let foe = w.add(ObjectType::Creature, "foe", "foe", area, Vec3::new(3.0, 0.0, 0.0));
        let ask = ScriptTarget {
            target_type: TARGET_HOSTILE,
            event: 1001,
            caller: other,
            receiver: area,
            text: "tag".into(),
            size: 0.0,
        };
        (w, hero, other, foe, ask)
    }

    /// 0x0070D943: the event's number is the request's (+0x5C).
    #[test]
    fn deliver_target_event_0x0070d8d0_numbers_the_event_as_requested() {
        let (w, _, _, foe, ask) = with_request();
        for event in [1001, 1002, 7] {
            let req = ScriptTarget { event, ..ask.clone() };
            assert_eq!(req.build_target_event(&w, foe, Vec3::ZERO).kind, event);
        }
    }

    /// 0x0070D8F6, 0x0070D939: the creator is the controlled creature when the event is made, not the caller.
    #[test]
    fn deliver_target_event_0x0070d8d0_is_made_by_the_controlled_creature() {
        let (mut w, hero, other, foe, ask) = with_request();
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
        assert_eq!(ask.build_target_event(&w, foe, Vec3::ZERO).creator, hero);
        crate::game::party::selection::set_selection_list(&mut w, &[other], true);
        assert_eq!(crate::game::party::selection::controlled(&w), other);
        assert_eq!(ask.build_target_event(&w, foe, Vec3::ZERO).creator, other);
        let not_caller = ScriptTarget { caller: foe, ..ask };
        assert_eq!(not_caller.build_target_event(&w, foe, Vec3::ZERO).creator, other);
    }

    /// 0x0070D96B: the event goes to the request's receiver (+0x64).
    #[test]
    fn deliver_target_event_0x0070d8d0_goes_to_the_receiver() {
        let (w, hero, _, foe, ask) = with_request();
        assert_eq!(ask.build_target_event(&w, foe, Vec3::ZERO).target, ask.receiver);
        let to_hero = ScriptTarget { receiver: hero, ..ask };
        assert_eq!(to_hero.build_target_event(&w, foe, Vec3::ZERO).target, hero);
    }

    /// 0x0070D946: object 0 is the target as given, OBJECT_INVALID for the ground, and the event's only object.
    #[test]
    fn deliver_target_event_0x0070d8d0_object_0_is_the_target_as_given() {
        let (w, _, _, foe, ask) = with_request();
        assert_eq!(ask.build_target_event(&w, foe, Vec3::ZERO).data.objects(), vec![foe]);
        assert_eq!(
            ask.build_target_event(&w, OBJECT_INVALID, Vec3::ZERO).data.objects(),
            vec![OBJECT_INVALID]
        );
    }

    /// 0x0070D954: vector 0 is the point alone, with no area and no facing, whatever the target.
    #[test]
    fn deliver_target_event_0x0070d8d0_vector_0_is_the_point_alone() {
        let (w, _, _, foe, ask) = with_request();
        let point = Vec3::new(3.0, 4.0, 5.0);
        for target in [foe, OBJECT_INVALID] {
            let e = ask.build_target_event(&w, target, point);
            assert_eq!(e.data.vectors().len(), 1);
            assert_eq!(e.data.vectors()[0], point);
        }
    }

    /// 0x0070D959-0x0070D966: a request's string is the event's own script, never a data string; with none there is no
    /// own script. The event carries no ints, floats or strings.
    #[test]
    fn deliver_target_event_0x0070d8d0_the_string_is_the_events_own_script() {
        let (w, _, _, foe, ask) = with_request();
        let e = ask.build_target_event(&w, foe, Vec3::ZERO);
        assert!(e.data.strings().is_empty());
        assert!(e.data.ints().is_empty());
        assert!(e.data.floats().is_empty());
        assert_eq!(ask.own_script(), Some("tag"));
        let plain = ScriptTarget {
            text: String::new(),
            ..ask
        };
        assert!(plain.own_script().is_none());
        assert!(plain.build_target_event(&w, foe, Vec3::ZERO).data.strings().is_empty());
    }

    /// A world with `n` creatures made active members of the party, in that order.
    fn with_members(n: usize) -> (World, Vec<u32>) {
        let mut w = World::default();
        let area = w.module();
        let members = (0..n)
            .map(|i| {
                let tag = format!("m{i}");
                let c = w.add(ObjectType::Creature, &tag, &tag, area, Vec3::ZERO);
                crate::game::party::membership::set_follower_state(&mut w, c, 1);
                c
            })
            .collect::<Vec<_>>();
        (w, members)
    }

    /// 0x0070D7FA-0x0070D82C: a member is sent only with its can-level-up flag (+0xB84) set and its auto level-up not 0.
    #[test]
    fn auto_level_up_party_0x0070d760_needs_both_the_flag_and_the_setting() {
        let (mut w, m) = with_members(4);
        let (both, flag_only, setting_only, neither) = (m[0], m[1], m[2], m[3]);
        w.interface.can_level_up.extend([both, flag_only]);
        w.interface.auto_level_up.insert(both, 1);
        w.interface.auto_level_up.insert(flag_only, 0);
        w.interface.auto_level_up.insert(setting_only, 1);
        assert!(!w.interface.can_level_up.contains(&neither));
        assert_eq!(auto_level_up_party(&w), vec![both]);
    }

    /// 0x0070D82A and 0x0071A1F8: any setting not 0 sends (2 as 1 does); a member with no setting reads 0 and is not sent.
    #[test]
    fn auto_level_up_party_0x0070d760_any_nonzero_setting_sends_and_none_is_zero() {
        let (mut w, m) = with_members(3);
        w.interface.can_level_up.extend(m.iter().copied());
        w.interface.auto_level_up.insert(m[0], 2);
        w.interface.auto_level_up.insert(m[1], 1);
        assert!(!w.interface.auto_level_up.contains_key(&m[2]));
        assert_eq!(auto_level_up_party(&w), vec![m[0], m[1]]);
    }

    /// 0x0070D7A4: only the party's active list is walked: a creature outside it is not sent with both flags set.
    #[test]
    fn auto_level_up_party_0x0070d760_walks_the_active_party_alone() {
        let (mut w, m) = with_members(1);
        let area = w.module();
        let outsider = w.add(ObjectType::Creature, "out", "out", area, Vec3::ZERO);
        for c in [m[0], outsider] {
            w.interface.can_level_up.insert(c);
            w.interface.auto_level_up.insert(c, 1);
        }
        assert!(!crate::game::party::membership::members(&w).contains(&outsider));
        assert_eq!(auto_level_up_party(&w), vec![m[0]]);
    }

    /// 0x0070D7B7-0x0070D8B1: the members are sent in the list's order, each once, the leader moved to its head too.
    #[test]
    fn auto_level_up_party_0x0070d760_sends_in_the_partys_order_each_once() {
        let (mut w, m) = with_members(3);
        for &c in &m {
            w.interface.can_level_up.insert(c);
            w.interface.auto_level_up.insert(c, 1);
        }
        assert_eq!(auto_level_up_party(&w), m);
        crate::game::party::membership::set_leader(&mut w, m[2]);
        let order: Vec<u32> = crate::game::party::membership::members(&w)
            .into_iter()
            .filter(|c| m.contains(c))
            .collect();
        assert_eq!(order[0], m[2]);
        assert_eq!(order.len(), 3);
        assert_eq!(auto_level_up_party(&w), order);
    }

    /// 0x0070D83F with 0x007FCF60: each member sent is the creature of a CHARGEN_AUTOLEVEL event on the module.
    #[test]
    fn auto_level_up_party_0x0070d760_each_member_is_an_autolevel_event_on_the_module() {
        let (mut w, m) = with_members(2);
        for &c in &m {
            w.interface.can_level_up.insert(c);
            w.interface.auto_level_up.insert(c, 1);
        }
        let module = w.module();
        for (sent, &c) in auto_level_up_party(&w).into_iter().zip(&m) {
            let e = crate::game_modes::chargen::gui_char_gen_base::handle_message_auto_level_up_message(module, sent);
            assert_eq!(
                (e.kind, e.creator, e.target),
                (crate::gui::levelup::CHARGEN_AUTOLEVEL, module, module)
            );
            assert_eq!(e.data.objects(), vec![c]);
        }
    }

    /// 0x00711B50: the self bit alone is the caster; ForceSelfTarget held takes any target type with the self bit (here
    /// self and friendly, 0x03) to the caster, and does nothing for one without it (hostile, 0x04); a mode on is the caster's.
    #[test]
    fn force_self_target_takes_an_ability_with_the_self_bit_to_the_caster() {
        assert!(super::on_caster(0x01, false, false));
        assert!(!super::on_caster(0x03, false, false));
        assert!(super::on_caster(0x03, true, false));
        assert!(!super::on_caster(0x04, true, false));
        assert!(super::on_caster(0x04, false, true));
    }

    /// `GameModeExplore::ValidTarget` 0x0070D550, at 0x0070D63C: an area of effect object (type 0xC) is taken only by a target
    /// type with the 0x10 bit.
    #[test]
    fn valid_target_takes_an_area_of_effect_object_only_by_the_0x10_bit() {
        let mut w = crate::world::World::default();
        let aoe = w.add(
            crate::world::state::object::ObjectType::AreaOfEffect,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        assert!(valid_target(&w, aoe, TARGET_AREA_OF_EFFECT));
        assert!(!valid_target(&w, aoe, TARGET_AREA_OF_EFFECT - 1));
        assert!(!valid_target(&w, aoe, EVERY_BIT & !TARGET_AREA_OF_EFFECT));
    }

    /// Every bit `ValidTarget` reads, and the ground bit it does not.
    const EVERY_BIT: i32 = 0xFF;

    /// A world whose controlled creature is the hero (alive, in group 0, in the party), with a living creature `other` in
    /// group 1.
    fn with_controlled() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.place(hero).map_or(0, |o| o.area);
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, hero, 1);
        w.party_state.selection.put(&[hero]);
        crate::test_support::set_health(&mut w, hero, 10.0);
        crate::test_support::set_health(&mut w, other, 10.0);
        w.standing_mut(hero).unwrap().allegiance.group = 0;
        w.standing_mut(other).unwrap().allegiance.group = 1;
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
        (w, hero, other)
    }

    fn set_hostile_byte(w: &mut World, id: u32, hostile: bool) {
        crate::test_support::creature_data_mut(w.get_mut(id).unwrap())
            .hostility
            .is_hostile = hostile;
    }

    /// 0x0070D557: no object is refused, whatever the bits.
    #[test]
    fn valid_target_0x0070d550_refuses_no_object() {
        let (w, _, other) = with_controlled();
        for t in [0, EVERY_BIT, TARGET_SELF, TARGET_HOSTILE] {
            assert!(!valid_target(&w, OBJECT_INVALID, t), "{t:#x}");
            assert!(!valid_target(&w, other + 1000, t), "{t:#x}");
        }
    }

    /// 0x0070D571-0x0070D57A: the controlled creature needs the self bit alone, dead or flagged hostile too.
    #[test]
    fn valid_target_0x0070d550_the_controlled_creature_needs_the_self_bit() {
        let (mut w, hero, _) = with_controlled();
        assert!(valid_target(&w, hero, TARGET_SELF));
        assert!(!valid_target(&w, hero, EVERY_BIT & !TARGET_SELF));
        set_hostile_byte(&mut w, hero, true);
        assert!(valid_target(&w, hero, TARGET_SELF));
        assert!(!valid_target(&w, hero, TARGET_HOSTILE | TARGET_PARTY_HOSTILE));
        crate::test_support::set_health(&mut w, hero, 0.0);
        assert!(w.creature_dead(hero));
        assert!(valid_target(&w, hero, TARGET_SELF));
        assert!(!valid_target(&w, hero, TARGET_BODY));
    }

    /// 0x0070D599-0x0070D5A4: a dead creature not controlled needs the body bit alone, whatever its hostility or party.
    #[test]
    fn valid_target_0x0070d550_a_dead_creature_needs_the_body_bit() {
        let (mut w, _, other) = with_controlled();
        crate::test_support::set_health(&mut w, other, 0.0);
        for (hostile, member) in [(false, false), (true, false), (true, true)] {
            crate::game::party::membership::set_follower_state(&mut w, other, if member { 1 } else { 0 });
            set_hostile_byte(&mut w, other, hostile);
            assert!(valid_target(&w, other, TARGET_BODY), "{hostile} {member}");
            assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_BODY), "{hostile} {member}");
        }
    }

    /// 0x0070D5B9-0x0070D5CD: a living creature whose cached IsHostile byte is clear needs the friendly bit alone, even
    /// where its group is hostile to the controlled creature's now.
    #[test]
    fn valid_target_0x0070d550_a_creature_not_flagged_hostile_needs_the_friendly_bit() {
        let (mut w, hero, other) = with_controlled();
        w.set_hostile(0, 1, true);
        assert!(crate::game::combat::hostile_to(&w, hero, other));
        set_hostile_byte(&mut w, other, false);
        assert!(valid_target(&w, other, TARGET_FRIENDLY));
        assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_FRIENDLY));
    }

    /// 0x0070D5EE-0x0070D5F8: a living creature flagged hostile and in the party needs 0x80; the hostile bit does not take it.
    #[test]
    fn valid_target_0x0070d550_a_hostile_party_member_needs_the_0x80_bit() {
        let (mut w, _, other) = with_controlled();
        crate::game::party::membership::set_follower_state(&mut w, other, 1);
        assert!(crate::game::party::membership::members(&w).contains(&other));
        set_hostile_byte(&mut w, other, true);
        assert!(valid_target(&w, other, TARGET_PARTY_HOSTILE));
        assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_PARTY_HOSTILE));
    }

    /// 0x0070D600-0x0070D61D: a living creature flagged hostile and not in the party needs the hostile bit alone, even where
    /// the groups are not hostile now.
    #[test]
    fn valid_target_0x0070d550_a_hostile_stranger_needs_the_hostile_bit() {
        let (mut w, hero, other) = with_controlled();
        w.set_hostile(0, 1, false);
        assert!(!crate::game::combat::hostile_to(&w, hero, other));
        set_hostile_byte(&mut w, other, true);
        assert!(valid_target(&w, other, TARGET_HOSTILE));
        assert!(!valid_target(&w, other, EVERY_BIT & !TARGET_HOSTILE));
    }

    /// 0x0070D625-0x0070D62F: a placeable needs the placeable bit alone.
    #[test]
    fn valid_target_0x0070d550_a_placeable_needs_the_placeable_bit() {
        let (w, p) = with_placeable();
        assert!(valid_target(&w, p, TARGET_PLACEABLE));
        assert!(!valid_target(&w, p, EVERY_BIT & !TARGET_PLACEABLE));
    }

    /// 0x0070D63A: an object neither creature, placeable nor area of effect is taken whatever the bits, none too.
    #[test]
    fn valid_target_0x0070d550_any_other_object_is_taken_by_any_bits() {
        let mut w = World::default();
        let area = w.module();
        for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
            let o = w.add(kind, "x", "x", area, Vec3::ZERO);
            for t in [0, EVERY_BIT, crate::game::combat::ability::TARGET_GROUND] {
                assert!(valid_target(&w, o, t), "{kind:?} {t:#x}");
            }
        }
    }

    /// Only the case's own bit counts: the ground bit (0x20) takes no creature, placeable or area of effect, and the self
    /// bit takes no creature but the controlled one.
    #[test]
    fn valid_target_0x0070d550_only_the_cases_own_bit_counts() {
        let (mut w, _, other) = with_controlled();
        let ground = crate::game::combat::ability::TARGET_GROUND;
        let area = w.module();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
        for hostile in [false, true] {
            set_hostile_byte(&mut w, other, hostile);
            assert!(!valid_target(&w, other, ground));
            assert!(!valid_target(&w, other, TARGET_SELF));
        }
        assert!(!valid_target(&w, p, ground));
        assert!(!valid_target(&w, aoe, ground));
    }

    /// 0x00711B50 at 0x00711D3A: a selected target is used on when valid and begins the aim when not, without asking AutoTarget;
    /// at 0x00711DAA a caster that is no creature does nothing when AutoTarget is set, and begins the aim when it is not.
    #[test]
    fn perform_ability_message_0x00711b50_selected_target_and_missing_caster() {
        let mut w = crate::world::World::default();
        let module = w.module();
        let caster = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            module,
            Vec3::ZERO,
        );
        let friend = w.add(
            crate::world::state::object::ObjectType::Creature,
            "f",
            "f",
            module,
            Vec3::new(1.0, 0.0, 0.0),
        );
        let placeable = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            module,
            PLACEABLE_AT,
        );
        // The selection is taken: the placeable is valid for the placeable bit, and AutoTarget is not asked.
        assert!(matches!(
            order_off_caster(&w, caster, Some(placeable), true, TARGET_PLACEABLE),
            Order::Use(t) if t == placeable
        ));
        // The selection is not taken: the aim begins, though AutoTarget is set and the caster has a valid attack target.
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap())
            .combat
            .set_attack_target(Some(friend));
        assert!(matches!(
            order_off_caster(&w, caster, Some(placeable), true, TARGET_SELF),
            Order::Begin
        ));
        // A selection that is no object is none.
        assert!(matches!(
            order_off_caster(&w, caster, Some(OBJECT_INVALID), true, TARGET_FRIENDLY),
            Order::Use(t) if t == friend
        ));
        // No AutoTarget: the aim begins; a caster that is no creature with AutoTarget: nothing.
        assert!(matches!(
            order_off_caster(&w, caster, None, false, TARGET_FRIENDLY),
            Order::Begin
        ));
        assert!(matches!(
            order_off_caster(&w, OBJECT_INVALID, None, true, TARGET_FRIENDLY),
            Order::Nothing
        ));
        assert!(matches!(
            order_off_caster(&w, OBJECT_INVALID, None, false, TARGET_FRIENDLY),
            Order::Begin
        ));
    }

    /// Fixture: where the test's placeable stands.
    const PLACEABLE_AT: Vec3 = Vec3::new(2.0, 0.0, 0.0);

    const WALKABLE: Pointed = Pointed::Ground { walkable: true };

    /// 0x0070F04D-0x0070F054: walkable ground is good for an ability with the ground bit, alone or among others; only
    /// bit 5 is read (0x0070F051), so every other bit set leaves it bad.
    #[test]
    fn aim_record_valid_walkable_ground_is_good_by_the_ground_bit_alone() {
        let w = World::default();
        let ground = crate::game::combat::ability::TARGET_GROUND;
        assert!(aim_record_valid(&w, ground, WALKABLE, None));
        assert!(aim_record_valid(&w, ground | TARGET_HOSTILE, WALKABLE, None));
        assert!(!aim_record_valid(&w, 0, WALKABLE, None));
        assert!(!aim_record_valid(&w, !ground, WALKABLE, None));
    }

    /// 0x0070F04B: ground the cursor may not walk to (+0x18 clear) falls to the type-2 test and is bad, ground bit or not.
    #[test]
    fn aim_record_valid_unwalkable_ground_is_never_good() {
        let w = World::default();
        let ground = crate::game::combat::ability::TARGET_GROUND;
        let unwalkable = Pointed::Ground { walkable: false };
        assert!(!aim_record_valid(&w, ground, unwalkable, None));
        assert!(!aim_record_valid(&w, -1, unwalkable, None));
    }

    /// 0x0070F05F-0x0070F076: an object record is good exactly when `ValidTarget` takes it for the target type.
    #[test]
    fn aim_record_valid_an_object_is_good_as_valid_target_takes_it() {
        let (w, p) = with_placeable();
        assert!(aim_record_valid(&w, TARGET_PLACEABLE, Pointed::Object(p), None));
        assert!(!aim_record_valid(&w, TARGET_HOSTILE, Pointed::Object(p), None));
        for t in [0, TARGET_PLACEABLE, TARGET_HOSTILE, TARGET_FRIENDLY | TARGET_PLACEABLE] {
            assert_eq!(
                aim_record_valid(&w, t, Pointed::Object(p), None),
                valid_target(&w, p, t),
                "{t:#x}"
            );
        }
    }

    /// 0x0070F05A: an object record goes to `ValidTarget` alone; the ground bit does not make a refused object good.
    #[test]
    fn aim_record_valid_an_object_ignores_the_ground_bit() {
        let (w, p) = with_placeable();
        let ground = crate::game::combat::ability::TARGET_GROUND;
        assert!(!aim_record_valid(&w, ground, Pointed::Object(p), None));
    }

    /// 0x0070F069: an object record whose id finds no object (`GetObjectById` none) is refused by `ValidTarget`.
    #[test]
    fn aim_record_valid_an_object_not_in_the_world_is_bad() {
        let w = World::default();
        assert!(!aim_record_valid(&w, -1, Pointed::Object(OBJECT_INVALID), None));
    }

    /// 0x0070F039, 0x0070F040: no record, or a record of type 0 (the pick met nothing), is bad whatever the target type.
    #[test]
    fn aim_record_valid_nothing_is_bad() {
        let w = World::default();
        assert!(!aim_record_valid(&w, -1, Pointed::Nothing, None));
        assert!(!aim_record_valid(&w, 0, Pointed::Nothing, None));
    }

    /// 0x0070F600 calls 0x0070F030: a portrait's creature is the cursor object, not the record, so the record over it is
    /// bad though `ValidTarget` takes it; another object stays judged.
    #[test]
    fn aim_record_valid_a_portraits_creature_is_not_the_record() {
        let (w, p) = with_placeable();
        assert!(!aim_record_valid(&w, TARGET_PLACEABLE, Pointed::Object(p), Some(p)));
        assert!(aim_record_valid(&w, TARGET_PLACEABLE, Pointed::Object(p), Some(p + 1)));
    }

    /// `GameModeExplore::AimObjectValid` 0x0070F090: an id that finds no object (`GetObjectById` null, 0x0070F0A3) is
    /// refused (`ValidTarget` returns 0 for null, 0x0070D550), whatever the target type, every bit set included.
    #[test]
    fn aim_object_valid_an_id_with_no_object_is_refused() {
        let (w, p) = with_placeable();
        for t in [-1, 0, TARGET_PLACEABLE, TARGET_SELF | TARGET_FRIENDLY | TARGET_HOSTILE] {
            assert!(!valid_target(&w, OBJECT_INVALID, t), "{t:#x}");
            assert!(!valid_target(&w, p + 1, t), "{t:#x}");
        }
    }

    /// 0x0070F09B-0x0070F0AB: the object found is judged by `ValidTarget` with the target type passed through unchanged:
    /// a placeable is taken by the placeable bit, alone or among others, and refused without it.
    #[test]
    fn aim_object_valid_an_object_is_judged_by_valid_target_with_the_target_type() {
        let (w, p) = with_placeable();
        assert!(valid_target(&w, p, TARGET_PLACEABLE));
        assert!(valid_target(&w, p, TARGET_PLACEABLE | TARGET_HOSTILE));
        assert!(!valid_target(&w, p, TARGET_HOSTILE));
        assert!(!valid_target(&w, p, 0));
        assert!(!valid_target(&w, p, !TARGET_PLACEABLE));
    }

    /// A world with an area and the controlled creature in it, far from the aims below.
    fn aimed_world() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::new(-50.0, 0.0, 0.0));
        w.party_state.selection.put(&[me]);
        (w, area, me)
    }

    /// The area's creatures put in its tree, every one in a room.
    fn build_trees(w: &mut World) {
        crate::world::area::creature_tree::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
    }

    /// A circle of radius 2 at the origin.
    fn circle() -> AimedArea {
        AimedArea {
            shape: AimShape::Circle,
            size: 2.0,
            length: 0.0,
            centre: Vec3::ZERO,
            direction: Vec3::ZERO,
        }
    }

    /// A cone 35 degrees wide and 10 long at the origin, the point toward +x (its direction from the point to the caster, -x).
    fn cone() -> AimedArea {
        AimedArea {
            shape: AimShape::Cone,
            size: 35.0,
            length: 10.0,
            centre: Vec3::ZERO,
            direction: Vec3::new(-1.0, 0.0, 0.0),
        }
    }

    /// Tables whose every apr_base row has this `PerSpace`, and nothing else.
    fn spaces(space: f32) -> crate::test_support::TableRows {
        crate::test_support::TableRows::default().float(
            crate::TABLE_APPEARANCE,
            "PerSpace",
            crate::test_support::ANY,
            space,
        )
    }

    /// What is marked where every creature's personal space is `space`.
    fn marked(
        w: &World,
        good: bool,
        area: &AimedArea,
        query: Option<crate::world::rooms::RoomMask>,
        space: f32,
    ) -> Vec<u32> {
        let data = spaces(space);
        mark_aimed_area(w, good, area, query, Some(&data))
    }

    /// GameModeExplore::MarkAimedArea 0x00710B90 (0x00710C21, 0x00710D8F): with no good aim nothing is marked, the
    /// placeable and the creature at the centre included.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_marks_nothing_without_a_good_aim() {
        let (mut w, area, _) = aimed_world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        build_trees(&mut w);
        assert!(marked(&w, false, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty());
        let both = marked(&w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5);
        assert!(both.contains(&p) && both.contains(&c));
    }

    /// 0x00710BEC to 0x00710C1F: the aim is good by the cursor object (`AimObjectValid` 0x0070F090) alone, or by the pick's
    /// record (`AimRecordValid` 0x0070F030) alone, both with the aim's target type; neither, it is not.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_is_good_by_the_cursor_object_or_the_record() {
        let (w, p) = with_placeable();
        let ground = Pointed::Ground { walkable: true };
        assert!(
            aim_good(&w, TARGET_PLACEABLE, Some(p), Pointed::Nothing, None),
            "the object alone"
        );
        assert!(
            aim_good(&w, TARGET_PLACEABLE, None, Pointed::Object(p), None),
            "the record's object alone"
        );
        assert!(
            aim_good(&w, crate::game::combat::ability::TARGET_GROUND, Some(p), ground, None),
            "the record's ground alone"
        );
        assert!(!aim_good(&w, TARGET_HOSTILE, Some(p), Pointed::Object(p), None));
        assert!(!aim_good(
            &w,
            TARGET_PLACEABLE,
            None,
            Pointed::Ground { walkable: false },
            None
        ));
    }

    /// 0x00710C9A, 0x00710E89: the creature's shape marks nothing, even with a good aim.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_the_creatures_shape_marks_nothing() {
        let (mut w, area, _) = aimed_world();
        w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        build_trees(&mut w);
        let shape = AimedArea {
            shape: AimShape::Creature,
            ..circle()
        };
        assert!(marked(&w, true, &shape, Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty());
    }

    /// 0x00710D1D (`WithinRadius2D` 0x004EB340, the object's radius 0): a placeable of the area, active or not, is marked
    /// within the circle's radius on the ground, the edge included, its height not counted; beyond, or in another area, not.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_a_circle_marks_the_areas_placeables_on_its_disc() {
        let (mut w, area, _) = aimed_world();
        let edge = w.add(ObjectType::Placeable, "e", "e", area, Vec3::new(2.0, 0.0, 0.0));
        let high = w.add(ObjectType::Placeable, "h", "h", area, Vec3::new(0.0, 1.0, 30.0));
        let out = w.add(ObjectType::Placeable, "o", "o", area, Vec3::new(2.1, 0.0, 0.0));
        let elsewhere = w.add(ObjectType::Placeable, "x", "x", w.module(), Vec3::ZERO);
        let asleep = w.add(ObjectType::Placeable, "s", "s", area, Vec3::new(1.0, 0.0, 0.0));
        w.activity_mut(asleep).unwrap().active = false;
        let m = marked(&w, true, &circle(), None, 0.5);
        assert!(m.contains(&edge) && m.contains(&high) && m.contains(&asleep));
        assert!(!m.contains(&out) && !m.contains(&elsewhere));
    }

    /// 0x00710CA0 (`InCone2D` 0x004EB3B0): a placeable is marked within the cone, which opens against the aim's direction,
    /// with the cone's angle and length; behind its apex, beside it or past its length, not.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_a_cone_marks_what_lies_within_it() {
        let (mut w, area, _) = aimed_world();
        let ahead = w.add(ObjectType::Placeable, "a", "a", area, Vec3::new(5.0, 0.5, 0.0));
        let behind = w.add(ObjectType::Placeable, "b", "b", area, Vec3::new(-5.0, 0.0, 0.0));
        let beside = w.add(ObjectType::Placeable, "s", "s", area, Vec3::new(5.0, 3.0, 0.0));
        let past = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(11.0, 0.0, 0.0));
        let m = marked(&w, true, &cone(), None, 0.5);
        assert_eq!(m, vec![ahead]);
        assert!(!m.contains(&behind) && !m.contains(&beside) && !m.contains(&past));
    }

    /// 0x00710C83: the first pass passes creatures over; a creature at the centre the room query does not return (no room
    /// at the centre) is not marked.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_a_creature_is_marked_only_by_the_room_query() {
        let (mut w, area, _) = aimed_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(
            marked(&w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty(),
            "no tree built"
        );
        build_trees(&mut w);
        assert!(
            marked(&w, true, &circle(), None, 0.5).is_empty(),
            "no room at the centre"
        );
        assert_eq!(
            marked(&w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5),
            vec![c]
        );
    }

    /// 0x00710DD7, 0x00710E1C: the room query is a sphere about the centre, of the circle's radius or the cone's length (not
    /// its angle) and [`AIM_QUERY_MARGIN`]: a creature beyond it is not marked whatever its personal space.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_the_query_reaches_the_radius_or_length_and_the_margin() {
        let (mut w, area, _) = aimed_world();
        let reach = circle().size + AIM_QUERY_MARGIN;
        let high = w.add(ObjectType::Creature, "h", "h", area, Vec3::new(0.0, 0.0, reach + 1.0));
        let low = w.add(ObjectType::Creature, "l", "l", area, Vec3::new(0.0, 0.0, reach));
        let near_tip = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(14.0, 0.0, 0.0));
        let far_tip = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(16.0, 0.0, 0.0));
        build_trees(&mut w);
        let all = Some(crate::world::rooms::RoomMask::ALL);
        let m = marked(&w, true, &circle(), all, 0.5);
        assert!(m.contains(&low), "the sphere's edge is in");
        assert!(!m.contains(&high), "the distance is the sphere's, not the ground's");
        let m = marked(&w, true, &cone(), all, 10.0);
        assert!(m.contains(&near_tip));
        assert!(
            !m.contains(&far_tip),
            "the cone's query is its length and 5, not its angle"
        );
    }

    /// 0x00710EDD, 0x00710F0D: a creature counts by its personal space (slot 0x9C, `CCCreature::PersonalSpace` 0x006A21A0):
    /// one whose centre is outside the circle is marked when its space reaches it. The space is its appearance's
    /// `PerSpace`, and where the row has none the record's preset ([`crate::game::combat::attack::reach::APPEARANCE_RADIUS`]), not 0.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_a_creature_counts_by_its_personal_space() {
        let (mut w, area, _) = aimed_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(2.5, 0.0, 0.0));
        let beyond = w.add(
            ObjectType::Creature,
            "d",
            "d",
            area,
            Vec3::new(
                circle().size + crate::game::combat::attack::reach::APPEARANCE_RADIUS + 0.1,
                0.0,
                0.0,
            ),
        );
        build_trees(&mut w);
        let all = Some(crate::world::rooms::RoomMask::ALL);
        assert_eq!(marked(&w, true, &circle(), all, 0.5), vec![c]);
        assert!(marked(&w, true, &circle(), all, 0.4).is_empty());
        let preset = mark_aimed_area(&w, true, &circle(), all, None);
        assert!(preset.contains(&c), "no PerSpace cell: the preset reaches 2.5");
        assert!(!preset.contains(&beyond), "and not 2.7");
    }

    /// 0x00710F26: a creature that is not interactive (+0x42C clear) is not marked, though inside.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_a_creature_not_interactive_is_not_marked() {
        let (mut w, area, _) = aimed_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.standing_mut(c).unwrap().interaction.interactive = false;
        build_trees(&mut w);
        assert!(marked(&w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty());
    }

    /// 0x00710F35 to 0x00710F3C: the controlled creature is never marked, though inside.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_the_controlled_creature_is_not_marked() {
        let (mut w, _, me) = aimed_world();
        let at_me = AimedArea {
            centre: w.place(me).unwrap().position,
            ..circle()
        };
        build_trees(&mut w);
        assert!(marked(&w, true, &at_me, Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty());
    }

    /// GameModeExplore::UpdateAim 0x00710F80 (0x00710FFD to 0x007113C4): with no good aim there is no mark, whatever the shape.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_no_good_aim_has_no_mark() {
        let at = Vec3::new(3.0, 0.0, 0.0);
        for shape in [AimShape::Circle, AimShape::Cone, AimShape::Creature] {
            assert_eq!(update_aim(false, shape, at, Vec3::ZERO, Some(10.0)), None, "{shape:?}");
        }
    }

    /// GameModeExplore::EndTargeting 0x007113F0 (0x0071141B): `ResetAbilityTargeting` leaves no aim up, a script's request
    /// or any other the host keeps.
    #[test]
    fn game_mode_explore_end_targeting_0x007113f0_leaves_no_aim_up() {
        let mut script = Some(request_of(4.0));
        end_targeting(&mut script);
        assert_eq!(script, None);
        let mut ability = Some(7);
        end_targeting(&mut ability);
        assert_eq!(ability, None);
    }

    /// 0x00711422: `UpdateAim` runs after the reset, when no aim is up and so none is good: the mark is taken away, whatever
    /// shape the ended aim had.
    #[test]
    fn game_mode_explore_end_targeting_0x007113f0_takes_the_mark_away() {
        for shape in [AimShape::Circle, AimShape::Cone] {
            let mut aim = Some(shape);
            end_targeting(&mut aim);
            // No aim: nothing for `aim_good` to judge, so `UpdateAim` is run with no good aim.
            let good = aim.is_some();
            assert_eq!(
                update_aim(good, shape, Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO, Some(10.0)),
                None,
                "{shape:?}"
            );
        }
    }

    /// 0x00711427 to 0x00711455: the cursor set is "standard" on every call, with no test of the aim: the same with one up
    /// and with none.
    #[test]
    fn game_mode_explore_end_targeting_0x007113f0_sets_the_standard_cursor_with_or_without_an_aim() {
        let mut aim = Some(request_of(4.0));
        assert_eq!(end_targeting(&mut aim), crate::input::cursor::STANDARD);
        assert_eq!(end_targeting(&mut aim), crate::input::cursor::STANDARD);
        assert_eq!(end_targeting(&mut None::<ScriptTarget>), "standard");
    }

    /// 0x00710FEE: the creature's shape has no mark, even with a good aim.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_the_creatures_shape_has_no_mark() {
        assert_eq!(
            update_aim(
                true,
                AimShape::Creature,
                Vec3::new(3.0, 0.0, 0.0),
                Vec3::ZERO,
                Some(10.0)
            ),
            None
        );
    }

    /// 0x007110FF: a circle's mark is centred at the aimed point, its height kept, with no direction.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_a_circle_is_centred_at_the_point() {
        let at = Vec3::new(3.0, 4.0, 2.0);
        let placed = update_aim(true, AimShape::Circle, at, Vec3::new(1.0, 1.0, 0.0), Some(10.0)).unwrap();
        assert_eq!(placed.centre, at);
        assert_eq!(placed.direction, None);
        assert_eq!(placed.row, RING_CIRCLE);
    }

    /// 0x007110C6 to 0x007110DB (`Distance2D` 0x0067A000): out of reach only strictly beyond the reach on the ground; at
    /// the reach, however far above the caster, in reach.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_a_circle_is_out_of_reach_strictly_beyond_it_on_the_ground() {
        let me = Vec3::new(1.0, 2.0, 0.0);
        let row = |at: Vec3| update_aim(true, AimShape::Circle, at, me, Some(5.0)).unwrap().row;
        assert_eq!(
            row(Vec3::new(4.0, 6.0, 100.0)),
            RING_CIRCLE,
            "5 on the ground, high above"
        );
        assert_eq!(row(Vec3::new(4.0, 6.5, 0.0)), RING_OUT_OF_REACH);
        assert_eq!(row(Vec3::new(2.0, 2.0, 0.0)), RING_CIRCLE);
    }

    /// `ClampReach60` (0x0069F330, at 0x007110B1): a reach above [`crate::game::combat::ability::MAX_RANGE`] is taken as it.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_the_reach_is_capped_at_60() {
        let cap = crate::game::combat::ability::MAX_RANGE;
        let row = |x: f32| {
            update_aim(
                true,
                AimShape::Circle,
                Vec3::new(x, 0.0, 0.0),
                Vec3::ZERO,
                Some(cap * 2.0),
            )
            .unwrap()
            .row
        };
        assert_eq!(row(cap + 1.0), RING_OUT_OF_REACH);
        assert_eq!(row(cap), RING_CIRCLE);
    }

    /// 0x0071105B, 0x007110E2 to 0x007110EB: a circle with no ability (a script's request) is never out of reach.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_a_circle_with_no_ability_is_never_out_of_reach() {
        let placed = update_aim(true, AimShape::Circle, Vec3::new(500.0, 0.0, 0.0), Vec3::ZERO, None).unwrap();
        assert_eq!(placed.row, RING_CIRCLE);
    }

    /// 0x00711061, 0x0071112A: a cone is centred at the caster and never out of reach, however far the point.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_a_cone_is_at_the_caster_never_out_of_reach() {
        let me = Vec3::new(1.0, 2.0, 3.0);
        let placed = update_aim(true, AimShape::Cone, Vec3::new(500.0, 0.0, 0.0), me, Some(1.0)).unwrap();
        assert_eq!(placed.centre, me);
        assert_eq!(placed.row, RING_CONE);
    }

    /// 0x00711138 to 0x00711164: the cone's direction is the level unit vector from the point to the caster, the
    /// point's height not counted.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_a_cones_direction_is_level_from_the_point_to_the_caster() {
        let me = Vec3::new(0.0, 0.0, 0.0);
        let at = Vec3::new(3.0, 4.0, 20.0);
        let d = update_aim(true, AimShape::Cone, at, me, None)
            .unwrap()
            .direction
            .unwrap();
        assert!((d.x + 0.6).abs() < 1e-6 && (d.y + 0.8).abs() < 1e-6, "{d:?}");
        assert_eq!(d.z, 0.0);
    }

    /// `Vector3::Normalized` (0x00451A30, at 0x00711159): the point on the caster (within a millimetre on the ground) gives
    /// the direction (1, 0, 0), not none or zero.
    #[test]
    fn game_mode_explore_update_aim_0x00710f80_a_cone_aimed_at_the_caster_points_along_x() {
        let me = Vec3::new(2.0, 3.0, 0.0);
        let on_me = update_aim(true, AimShape::Cone, Vec3::new(2.0, 3.0, 5.0), me, None).unwrap();
        assert_eq!(on_me.direction, Some(Vec3::X));
        let near = update_aim(true, AimShape::Cone, Vec3::new(2.0005, 3.0, 0.0), me, None).unwrap();
        assert_eq!(near.direction, Some(Vec3::X));
    }

    /// A world with a caster creature at (1, 1, 0) and two placeables, which [`TARGET_PLACEABLE`] takes and
    /// [`TARGET_HOSTILE`] does not.
    fn click_world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.module();
        let caster = w.add(ObjectType::Creature, "caster", "caster", area, Vec3::new(1.0, 1.0, 0.0));
        let a = w.add(ObjectType::Placeable, "a", "a", area, Vec3::new(4.0, 0.0, 0.0));
        let b = w.add(ObjectType::Placeable, "b", "b", area, Vec3::new(0.0, 4.0, 0.0));
        (w, caster, a, b)
    }

    /// The click (0x007116C0) with a circle's aim of reach 5 for `caster`.
    fn clicked(
        w: &World,
        target_type: i32,
        caster: u32,
        portrait: Option<u32>,
        cursor: Option<u32>,
        point: Option<Vec3>,
    ) -> Option<CursorPick> {
        perform_ability_on_target_under_cursor_message(
            w,
            target_type,
            AimShape::Circle,
            caster,
            5.0,
            portrait,
            cursor,
            point,
        )
    }

    /// 0x007116D3 to 0x00711740: a portrait's creature that ValidTarget takes is picked, before the cursor object and
    /// the point.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_picks_a_taken_portrait_first() {
        let (w, caster, a, b) = click_world();
        let point = Some(Vec3::new(2.0, 2.0, 0.0));
        assert_eq!(
            clicked(&w, TARGET_PLACEABLE, caster, Some(a), Some(b), point),
            Some(CursorPick::Object(a))
        );
    }

    /// 0x00711703: a portrait's creature that ValidTarget refuses picks nothing; the cursor object and the point, both
    /// good, are not looked at.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_a_refused_portrait_picks_nothing() {
        let (mut w, caster, a, _) = click_world();
        let area = w.module();
        let ground = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        let point = Some(Vec3::new(2.0, 2.0, 0.0));
        assert_eq!(clicked(&w, TARGET_HOSTILE, caster, Some(a), Some(ground), point), None);
    }

    /// 0x0071175D: a script's request (no ability, no caster, no reach) takes the same portrait pick, the host delivering
    /// it with the object's position. A portrait id that finds no object (`GetObjectById` null, 0x007116E8) is passed over
    /// to the cursor object.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_a_scripts_request_picks_the_portrait_alike() {
        let (w, _, a, b) = click_world();
        let script = |portrait| {
            perform_ability_on_target_under_cursor_message(
                &w,
                TARGET_PLACEABLE,
                AimShape::Creature,
                OBJECT_INVALID,
                0.0,
                portrait,
                Some(b),
                Some(Vec3::new(2.0, 2.0, 0.0)),
            )
        };
        assert_eq!(script(Some(a)), Some(CursorPick::Object(a)));
        assert_eq!(script(Some(9999)), Some(CursorPick::Object(b)));
    }

    /// 0x00711772 to 0x007117C8: with no portrait the cursor object AimObjectValid takes is picked, not the point; one it
    /// refuses gives way to the point.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_picks_a_taken_cursor_object_over_the_point() {
        let (w, caster, a, _) = click_world();
        let point = Vec3::new(2.0, 2.0, 0.0);
        assert_eq!(
            clicked(&w, TARGET_PLACEABLE, caster, None, Some(a), Some(point)),
            Some(CursorPick::Object(a))
        );
        assert_eq!(
            clicked(&w, TARGET_HOSTILE, caster, None, Some(a), Some(point)),
            Some(CursorPick::Point(point))
        );
    }

    /// 0x00711800 to 0x00711904: with no portrait and no cursor object taken, the pick's point with no target.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_falls_to_the_picks_point() {
        let (w, caster, _, _) = click_world();
        let point = Vec3::new(2.0, 3.0, 0.5);
        assert_eq!(
            clicked(&w, TARGET_PLACEABLE, caster, None, None, Some(point)),
            Some(CursorPick::Point(point))
        );
    }

    /// 0x0071189D to 0x007118DA: a cone's point beyond its reach on the ground is brought back along the 3D way from the
    /// caster to the reach: caster (1, 1, 0), point (1, 11, 0) and reach 4 give (1, 5, 0); the height is in the way.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_brings_a_cones_far_point_to_its_reach() {
        let (w, caster, _, _) = click_world();
        let cone = |point: Vec3| {
            perform_ability_on_target_under_cursor_message(
                &w,
                TARGET_PLACEABLE,
                AimShape::Cone,
                caster,
                4.0,
                None,
                None,
                Some(point),
            )
        };
        assert_eq!(
            cone(Vec3::new(1.0, 11.0, 0.0)),
            Some(CursorPick::Point(Vec3::new(1.0, 5.0, 0.0)))
        );
        // 3D: (0, 3, 4) from the caster, 2D distance 3 above a reach of 2: two fifths of the way, (0, 1.2, 1.6).
        let Some(CursorPick::Point(p)) = perform_ability_on_target_under_cursor_message(
            &w,
            TARGET_PLACEABLE,
            AimShape::Cone,
            caster,
            2.0,
            None,
            None,
            Some(Vec3::new(1.0, 4.0, 4.0)),
        ) else {
            panic!("a point");
        };
        assert!((p - Vec3::new(1.0, 2.2, 1.6)).length() < 1e-5, "{p:?}");
    }

    /// TEST AH,5 / JP at 0x00711898: a cone's point within its reach, or at it exactly, is kept as picked; a cone with no
    /// caster (0x00711878) too.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_keeps_a_cones_point_within_or_at_reach() {
        let (w, caster, _, _) = click_world();
        let cone = |caster: u32, point: Vec3| {
            perform_ability_on_target_under_cursor_message(
                &w,
                TARGET_PLACEABLE,
                AimShape::Cone,
                caster,
                4.0,
                None,
                None,
                Some(point),
            )
        };
        for point in [Vec3::new(1.0, 3.0, 9.0), Vec3::new(1.0, 5.0, 0.0)] {
            assert_eq!(cone(caster, point), Some(CursorPick::Point(point)));
        }
        let far = Vec3::new(1.0, 50.0, 0.0);
        assert_eq!(cone(OBJECT_INVALID, far), Some(CursorPick::Point(far)));
    }

    /// 0x00711823: only a cone (shape 2) is brought to its reach; a circle's or a creature-shaped aim's far point is kept.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_keeps_a_circles_or_creatures_far_point() {
        let (w, caster, _, _) = click_world();
        let far = Vec3::new(1.0, 50.0, 0.0);
        for shape in [AimShape::Circle, AimShape::Creature] {
            assert_eq!(
                perform_ability_on_target_under_cursor_message(
                    &w,
                    TARGET_PLACEABLE,
                    shape,
                    caster,
                    4.0,
                    None,
                    None,
                    Some(far)
                ),
                Some(CursorPick::Point(far))
            );
        }
    }

    /// 0x00711970 to 0x007119AF: a member ValidTarget takes for the ability's target type is picked, its own id, for the
    /// host's UseAbility.
    #[test]
    fn perform_ability_on_player_message_0x00711940_picks_a_taken_member() {
        let (w, _, a, _) = click_world();
        assert_eq!(
            perform_ability_on_player_message(&w, Some(TARGET_PLACEABLE), a),
            Some(a)
        );
    }

    /// 0x007119BF to 0x007119E4: a script's request is judged by its own mask (GetAimTargetType's +0x54 with no ability) and
    /// picks the member alike, for the host's DeliverTargetEvent with its position.
    #[test]
    fn perform_ability_on_player_message_0x00711940_a_scripts_request_picks_by_its_mask() {
        let (w, _, a, _) = click_world();
        let request = TARGET_PLACEABLE | TARGET_HOSTILE;
        assert_eq!(perform_ability_on_player_message(&w, Some(request), a), Some(a));
        assert_eq!(perform_ability_on_player_message(&w, Some(TARGET_FRIENDLY), a), None);
    }

    /// JZ 0x007119E9 at 0x00711977: a member ValidTarget refuses is not picked.
    #[test]
    fn perform_ability_on_player_message_0x00711940_a_refused_member_is_not_picked() {
        let (w, _, a, _) = click_world();
        assert_eq!(perform_ability_on_player_message(&w, Some(TARGET_HOSTILE), a), None);
    }

    /// 0x0071195B then 0x00711970: an id GetObjectById does not find is refused by ValidTarget, whatever bits are set.
    #[test]
    fn perform_ability_on_player_message_0x00711940_an_id_with_no_object_is_not_picked() {
        let (w, _, _, _) = click_world();
        assert_eq!(perform_ability_on_player_message(&w, Some(-1), 9999), None);
    }

    /// 0x00711981 and 0x007119C6: with no aim up (no ability, no request) nothing is picked, though the object is there.
    #[test]
    fn perform_ability_on_player_message_0x00711940_picks_nothing_with_no_aim_up() {
        let (w, _, a, _) = click_world();
        assert_eq!(perform_ability_on_player_message(&w, None, a), None);
    }

    /// 0x00711AEF to 0x00711B16: the cancel plays sound_gui row 3 (PUSH 0x3), column "Click" (0x00B05DAC).
    #[test]
    fn handle_message_cancel_ability_targeting_message_0x00711ac0_plays_the_click() {
        let mut aim = Some(1);
        let cancelled = handle_message_cancel_ability_targeting_message(&mut aim);
        assert_eq!(
            cancelled.sound,
            (
                crate::game::party::follow::CLICK_SOUND_INDEX,
                crate::game::party::follow::CLICK_SOUND
            )
        );
        assert_eq!(cancelled.sound, (3, "Click"));
    }

    /// 0x00711B2B: EndTargeting leaves an ability's aim ended.
    #[test]
    fn handle_message_cancel_ability_targeting_message_0x00711ac0_ends_an_abilitys_aim() {
        let mut aim = Some(42);
        handle_message_cancel_ability_targeting_message(&mut aim);
        assert_eq!(aim, None);
    }

    /// 0x00711B2B: EndTargeting's reset clears a script's request alike.
    #[test]
    fn handle_message_cancel_ability_targeting_message_0x00711ac0_ends_a_scripts_request() {
        let mut aim = Some(ScriptTarget {
            target_type: TARGET_PLACEABLE,
            event: 7,
            caller: OBJECT_INVALID,
            receiver: OBJECT_INVALID,
            text: String::new(),
            size: 2.0,
        });
        handle_message_cancel_ability_targeting_message(&mut aim);
        assert_eq!(aim, None);
    }

    /// 0x00711455 inside EndTargeting: the cancel gives the GUI system the "standard" cursor.
    #[test]
    fn handle_message_cancel_ability_targeting_message_0x00711ac0_sets_the_standard_cursor() {
        let mut aim = Some(1);
        let cancelled = handle_message_cancel_ability_targeting_message(&mut aim);
        assert_eq!(cancelled.cursor, crate::input::cursor::STANDARD);
    }

    /// No branch in 0x00711AC0 to 0x00711B42: with no aim up the click is still played and the cursor still set.
    #[test]
    fn handle_message_cancel_ability_targeting_message_0x00711ac0_acts_with_no_aim_up() {
        let mut aim: Option<i32> = None;
        let cancelled = handle_message_cancel_ability_targeting_message(&mut aim);
        assert_eq!(
            cancelled,
            CancelledAim {
                sound: (
                    crate::game::party::follow::CLICK_SOUND_INDEX,
                    crate::game::party::follow::CLICK_SOUND
                ),
                cursor: crate::input::cursor::STANDARD,
            }
        );
        assert_eq!(aim, None);
    }

    /// 0x00711B16 before 0x00711B2B: the sound is played before the end, so it is the same whatever aim was up.
    #[test]
    fn handle_message_cancel_ability_targeting_message_0x00711ac0_plays_before_the_end_whatever_the_aim() {
        let with_aim = handle_message_cancel_ability_targeting_message(&mut Some(5));
        let without = handle_message_cancel_ability_targeting_message::<i32>(&mut None);
        assert_eq!(with_aim, without);
    }

    /// 0x00711A06 to 0x00711A2F: the selected target (g_selectedTarget) is found and judged by ValidTarget with the aim's
    /// target type; one it takes is picked, its own id.
    #[test]
    fn perform_ability_on_selected_target_message_0x00711a00_picks_a_taken_selected_target() {
        let (w, _, a, b) = click_world();
        assert_eq!(
            perform_ability_on_player_message(&w, Some(TARGET_PLACEABLE), a),
            Some(a)
        );
        assert_eq!(
            perform_ability_on_player_message(&w, Some(TARGET_PLACEABLE), b),
            Some(b)
        );
    }

    /// 0x00711A38 to 0x00711A6E: an ability's aim picks the selected object for UseAbility, the object itself the target
    /// (no point of its own: the zero vector at 0x00711A42 is the point passed).
    #[test]
    fn perform_ability_on_selected_target_message_0x00711a00_an_abilitys_aim_picks_the_object_itself() {
        let (w, _, a, _) = click_world();
        assert_eq!(
            perform_ability_on_player_message(&w, Some(TARGET_PLACEABLE | TARGET_HOSTILE), a),
            Some(a)
        );
    }

    /// 0x00711A7E to 0x00711AA3: a script's aim, judged by its own mask, picks the selected object; the event delivered
    /// carries the object and its position (+0x120), and EndTargeting then leaves no aim up.
    #[test]
    fn perform_ability_on_selected_target_message_0x00711a00_a_scripts_aim_delivers_the_objects_position() {
        let (w, _, a, _) = click_world();
        let request = ScriptTarget {
            target_type: TARGET_PLACEABLE,
            event: 7,
            caller: OBJECT_INVALID,
            receiver: OBJECT_INVALID,
            text: String::new(),
            size: 0.0,
        };
        let picked = perform_ability_on_player_message(&w, Some(request.target_type), a).unwrap();
        let at = w.place(picked).unwrap().position;
        let event = request.build_target_event(&w, picked, at);
        assert_eq!(event.data.objects(), vec![a]);
        assert_eq!(event.data.vectors()[0], Vec3::new(4.0, 0.0, 0.0));
        let mut aim = Some(request);
        assert_eq!(end_targeting(&mut aim), crate::input::cursor::STANDARD);
        assert_eq!(aim, None);
    }

    /// JZ 0x00711AA8 at 0x00711A36: a selected object ValidTarget refuses for the aim's type is not picked.
    #[test]
    fn perform_ability_on_selected_target_message_0x00711a00_a_refused_selected_target_is_not_picked() {
        let (w, _, a, _) = click_world();
        assert_eq!(perform_ability_on_player_message(&w, Some(TARGET_HOSTILE), a), None);
        assert_eq!(perform_ability_on_player_message(&w, Some(TARGET_FRIENDLY), a), None);
    }

    /// JZ 0x00711AA8 at 0x00711A85: with no aim up (no ability, no script's request) nothing is picked.
    #[test]
    fn perform_ability_on_selected_target_message_0x00711a00_picks_nothing_with_no_aim_up() {
        let (w, _, a, _) = click_world();
        assert_eq!(perform_ability_on_player_message(&w, None, a), None);
    }

    /// 0x00711A1A: no selected target (-1) or a gone object finds nothing, which ValidTarget refuses whatever bits are set.
    #[test]
    fn perform_ability_on_selected_target_message_0x00711a00_no_selected_object_picks_nothing() {
        let (w, _, _, _) = click_world();
        assert_eq!(perform_ability_on_player_message(&w, Some(-1), OBJECT_INVALID), None);
        assert_eq!(perform_ability_on_player_message(&w, Some(-1), 9999), None);
    }

    /// 0x00711802: nothing under the cursor (no portrait, no cursor object taken, no pick record) picks nothing.
    #[test]
    fn perform_ability_on_target_under_cursor_message_0x007116c0_nothing_under_the_cursor_picks_nothing() {
        let (w, caster, a, _) = click_world();
        assert_eq!(clicked(&w, TARGET_PLACEABLE, caster, None, None, None), None);
        assert_eq!(clicked(&w, TARGET_HOSTILE, caster, None, Some(a), None), None);
    }

    /// The ability the order tests use.
    const ORDER_ABILITY: i32 = 200;

    /// abi_base's row of [`ORDER_ABILITY`] for the order: its TargetType, UseType, AutoTarget and AbilityType.
    fn order_row(
        target_type: i32,
        use_type: i32,
        auto_target: i32,
        ability_type: i32,
    ) -> crate::test_support::TableRows {
        crate::test_support::TableRows::default()
            .int(crate::TABLE_ABILITIES, "TargetType", ORDER_ABILITY, target_type)
            .int(crate::TABLE_ABILITIES, "UseType", ORDER_ABILITY, use_type)
            .int(crate::TABLE_ABILITIES, "AutoTarget", ORDER_ABILITY, auto_target)
            .int(crate::TABLE_ABILITIES, "AbilityType", ORDER_ABILITY, ability_type)
    }

    /// abi_base's AbilityType of a talent, and of an item ability (`CanUseAbility` 0x0071CEF9).
    const TALENT: i32 = 1;
    const ITEM_ABILITY: i32 = 4;

    /// An area with a creature caster, a creature beside it and a placeable.
    fn order_world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let friend = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(1.0, 0.0, 0.0));
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, PLACEABLE_AT);
        (w, caster, friend, placeable)
    }

    /// The order by `caster` with the row's three columns.
    fn order(
        w: &mut World,
        row: (i32, i32, i32),
        caster: u32,
        force_self: bool,
        selected: Option<u32>,
    ) -> PerformAbility {
        let data = order_row(row.0, row.1, row.2, TALENT);
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&data);
        handle_message_perform_ability_message(&mut f, ORDER_ABILITY, caster, OBJECT_INVALID, force_self, selected)
    }

    fn used_on(p: &PerformAbility) -> Option<u32> {
        match p {
            PerformAbility::Allowed {
                order: Order::Use(t), ..
            } => Some(*t),
            _ => None,
        }
    }

    fn begun(p: &PerformAbility) -> bool {
        matches!(
            p,
            PerformAbility::Allowed {
                order: Order::Begin,
                ..
            }
        )
    }

    /// A cooldown on [`ORDER_ABILITY`] for `who`, so `CanUseAbility` refuses it.
    fn cool_down(w: &mut World, who: u32) {
        w.clock_mut().now = 1.0;
        w.get_mut(who)
            .unwrap()
            .abilities
            .cooldowns_mut()
            .running(ORDER_ABILITY, "", 5.0, 4.0);
    }

    /// 0x00711B86: TargetType 0 does nothing, CanUseAbility not asked (a cooled-down ability is not refused).
    #[test]
    fn perform_ability_message_0x00711b50_target_type_zero_does_nothing() {
        let (mut w, caster, _, placeable) = order_world();
        cool_down(&mut w, caster);
        assert!(matches!(
            order(&mut w, (0, 0, 1), caster, true, Some(placeable)),
            PerformAbility::NoTargetType
        ));
    }

    /// 0x00711C3F: a creature caster that CanUseAbility refuses does nothing, whatever the target.
    #[test]
    fn perform_ability_message_0x00711b50_a_refused_creature_does_nothing() {
        let (mut w, caster, _, placeable) = order_world();
        assert_eq!(
            used_on(&order(&mut w, (TARGET_SELF, 0, 0), caster, false, None)),
            Some(caster)
        );
        cool_down(&mut w, caster);
        assert!(matches!(
            order(&mut w, (TARGET_SELF, 0, 0), caster, false, None),
            PerformAbility::Refused(_)
        ));
        assert!(matches!(
            order(&mut w, (TARGET_PLACEABLE, 0, 1), caster, false, Some(placeable)),
            PerformAbility::Refused(_)
        ));
    }

    /// 0x00711BC4, 0x00711C1E: a caster that is no creature is not asked CanUseAbility, so its cooldown does not refuse it.
    #[test]
    fn perform_ability_message_0x00711b50_a_caster_not_a_creature_is_not_asked_can_use_ability() {
        let (mut w, _, _, placeable) = order_world();
        cool_down(&mut w, placeable);
        assert_eq!(
            used_on(&order(&mut w, (TARGET_SELF, 0, 0), placeable, false, None)),
            Some(placeable)
        );
    }

    /// 0x00711C4A: TargetType the self bit alone is used on the caster, though a valid target is selected and AutoTarget set.
    #[test]
    fn perform_ability_message_0x00711b50_self_alone_is_used_on_the_caster() {
        let (mut w, caster, friend, placeable) = order_world();
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap())
            .combat
            .set_attack_target(Some(friend));
        assert_eq!(
            used_on(&order(&mut w, (TARGET_SELF, 0, 1), caster, false, Some(placeable))),
            Some(caster)
        );
        // The self bit among others, without ForceSelfTarget, is not the caster's.
        assert_eq!(
            used_on(&order(
                &mut w,
                (TARGET_SELF | TARGET_PLACEABLE, 0, 0),
                caster,
                false,
                Some(placeable)
            )),
            Some(placeable)
        );
    }

    /// 0x00711C90-0x00711C9E: ForceSelfTarget held takes an ability with the self bit among others to the caster; held
    /// without the self bit, the order goes on to the selected target.
    #[test]
    fn perform_ability_message_0x00711b50_force_self_target_needs_the_self_bit() {
        let (mut w, caster, _, placeable) = order_world();
        assert_eq!(
            used_on(&order(
                &mut w,
                (TARGET_SELF | TARGET_PLACEABLE, 0, 0),
                caster,
                true,
                Some(placeable)
            )),
            Some(caster)
        );
        assert_eq!(
            used_on(&order(&mut w, (TARGET_PLACEABLE, 0, 0), caster, true, Some(placeable))),
            Some(placeable)
        );
    }

    /// 0x00711CCC, 0x00711CD3: a mode (UseType 2) the caster has on (IsModeOn 1) is used on the caster; off, or on with
    /// another UseType, the aim begins.
    #[test]
    fn perform_ability_message_0x00711b50_a_mode_on_is_used_on_the_caster() {
        let (mut w, caster, _, _) = order_world();
        w.interface.quickbars.insert(caster, Default::default());
        w.get_mut(caster)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, ORDER_ABILITY);
        w.get_mut(caster)
            .unwrap()
            .set_ability_gui_attribute(true, true, ORDER_ABILITY, 0);
        assert!(begun(&order(
            &mut w,
            (TARGET_HOSTILE, USE_TYPE_MODE, 0),
            caster,
            false,
            None
        )));
        w.get_mut(caster)
            .unwrap()
            .set_ability_gui_attribute(true, true, ORDER_ABILITY, 1);
        assert_eq!(
            used_on(&order(&mut w, (TARGET_HOSTILE, USE_TYPE_MODE, 0), caster, false, None)),
            Some(caster)
        );
        assert!(begun(&order(&mut w, (TARGET_HOSTILE, 0, 0), caster, false, None)));
    }

    /// 0x00711D3A-0x00711D60: a selected target is used on when ValidTarget takes it and begins the aim when not, AutoTarget
    /// not asked though the caster has a valid attack target.
    #[test]
    fn perform_ability_message_0x00711b50_a_selected_target_is_used_or_begins_the_aim() {
        let (mut w, caster, friend, placeable) = order_world();
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap())
            .combat
            .set_attack_target(Some(friend));
        assert_eq!(
            used_on(&order(
                &mut w,
                (TARGET_PLACEABLE | TARGET_FRIENDLY, 0, 1),
                caster,
                false,
                Some(placeable)
            )),
            Some(placeable)
        );
        assert!(begun(&order(
            &mut w,
            (TARGET_FRIENDLY, 0, 1),
            caster,
            false,
            Some(placeable)
        )));
    }

    /// 0x00711D97: no selected target and AutoTarget 0 begins the aim, though the caster has a valid attack target.
    #[test]
    fn perform_ability_message_0x00711b50_no_auto_target_begins_the_aim() {
        let (mut w, caster, friend, _) = order_world();
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap())
            .combat
            .set_attack_target(Some(friend));
        assert!(begun(&order(&mut w, (TARGET_FRIENDLY, 0, 0), caster, false, None)));
    }

    /// 0x00711DB5-0x00711DD7: with AutoTarget and no selection, the caster's attack target is used on when ValidTarget takes
    /// it; one not taken, or none, begins the aim.
    #[test]
    fn perform_ability_message_0x00711b50_auto_target_uses_a_valid_attack_target() {
        let (mut w, caster, friend, _) = order_world();
        assert!(begun(&order(&mut w, (TARGET_FRIENDLY, 0, 1), caster, false, None)));
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap())
            .combat
            .set_attack_target(Some(friend));
        assert_eq!(
            used_on(&order(&mut w, (TARGET_FRIENDLY, 0, 1), caster, false, None)),
            Some(friend)
        );
        assert!(begun(&order(&mut w, (TARGET_HOSTILE, 0, 1), caster, false, None)));
    }

    /// 0x00711DAA: with AutoTarget and no selection, a caster that is no creature has neither the use nor the aim.
    #[test]
    fn perform_ability_message_0x00711b50_auto_target_by_a_caster_not_a_creature_does_nothing() {
        let (mut w, _, _, placeable) = order_world();
        assert!(matches!(
            order(&mut w, (TARGET_FRIENDLY, 0, 1), placeable, false, None),
            PerformAbility::Allowed {
                order: Order::Nothing,
                ..
            }
        ));
    }

    /// 0x00711BF8-0x00711C18: CanUseAbility is asked with the order's item's tag, and with none where the item is no
    /// object: an item ability cooling down under its item's tag is refused from that item and allowed from none.
    #[test]
    fn perform_ability_message_0x00711b50_can_use_ability_is_asked_with_the_items_tag() {
        let (mut w, caster, _, _) = order_world();
        let area = w.place(caster).unwrap().area;
        let item = w.add(ObjectType::Item, "potion", "potion", area, Vec3::ZERO);
        w.get_mut(caster)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, ORDER_ABILITY);
        w.clock_mut().now = 1.0;
        w.get_mut(caster)
            .unwrap()
            .abilities
            .cooldowns_mut()
            .running(ORDER_ABILITY, "potion", 5.0, 4.0);
        let mut from = |item: u32| {
            let data = order_row(TARGET_SELF, 0, 0, ITEM_ABILITY);
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&data);
            handle_message_perform_ability_message(&mut f, ORDER_ABILITY, caster, item, false, None)
        };
        assert!(matches!(from(item), PerformAbility::Refused(_)));
        assert_eq!(used_on(&from(OBJECT_INVALID)), Some(caster));
    }

    /// 0x00711E0D-0x00711E61: the shape set after the order is a circle where AOE_Idx is above 0, whatever AOE_Type; else
    /// AOE_Type's: 1 a circle, 2 a cone, any other a creature's.
    #[test]
    fn perform_ability_message_0x00711b50_the_shape_is_a_circle_with_an_aoe_idx_else_the_aoe_type() {
        assert_eq!(ability_target_shape(3, 0), AimShape::Circle);
        assert_eq!(ability_target_shape(1, AOE_TYPE_CONE), AimShape::Circle);
        assert_eq!(ability_target_shape(0, AOE_TYPE_CIRCLE), AimShape::Circle);
        assert_eq!(ability_target_shape(0, AOE_TYPE_CONE), AimShape::Cone);
        assert_eq!(ability_target_shape(0, 0), AimShape::Creature);
        assert_eq!(ability_target_shape(-1, AOE_TYPE_CONE), AimShape::Cone);
    }

    /// An aim kept as (caster, ability), as `check_targeting`'s key reads it.
    type Kept = (u32, i32);

    /// `CheckTargeting` on `aim` in `w`: the cursor an end set, and the aim left.
    fn check(w: &mut World, aim: Option<Kept>) -> (Option<&'static str>, Option<Kept>) {
        let mut aim = aim;
        let mut f = crate::scripting::delivery::functions(w);
        let ended = check_targeting(&mut f, &mut aim, |a: &Kept| *a);
        (ended, aim)
    }

    /// The aimed ability; with no table it is of type 0 and costs nothing, so only a cooldown refuses it.
    const ABILITY: i32 = 10100;

    /// A cooldown of `ability` under `tag` on `who`, running until 6 s.
    fn cool(w: &mut World, who: u32, ability: i32, tag: &str) {
        w.get_mut(who)
            .unwrap()
            .abilities
            .cooldowns_mut()
            .running(ability, tag, 6.0, 6.0);
    }

    /// 0x00711E8F: with no aim up nothing is done, no end and no cursor.
    #[test]
    fn check_targeting_0x00711e80_no_aim_does_nothing() {
        let (mut w, _, _) = aimed_world();
        assert_eq!(check(&mut w, None), (None, None));
    }

    /// 0x00711E98: an aim with no ability (a script's request) is left alone, though its caster is not controlled.
    #[test]
    fn check_targeting_0x00711e80_an_aim_with_no_ability_is_left_alone() {
        let (mut w, area, _) = aimed_world();
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        assert_eq!(check(&mut w, Some((other, 0))), (None, Some((other, 0))));
        assert_eq!(
            check(&mut w, Some((OBJECT_INVALID, 0))),
            (None, Some((OBJECT_INVALID, 0)))
        );
    }

    /// 0x00711EC3, 0x00711F00: the controlled creature's aim of an ability it can use is kept.
    #[test]
    fn check_targeting_0x00711e80_the_controlled_casters_usable_aim_is_kept() {
        let (mut w, _, me) = aimed_world();
        assert_eq!(check(&mut w, Some((me, ABILITY))), (None, Some((me, ABILITY))));
    }

    /// 0x00711EC3-0x00711EC7: an aim whose caster is not the controlled creature ends, the standard cursor set, though the
    /// caster could use the ability.
    #[test]
    fn check_targeting_0x00711e80_a_caster_not_controlled_ends_the_aim() {
        let (mut w, area, _) = aimed_world();
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        assert_eq!(
            check(&mut w, Some((other, ABILITY))),
            (Some(crate::input::cursor::STANDARD), None)
        );
    }

    /// 0x00711EA7, 0x00711EB3: with no controlled creature (-1) the aim of a real caster ends.
    #[test]
    fn check_targeting_0x00711e80_no_controlled_creature_ends_the_aim() {
        let (mut w, _, me) = aimed_world();
        w.party_state.selection.put(&[]);
        assert_eq!(
            check(&mut w, Some((me, ABILITY))),
            (Some(crate::input::cursor::STANDARD), None)
        );
    }

    /// 0x00711EDF: a caster `GetCreatureById` does not find ends the aim.
    #[test]
    fn check_targeting_0x00711e80_a_caster_that_is_gone_ends_the_aim() {
        let (mut w, _, _) = aimed_world();
        let gone = w.ids().into_iter().max().unwrap() + 1;
        assert_eq!(
            check(&mut w, Some((gone, ABILITY))),
            (Some(crate::input::cursor::STANDARD), None)
        );
    }

    /// 0x00711F00-0x00711F05: the controlled caster's aim ends once `CanUseAbility` refuses it (here its cooldown), and is
    /// kept again once the cooldown is over.
    #[test]
    fn check_targeting_0x00711e80_an_ability_the_caster_cannot_use_ends_the_aim() {
        let (mut w, _, me) = aimed_world();
        cool(&mut w, me, ABILITY, "");
        assert_eq!(
            check(&mut w, Some((me, ABILITY))),
            (Some(crate::input::cursor::STANDARD), None)
        );
        w.get_mut(me).unwrap().abilities.cooldowns_mut().tick(7.0);
        assert_eq!(check(&mut w, Some((me, ABILITY))), (None, Some((me, ABILITY))));
    }

    /// 0x00711EF2: `CanUseAbility` is asked with no tag, so a cooldown of the ability under a tag does not end the aim.
    #[test]
    fn check_targeting_0x00711e80_asks_under_no_tag() {
        let (mut w, _, me) = aimed_world();
        cool(&mut w, me, ABILITY, "an_item");
        assert_eq!(check(&mut w, Some((me, ABILITY))), (None, Some((me, ABILITY))));
        cool(&mut w, me, ABILITY + 1, "");
        assert_eq!(
            check(&mut w, Some((me, ABILITY))),
            (None, Some((me, ABILITY))),
            "another ability's cooldown"
        );
    }

    /// Two creatures selected, the first controlled, and the event queue emptied.
    fn gui_world() -> (World, u32, u32) {
        let (mut w, caster, friend, _) = order_world();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[caster, friend],
            true
        ));
        w.truncate_queue(0);
        w.take_raised_now();
        (w, caster, friend)
    }

    /// The ON_SELECT events given (`RunEventScript` delivers each at once).
    fn on_selects(w: &World) -> Vec<(u32, u32)> {
        w.given_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == crate::game::party::selection::ON_SELECT)
            .map(|(_, q)| (q.event.creator, q.event.target))
            .collect()
    }

    fn gui_order(w: &mut World, in_targeting_mode: bool, selected_char: Option<u32>) -> bool {
        handle_message_perform_ability_message_gui(
            &mut crate::scripting::delivery::functions(w),
            in_targeting_mode,
            selected_char,
        )
    }

    /// 0x00718184: where the base mode does not aim after the order, nothing is selected and no hide is sent.
    #[test]
    fn perform_ability_message_gui_0x00718110_no_aim_selects_nothing_and_hides_nothing() {
        let (mut w, caster, friend) = gui_world();
        assert!(!gui_order(&mut w, false, Some(friend)));
        assert_eq!(crate::game::party::selection::selection(&w), [caster, friend]);
        assert!(!gui_order(&mut w, false, None));
        assert_eq!(crate::game::party::selection::selection(&w), [caster, friend]);
        assert!(on_selects(&w).is_empty());
    }

    /// 0x007181DD: where the base mode aims, a `HideFullScreenGUIMessage` goes to the controller.
    #[test]
    fn perform_ability_message_gui_0x00718110_an_aim_hides_the_screens() {
        let (mut w, _, friend) = gui_world();
        assert!(gui_order(&mut w, true, Some(friend)));
        let (mut w, _, _) = gui_world();
        assert!(gui_order(&mut w, true, None));
    }

    /// 0x0071819E-0x007181AD: the screens' character (`GUI.SelectedChar`) is selected as a click selects it
    /// (`Select(id, 0)`): the sole selection, controlled, sent ON_SELECT with it the creator and the target.
    #[test]
    fn perform_ability_message_gui_0x00718110_selects_the_screens_character() {
        let (mut w, _, friend) = gui_world();
        gui_order(&mut w, true, Some(friend));
        assert_eq!(crate::game::party::selection::selection(&w), [friend]);
        assert_eq!(crate::game::party::selection::controlled(&w), friend);
        assert_eq!(on_selects(&w), [(friend, friend)]);
    }

    /// With no follower picked the attribute is the controlled creature (`OnSelectionChanged`, 0x00637432): Select of it
    /// narrows a selection of several to it alone, with ON_SELECT.
    #[test]
    fn perform_ability_message_gui_0x00718110_none_selects_the_controlled_creature_alone() {
        let (mut w, caster, _) = gui_world();
        gui_order(&mut w, true, None);
        assert_eq!(crate::game::party::selection::selection(&w), [caster]);
        assert_eq!(crate::game::party::selection::controlled(&w), caster);
        assert_eq!(on_selects(&w), [(caster, caster)]);
    }

    /// 0x00639F09 under 0x007181AD: the character already the sole selection is not selected again (no ON_SELECT), and the
    /// screens are still hidden.
    #[test]
    fn perform_ability_message_gui_0x00718110_the_selection_already_made_still_hides() {
        let (mut w, caster, _) = gui_world();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[caster],
            true
        ));
        w.truncate_queue(0);
        w.take_raised_now();
        assert!(gui_order(&mut w, true, Some(caster)));
        assert_eq!(crate::game::party::selection::selection(&w), [caster]);
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00718160 then 0x0071817F: the order goes to the base mode first and its aim is asked after, so an aim the order
    /// itself begins hides the screens; an order used at once begins none and hides nothing.
    #[test]
    fn perform_ability_message_gui_0x00718110_an_aim_the_order_begins_counts() {
        let (mut w, caster, friend) = gui_world();
        let performed = order(&mut w, (TARGET_HOSTILE | TARGET_PLACEABLE, 0, 0), caster, false, None);
        assert!(begun(&performed));
        assert!(gui_order(&mut w, begun(&performed), Some(friend)));
        assert_eq!(crate::game::party::selection::selection(&w), [friend]);
        let (mut w, caster, friend) = gui_world();
        let performed = order(&mut w, (TARGET_SELF, 0, 0), caster, false, None);
        assert_eq!(used_on(&performed), Some(caster));
        assert!(!gui_order(&mut w, begun(&performed), Some(friend)));
        assert_eq!(crate::game::party::selection::selection(&w), [caster, friend]);
    }
}
