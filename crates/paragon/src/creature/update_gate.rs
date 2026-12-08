//! The gate on a creature's per-frame update, `CCCreature::ThrottleUpdate` (0x006A5200), for the systems that are slot
//! 0x160's work (`CCCreature::RefreshIsInParty` 0x006BD4D0): the movement controller (`walk`, `UpdateMovement`), the
//! body tilt. The rule is core's ([`paragon_core::game::creature_throttle`], DAOLib dev/TURN_BASED.md, "Its other
//! reader, 0x006A5200"): a creature that is flagged (+0xCFC) or in the party updates every frame, any other once its
//! model's level of detail's gap (0.1, 0.2 or 0.5 s) has gathered, given all of the time.
//!
//! What the byte +0xCFC is: `UpdateByte0xCFC` (0x006A42E0) sets it for a creature with a model object when that
//! object's flag 0x20 is set, the appearance is the Wisp's, or the selection ring's effect object (+0xA08) has the
//! flag. Flag 0x20 is the culler's "visible this frame" bit (DAOLib f0b732a, TURN_BASED.md under +0xCFC):
//! `Renderer::ResolveVisibilityAndDraw` 0x00467050 clears it on every scene object
//! (`EclipseUmbraScene::ClearObjectsVisibleFlag` 0x00467000, at 0x00467079) and Umbra's visible-instance command
//! (`EclipseUmbraCommander::command` 0x0045C8E0, case 0x30, at 0x0045CE0F and 0x0045CE79) sets it on each object it
//! draws. So a creature whose model or ring was drawn updates every frame, and one off screen or occluded by its
//! model's level of detail's gap. Here Umbra's visible set is the renderer's own, the frustum and the room graph:
//! `flag_0x20` is [`ViewVisibility`] of any of the figure's meshes, `ring_flag` the same of the ring effect's nodes. A
//! RENDERER DIFFERENCE (not an inference): Umbra's occlusion is finer than the room graph, so a creature behind a wall
//! in a visible room is drawn-culled there and updates here. The flag read is the last frame's: `EclipseGame::Update`
//! (its call at 0x00412FAD) runs `CClientExoApp::FrameUpdate` (0x005D7560) (`GameModeController::Update`, so
//! `ClientAIMaster::Update` and `UpdateByte0xCFC`) before `FrameStep` and the graphics driver's present (`g_graphics`
//! slots +0x50, +0x54), where the scene is resolved and drawn; `ViewVisibility` is last frame's here too.
//!
//! The other setters of the flag, none per frame: `EclipseUmbraScene::AddObject` 0x00467FF0 (an object added outside
//! Umbra's culling: Paragon has none), `Object::UpdateAnimationNow` 0x00549600, `AnimBase::SetModelFlag20` 0x00A5D4A0
//! (from `AnimBaseWield` 0x00A66980), `GUI::CopyEquipmentToPaperCreature` 0x007B8BC7 (the paperdoll's own model, not a
//! world creature) and `EC::Cutscene::Actor::ResetModel` 0x007CE456 (a cut's actor, cutscene.rs, not taken here): no
//! counterpart wired.
//!
//! The systems that are not gated here: the look-at (it writes the bones after the clips pose them each frame, so a
//! skipped frame would show the unlooked pose; its own `UpdateLookAt` is behind the throttle in the exe, PLAY CHECK on
//! far creatures), the animation clips and the root motion (the animation manager runs after slot 0x160 and is not
//! behind the throttle), and the movement sounds, corpse decay, melee-ring centres and quickbar (not Bevy systems of
//! the creature). A creature with no [`UpdateGate`] (the free-camera character, an actor of no script world) always
//! updates.
//!
//! Before the throttle, the list: `ClientAIMaster::Update` (0x0064A2D0) calls slot 0x160 only for the objects on its id
//! list, which `SetVisible(true)` puts an object on (`AddObject` 0x00649BE0) and the end of a fade-out takes it off
//! (`CCObject::UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30): a creature out of the scene (past the band
//! pass's show distance, or deactivated) gets no movement controller, tilt, cooldowns or look-at at all, and its
//! throttle does not gather, until it is shown again, which wakes the throttle. The gate's answers are handed to the
//! script world each frame (`SliceState::set_client_pass`) for the slot-0x160 parts it keeps: the cooldowns and the
//! shown corpse's decay.

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use crate::scripting::Draws;
use crate::scripting::install_data::{InstallData, as_data};
use crate::world::level::{Install, creature_spawn::DrawnAs};
use bevy::ecs::change_detection::Tick;
use bevy::ecs::system::{Deferred, SystemBuffer, SystemChangeTick, SystemMeta, SystemParam};
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use paragon_core::ai::ai_slice::{SliceState, get_microseconds, secs_of_ms};
use paragon_core::game::creature_throttle::{ThrottleStore, UpdateThrottle, byte_0xcfc_set};
use paragon_core::game::party::PartyData;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::timer::{WorldClock, world_timer};

pub struct UpdateGatePlugin;

impl Plugin for UpdateGatePlugin {
    fn build(&self, app: &mut App) {
        // The client pass's (`ClientAIMaster::Update` 0x0064A2D0, after the frame's switch at 0x00641F9A), which reads
        // the rooms' darkness before the area's update of them (the mode's update, `CCModule::Update` into
        // `CCArea::Update` 0x0068AF30, whose `RoomsSeen` world/rooms.rs runs after the frame).
        app.init_resource::<ClientAiMaster>()
            .add_systems(Startup, start_world_timer)
            .add_systems(crate::scripting::world_pass::ClientPass, gate.in_set(UpdateGateSet));
    }
}

/// The systems that read the gate run after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct UpdateGateSet;

/// `ClientAIMaster`'s own update timer (`ClientAIMaster` +0x58, an `ObjectTimer`): the client app's, so it outlives a
/// load, which makes a new world. Each `ClientAIMaster::Update` (0x0064A2D0) runs `ObjectTimer::Update` first (CALL
/// 0x0064A2D9) and gives every listed object's slot 0x160 its milliseconds as seconds (0x0064A2E4-0x0064A303). Across a
/// load from the main menu the timer was last stamped at the menu's clock, so its next update gives the gap to the
/// save's time: on vanilla's Ladder Slot_8, 4,480,647 ms, which decays every pending corpse at once (#428). In a load
/// from a session that ran past the save's time it gives 0.
#[derive(Resource, Default)]
pub struct ClientAiMaster {
    timer: paragon_core::world::state::timer::ObjectTimer,
    /// The creatures whose update runs past the throttle this frame, in the pass's order: each one's drawing, its
    /// object and the seconds it runs with. The parts of slot 0x160 that are systems of their own after the gate (the
    /// movement sounds, audio/creature_sound.rs) walk it in that order.
    pub(crate) turns: Vec<(Entity, u32, f32)>,
}

/// The client app's world timer made at its start (`EC::WorldTimer::WorldTimer` 0x00A35F30): the new-game date less the
/// machine's `Clock::Microseconds` then, so the main menu's world time, and the gap a load from it gives, are
/// vanilla's. Exclusive: the date is set over the rules' world (core's `world_timer`).
fn start_world_timer(world: &mut World) {
    if crate::scripting::rules::has_rules(world) {
        world_timer(RulesWorld::from_ecs_mut(world), microseconds()); // CALL 0x00A35FA3
    }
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

/// A creature's `+0xD00` and this frame's answer.
#[derive(Component, Clone, Copy, Default, PartialEq)]
pub struct UpdateGate {
    throttle: UpdateThrottle,
    /// The time this frame's update runs with, or `None` when the frame is throttled or the creature is off the list.
    dt: Option<f32>,
    /// Whether the creature was on `ClientAIMaster`'s list last frame: coming back on it wakes the throttle.
    listed: bool,
}

impl UpdateGate {
    /// The time the per-frame update gets this frame: `None` when throttled, `frame` for an entity with no gate.
    pub fn dt(gate: Option<&Self>, frame: f32) -> Option<f32> {
        gate.map_or(Some(frame), |g| g.dt)
    }

    /// `SetVisible(true)`: the next update runs at once.
    pub fn wake(&mut self) {
        self.throttle.wake();
    }

    /// The rules' last store into the accumulator taken in: `CCCreature::SetVisible`'s (0x006AA890, the wake-up value
    /// for a show, 0.0 for a hide) or `CCCreature::SetShownInRoom`'s (0x006A0EA0, the wake-up value).
    pub fn take_store(&mut self, store: ThrottleStore) {
        self.throttle.take_store(store);
    }
}

/// Read the drawing and throttle stores in parallel. The ordered client updates that follow can refresh
/// effects through core's game functions, so they run together at this system's command flush.
pub(crate) fn gate(
    mut pending: Deferred<PendingGate>,
    frame: Option<GateFrame>,
    stores: Stores,
    clock: Option<Res<WorldClock>>,
    ticks: SystemChangeTick,
    mut previous: Local<Option<Tick>>,
) {
    let (Some(mut f), Some(clock)) = (frame, clock) else {
        return;
    };
    // Stores remain pending while required resources are absent, just as the old query state did.
    let last_run = previous.replace(ticks.this_run()).unwrap_or(ticks.last_run());
    // `ClientAIMaster::Update`'s timer, its milliseconds as seconds (FMUL by 0.001 at 0x0064A2F1).
    pending.dt = Some(secs_of_ms(f.client.timer.update(clock.world_timer()) as f32));
    pending.creatures.clear();
    pending.creatures.extend(
        f.creatures
            .iter()
            .filter_map(|(entity, draws, gate, figure, drawn, ring)| {
                let object = f.ids.get(draws.0).ok()?.0;
                let lods = figure.and_then(|fig| f.figures.get(fig.entity()).ok());
                let drawn_view = |e: Entity| f.views.get(e).is_ok_and(|v| v.get());
                let flag_0x20 = lods.is_some_and(|l| l.mesh_entities().any(drawn_view));
                let apr_base = drawn.map_or(0, |d| d.0);
                let ring_flag = lods.is_some()
                    && !byte_0xcfc_set(true, flag_0x20, apr_base, false)
                    && ring.is_some_and(|r| {
                        let effect = r.effect();
                        drawn_view(effect) || f.children.iter_descendants(effect).any(drawn_view)
                    });
                Some(Seen {
                    entity,
                    object,
                    gated: gate,
                    store: stores.get(draws.0).ok().and_then(|(_, store)| {
                        store
                            .last_changed()
                            .is_newer_than(last_run, ticks.this_run())
                            .then_some(*store)
                    }),
                    flagged: byte_0xcfc_set(lods.is_some(), flag_0x20, apr_base, ring_flag),
                    lod: lods.map_or(-1, ModelLods::level),
                })
            }),
    );
}

/// Drawing and throttle reads, with scratch space reused when the client pass flushes.
#[derive(Default)]
pub(crate) struct PendingGate {
    dt: Option<f32>,
    creatures: Vec<Seen>,
    party: Vec<u32>,
    flags: Vec<u32>,
    pass: Vec<(u32, Option<f32>)>,
}

impl SystemBuffer for PendingGate {
    fn apply(&mut self, _: &SystemMeta, world: &mut World) {
        if let Some(dt) = self.dt.take() {
            self.apply_gate(world, dt);
        }
    }

    fn queue(&mut self, _: &SystemMeta, mut world: DeferredWorld) {
        if self.dt.is_some() {
            let mut pending = std::mem::take(self);
            world.commands().queue(move |world: &mut World| {
                if let Some(dt) = pending.dt.take() {
                    pending.apply_gate(world, dt);
                }
            });
        }
    }
}

impl PendingGate {
    /// Keep each creature's gate and core update interleaved in drawing order.
    fn apply_gate(&mut self, world: &mut World, dt: f32) {
        let install = Install::of(world);
        let data = InstallData::of(install.as_deref());
        let data = as_data(data.as_ref());
        let held = world.resource::<WorldClock>().world_held();
        self.party.clear();
        self.party
            .extend_from_slice(world.resource::<PartyData>().membership.active());
        let mut turns = std::mem::take(&mut world.resource_mut::<ClientAiMaster>().turns);
        turns.clear();
        for seen in self.creatures.drain(..) {
            let object = seen.object;
            let Some(entity) = world.resource::<Objects>().entity(object) else {
                continue;
            };
            if !world
                .get::<Object>(entity)
                .is_some_and(|o| o.kind == ObjectType::Creature)
            {
                continue;
            }
            if seen.flagged {
                self.flags.push(object);
            }
            if !seen.gated {
                if let Ok(mut creature) = world.get_entity_mut(seen.entity) {
                    creature.insert(UpdateGate::default());
                }
                continue;
            }
            let listed = world.get::<ModelState>(entity).is_some_and(|m| m.scene.listed());
            let Some(&gate) = world.get::<UpdateGate>(seen.entity) else {
                continue;
            };
            let mut next = gate;
            if let Some(store) = seen.store {
                next.take_store(store); // SetVisible's store at 0x006AA8BC, SetShownInRoom's at 0x006A0EC0
            }
            let was_listed = next.listed;
            next.dt = next.throttle.frame_dt(
                dt,
                held,
                listed,
                was_listed,
                seen.flagged,
                self.party.contains(&object),
                seen.lod,
            );
            next.listed = listed;
            let runs = next.dt;
            if next != gate
                && let Some(mut gate) = world.get_mut::<UpdateGate>(seen.entity)
            {
                *gate = next;
            }
            self.pass.push((object, runs));
            // The update that runs (slot 0x160 past the throttle): core's rest of it, from the room the host finds it in.
            if let (Some(dt), false) = (runs, held) {
                turns.push((seen.entity, object, dt));
                let room = crate::movement::ground::Ground::walk_of(world)
                    .and_then(|g| g.room_of(RulesWorld::from_ecs(world), object));
                let darkness = world
                    .get_resource::<crate::world::rooms::RoomVisibility>()
                    .map_or(Some(0.0), |r| r.darkness_of_room(room));
                if paragon_core::game::creature_update::client_update(
                    RulesWorld::from_ecs_mut(world),
                    data,
                    object,
                    darkness,
                ) && let Some(mut gate) = world.get_mut::<UpdateGate>(seen.entity)
                {
                    gate.wake();
                }
            }
        }
        if let Some(mut client) = world.get_resource_mut::<ClientAiMaster>() {
            client.turns = turns;
        }
        let mut slice = world.resource_mut::<SliceState>();
        slice.set_flagged(self.flags.drain(..));
        slice.set_client_pass(self.pass.drain(..));
    }
}

/// The stores the rules made into the creatures' accumulators ([`ThrottleStore`]), each with the id of the object whose
/// entity holds it: the gate's own reading, whose changes are those since its last pass.
pub(crate) type Stores<'w, 's> = Query<'w, 's, (&'static ObjectId, Ref<'static, ThrottleStore>)>;

/// What the gate reads of the app: its own timer, and each creature's gate, drawing and the id of the object it draws.
#[derive(SystemParam)]
pub(crate) struct GateFrame<'w, 's> {
    client: ResMut<'w, ClientAiMaster>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            Has<UpdateGate>,
            Option<&'static HasFigure>,
            Option<&'static DrawnAs>,
            Option<&'static crate::render::vfx::rings::Ring>,
        ),
    >,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    figures: Query<'w, 's, &'static ModelLods>,
    views: Query<'w, 's, &'static ViewVisibility>,
    children: Query<'w, 's, &'static Children>,
}

/// A creature as the gate read its drawing: whether it has a gate yet, its byte +0xCFC (`byte_0xcfc_set`), the level of
/// detail drawn.
struct Seen {
    entity: Entity,
    object: u32,
    gated: bool,
    store: Option<ThrottleStore>,
    flagged: bool,
    lod: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::rules;
    use paragon_core::world::creature::room_visibility::set_shown_in_room;

    /// When a rule stores a creature's throttle's wake-up value in a frame (a cut turning its room flag on:
    /// `CCCreature::SetShownInRoom` 0x006A0EA0 at 0x006A0EC0), the gate shall run that creature's update in that
    /// frame's pass, and throttle it again in the next: the store is taken in once, in the frame it was made.
    #[test]
    fn a_store_made_in_a_frame_wakes_the_throttle_in_that_frames_pass() {
        /// The frame whose rules turn the creature's room flag on, after the list's own wake (the second) has run out.
        const STORE_FRAME: u32 = 4;
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ClientAiMaster>();
        let id = {
            let w = RulesWorld::from_ecs_mut(app.world_mut());
            let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
            let c = w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
            // Its flag is the cut's alone: the client update does not make it from the room.
            w.model_state_mut(c).unwrap().shown_automatic = false;
            c
        };
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
        let turn_on = move |world: &mut World, mut frame: Local<u32>| {
            *frame += 1;
            if *frame == STORE_FRAME {
                set_shown_in_room(RulesWorld::from_ecs_mut(world), id, true);
            }
        };
        app.add_systems(Update, (turn_on, gate).chain());
        let mut ran = Vec::new();
        for _ in 0..=STORE_FRAME {
            app.update();
            ran.push(app.world().get::<UpdateGate>(drawing).is_some_and(|g| g.dt.is_some()));
        }
        // The first frame gives the drawing its gate; the second runs it as it comes on the list; the third is
        // throttled.
        assert_eq!(ran, [false, true, false, true, false]);
    }

    /// A resource-less frame must not consume stores that the next successful pass needs.
    #[test]
    fn a_throttle_store_remains_pending_while_the_client_resource_is_missing() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ClientAiMaster>().add_systems(Update, gate);
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        let id = w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
        w.model_state_mut(id).unwrap().shown_automatic = false;
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().get::<UpdateGate>(drawing).unwrap().dt.is_none());
        let client = app.world_mut().remove_resource::<ClientAiMaster>().unwrap();
        set_shown_in_room(RulesWorld::from_ecs_mut(app.world_mut()), id, true);
        app.update();
        app.insert_resource(client);
        app.update();
        assert!(app.world().get::<UpdateGate>(drawing).unwrap().dt.is_some());
        app.update();
        assert!(app.world().get::<UpdateGate>(drawing).unwrap().dt.is_none());
    }
}
