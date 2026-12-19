//! The gate on a creature's per-frame update, `CCCreature::ThrottleUpdate` (0x006A5200), for the systems that are slot
//! 0x160's work (`CCCreature::RefreshIsInParty` 0x006BD4D0): the movement controller (`walk`, `UpdateMovement`), the
//! body tilt, and the look-at update (`update_look_at`, `UpdateLookAt`). The rule is core's
//! ([`paragon_core::game::creature_throttle`], DAOLib dev/TURN_BASED.md, "Its other reader, 0x006A5200"): a creature
//! that is flagged (+0xCFC) or in the party updates every frame, any other once its model's level of detail's gap
//! (0.1, 0.2 or 0.5 s) has gathered, given all of the time.
//!
//! What the byte +0xCFC is: `UpdateByte0xCFC` (0x006A42E0) sets it for a creature with a model object when that
//! object's flag 0x20 is set, the appearance is the Wisp's, or the selection ring's effect object (+0xA08) has the
//! flag. Flag 0x20 is the culler's "visible this frame" bit (DAOLib f0b732a, TURN_BASED.md under +0xCFC):
//! `Renderer::ResolveVisibilityAndDraw` 0x00467050 clears it on every scene object
//! (`EclipseUmbraScene::ClearObjectsVisibleFlag` 0x00467000, at 0x00467079) and Umbra's visible-instance command
//! (`EclipseUmbraCommander::command` 0x0045C8E0, case 0x30, at 0x0045CE0F and 0x0045CE79) sets it on each object it
//! draws. So a creature whose model or ring was drawn updates every frame, and one off screen or occluded by its
//! model's level of detail's gap. Here `flag_0x20` and `ring_flag` combine Bevy's CPU [`ViewVisibility`] (the frustum
//! and room graph) with the active game camera's frame-tagged GPU Hi-Z occlusion result
//! ([`crate::render::occlusion::CreatureOcclusion`]), falling back cleanly to [`ViewVisibility`] when GPU Hi-Z results
//! are disabled, unready, or stale. The flag read is the last frame's: `EclipseGame::Update`
//! (its call at 0x00412FAD) runs `CClientExoApp::FrameUpdate` (0x005D7560) (`GameModeController::Update`, so
//! `ClientAIMaster::Update` and `UpdateByte0xCFC`) before `FrameStep` and the graphics driver's present (`g_graphics`
//! slots +0x50, +0x54), where the scene is resolved and drawn; the GPU Hi-Z snapshot and `ViewVisibility` are likewise
//! from the preceding rendered frame.
//!
//! The other setters of the flag, none per frame: `EclipseUmbraScene::AddObject` 0x00467FF0 (an object added outside
//! Umbra's culling: Paragon has none), `Object::UpdateAnimationNow` 0x00549600, `AnimBase::SetModelFlag20` 0x00A5D4A0
//! (from `AnimBaseWield` 0x00A66980), `GUI::CopyEquipmentToPaperCreature` 0x007B8BC7 (the paperdoll's own model, not a
//! world creature) and `EC::Cutscene::Actor::ResetModel` 0x007CE456 (a cut's actor, cutscene.rs, not taken here): no
//! counterpart wired.
//!
//! The systems that are not gated here: the post-animation look-at bone overlay (`look_at` in `PostUpdate`, which
//! writes the held look-at pose onto the bones after clips pose them each frame, while `update_look_at` itself IS gated
//! by [`UpdateGate`] in `ClientPass` with its full gathered time), the animation clips and the root motion (the
//! animation manager runs after slot 0x160 and is not behind the throttle), and the movement sounds, corpse decay,
//! melee-ring centres and quickbar (not Bevy systems of the creature). A creature with no [`UpdateGate`] (the
//! free-camera character, an actor of no script world) always updates.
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
use bevy::ecs::system::{SystemChangeTick, SystemParam};
use bevy::prelude::*;
use paragon_core::ai::ai_slice::{SliceState, secs_of_ms};
use paragon_core::game::creature_throttle::{ThrottleStore, UpdateThrottle, byte_0xcfc_set};
use paragon_core::game::party::PartyData;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::timer::WorldClock;

pub struct UpdateGatePlugin;

impl Plugin for UpdateGatePlugin {
    fn build(&self, app: &mut App) {
        // The client pass's (`ClientAIMaster::Update` 0x0064A2D0, after the frame's switch at 0x00641F9A), which reads
        // the rooms' darkness before the area's update of them (the mode's update, `CCModule::Update` into
        // `CCArea::Update` 0x0068AF30, whose `RoomsSeen` world/rooms.rs runs after the frame).
        // `run_client_updates` (`SetShownInRoom` and `UpdateControllerExtents` inside `CCCreature::AIUpdate`
        // 0x006BD4D0, `CCCreature.cpp:11437-11471`) runs after `UpdateMovement` and `RootMotionSet` so room visibility
        // and capsule extent growth observe this frame's moved position.
        app.init_resource::<ClientAiMaster>()
            .init_resource::<crate::render::occlusion::CreatureOcclusion>()
            .add_systems(
                crate::scripting::world_pass::ClientPass,
                (
                    gate.in_set(UpdateGateSet),
                    run_client_updates
                        .after(UpdateGateSet)
                        .after(crate::creature::root_motion::RootMotionSet),
                ),
            );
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
    /// Sorted IDs unregistered by this pass's UpdateFade, still due a turn before FlushDeferredRemovals.
    pub(crate) removals: Vec<u32>,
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

/// Scratch buffers reused across client passes so [`gate`] allocates nothing per frame.
#[derive(Default)]
pub(crate) struct GateScratch {
    flags: Vec<u32>,
    pass: std::collections::HashMap<u32, (Entity, Option<f32>)>,
}

/// Evaluate each creature's update gate in typed Bevy ECS, updating [`UpdateGate`], [`ClientAiMaster::turns`], and
/// [`SliceState`]. A drawing with no gate yet is gated at once with a new one (`ThrottleUpdate` 0x006A5200 needs no
/// set-up frame). The turns are taken in `ClientAIMaster`'s list order (`AddObject` 0x00649BE0 appends, `Update`
/// 0x0064A2D0 walks it); core's per-creature `client_update` callbacks run afterward in [`run_client_updates`] once
/// frame movement and [`crate::creature::root_motion::RootMotionSet`] have settled (`CCCreature::AIUpdate` 0x006BD4D0,
/// `CCCreature.cpp:11437-11471`).
pub(crate) fn gate(
    mut commands: Commands,
    frame: Option<GateFrame>,
    ticks: SystemChangeTick,
    mut previous: Local<Option<Tick>>,
    mut scratch: Local<GateScratch>,
) {
    let Some(mut f) = frame else {
        return;
    };
    // Stores remain pending while required resources are absent, just as the old query state did.
    let last_run = previous.replace(ticks.this_run()).unwrap_or(ticks.last_run());
    // `ClientAIMaster::Update`'s timer, its milliseconds as seconds (FMUL by 0.001 at 0x0064A2F1).
    let dt = secs_of_ms(f.client.timer.update(f.clock.world_timer()));
    // The clocks' byte (0x0064A2E9: a pause or a cut's hold): `UpdateObjectsPaused` (0x0064A100) and return, no
    // object's slot 0x160 (`CCCreature::AIUpdate` 0x006BD4D0), so no throttle's turn either.
    let held = f.clock.world_clocks_stopped();
    let party = f.party.membership.active();
    f.client.turns.clear();
    scratch.flags.clear();
    scratch.pass.clear();
    for (entity, draws, gate, figure, drawn, ring) in &mut f.creatures {
        let Ok((&ObjectId(object), obj, model, store)) = f.object_state.get(draws.0) else {
            continue;
        };
        if obj.kind != ObjectType::Creature {
            continue;
        }
        let lods = figure.and_then(|fig| f.figures.get(fig.entity()).ok());
        let drawn_view = |e: Entity| f.views.get(e).is_ok_and(|v| v.get());
        let gpu_vis = f
            .occlusion
            .as_deref()
            .and_then(|occlusion| occlusion.visibility_for(entity));
        let cpu_model_drawn = lods.is_some_and(|l| l.mesh_entities().any(drawn_view));
        let flag_0x20 = cpu_model_drawn && gpu_vis.is_none_or(|v| v.model_visible);
        let apr_base = drawn.map_or(0, |d| d.0);
        let ring_flag = lods.is_some()
            && !byte_0xcfc_set(true, flag_0x20, apr_base, false)
            && ring.is_some_and(|r| {
                let effect = r.effect();
                let cpu_ring_drawn = drawn_view(effect) || f.children.iter_descendants(effect).any(drawn_view);
                cpu_ring_drawn && gpu_vis.and_then(|v| v.ring_visible).unwrap_or(true)
            });
        let flagged = byte_0xcfc_set(lods.is_some(), flag_0x20, apr_base, ring_flag);
        if flagged {
            scratch.flags.push(object);
        }
        let store = store.and_then(|store| {
            store
                .last_changed()
                .is_newer_than(last_run, ticks.this_run())
                .then_some(*store)
        });
        let listed = model.is_some_and(|m| m.scene.listed());
        let mut next = gate.as_deref().copied().unwrap_or_default();
        if let Some(store) = store {
            next.take_store(store); // SetVisible's store at 0x006AA8BC, SetShownInRoom's at 0x006A0EC0
        }
        let was_listed = next.listed;
        next.dt = next.throttle.frame_dt(
            dt,
            held,
            // UpdateFade (0x0064A44C) can unregister the object, but its slot 0x160 (0x0064A463) still runs.
            listed || f.client.removals.binary_search(&object).is_ok(),
            was_listed,
            flagged,
            party.contains(&object),
            lods.map_or(-1, ModelLods::level),
        );
        next.listed = listed;
        scratch.pass.insert(object, (entity, next.dt));
        match gate {
            Some(mut gate) => {
                gate.set_if_neq(next);
            }
            None => {
                commands.entity(entity).insert(next);
            }
        }
    }
    if !held {
        let turns = f.listed.0.iter().filter_map(|&id| match scratch.pass.get(&id) {
            Some(&(entity, Some(dt))) => Some((entity, id, dt)),
            _ => None,
        });
        f.client.turns.extend(turns);
    }
    if !f.client.removals.is_empty() {
        paragon_core::world::objects::scene::apply_visible_changes(&mut f.listed, &mut f.client.removals);
    }
    f.slice.set_flagged(scratch.flags.drain(..));
    f.slice
        .set_client_pass(scratch.pass.drain().map(|(id, (_, dt))| (id, dt)));
}

/// Run core's per-creature `client_update` (`SetShownInRoom` and `UpdateControllerExtents`, `CCCreature::AIUpdate`
/// 0x006BD4D0, `CCCreature.cpp:11441-11471`) for every creature that passed the throttle this frame, in the list's
/// order, after frame movement and [`crate::creature::root_motion::RootMotionSet`].
fn run_client_updates(world: &mut World) {
    if !world.contains_resource::<Objects>() {
        return;
    }
    let Some(mut client) = world.get_resource_mut::<ClientAiMaster>() else {
        return;
    };
    if client.turns.is_empty() {
        return;
    }
    let turns = std::mem::take(&mut client.turns);
    let install = Install::of(world);
    let data = InstallData::of(install.as_deref());
    let data = as_data(data.as_ref());
    for &(entity, object, _) in &turns {
        // The update that runs (slot 0x160 past the throttle): core's rest of it, from the room the host finds it in.
        let darkness = world
            .get_resource::<crate::world::rooms::RoomVisibility>()
            .map_or(Some(0.0), |rooms| {
                rooms.darkness_of_room(|| {
                    world
                        .get_resource::<crate::movement::ground::Ground>()
                        .and_then(|g| g.room_of(RulesWorld::from_ecs(world), object))
                })
            });
        if paragon_core::game::creature_update::client_update(
            RulesWorld::from_ecs_mut(world),
            data.unwrap_or(&paragon_core::game::NO_TABLES),
            object,
            darkness,
        ) && let Some(mut gate) = world.get_mut::<UpdateGate>(entity)
        {
            gate.wake();
        }
    }
    if let Some(mut client) = world.get_resource_mut::<ClientAiMaster>() {
        client.turns = turns;
    }
}

/// What the gate reads and writes of the app: its own timer, core's world resources, and each creature's gate, drawing
/// and object components.
#[derive(SystemParam)]
pub(crate) struct GateFrame<'w, 's> {
    client: ResMut<'w, ClientAiMaster>,
    clock: Res<'w, WorldClock>,
    party: Res<'w, PartyData>,
    // The queued client updates need the rules world installed, including the object table.
    _objects: Res<'w, Objects>,
    listed: ResMut<'w, paragon_core::world::resources::VisibleOrder>,
    slice: ResMut<'w, SliceState>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            Option<&'static mut UpdateGate>,
            Option<&'static HasFigure>,
            Option<&'static DrawnAs>,
            Option<&'static crate::render::vfx::rings::Ring>,
        ),
    >,
    object_state: Query<
        'w,
        's,
        (
            &'static ObjectId,
            &'static Object,
            Option<&'static ModelState>,
            Option<Ref<'static, ThrottleStore>>,
        ),
    >,
    figures: Query<'w, 's, &'static ModelLods>,
    views: Query<'w, 's, &'static ViewVisibility>,
    children: Query<'w, 's, &'static Children>,
    occlusion: Option<Res<'w, crate::render::occlusion::CreatureOcclusion>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::rules;
    use paragon_core::world::creature::room_visibility::set_shown_in_room;

    #[test]
    fn a_client_turn_reveals_the_creature_when_room_visibility_is_disengaged() {
        use crate::movement::ground::Ground;
        use crate::world::rooms::RoomVisibility;
        use paragon_core::math::Vec3;

        let mut app = App::new();
        rules::rules_into(app.world_mut(), RulesWorld::default());
        app.init_resource::<ClientAiMaster>()
            .init_resource::<RoomVisibility>()
            .insert_resource(Ground::empty())
            .add_systems(Update, (gate, run_client_updates).chain());
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let id = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.model_state_mut(id).unwrap().shown_automatic = true;
        set_shown_in_room(w, id, false);
        crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());

        app.update();

        let w = RulesWorld::from_ecs(app.world());
        assert!(w.model_state(id).unwrap().shown_in_room);
    }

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
        // The first frame gates the drawing at once and runs it as it comes on the list (`ThrottleUpdate` 0x006A5200
        // needs no set-up frame); the next two are throttled.
        assert_eq!(ran, [true, false, false, true, false]);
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

    fn spawn_cpu_visible_creature(
        app: &mut App,
        area: u32,
        tag: &str,
        apr_base: i32,
        with_ring: bool,
    ) -> (u32, Entity, Entity, Option<Entity>) {
        let id = {
            let w = RulesWorld::from_ecs_mut(app.world_mut());
            let c = w.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
            w.model_state_mut(c).unwrap().shown_automatic = false;
            c
        };
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), id, DrawnAs(apr_base));
        let mesh = app.world_mut().spawn(ViewVisibility::VISIBLE).id();
        app.world_mut().spawn((
            crate::creature::figure::FigureOf(drawing),
            ModelLods::new(vec![(mesh, 1)]),
            ChildOf(drawing),
        ));
        let ring_mesh = with_ring.then(|| {
            let ring_effect = app
                .world_mut()
                .spawn((crate::render::vfx::rings::RingOf::new(drawing), ChildOf(drawing)))
                .id();
            app.world_mut()
                .spawn((ViewVisibility::VISIBLE, ChildOf(ring_effect)))
                .id()
        });
        (id, drawing, mesh, ring_mesh)
    }

    /// ClientAIMaster::Update (0x0064A2D0) returns after UpdateObjectsPaused (0x0064A100).
    /// Even a fully visible creature has no CCCreature::AIUpdate (0x006BD4D0) turn.
    #[test]
    fn ecs_proof_pause_does_not_run_creature_client_turns() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), RulesWorld::default());
        app.init_resource::<ClientAiMaster>().add_systems(Update, gate);
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        spawn_cpu_visible_creature(&mut app, area, "visible", 0, false);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<ClientAiMaster>().turns.len(), 1);
        assert!(RulesWorld::from_ecs_mut(app.world_mut()).set_paused(true, false));
        app.update();
        assert_eq!(app.world().resource::<ClientAiMaster>().turns.len(), 0);
    }

    /// ClientAIMaster::AddObject (0x00649BE0) appends immediately. The next Update
    /// (0x0064A2D0) visits the listed, visible creature even on its first frame.
    #[test]
    fn ecs_proof_first_client_turn_is_due_when_listed() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), RulesWorld::default());
        app.init_resource::<ClientAiMaster>().add_systems(Update, gate);
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        let (id, _, _, _) = spawn_cpu_visible_creature(&mut app, area, "new", 0, false);
        assert!(RulesWorld::from_ecs(app.world()).visible_order().contains(&id));
        app.update();
        assert_eq!(app.world().resource::<ClientAiMaster>().turns.len(), 1);
    }

    #[test]
    fn client_turns_follow_a_drawings_rekeyed_object_until_it_is_destroyed() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), RulesWorld::default());
        app.init_resource::<ClientAiMaster>().add_systems(Update, gate);
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        let (old, drawing, _, _) = spawn_cpu_visible_creature(&mut app, area, "saved", 0, false);
        let saved = old + 100;
        RulesWorld::from_ecs_mut(app.world_mut()).rekey(old, saved);
        app.update();
        let turns = &app.world().resource::<ClientAiMaster>().turns;
        assert_eq!(turns.len(), 1);
        assert_eq!((turns[0].0, turns[0].1), (drawing, saved));

        RulesWorld::from_ecs_mut(app.world_mut()).destroy(saved).unwrap();
        app.update();
        assert!(app.world().get_entity(drawing).is_ok());
        assert!(app.world().resource::<ClientAiMaster>().turns.is_empty());
    }

    /// ClientAIMaster::Update (0x0064A2D0) follows AddObject (0x00649BE0) order,
    /// independent of the order in which the renderer finishes preparing the creatures.
    #[test]
    fn ecs_proof_client_turns_follow_the_registration_list() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), RulesWorld::default());
        app.init_resource::<ClientAiMaster>().add_systems(Update, gate);
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        let (a, first, _, _) = spawn_cpu_visible_creature(&mut app, area, "a", 0, false);
        let (b, second, _, _) = spawn_cpu_visible_creature(&mut app, area, "b", 0, false);
        let listed = RulesWorld::from_ecs(app.world()).visible_order();
        assert!(listed.ends_with(&[a, b]));
        app.world_mut().entity_mut(second).insert(UpdateGate::default());
        app.world_mut().entity_mut(first).insert(UpdateGate::default());
        app.update();
        let turns = &app.world().resource::<ClientAiMaster>().turns;
        assert_eq!(turns.iter().map(|turn| turn.1).collect::<Vec<_>>(), [a, b]);
    }

    /// CCCreature::AIUpdate (0x006BD4D0) calls UpdateMeleeRingCentre (0x006A3060) once
    /// per ring, after movement and corpse decay. The throttle cannot publish an earlier centre.
    #[test]
    fn ecs_proof_ring_is_refreshed_only_after_movement() {
        use paragon_core::game::combat::melee_ring::{create_melee_rings, ring_centre};
        use paragon_core::math::Vec3;

        let mut app = App::new();
        rules::rules_into(app.world_mut(), RulesWorld::default());
        app.init_resource::<ClientAiMaster>().add_systems(Update, gate);
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let (id, drawing, _, _) = spawn_cpu_visible_creature(&mut app, area, "moving", 0, false);
        app.world_mut().entity_mut(drawing).insert(UpdateGate::default());
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        create_melee_rings(w, &paragon_core::game::NO_TABLES, id);
        assert_eq!(ring_centre(w, id, 0), Some(Vec3::ZERO));
        w.place_mut(id).unwrap().position = Vec3::X;
        app.update();
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let before_move = ring_centre(w, id, 0).unwrap();
        w.place_mut(id).unwrap().position = Vec3::Y;
        let mut game = paragon_core::game::Game::bare(w);
        paragon_core::frame::client_parts(&mut game, 0.05);
        let after_move = ring_centre(game.world, id, 0).unwrap();
        assert_eq!((before_move, after_move), (Vec3::ZERO, Vec3::Y));
    }

    #[test]
    fn gpu_occlusion_throttles_cpu_visible_creatures_behind_walls_and_honours_ring_party_and_wisp() {
        use crate::render::occlusion::{
            CreatureGpuVisibility, CreatureOcclusion, CreatureOcclusionSnapshot, MAX_OCCLUSION_LAG_FRAMES,
        };
        use bevy::ecs::entity::EntityHashMap;

        const WISP_ROW: i32 = 14;

        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ClientAiMaster>()
            .init_resource::<CreatureOcclusion>()
            .add_systems(Update, gate);

        let camera = app.world_mut().spawn_empty().id();
        let area = {
            let w = RulesWorld::from_ecs_mut(app.world_mut());
            w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO)
        };
        let (occluded_id, occluded_drawing, _, _) = spawn_cpu_visible_creature(&mut app, area, "occluded", 0, false);
        let (ring_peek_id, ring_peek_drawing, _, _) = spawn_cpu_visible_creature(&mut app, area, "ring_peek", 0, true);
        let (ring_occ_id, ring_occluded_drawing, _, _) =
            spawn_cpu_visible_creature(&mut app, area, "ring_occ", 0, true);
        let (party_id, party_drawing, _, _) = spawn_cpu_visible_creature(&mut app, area, "party", 0, false);
        let (wisp_id, wisp_drawing, _, _) = spawn_cpu_visible_creature(&mut app, area, "wisp", WISP_ROW, false);
        let (newcomer_id, newcomer_drawing, _, _) = spawn_cpu_visible_creature(&mut app, area, "newcomer", 0, false);

        paragon_core::game::party::membership::set_follower_state(
            RulesWorld::from_ecs_mut(app.world_mut()),
            party_id,
            1,
        );

        // Frame 1 inserts UpdateGate; Frame 2 runs initial listing wake (0 dt elapsed).
        app.update();
        app.update();
        for d in [
            occluded_drawing,
            ring_peek_drawing,
            ring_occluded_drawing,
            party_drawing,
            wisp_drawing,
            newcomer_drawing,
        ] {
            assert!(app.world().get::<UpdateGate>(d).unwrap().dt.is_some());
        }

        // Publish a fresh game-camera GPU Hi-Z snapshot from frame 9 while main world is at frame 10.
        let mut creatures = EntityHashMap::default();
        creatures.insert(
            occluded_drawing,
            CreatureGpuVisibility {
                model_visible: false,
                ring_visible: None,
            },
        );
        creatures.insert(
            ring_peek_drawing,
            CreatureGpuVisibility {
                model_visible: false,
                ring_visible: Some(true),
            },
        );
        creatures.insert(
            ring_occluded_drawing,
            CreatureGpuVisibility {
                model_visible: false,
                ring_visible: Some(false),
            },
        );
        creatures.insert(
            party_drawing,
            CreatureGpuVisibility {
                model_visible: false,
                ring_visible: None,
            },
        );
        creatures.insert(
            wisp_drawing,
            CreatureGpuVisibility {
                model_visible: false,
                ring_visible: None,
            },
        );
        // `newcomer_drawing` is intentionally omitted from the snapshot to verify CPU fallback.
        *app.world_mut().resource_mut::<CreatureOcclusion>() = CreatureOcclusion {
            current_frame: 10,
            active_camera: Some(camera),
            latest: Some(CreatureOcclusionSnapshot {
                camera,
                frame: 9,
                creatures,
            }),
        };

        app.update();
        let ran = |app: &App, d: Entity| app.world().get::<UpdateGate>(d).unwrap().dt.is_some();
        // Behind-wall non-party creatures are throttled despite CPU ViewVisibility::VISIBLE!
        assert!(!ran(&app, occluded_drawing));
        assert!(!ran(&app, ring_occluded_drawing));
        // Visible selection ring, party member, Wisp, and unrecorded newcomer all run!
        assert!(ran(&app, ring_peek_drawing));
        assert!(ran(&app, party_drawing));
        assert!(ran(&app, wisp_drawing));
        assert!(ran(&app, newcomer_drawing));

        let slice = app.world().resource::<SliceState>();
        assert!(!slice.is_flagged(occluded_id));
        assert!(!slice.is_flagged(ring_occ_id));
        assert!(!slice.is_flagged(party_id));
        assert!(slice.is_flagged(ring_peek_id));
        assert!(slice.is_flagged(wisp_id));
        assert!(slice.is_flagged(newcomer_id));

        // Once the GPU snapshot ages past MAX_OCCLUSION_LAG_FRAMES, the gate falls back to CPU ViewVisibility.
        app.world_mut().resource_mut::<CreatureOcclusion>().current_frame = 10 + MAX_OCCLUSION_LAG_FRAMES;
        app.update();
        assert!(ran(&app, occluded_drawing));
        assert!(ran(&app, ring_occluded_drawing));
    }

    /// `CCCreature::AIUpdate` (0x006BD4D0, `CCCreature.cpp:11437-11471`) calls `UpdateMovement` before
    /// `SetShownInRoom` and `UpdateControllerExtents`. In `ClientPass`, `run_client_updates` shall run after
    /// `UpdateGateSet` and `RootMotionSet` so movement in the same frame settles before `client_update` runs.
    #[test]
    fn ai_update_0x006bd4d0_run_client_updates_runs_after_root_motion_in_client_pass() {
        use crate::creature::root_motion::{RootMotionPlugin, RootMotionSet};
        use crate::scripting::world_pass::{ClientPass, schedule};
        use paragon_core::math::Vec3;

        let mut app = App::new();
        app.add_schedule(schedule(ClientPass));
        app.add_plugins((UpdateGatePlugin, RootMotionPlugin));
        rules::rules_into(app.world_mut(), RulesWorld::default());
        app.init_resource::<crate::world::rooms::RoomVisibility>()
            .insert_resource(crate::movement::ground::Ground::empty());

        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let id = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.model_state_mut(id).unwrap().shown_automatic = true;
        set_shown_in_room(w, id, false);
        crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());

        // Simulate movement/root motion moving the creature during `RootMotionSet` and toggling `shown_automatic`
        // only after movement: if `run_client_updates` ran before `RootMotionSet`, `shown_in_room` would stay false.
        RulesWorld::from_ecs_mut(app.world_mut())
            .model_state_mut(id)
            .unwrap()
            .shown_automatic = false;
        let move_in_root_motion = move |world: &mut World| {
            let w = RulesWorld::from_ecs_mut(world);
            w.place_mut(id).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
            w.model_state_mut(id).unwrap().shown_automatic = true;
        };
        app.add_systems(ClientPass, move_in_root_motion.in_set(RootMotionSet));

        app.world_mut().run_schedule(ClientPass);

        let w = RulesWorld::from_ecs(app.world());
        assert_eq!(w.place(id).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        assert!(
            w.model_state(id).unwrap().shown_in_room,
            "run_client_updates must observe post-RootMotionSet state in the same ClientPass"
        );
    }
}
