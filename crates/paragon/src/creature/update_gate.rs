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
//! room graph, so a creature behind a wall in a visible room is drawn-culled there and updates here. INFERRED (#169): whether the update
//! reads the flag of this frame's resolve or of the last (lib-agent-3 left it unread); `ViewVisibility` is last frame's here.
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

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::DrawnAs;
use bevy::prelude::*;
use paragon_core::creature_throttle::{UpdateThrottle, flagged};
use paragon_core::{ObjectType, members_in_order};
use std::collections::HashSet;

pub struct UpdateGatePlugin;

impl Plugin for UpdateGatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, gate.in_set(UpdateGateSet));
    }
}

/// The systems that read the gate run after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct UpdateGateSet;

/// A creature's `+0xD00` and this frame's answer.
#[derive(Component, Default)]
pub struct UpdateGate {
    throttle: UpdateThrottle,
    /// The time this frame's update runs with, or `None` when the frame is throttled.
    dt: Option<f32>,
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
}

#[allow(clippy::type_complexity)]
fn gate(
    mut commands: Commands,
    time: Res<Time>,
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
) {
    let held = world.0.world_held();
    let dt = time.delta_secs();
    let party: HashSet<u32> = members_in_order(&world.0).into_iter().collect();
    let mut flags = Vec::new();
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
        let is_flagged = flagged(lods.is_some(), flag_0x20, drawn.map_or(0, |d| d.0), ring_flag);
        if is_flagged {
            flags.push(object.0);
        }
        let Some(mut gate) = gate else {
            commands.entity(entity).insert(UpdateGate::default());
            continue;
        };
        // A held world updates nothing (its systems return), and the clock stands: nothing accumulates.
        gate.dt = if held {
            Some(dt)
        } else {
            let lod = lods.map_or(-1, ModelLods::level);
            gate.throttle.gate(dt, is_flagged, party.contains(&object.0), lod)
        };
    }
    world.0.slice.set_flagged(flags);
}
