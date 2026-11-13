//! The gate on a creature's per-frame update, `CCCreature::ThrottleUpdate` (0x006A5200), for the systems that are slot 0x160's
//! work (`CCCreature::RefreshIsInParty` 0x006BD4D0): the movement controller (`walk`, `UpdateMovement`), the body tilt. The rule is core's ([`paragon_core::creature_throttle`], DAOLib dev/TURN_BASED.md, "Its other reader, 0x006A5200"):
//! a creature that is flagged (+0xCFC) or in the party updates every frame, any other once its model's level of detail's gap
//! (0.1, 0.2 or 0.5 s) has gathered, given all of the time.
//!
//! What the byte +0xCFC is: `UpdateByte0xCFC` (0x006A42E0) sets it for a creature with a model object when that object's flag 0x20 is
//! set, the appearance is the Wisp's, or the selection ring's effect object (+0xA08) has the flag. Flag 0x20 is the culler's "visible
//! this frame" bit (DAOLib f0b732a, TURN_BASED.md under +0xCFC): `Renderer::ResolveVisibilityAndDraw` 0x00467050 clears it on every
//! scene object (`EclipseUmbraScene::ClearObjectsVisibleFlag` 0x00467000, at 0x00467079) and Umbra's visible-instance command
//! (`EclipseUmbraCommander::command` 0x0045C8E0, case 0x30, at 0x0045CE0F and 0x0045CE79) sets it on each object it draws. So a creature
//! whose model or ring was drawn updates every frame, and one off screen or occluded by its model's level of detail's gap.
//! Here Umbra's visible set is the renderer's own, the frustum and the room graph: `flag_0x20` is [`ViewVisibility`] of any of the figure's
//! meshes, `ring_flag` the same of the ring effect's nodes. A RENDERER DIFFERENCE (not an inference): Umbra's occlusion is finer than the
//! room graph, so a creature behind a wall in a visible room is drawn-culled there and updates here. The flag read is the last
//! frame's: `EclipseGame::Update` (its call at 0x00412FAD) runs `CClientExoApp::FrameUpdate` (0x005D7560)
//! (`GameModeController::Update`, so `ClientAIMaster::Update` and `UpdateByte0xCFC`) before `FrameStep` and the graphics
//! driver's present (`g_graphics` slots +0x50, +0x54), where the scene is resolved and drawn; `ViewVisibility` is last frame's here too.
//!
//! The other setters of the flag, none per frame: `EclipseUmbraScene::AddObject` 0x00467FF0 (an object added outside Umbra's culling:
//! Paragon has none), `Object::UpdateAnimationNow` 0x00549600, `AnimBase::SetModelFlag20` 0x00A5D4A0 (from `AnimBaseWield` 0x00A66980),
//! `GUI::CopyEquipmentToPaperCreature` 0x007B8BC7 (the paperdoll's own model, not a world creature) and
//! `EC::Cutscene::Actor::ResetModel` 0x007CE456 (a cut's actor, cutscene.rs, not taken here): no counterpart wired.
//!
//! The systems that are not gated here: the look-at (it writes the bones after the clips pose them each frame, so a skipped frame
//! would show the unlooked pose; its own `UpdateLookAt` is behind the throttle in the exe, PLAY CHECK on far creatures), the animation clips and the root motion (the animation manager runs after slot 0x160 and is
//! not behind the throttle), and the movement sounds, corpse decay, melee-ring centres and quickbar (not Bevy systems of the creature).
//! A creature with no [`UpdateGate`] (the free-camera character, an actor of no script world) always updates.
//!
//! Before the throttle, the list: `ClientAIMaster::Update` (0x0064A2D0) calls slot 0x160 only for the objects on its id list,
//! which `SetVisible(true)` puts an object on (`AddObject` 0x00649BE0) and the end of a fade-out takes it off
//! (`CCObject::UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30): a creature out of the scene (past the band pass's show
//! distance, or deactivated) gets no movement controller, tilt, cooldowns or look-at at all, and its throttle does not gather,
//! until it is shown again, which wakes the throttle. The gate's answers are handed to the script world each frame
//! (`SliceState::set_client_pass`) for the slot-0x160 parts it keeps: the cooldowns and the shown corpse's decay.

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::DrawnAs;
use bevy::prelude::*;
use paragon_core::creature_throttle::{UpdateThrottle, byte_0xcfc_set};
use paragon_core::{ObjectType, members_in_order};
use std::collections::HashSet;

pub struct UpdateGatePlugin;

impl Plugin for UpdateGatePlugin {
    fn build(&self, app: &mut App) {
        // The client pass reads the rooms' darkness before the area's update of them (`ClientAIMaster::Update` precedes
        // `World_Update`, whose area update runs `RoomsSeen`, 0x0068AF30).
        app.init_resource::<ClientAiMaster>()
            .add_systems(Startup, start_world_timer)
            .add_systems(
                Update,
                gate.in_set(UpdateGateSet).before(crate::world::rooms::update_rooms),
            );
    }
}

/// The systems that read the gate run after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct UpdateGateSet;

/// `ClientAIMaster`'s own update timer (`ClientAIMaster` +0x58, an `ObjectTimer`): the client app's, so it outlives a load,
/// which makes a new world. Each `ClientAIMaster::Update` (0x0064A2D0) runs `ObjectTimer::Update` first (CALL 0x0064A2D9) and
/// gives every listed object's slot 0x160 its milliseconds as seconds (0x0064A2E4-0x0064A303). Across a load from the main menu
/// the timer was last stamped at the menu's clock, so its next update gives the gap to the save's time: on vanilla's Ladder
/// Slot_8, 4,480,647 ms, which decays every pending corpse at once (#428). In a load from a session that ran past the save's
/// time it gives 0.
#[derive(Resource, Default)]
pub struct ClientAiMaster {
    timer: paragon_core::ObjectTimer,
}

/// The client app's world timer made at its start (`EC::WorldTimer::WorldTimer` 0x00A35F30): the new-game date less the
/// machine's `Clock::Microseconds` then, so the main menu's world time, and the gap a load from it gives, are vanilla's.
fn start_world_timer(mut world: ResMut<ScriptWorld>) {
    paragon_core::world_timer(&mut world.0, microseconds()); // CALL 0x00A35FA3 (SetDateTime in the constructor)
}

/// `Clock::Microseconds` as `EngineServices::GetMicroseconds` (0x004BFF40) reads it: `QueryPerformanceCounter`
/// times 1,000,000 over `QueryPerformanceFrequency`, 0 where either call fails. The counter runs from Windows' start.
fn microseconds() -> i64 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn QueryPerformanceCounter(count: *mut i64) -> i32;
            fn QueryPerformanceFrequency(frequency: *mut i64) -> i32;
        }
        let (mut count, mut frequency) = (0i64, 0i64);
        // SAFETY: each call writes one i64 through a pointer to a local that outlives it.
        let ok = unsafe { QueryPerformanceCounter(&mut count) != 0 && QueryPerformanceFrequency(&mut frequency) != 0 };
        get_microseconds(ok.then_some((count, frequency)))
    }
    #[cfg(not(windows))]
    {
        get_microseconds(None)
    }
}

/// `EngineServices::GetMicroseconds` (0x004BFF40) from what the counter calls gave: the count times 1,000,000 over the
/// frequency, 0 where either call failed (`None`) or the frequency is 0.
pub(crate) fn get_microseconds(read: Option<(i64, i64)>) -> i64 {
    match read {
        Some((count, frequency)) if frequency != 0 => {
            (i128::from(count) * US_PER_SECOND / i128::from(frequency)) as i64
        }
        _ => 0,
    }
}

/// The microseconds in a second the counter is scaled by (0x004BFF40).
pub(crate) const US_PER_SECOND: i128 = 1_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    /// `EngineServices::GetMicroseconds` (0x004BFF40), as `Clock::Microseconds` (0x004BFFF0) returns it: 0 where the counter
    /// or its frequency cannot be read; the count scaled to microseconds where they can.
    #[test]
    fn clock_microseconds_0x004bfff0_is_0_when_the_counter_cannot_be_read() {
        assert_eq!(get_microseconds(None), 0);
        assert_eq!(get_microseconds(Some((5, 0))), 0);
        assert_eq!(get_microseconds(Some((30, 10))), 3 * US_PER_SECOND as i64);
    }
}

/// A creature's `+0xD00` and this frame's answer.
#[derive(Component, Default)]
pub struct UpdateGate {
    throttle: UpdateThrottle,
    /// The time this frame's update runs with, or `None` when the frame is throttled or the creature is off the list.
    dt: Option<f32>,
    /// Whether the creature was on `ClientAIMaster`'s list last frame: coming back on it wakes the throttle.
    listed: bool,
}

impl UpdateGate {
    /// The time the per-frame update gets this frame: `None` when throttled, `frame` for an entity with no gate.
    pub fn dt(gate: Option<&UpdateGate>, frame: f32) -> Option<f32> {
        gate.map_or(Some(frame), |g| g.dt)
    }

    /// `SetVisible(true)`: the next update runs at once.
    pub fn wake(&mut self) {
        self.throttle.wake();
    }

    /// `CCCreature::SetVisible`'s store (0x006AA890): the wake-up value for a show, 0.0 for a hide.
    pub fn set_visible(&mut self, shown: bool) {
        self.throttle.set_visible(shown);
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn gate(
    mut commands: Commands,
    mut client: ResMut<ClientAiMaster>,
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        Option<&mut UpdateGate>,
        Option<&HasFigure>,
        Option<&DrawnAs>,
        Option<&crate::render::vfx::rings::Ring>,
    )>,
    figures: Query<&ModelLods>,
    views: Query<&ViewVisibility>,
    children: Query<&Children>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    rooms: Option<Res<crate::world::rooms::RoomVisibility>>,
    install: Option<Res<crate::world::level::Install>>,
) {
    let data = install
        .as_ref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let held = world.0.world_held();
    // `ClientAIMaster::Update`'s timer, its milliseconds as seconds (FMUL by 0.001 at 0x0064A2F1).
    let dt = paragon_core::secs_of_ms(client.timer.update(world.0.world_timer()) as f32); // CALL 0x0064A2D9, CALL 0x006FA201, FMUL 0x0064A2F1
    // A cut's suspension or release turned these on (`CCCreature::SetShownInRoom` 0x006A0EA0 stores the wake-up value).
    let turned_on = std::mem::take(&mut world.0.shown_on);
    // `CCCreature::SetVisible` (0x006AA890) stores the throttle's accumulator on every change of the visible byte.
    let visible_changed = std::mem::take(&mut world.0.visible_changed);
    let party: HashSet<u32> = members_in_order(&world.0).into_iter().collect();
    let mut flags = Vec::new();
    let mut pass = Vec::new();
    for (entity, object, gate, figure, drawn, ring) in &mut creatures {
        if !world.0.get(object.0).is_some_and(|o| o.kind == ObjectType::Creature) {
            continue;
        }
        let lods = figure.and_then(|f| figures.get(f.entity()).ok());
        let drawn_view = |e: Entity| views.get(e).is_ok_and(|v| v.get());
        let flag_0x20 = lods.is_some_and(|l| l.mesh_entities().any(drawn_view));
        let ring_flag = ring.is_some_and(|r| {
            let effect = r.effect();
            drawn_view(effect) || children.iter_descendants(effect).any(drawn_view)
        });
        let is_flagged = byte_0xcfc_set(lods.is_some(), flag_0x20, drawn.map_or(0, |d| d.0), ring_flag);
        if is_flagged {
            flags.push(object.0);
        }
        let Some(mut gate) = gate else {
            commands.entity(entity).insert(UpdateGate::default());
            continue;
        };
        if turned_on.contains(&object.0) {
            gate.wake();
        }
        for &(_, shown) in visible_changed.iter().filter(|(id, _)| *id == object.0) {
            gate.set_visible(shown); // the store, 0x006AA8BC
        }
        let listed = paragon_core::client_listed(&world.0, object.0);
        // `SetVisible(true)` stores the throttle's wake-up value (0x006A5200): the first update back runs at once.
        if listed && !gate.listed {
            gate.wake();
        }
        gate.listed = listed;
        // A held world updates nothing (its systems return), and the clock stands: nothing accumulates. Off the list there
        // is no slot 0x160, so no throttle either.
        gate.dt = if held {
            Some(dt)
        } else if !listed {
            None
        } else {
            let lod = lods.map_or(-1, ModelLods::level);
            gate.throttle.gate(dt, is_flagged, party.contains(&object.0), lod)
        };
        pass.push((object.0, gate.dt));
        // The update that runs (slot 0x160 past the throttle) makes the shown-in-room flag again from the creature's room
        // (0x006BD591-0x006BD5D0); turned on, it stores the throttle's wake-up value (`CCCreature::SetShownInRoom` 0x006A0EA0).
        if gate.dt.is_some() && !held {
            let room = ground.as_deref().and_then(|g| g.room_of(&world.0, object.0));
            let darkness = rooms.as_deref().map_or(Some(0.0), |r| r.darkness_of_room(room));
            if paragon_core::refresh_shown_in_room(&mut world.0, object.0, darkness) {
                gate.wake();
            }
            // Its melee rings' centres made again from where it stands (`UpdateMeleeRingCentre` over every ring, 0x006BD5D2).
            paragon_core::update_melee_ring_centre(&mut world.0, object.0); // CALL 0x006BD5F4
            // The pool member's state (`RefreshPoolMemberState`, CALL 0x006BD6DC), then the hand items' stealth refresh, later in the
            // same update (the CALL at 0x006BD6E3).
            let data = data.as_ref().map(|d| d as &dyn paragon_core::Data);
            paragon_core::refresh_pool_member_state(&mut world.0, data, object.0); // CALL 0x006BD6DC
            paragon_core::refresh_hand_item_stealth(&mut world.0, object.0); // CALL 0x006BD6E3
        }
    }
    world.0.slice.set_flagged(flags);
    world.0.slice.set_client_pass(pass);
}
