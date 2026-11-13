//! Aiming an ability (#340): a quickbar ability that finds no target asks the player for one, the cursor and the ground
//! showing the ability's shape, until a click uses it or a cancel drops it. Read in the GOG exe (Ghidra, read-only):
//!
//! - **The order** (`GameModeExplore::HandleMessage_PerformAbilityMessage` 0x00711B50, which a quickbar slot's click and
//!   its key both send: Quickbar.as `ActivateQuickslot` presses the slot): nothing for an ability whose abi_base
//!   `TargetType` is 0; nothing when `CCCreatureStats::CanUseAbility` (with the slot's item's tag) refuses. Then the
//!   ability is used (`GameModeExplore::UseAbility` 0x00711680, `Orders::UseAbility` 0x007F6690 and the targeting ended)
//!   - on the caster when `TargetType` is 1, or input 0x2F `ForceSelfTarget` is held and the self bit is set, or it is a
//!     mode (`UseType` 2) the caster has switched on (0x0071A1A0);
//!   - else on the selected target (`g_selectedTarget` 0x00C06794, which only the target-cycling messages set,
//!     0x0070D030) when there is one, if [`valid_target`] takes it; there is one and it is not taken: the aim begins;
//!   - else, where `AutoTarget` is set, on the caster's attack target (`GameModeExplore::AttackTarget` 0x0070B980: the
//!     combat data's +4, none for a dead caster; by a creature's id, `AttackTargetById` 0x0070C970, which the mode's update
//!     asks for the cursor's marker, 0x007130C8) if [`valid_target`] takes it;
//!   - else the aim begins (`GameModeExplore::BeginTargeting` 0x0070BA30). The aim (`g_abilityTargeting` 0x00C35F60)
//!     keeps the ability (+0x40), its `AbilityType` (+0x44), the item (+0x48), its `TargetType` (+0x4C) and the caster
//!     (+0x50), and the mode's cursor is chosen again at once (slot 0x70 with 0, 0x0070F600). The shape
//!     (`g_abilityTargetShape` 0x00C35F74) is set after, from the row: a circle where `AOE_Idx` (0x00C35F70) is above 0,
//!     else `AOE_Type` (0 a creature, 1 a circle, 2 a cone).
//! - **Each frame** (the mode's update 0x00712F90): the aim ends (0x00711E80) when the controlled creature is not the
//!   caster, or the caster cannot use the ability any more (`CanUseAbility(ability, 0, 0)`); it ends too when the mode is
//!   left for one not explore or combat (`GameModeExplore` slot 8, 0x00711480). `UpdateAim` (0x00710F80) then places the
//!   area's mark and 0x00710B90 marks what is inside it, below.
//! - **What is under the cursor** is judged two ways, as the cursor, the input context (`GameModeExplore` slot 30,
//!   0x00710120: `TargetingModeOverValidTarget`, `...OverInvalidTarget`, `...OverGUI`) and the mark all judge it: the
//!   pick's record (+0xD0, 0x0070F030) is good when it is ground the cursor may walk to and `TargetType` has the ground
//!   bit 0x20, or an object [`valid_target`] takes; the cursor object (+0xCC, 0x0070F090) when [`valid_target`] takes it.
//! - **The click** (`PerformAbilityOnTargetUnderCursorMessage` 0x007116C0, the select button's release, 0x006E67B9, bound
//!   in the valid-target context alone): a portrait's creature (`GUITargetedPlayer` 0x00C35FF0) is used on if
//!   [`valid_target`] takes it, else nothing; otherwise the cursor object if taken; otherwise, wherever the pick met
//!   something, at its point with no target, the target not judged (the command's own test, `target_valid`, refuses a
//!   point to an ability without the ground bit), a cone's point brought within its range (ranges.gda `PrimaryRange`)
//!   of the caster. Nothing under the cursor at all: the aim stays.
//! - **The cancel** (`CancelAbilityTargetingMessage` 0x00711AC0: the interface's "Click" sound, row 3 of `sound_gui`,
//!   and the aim ended): Escape's press (0x006E683D, key 1) and the act button's release (0x006E68BD), in all three
//!   targeting contexts. The camera's look (`CursorLookMode`, the act button's drag, controls.rs) is a context of its own,
//!   chosen first (0x00710120), so a drag's release does not cancel.
//! - **Paused**: the mode's update runs paused as unpaused, so the aim, its mark and its click all work paused; the
//!   command waits in the queue.
//!
//! The area (`UpdateAim` 0x00710F80; the shape's numbers 0x00C35F78 and 0x00C35F7C): a circle's radius is
//! `vfx_persistent`'s `Radius` at `AOE_Idx` where that is above 0, else `AOE_Param1`; a cone's angle `AOE_Param1` (in
//! degrees, the whole cone) and length `AOE_Param2`; a radius or length of 0 is taken as 10. The mark (`g_aimRing`
//! 0x00C0679C) is a visual effect (`AimRingEffect` 0x0070AB20: 30017 "AOE Selection", 30019 "AOE No Selection" for a
//! circle out of the controlled creature's reach, 30018 "Cone Selection") placed by `VfxManager::Place` at a model
//! scale of the radius or length over 10 (render/vfx/rings.rs `aim_ring`); a circle at the cursor object, else the pick's point, out of
//! reach when it is further (on the ground) than the ability's `PrimaryRange`, never more than 60 (0x0069F330), from
//! the controlled creature; a cone at the controlled creature, its direction the level one from the point to the
//! creature. None for a creature's shape, or when neither the record nor the cursor object is good.
//!
//! What is inside (0x00710B90, the objects' +0x42E, which `UpdateGlow` lights, glow.rs): with a circle or a cone and a
//! good record or cursor object, an object of the area that is not a creature, by its position alone; a creature near
//! the centre (the room's query, within the radius and 5 m) that is interactive (+0x42C) and not the controlled
//! creature, by its position and its size (apr_base `PerSpace`, its slot 39). A circle takes what its disc meets on the
//! ground (0x004EB340); a cone what is within its length and between its two edges, or meets either edge (0x004EB3B0).
//!
//! Input 0x2F `ForceSelfTarget` is `Input::IsDown` (0x00892340) at the order (0x00711B50): bound to Alt alone (tables.rs's
//! registration of 0x10400000, read in the exe's table), so Alt held with a self bit in `TargetType` uses the ability on the
//! caster (`perform_ability`'s `force_self`).
//!
//! Open on #169: `g_selectedTarget` taken as none (Paragon has no target-cycling keys); BeginTargeting's option test (ClientOptions +0x614, which shows
//! "Target Required" instead) taken as off; 0x0071A1A0's answer taken as the creature's switched-on modes
//! (`creature.modal`); +0x4E8 as hostile to the controlled creature and slot 0x1D0 as dead, as glow.rs takes them; the
//! pick's point on an object taken as the object's position; 0x004EB240 taken as a segment meeting a circle; the cone's
//! point brought within range along the 3-D line to the caster (0x00451A30 is `Vector3::Normalized`, read: the line's direction
//! is that of the two points); the room's creature query taken as
//! every creature of the area within the radius and 5 m; the explore context's `Pre_Selection` (0x4B) taken as not held
//! while aiming, so the aim's own `_pressed` shapes show (cursor.rs).

use crate::input::controls::UnderCursor;
use crate::scripting::ScriptWorld;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::OBJECT_INVALID;

/// abi_* (Abilities), ranges.gda, apr_* (Appearances) and vfx_persistent: their worksheets (m2da_base).
const ABILITIES: i32 = 1;
const APPEARANCES: i32 = 2;
const PERSISTENT: i32 = 96;
const RANGES: i32 = 134;

/// TargetType's bits the aim reads (0x0070D550, 0x0070F030).
const TARGET_SELF: i32 = 0x01;
const TARGET_FRIENDLY: i32 = 0x02;
const TARGET_HOSTILE: i32 = 0x04;
const TARGET_PLACEABLE: i32 = 0x08;
/// The bit an area of effect object needs (type 0xC): `GameModeExplore::ValidTarget` 0x0070D550 tests it at 0x0070D63C.
const TARGET_AREA_OF_EFFECT: i32 = 0x10;
const TARGET_GROUND: i32 = 0x20;
const TARGET_BODY: i32 = 0x40;
const TARGET_PARTY_HOSTILE: i32 = 0x80;

/// `UseType` 2: a mode, switched on and off.
const USE_MODE: i32 = 2;

/// The mark's rows (`AimRingEffect` 0x0070AB20).
const RING_CIRCLE: i64 = 30017;
const RING_CONE: i64 = 30018;
const RING_OUT_OF_REACH: i64 = 30019;

/// A reach is never more than this (0x0069F330).
const REACH_LIMIT: f32 = 60.0;

/// The room's query for creatures reaches this past the radius (0x00710B90: the sphere's radius + 5).
const QUERY_MARGIN: f32 = 5.0;

/// `sound_gui`'s row the cancel plays, in its "Click" column (0x00711AC0: the GUI's slot 0x124 with 3, "Click").
const CANCEL_SOUND: i32 = 3;

/// The ability's shape (`g_abilityTargetShape` 0x00C35F74).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Creature,
    Circle,
    Cone,
}

/// An ability waiting for its target (`g_abilityTargeting` 0x00C35F60 while its +0x40 is not 0).
#[derive(Clone, Debug)]
pub struct Aim {
    pub ability: i32,
    /// The item it is used from (+0x48), `OBJECT_INVALID` for none.
    pub item: u32,
    /// Its `TargetType` (+0x4C).
    pub target_type: i32,
    /// Who uses it (+0x50).
    pub caster: u32,
    pub shape: Shape,
    /// A circle's radius or a cone's angle in degrees (0x00C35F78), and a cone's length (0x00C35F7C).
    pub size: f32,
    pub length: f32,
    /// The mark's model scale (`UpdateAim`'s local_58: the radius or length over 10).
    pub scale: f32,
    /// The ability's reach (its `Range`'s `PrimaryRange`).
    pub reach: f32,
    /// Counts the aims begun, so a new one makes its mark anew (0x00C35E74, set by each PerformAbility).
    pub generation: u32,
    /// A script's request for a target (`RequestTarget`, 0x0070BB70) instead of an ability's: `ability` is 0, the pick is
    /// delivered to the script as an event (core `ScriptTarget`) and the aim ended.
    pub script: Option<paragon_core::ScriptTarget>,
}

/// The aim, if one is up.
#[derive(Resource, Default)]
pub struct AbilityTargeting {
    pub aim: Option<Aim>,
    generation: u32,
    /// Whether the explore or combat mode was current last frame, for its leave.
    was_running: bool,
}

impl AbilityTargeting {
    /// `GameModeExplore::IsInTargetingMode` (0x0070B4E0): the targeting attribute, set while an ability or a script's request
    /// waits for its target.
    pub fn is_in_targeting_mode(&self) -> bool {
        self.aim.is_some()
    }

    /// 0x007113F0: the aim ended (its state reset by 0x0070AB60, the mark taken away by `UpdateAim`).
    pub fn end(&mut self) {
        self.aim = None;
    }
}

/// The aim's mark this frame (`UpdateAim`), for vfx.rs to draw: its row, where (the game's axes), the level direction
/// a cone points along, the model's scale, and which aim it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub row: i64,
    pub at: Vec3,
    pub direction: Option<Vec2>,
    pub scale: f32,
    pub generation: u32,
}

/// The mark, and what is inside the aimed area (+0x42E), for glow.rs.
#[derive(Resource, Default)]
pub struct AimArea {
    pub mark: Option<Mark>,
    pub inside: Vec<u32>,
}

/// The aim's systems, before what draws them (render/vfx/rings.rs `aim_ring`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AimSystems;

pub struct AimPlugin;

impl Plugin for AimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AbilityTargeting>()
            .init_resource::<AimArea>()
            .add_systems(PreUpdate, escape.after(bevy::input::InputSystems))
            .add_systems(
                Update,
                (
                    take_script_request,
                    end_checks,
                    perform_on_selected,
                    click.after(crate::ui::hud::pick),
                    update_aim,
                )
                    .chain()
                    .in_set(AimSystems),
            );
    }
}

fn number(install: &daolib_sys::Index, worksheet: i32, row: i32, column: &str) -> Option<f32> {
    install
        .worksheet_cell(worksheet, row, column)
        .ok()
        .and_then(|c| c.number())
        .map(|n| n as f32)
}

/// `GameModeExplore::ValidTarget` (0x0070D550): whether an ability of `target_type` may be aimed at `id`. A creature: the
/// controlled one needs the self bit; a dead one the body bit; one not hostile the friendly bit; a hostile member of the
/// party 0x80; any other hostile the hostile bit. A placeable needs the placeable bit and an area of effect (type 0xC,
/// 0x0070D63C) the 0x10 bit; anything else is taken.
pub fn valid_target(w: &paragon_core::World, id: u32, target_type: i32) -> bool {
    let Some(o) = w.get(id) else { return false };
    let bit = |b: i32| target_type & b != 0;
    match o.kind {
        paragon_core::ObjectType::Creature => {
            let controlled = paragon_core::controlled(w);
            if id == controlled {
                bit(TARGET_SELF)
            } else if w.creature_dead(id) {
                bit(TARGET_BODY)
            } else if !paragon_core::hostile_to(w, controlled, id) {
                bit(TARGET_FRIENDLY)
            } else if paragon_core::members_in_order(w).contains(&id) {
                bit(TARGET_PARTY_HOSTILE)
            } else {
                bit(TARGET_HOSTILE)
            }
        }
        paragon_core::ObjectType::Placeable => bit(TARGET_PLACEABLE),
        paragon_core::ObjectType::AreaOfEffect => bit(TARGET_AREA_OF_EFFECT),
        _ => true,
    }
}

/// The player's order to use an ability (`PerformAbilityMessage`, 0x00711B50): used at once on whatever the row allows,
/// or the aim begun. `item` is the slot's item (`OBJECT_INVALID` for none); `conjuring` the ability the caster's use is
/// conjuring (scripting/abilities.rs `conjuring_of`), for CanUseAbility; `force_self` whether input 0x2F `ForceSelfTarget` is
/// held now (`Input::IsDown`, 0x00711B50); `selected` the target the cycling messages selected (`g_selectedTarget`,
/// target_cycle.rs `SelectedTarget`).
#[allow(clippy::too_many_arguments)]
pub fn perform_ability(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    targeting: &mut AbilityTargeting,
    ability: i32,
    caster: u32,
    item: u32,
    conjuring: Option<i32>,
    force_self: bool,
    selected: Option<u32>,
) {
    let row = |column: &str| number(install, ABILITIES, ability, column).map_or(0, |n| n as i32);
    let target_type = row("TargetType");
    if target_type == 0 {
        return;
    }
    if world.0.get(caster).is_some() {
        // The order's item's tag (`item + 0xB8`), none without one (0x00711B50).
        let tag = world.0.get(item).map(|o| o.tag.clone()).unwrap_or_default();
        let refused = crate::scripting::with_functions(world, install, cache, talks, |f| {
            paragon_core::can_use_ability(f, caster, ability, &tag, conjuring).err()
        });
        if let Some(refusal) = refused {
            let why = refusal
                .reason
                .and_then(|r| talks.and_then(|t| t.string(r as u32)))
                .unwrap_or(refusal.why);
            info!("ability {ability}: {why}");
            return;
        }
    }
    let w = &world.0;
    let mode_on = w.get(caster).is_some_and(|o| o.creature.modal.contains(&ability));
    let on_caster = on_caster(target_type, force_self, row("UseType") == USE_MODE && mode_on);
    let choice = if on_caster {
        Order::Use(caster)
    } else {
        order_off_caster(w, caster, selected, row("AutoTarget") != 0, target_type)
    };
    match choice {
        Order::Use(target) => use_ability(
            world, install, cache, talks, targeting, ability, caster, item, target, None,
        ),
        Order::Begin => begin_targeting(
            &mut world.0.interface,
            install,
            targeting,
            ability,
            caster,
            item,
            target_type,
        ),
        Order::Nothing => {}
    }
}

/// What the order does when it is not for the caster (0x00711D0C to 0x00711DFA): the target the cycling messages selected
/// (`GetObjectById(g_selectedTarget)`, 0x00711D3A; set by `SelectTarget` 0x0070D030 alone) is used on if `ValidTarget` takes it,
/// else the aim begins (0x00711D60), and AutoTarget is not asked; with none, no AutoTarget begins the aim (0x00711D97); a
/// caster that is no creature does nothing (0x00711DAA); else the caster's attack target (`AttackTarget` 0x0070B980: none for
/// a dead caster) is used on if `ValidTarget` takes it, else the aim begins (0x00711DC6, 0x00711DD7).
fn order_off_caster(
    w: &paragon_core::World,
    caster: u32,
    selected: Option<u32>,
    auto_target: bool,
    target_type: i32,
) -> Order {
    let valid = |id: u32| w.get(id).is_some() && valid_target(w, id, target_type);
    if let Some(selected) = selected.filter(|id| w.get(*id).is_some()) {
        if valid(selected) {
            Order::Use(selected)
        } else {
            Order::Begin
        }
    } else if !auto_target {
        Order::Begin
    } else if w.get(caster).is_none() {
        Order::Nothing
    } else {
        let target = (!w.creature_dead(caster))
            .then(|| w.get(caster).and_then(|o| o.creature.attack_target))
            .flatten()
            .filter(|t| valid(*t));
        target.map_or(Order::Begin, Order::Use)
    }
}

/// Whether the aim's circle is out of reach (`UpdateAim` 0x00710F80): only an ability's circle has a reach to be beyond
/// (0x0071105B: with no ability the reach is not computed), and a script's request is never out of reach (0x007110E9).
fn out_of_reach(aim: &Aim, at: Vec3, caster_at: Vec3) -> bool {
    aim.ability != 0
        && aim.script.is_none()
        // CALL 0x0067A000 at 0x007110C6.
        && paragon_core::distance_2d(at.to_array(), caster_at.to_array()) > aim.reach.min(REACH_LIMIT)
}

/// What `PerformAbilityMessage` (0x00711B50) does once the ability is allowed.
enum Order {
    /// `UseAbility` on this object (0x00711680).
    Use(u32),
    /// `BeginTargeting` (0x0070BA30).
    Begin,
    /// Neither (0x00711DAA).
    Nothing,
}

/// Whether the order is for the caster itself (0x00711B50): the ability's `TargetType` is the self bit alone, or
/// `ForceSelfTarget` is held and the self bit is among them, or it is a mode the caster has on.
fn on_caster(target_type: i32, force_self: bool, mode_on: bool) -> bool {
    target_type == TARGET_SELF || (force_self && target_type & TARGET_SELF != 0) || mode_on
}

/// `BeginTargeting` (0x0070BA30) and the shape and area the order then sets (0x00711E0D, `UpdateAim`'s numbers). With the
/// option at `ClientOptions` +0x614 set it shows "Target Required" and begins nothing (0x0070BA69,
/// `Interface::refuses_targeting`).
fn begin_targeting(
    interface: &mut paragon_core::Interface,
    install: &daolib_sys::Index,
    targeting: &mut AbilityTargeting,
    ability: i32,
    caster: u32,
    item: u32,
    target_type: i32,
) {
    if interface.refuses_targeting() {
        return;
    }
    let int = |column: &str| number(install, ABILITIES, ability, column).map_or(0, |n| n as i32);
    let float = |column: &str| number(install, ABILITIES, ability, column).unwrap_or(0.0);
    let idx = int("AOE_Idx");
    let shape = if idx > 0 {
        Shape::Circle
    } else {
        match int("AOE_Type") {
            1 => Shape::Circle,
            2 => Shape::Cone,
            _ => Shape::Creature,
        }
    };
    let (mut size, mut length) = match shape {
        Shape::Circle if idx > 0 => (number(install, PERSISTENT, idx, "Radius").unwrap_or(0.0), 0.0),
        Shape::Circle => (float("AOE_Param1"), 0.0),
        Shape::Cone => (float("AOE_Param1"), float("AOE_Param2")),
        Shape::Creature => (10.0, 10.0),
    };
    let mut scale = match shape {
        Shape::Cone => length / 10.0,
        Shape::Circle => size / 10.0,
        Shape::Creature => 1.0,
    };
    if scale == 0.0 {
        (size, length, scale) = (10.0, 10.0, 1.0);
    }
    let reach = number(install, RANGES, int("Range"), "PrimaryRange").unwrap_or(0.0);
    targeting.generation = targeting.generation.wrapping_add(1);
    targeting.aim = Some(Aim {
        ability,
        item,
        target_type,
        caster,
        shape,
        size,
        length,
        scale,
        reach,
        generation: targeting.generation,
        script: None,
    });
    info!("aiming ability {ability} ({shape:?})");
}

/// `GameModeExplore::BeginScriptTargeting` (0x0070BB70): the aim of a script's `RequestTarget`, judged by the script's own
/// target-type mask (`GetAimTargetType`, +0x54, with no ability). The size is the script's radius and the length 0; a size
/// that is not 0 makes it a circle, else the creature's shape. A radius or length of 0 is taken as 10 as an ability's is
/// (`UpdateAim`). The caster is the controlled creature; no reach: with no ability the reach is not computed and a script's
/// request is never out of reach (0x0071105B, 0x007110E9).
fn begin_script_targeting(targeting: &mut AbilityTargeting, request: paragon_core::ScriptTarget, caster: u32) {
    let (shape, mut size, mut length, mut scale) = if request.size != 0.0 {
        (Shape::Circle, request.size, 0.0, request.size / 10.0)
    } else {
        (Shape::Creature, 0.0, 0.0, 0.0)
    };
    if scale == 0.0 {
        (size, length, scale) = (10.0, 10.0, 1.0);
    }
    targeting.generation = targeting.generation.wrapping_add(1);
    targeting.aim = Some(Aim {
        ability: 0,
        item: OBJECT_INVALID,
        target_type: request.target_type,
        caster,
        shape,
        size,
        length,
        scale,
        reach: 0.0,
        generation: targeting.generation,
        script: Some(request),
    });
    info!("aiming for a script ({shape:?})");
}

/// A script's `RequestTarget` (core `Interface::request_target`) begun as the aim, in the frame it was asked.
fn take_script_request(mut world: ResMut<ScriptWorld>, mut targeting: ResMut<AbilityTargeting>) {
    if let Some(request) = world.0.interface.target_request.take() {
        let caster = paragon_core::controlled(&world.0);
        begin_script_targeting(&mut targeting, request, caster);
    }
}

/// `DeliverTargetEvent` (0x0070D8D0) and `EndTargeting` (0x007113F0): the script's event for a pick of `target` (none for the
/// ground) at `point`, run at once on its receiver, and the aim ended.
#[allow(clippy::too_many_arguments)]
fn deliver_target_event(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    targeting: &mut AbilityTargeting,
    request: &paragon_core::ScriptTarget,
    target: u32,
    point: Vec3,
) {
    let event = request.build_target_event(&world.0, target, point.to_array());
    let receiver = request.receiver;
    if let Err(e) =
        crate::scripting::event_now_with(world, install, cache, talks, receiver, event, request.own_script())
    {
        info!("target event {}: {e}", request.event);
    }
    targeting.end();
}

/// A pick of `target` at `point` for the aim: its ability used (`UseAbility` 0x00711680), or its script's event delivered.
#[allow(clippy::too_many_arguments)]
fn pick_for_aim(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    targeting: &mut AbilityTargeting,
    aim: &Aim,
    target: u32,
    point: Option<Vec3>,
) {
    match &aim.script {
        Some(request) => {
            // An object's pick carries the object's position (+0x120); the ground's has none of an object.
            let at = point.or_else(|| world.0.get(target).map(|o| Vec3::from(o.position)));
            deliver_target_event(
                world,
                install,
                cache,
                talks,
                targeting,
                request,
                target,
                at.unwrap_or_default(),
            );
        }
        None => use_ability(
            world,
            install,
            cache,
            talks,
            targeting,
            aim.ability,
            aim.caster,
            aim.item,
            target,
            point,
        ),
    }
}

/// `PerformAbilityOnPlayerMessage` (0x00711940, a party member by id: a portrait's) and `PerformAbilityOnSelectedTargetMessage`
/// (0x00711A00, `g_selectedTarget`): the aim picks the object where `ValidTarget` takes it for the aim's target type
/// (`GetAimTargetType`), as the click on it does (0x007116C0): the ability used on it (its point the zero vector), or the
/// script's event delivered with the object's position. Nothing where no aim is up, or the object is not there or not taken.
#[allow(clippy::too_many_arguments)]
pub fn perform_on_object(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    targeting: &mut AbilityTargeting,
    object: u32,
) {
    let Some(aim) = targeting.aim.clone() else { return };
    if world.0.get(object).is_none() || !valid_target(&world.0, object, aim.target_type) {
        return;
    }
    pick_for_aim(world, install, cache, talks, targeting, &aim, object, None);
}

/// `PerformAbilityOnSelectedTargetMessage` from its key (0x00711A00).
fn perform_on_selected(
    mut keys: MessageReader<crate::input::KeyMessage>,
    selected: Res<crate::input::target_cycle::SelectedTarget>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    mut targeting: ResMut<AbilityTargeting>,
) {
    let asked = keys.read().any(|m| {
        matches!(
            m,
            crate::input::KeyMessage::Other("PerformAbilityOnSelectedTargetMessage")
        )
    });
    if let (true, Some(id)) = (asked, selected.0) {
        perform_on_object(&mut world, &install.0, &mut cache, talks.as_deref(), &mut targeting, id);
    }
}

/// `GameModeExplore::UseAbility` (0x00711680): the order given (`Orders::UseAbility` 0x007F6690: hud.rs
/// `order_ability`, or an item's use), on `target` or at `point`, and the aim ended.
#[allow(clippy::too_many_arguments)]
fn use_ability(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    targeting: &mut AbilityTargeting,
    ability: i32,
    caster: u32,
    item: u32,
    target: u32,
    point: Option<Vec3>,
) {
    if item != OBJECT_INVALID && world.0.get(item).is_some() {
        let on = (target != OBJECT_INVALID).then_some(target);
        if let Err(e) = crate::scripting::spending::use_item(
            world,
            install,
            cache,
            talks,
            caster,
            item,
            on,
            Some(ability),
            point.map(|p| p.to_array()),
        ) {
            info!("item {item}: {e}");
        }
    } else {
        crate::ui::hud::order_ability(
            world,
            install,
            cache,
            talks,
            ability,
            caster,
            target,
            point.map(|p| p.to_array()),
        );
    }
    targeting.end();
}

/// 0x00711E80, and the mode's leave (0x00711480): the aim ends when the explore or combat mode is left for another mode
/// (`GameModeExplore::Leave` ends it for any but explore and combat, the GUI mode among them), and, while the mode runs
/// (its update), when its caster is not the controlled creature or cannot use the ability any more. An aim begun in the GUI
/// mode (`GameModeGUI::PerformAbility` 0x00718110, gui.rs) lives on while that mode does: the explore mode's update, which
/// holds the checks, does not run then, and its leave has been made.
fn end_checks(
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut targeting: ResMut<AbilityTargeting>,
) {
    let mode = world.0.interface.game_mode;
    let running = mode.is_explore_or_combat();
    let left = std::mem::replace(&mut targeting.was_running, running) && !running;
    let Some(aim) = targeting.aim.as_ref() else { return };
    let (caster, ability) = (aim.caster, aim.ability);
    // `CheckTargeting` (0x00711E80) does nothing for an aim with no ability (a script's: `g_abilityTargeting_ability` 0), and
    // else ends it when the controlled creature is not its caster or the caster's `CanUseAbility(ability, 0, 0)` is false.
    let ends = left
        || !(running || mode == paragon_core::GameMode::Gui)
        || (running
            && ability != 0
            && (paragon_core::controlled(&world.0) != caster
                || world.0.get(caster).is_none()
                || crate::scripting::with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    paragon_core::usable(f, caster, ability).is_err()
                })));
    if ends {
        debug!("aim of {} ended", aim.ability);
        targeting.end();
    }
}

/// `CancelAbilityTargetingMessage` (0x00711AC0): the "Click" and the aim ended.
pub fn cancel(targeting: &mut AbilityTargeting, sounds: &crate::audio::gamesound::InterfaceSounds) {
    if targeting.is_in_targeting_mode() {
        sounds.push(CANCEL_SOUND, "Click");
        targeting.end();
    }
}

/// `CancelAbilityTargetingMessage` cancels: Escape's press (0x006E683D) or the right button's release, whatever is
/// held. The targeting groups bar `ToggleFullScreenGUIMessage MainMenu` (Escape's too, the `ToggleMainMenu` action's),
/// so while aiming Escape cancels and opens no menu (input.rs's gate).
fn escape(
    mut keys: MessageReader<crate::input::KeyMessage>,
    sounds: Res<crate::audio::gamesound::InterfaceSounds>,
    mut targeting: ResMut<AbilityTargeting>,
) {
    let asked = keys
        .read()
        .any(|m| *m == crate::input::KeyMessage::CancelAbilityTargeting);
    if asked && targeting.is_in_targeting_mode() {
        cancel(&mut targeting, &sounds);
    }
}

/// Where the pick met something this frame (the record +0xD0's point, game axes): the ground met, or an object's position
/// (INFERRED: the record's point on an object).
#[derive(bevy::ecs::system::SystemParam)]
pub struct PickPoint<'w> {
    under: Res<'w, UnderCursor>,
}

impl PickPoint<'_> {
    fn point(&self, w: &paragon_core::World) -> Option<Vec3> {
        match *self.under {
            UnderCursor::Ground { at, .. } => Some(at),
            UnderCursor::Object(id) => w.get(id).map(|o| Vec3::from(o.position)),
            UnderCursor::Nothing => None,
        }
    }

    /// The pick's record good for the aim (0x0070F030): walkable ground with the ground bit, or an object taken. A
    /// portrait's creature stands for the cursor object, not the record.
    pub(crate) fn record_valid(&self, w: &paragon_core::World, aim: &Aim, portrait: Option<u32>) -> bool {
        match *self.under {
            UnderCursor::Ground { walkable: true, .. } => aim.target_type & TARGET_GROUND != 0,
            UnderCursor::Object(id) if portrait != Some(id) => valid_target(w, id, aim.target_type),
            _ => false,
        }
    }

    /// The cursor object (+0xCC), a portrait's creature among them.
    fn object(&self) -> Option<u32> {
        match *self.under {
            UnderCursor::Object(id) => Some(id),
            _ => None,
        }
    }
}

/// The select button's release while aiming (`PerformAbilityOnTargetUnderCursorMessage` 0x007116C0).
#[allow(clippy::too_many_arguments)]
fn click(
    mouse: Res<ButtonInput<MouseButton>>,
    buttons: Res<crate::input::controls::MouseButtons>,
    over: Res<crate::ui::hud::PointerOverGui>,
    pick: PickPoint,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    mut targeting: ResMut<AbilityTargeting>,
) {
    if !mouse.just_released(buttons.select) {
        return;
    }
    let Some(aim) = targeting.aim.clone() else { return };
    let w = &world.0;
    let portrait = over.targeted_player.filter(|id| w.get(*id).is_some());
    // Over the interface with no creature of a portrait: `TargetingModeOverGUI`, which binds no click.
    if over.over && portrait.is_none() {
        return;
    }
    let talks = talks.as_deref();
    let use_on =
        |world: &mut ScriptWorld,
         cache: &mut crate::scripting::ScriptCache,
         targeting: &mut AbilityTargeting,
         target: u32,
         point: Option<Vec3>| { pick_for_aim(world, &install.0, cache, talks, targeting, &aim, target, point) };
    if let Some(id) = portrait {
        if valid_target(w, id, aim.target_type) {
            use_on(&mut world, &mut cache, &mut targeting, id, None);
        }
        return;
    }
    if let Some(id) = pick.object().filter(|id| valid_target(w, *id, aim.target_type)) {
        use_on(&mut world, &mut cache, &mut targeting, id, None);
        return;
    }
    let Some(mut point) = pick.point(w) else { return };
    if aim.shape == Shape::Cone
        && let Some(from) = w.get(aim.caster).map(|o| Vec3::from(o.position))
        // CALL 0x0067A000 at 0x00711886.
        && paragon_core::distance_2d(point.to_array(), from.to_array()) > aim.reach
    {
        point = from + (point - from).normalize_or_zero() * aim.reach;
    }
    use_on(&mut world, &mut cache, &mut targeting, OBJECT_INVALID, Some(point));
}

/// `UpdateAim` (0x00710F80) and 0x00710B90: the mark, and what is inside the area.
fn update_aim(
    world: Res<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    over: Res<crate::ui::hud::PointerOverGui>,
    pick: PickPoint,
    targeting: Res<AbilityTargeting>,
    mut area: ResMut<AimArea>,
    mut spaces: Local<HashMap<i32, f32>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
) {
    let w = &world.0;
    let (mark, inside) = targeting
        .aim
        .as_ref()
        .and_then(|aim| {
            let portrait = over.targeted_player.filter(|id| w.get(*id).is_some());
            let good = pick.object().is_some_and(|id| valid_target(w, id, aim.target_type))
                || pick.record_valid(w, aim, portrait);
            if aim.shape == Shape::Creature || !good {
                return None;
            }
            let controlled = paragon_core::controlled(w);
            let me = w.get(controlled)?;
            let me_at = Vec3::from(me.position);
            let at = pick
                .object()
                .and_then(|id| w.get(id))
                .map(|o| Vec3::from(o.position))
                .or_else(|| pick.point(w))
                .unwrap_or_default();
            let mark = match aim.shape {
                Shape::Circle => {
                    let far = out_of_reach(aim, at, me_at);
                    Mark {
                        row: if far { RING_OUT_OF_REACH } else { RING_CIRCLE },
                        at,
                        direction: None,
                        scale: aim.scale,
                        generation: aim.generation,
                    }
                }
                _ => Mark {
                    row: RING_CONE,
                    at: me_at,
                    direction: Some((me_at - at).truncate().normalize_or_zero()),
                    scale: aim.scale,
                    generation: aim.generation,
                },
            };
            let size_of = |o: &paragon_core::Object, spaces: &mut HashMap<i32, f32>| {
                *spaces
                    .entry(o.appearance)
                    .or_insert_with(|| number(&install.0, APPEARANCES, o.appearance, "PerSpace").unwrap_or(0.0))
            };
            let area_of = me.area;
            let mut inside = Vec::new();
            let reach_of_query = match aim.shape {
                Shape::Cone => aim.length,
                _ => aim.size,
            } + QUERY_MARGIN;
            // Pass 2 (0x00710E09): the creatures come only from the room query about the aim's centre, which is not made where
            // there is no room at the centre (0x00710DD7: `RoomAt` none returns); `creatures_near` is the area's tree
            // (`SpatialQuerySphere` 0x00686F70: the 3-D distance inclusive, the leaves alive and active), the rooms its `view`.
            // It is made with that room's mask (its +0x278, 0x00710E14).
            let query = match ground.as_ref() {
                Some(g) => g.room_at(mark.at.to_array()).map(|room| g.seen_from(room)),
                None => Some(paragon_core::RoomMask::ALL),
            };
            let queried = query.map_or_else(Vec::new, |query| {
                paragon_core::creatures_near(w, area_of, query, mark.at.to_array(), reach_of_query)
            });
            // Pass 1 (0x00710C83) tests every object of the area that is no creature, active or not; of those only a placeable
            // ever glows (glow.rs).
            let candidates = w.ids().into_iter().filter(|id| {
                queried.contains(id)
                    || w.get(*id)
                        .is_some_and(|o| o.area == area_of && o.kind == paragon_core::ObjectType::Placeable)
            });
            for id in candidates {
                let Some(o) = w.get(id) else { continue };
                let creature = o.kind == paragon_core::ObjectType::Creature;
                let place = Vec3::from(o.position).truncate();
                if creature {
                    // Then +0x42C and not the controlled creature.
                    let interactive = o.state.get("interactive").copied().unwrap_or(1) != 0;
                    if !interactive || id == controlled {
                        continue;
                    }
                }
                // Slot 0x9C (0x00710D06, 0x00710D36, 0x00710EDD, 0x00710F0D) reaches only the creature's personal space
                // (0x006A21A0) and `Stub::ReturnZeroFloat` (0x0083A430): every other kind's radius is 0.
                let radius = if creature { size_of(o, &mut spaces) } else { 0.0 };
                let hit = match (aim.shape, mark.direction) {
                    (Shape::Cone, Some(back)) => {
                        in_cone(place, radius, mark.at.truncate(), -back, aim.size, aim.length)
                    }
                    _ => discs_meet(place, radius, mark.at.truncate(), aim.size),
                };
                if hit {
                    inside.push(id);
                }
            }
            Some((mark, inside))
        })
        .unzip();
    let inside = inside.unwrap_or_default();
    if area.mark != mark {
        area.mark = mark;
    }
    if area.inside != inside {
        area.inside = inside;
    }
}

/// 0x004EB340 (`paragon_core::angle::within_radius_2d`): two discs on the ground meet.
fn discs_meet(a: Vec2, ra: f32, b: Vec2, rb: f32) -> bool {
    paragon_core::angle::within_radius_2d(a.to_array(), ra, b.to_array(), rb)
}

/// 0x004EB3B0: a disc (`p`, `r`) and a cone from `apex` along `direction`, `angle` degrees wide and `length` long: the
/// disc within the cone's length and strictly between its edges, or meeting either edge.
fn in_cone(p: Vec2, r: f32, apex: Vec2, direction: Vec2, angle: f32, length: f32) -> bool {
    if !(0.0..=180.0).contains(&angle) || !discs_meet(p, r, apex, length) {
        return false;
    }
    let half = (angle * 0.5).to_radians();
    let left = apex + Vec2::from_angle(half).rotate(direction) * length;
    let right = apex + Vec2::from_angle(-half).rotate(direction) * length;
    let to = p - apex;
    let between = (left - apex).perp_dot(to) < 0.0 && (right - apex).perp_dot(to) > 0.0;
    between || segment_meets(apex, left, p, r) || segment_meets(apex, right, p, r)
}

/// 0x004EB240 (INFERRED): the segment `a`-`b` comes within `r` of `p`.
fn segment_meets(a: Vec2, b: Vec2, p: Vec2, r: f32) -> bool {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 {
        ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + ab * t).distance_squared(p) <= r * r
}

/// The cursor's name while aiming (0x0070F600, 0x0070F7F0-0x007100E6), the pointer not over the interface: the shape's
/// own where the record is good (a cone's the creature's when there is a cursor object), `target_creatureLock` where only
/// the cursor object is, else the shape's `_invalid`; `_pressed` put on while the select button is held (input 0x4A
/// `Pre_PerformAbility`, button 0xC at 0x006E6773).
pub fn cursor_name(
    w: &paragon_core::World,
    aim: &Aim,
    under: &UnderCursor,
    portrait: Option<u32>,
    pressed: bool,
) -> String {
    let record = match *under {
        UnderCursor::Ground { walkable: true, .. } => aim.target_type & TARGET_GROUND != 0,
        UnderCursor::Object(id) if portrait != Some(id) => valid_target(w, id, aim.target_type),
        _ => false,
    };
    let object = match *under {
        UnderCursor::Object(id) => Some(id),
        _ => None,
    };
    let base = if record {
        match aim.shape {
            Shape::Creature => "target_creature",
            Shape::Circle => "target_circle",
            Shape::Cone if object.is_some() => "target_creature",
            Shape::Cone => "target_cone",
        }
    } else if object.is_some_and(|id| valid_target(w, id, aim.target_type)) {
        "target_creatureLock"
    } else {
        match aim.shape {
            Shape::Creature => "target_creature_invalid",
            Shape::Circle => "target_circle_invalid",
            Shape::Cone => "target_cone_invalid",
        }
    };
    if pressed {
        format!("{base}_pressed")
    } else {
        base.to_owned()
    }
}

#[cfg(test)]
mod tests {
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

    use super::*;

    /// `GameModeExplore::ValidTarget` 0x0070D550, at 0x0070D63C: an area of effect object (type 0xC) is taken only by a target
    /// type with the 0x10 bit.
    #[test]
    fn valid_target_takes_an_area_of_effect_object_only_by_the_0x10_bit() {
        let mut w = paragon_core::World::default();
        let aoe = w.add(paragon_core::ObjectType::AreaOfEffect, "a", "a", w.module(), [0.0; 3]);
        assert!(valid_target(&w, aoe, TARGET_AREA_OF_EFFECT));
        assert!(!valid_target(&w, aoe, TARGET_AREA_OF_EFFECT - 1));
    }

    /// A disc meets a circle across the ground (0x004EB340): the sum of the radii.
    #[test]
    fn discs_meet_by_the_sum_of_their_radii() {
        assert!(discs_meet(Vec2::ZERO, 0.5, Vec2::new(3.0, 0.0), 2.5));
        assert!(!discs_meet(Vec2::ZERO, 0.4, Vec2::new(3.0, 0.0), 2.5));
    }

    /// A cone 35 degrees wide and 10 long along +x: ahead inside, beside and behind not, a large disc at its edge met.
    #[test]
    fn a_cone_takes_what_is_between_its_edges_or_meets_them() {
        let (apex, along) = (Vec2::ZERO, Vec2::X);
        assert!(in_cone(Vec2::new(5.0, 0.5), 0.0, apex, along, 35.0, 10.0));
        assert!(!in_cone(Vec2::new(5.0, 3.0), 0.0, apex, along, 35.0, 10.0));
        assert!(!in_cone(Vec2::new(-5.0, 0.0), 0.0, apex, along, 35.0, 10.0));
        assert!(!in_cone(Vec2::new(11.0, 0.0), 0.0, apex, along, 35.0, 10.0));
        assert!(in_cone(Vec2::new(5.0, 3.0), 1.5, apex, along, 35.0, 10.0));
    }

    /// Fixture: where the test's placeable stands.
    const PLACEABLE_AT: [f32; 3] = [2.0, 0.0, 0.0];
    /// Fixture: an ability row.
    const ABILITY: i32 = 7;
    /// Fixture: how far the cursor is from the caster, in metres.
    const DISTANCE: f32 = 5.0;
    /// Fixture: an ability's reach short of `DISTANCE`.
    const SHORT_REACH: f32 = DISTANCE - 1.0;
    /// Fixture: a reach that `REACH_LIMIT` clamps.
    const LONG_REACH: f32 = REACH_LIMIT * 2.0;
    /// Fixture: an aim's size.
    const SIZE: f32 = 10.0;

    /// 0x00711B50 at 0x00711D3A: a selected target is used on when valid and begins the aim when not, without asking AutoTarget;
    /// at 0x00711DAA a caster that is no creature does nothing when AutoTarget is set, and begins the aim when it is not.
    #[test]
    fn perform_ability_message_0x00711b50_selected_target_and_missing_caster() {
        let mut w = paragon_core::World::default();
        let module = w.module();
        let caster = w.add(paragon_core::ObjectType::Creature, "c", "c", module, [0.0; 3]);
        let friend = w.add(paragon_core::ObjectType::Creature, "f", "f", module, [1.0, 0.0, 0.0]);
        let placeable = w.add(paragon_core::ObjectType::Placeable, "p", "p", module, PLACEABLE_AT);
        // The selection is taken: the placeable is valid for the placeable bit, and AutoTarget is not asked.
        assert!(matches!(
            order_off_caster(&w, caster, Some(placeable), true, TARGET_PLACEABLE),
            Order::Use(t) if t == placeable
        ));
        // The selection is not taken: the aim begins, though AutoTarget is set and the caster has a valid attack target.
        w.get_mut(caster).unwrap().creature.attack_target = Some(friend);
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

    /// `UpdateAim` 0x00710F80 at 0x0071105B and 0x007110E9: an aim with no ability, or a script's request, is never out of reach;
    /// an ability's circle is beyond its reach, clamped to `REACH_LIMIT`.
    #[test]
    fn update_aim_0x00710f80_reach_is_only_an_abilitys() {
        let mut aim = Aim {
            ability: 0,
            item: OBJECT_INVALID,
            target_type: 0,
            caster: 0,
            shape: Shape::Circle,
            size: SIZE,
            length: 0.0,
            scale: 1.0,
            reach: 0.0,
            generation: 0,
            script: None,
        };
        let (me, far) = (Vec3::ZERO, Vec3::new(DISTANCE, 0.0, 0.0));
        assert!(!out_of_reach(&aim, far, me));
        aim.ability = ABILITY;
        aim.reach = SHORT_REACH;
        assert!(out_of_reach(&aim, far, me));
        aim.reach = DISTANCE;
        assert!(!out_of_reach(&aim, far, me));
        aim.reach = LONG_REACH;
        assert!(out_of_reach(&aim, Vec3::new(REACH_LIMIT + 1.0, 0.0, 0.0), me));
        aim.script = Some(paragon_core::ScriptTarget {
            target_type: 0,
            event: 0,
            caller: OBJECT_INVALID,
            receiver: OBJECT_INVALID,
            text: String::new(),
            size: SIZE,
        });
        assert!(!out_of_reach(&aim, Vec3::new(REACH_LIMIT + 1.0, 0.0, 0.0), me));
    }

    /// `UpdateAim` 0x00710F80 measures the mark from the caster by `Distance2D` (CALL 0x0067A000 at 0x007110C6) and is
    /// out of reach only strictly above it (0x007110D6): a mark exactly at the reach on the ground is in reach however far
    /// above the caster, and one farther on the ground is out.
    #[test]
    fn update_aim_0x00710f80_measures_the_reach_on_the_ground() {
        let aim = Aim {
            ability: ABILITY,
            item: OBJECT_INVALID,
            target_type: 0,
            caster: 0,
            shape: Shape::Circle,
            size: SIZE,
            length: 0.0,
            scale: 1.0,
            reach: DISTANCE,
            generation: 0,
            script: None,
        };
        let me = Vec3::new(1.0, 2.0, 0.0);
        assert!(!out_of_reach(&aim, me + Vec3::new(3.0, 4.0, 100.0), me));
        assert!(out_of_reach(&aim, me + Vec3::new(3.0, 4.5, 0.0), me));
    }
}
