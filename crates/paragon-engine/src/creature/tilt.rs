//! The body tilt of four-legged creatures, corpses and sleepers (issue #72): wolves, dogs, bears and deer lean with the
//! slope they stand on, and a creature that lies dying lies along it. lib-agent-2's reading of the engine (GOG exe):
//! the per-frame routine 0x006A7AE0 over the target 0x006A7520, DAOLib dev/PATHFINDING.md (the tilt section).
//!
//! - **Who:** a creature whose apr_base row has `TerrainFollowPitch` or `TerrainFollowRoll` over 0 (16/4/1 for wolves,
//!   dogs, deer; 20/5/1 for bears; 90/90/0 for spiders and rats), with its `TerrainFollowPrecision`. While it lies (its
//!   current animation row's `State` == 1, `GetAnimState` 0x005CA710 through `paragon_core::animation::rows`) the
//!   limits become max(limit, 60 degrees) and the precision 1.
//! - **The target:** each ground normal n gives q = ShortestArc(Z, n) * Rz(heading); the pitch is the elevation of q's
//!   forward axis, the roll the twist left once the yaw and pitch are peeled off (positive pitch nose up, positive roll
//!   right side down). Precision 0: the one normal at the creature. Precision 1: GroundHeight's normals at pos +-
//!   facing * PerSpace, from the creature's height up, the two (pitch, roll) pairs averaged; a missed ray gives 0 and
//!   0. Clamped to the limits.
//! - **What turns:** the model only, about its origin (the feet), pitch then roll after the yaw; the creature's facing,
//!   place and walk are untouched. Here the model's trees hang from a [`Body`] node under the creature
//!   (`spawn_creature`), and that node is turned.
//! - **The slew,** per axis: cur += sign(d) * min(w * k * dt, |d|), w = 180 (1 - t) + 720 t degrees a second, t =
//!   min(|d| / 180, 1); k by the mover's state (+0xB20): 0.2 running, 0.8 walking, 0.1 standing with a root-motion clip
//!   held, 1 otherwise (stopping and a standing turn too).
//!
//! - **When the target is taken:** only while the creature's placement mark is set
//!   (`paragon_core::animation::tilt::Tilt`): `MarkPlacementDirty` 0x0069EE60 from `Play` on a change of State, a new
//!   place, a new facing and `BuildModel`, which also makes the tilt snap.
//!
//! The current row is the body's recorded one (core's `PlayingRows`, on the creature's object), as the engine's is
//! AnimBase +0x13C (`UpdateTerrainTilt` 0x006A7520 reads `GetAnimState(GetPlayingAnimation())`, 0x006956B0): a movement
//! cycle sets it to row 0 in both (`PlayTransition` and `OnEnterMotionMode` call `SetCurrentAnimation(0, ..)`;
//! `ClipSet::play_movement` records row 0).

use crate::creature::clipset::ClipSet;
use crate::movement::ground::Ground;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::vector::ToCore;
use crate::world::level::{Install, creature_spawn::DrawnAs, hero::Walker};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::tilt as tilt_rules;
use paragon_core::animation::tilt::{Params, Tilt, limits_of, rate};
use paragon_core::game::combat::CreatureData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::creature::appearance::gender;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_data::tables::Tables;

/// apr_base's worksheet.
const APPEARANCES: i32 = 2;

pub struct TiltPlugin;

impl Plugin for TiltPlugin {
    fn build(&self, app: &mut App) {
        // The gate the tilt (and `walk`) read, `ThrottleUpdate` 0x006A5200 (add_plugins takes 16 in a tuple).
        app.add_plugins(crate::creature::update_gate::UpdateGatePlugin);
        // `UpdateBodyTilt` (0x006A7AE0) follows the movement (`UpdateMovement` 0x006BB890, with the root motion) in
        // `RefreshIsInParty` (0x006BD4D0): after the controller and the root motion have placed and turned the
        // creature, in the client pass.
        app.add_systems(
            crate::scripting::world_pass::ClientPass,
            tilt.after(crate::creature::update_gate::UpdateGateSet)
                .after(crate::creature::root_motion::RootMotionSet),
        );
    }
}

/// The node under a creature that the model's trees hang from, and its tilt ([`Tilt`], with the creature's placement
/// mark). `seen_*` are what the creature had when the mark was last taken from it: `OnPositionChanged` and
/// `OnOrientationChanged` mark as the place or the facing is set, which here is a change seen between two frames.
#[derive(Component)]
pub struct Body {
    tilt: Tilt,
    seen_at: Option<Vec3>,
    seen_rot: Quat,
    seen_yaw: f32,
    seen_plays: u32,
    /// True while [`crate::creature::root_motion`] is driving this figure's 3D visual model offset/orientation for an
    /// active `SyncAlign` (`currentModel->SetPlace` / `SetOrientation` in `CCCreature::ApplyRootMotion` 0x006A3150).
    sync_posed: bool,
}

impl Default for Body {
    /// A body as `BuildModel` makes it (0x006BE1E1: marked, to apply at once: the tilt snaps).
    fn default() -> Self {
        Self {
            tilt: Tilt::built(),
            seen_at: None,
            seen_rot: Quat::IDENTITY,
            seen_yaw: 0.0,
            seen_plays: 0,
            sync_posed: false,
        }
    }
}

impl Body {
    /// Records whether `SyncAlign` currently owns this visual model root's 3D offset and orientation. When sync
    /// finishes (`false`), marks terrain tilt dirty so slope alignment snaps cleanly back to ground.
    pub(crate) fn set_sync_posed(&mut self, active: bool) {
        if self.sync_posed && !active {
            self.tilt.mark_placement_dirty(true);
        }
        self.sync_posed = active;
    }
}

/// The appearance row's tilt limits and precision (the appearance cache's +0xA8, +0xAC, +0xB0, 0x006A7570), with its
/// personal space (`CCCreature::PersonalSpace` 0x006A21A0, the calls at 0x006A76D4 and 0x006A771E:
/// [`paragon_core::game::combat::attack::reach::per_space_of`]). The height is the creature's own, by its gender's
/// column, and is set where the target is found ([`height`]).
fn params(install: &paragon_assets::Index, data: &InstallData, row: i32) -> Params {
    let cell = |column: &str| {
        install
            .worksheet_cell(APPEARANCES, row, column)
            .ok()
            .and_then(|c| c.number())
            .unwrap_or(0.0) as f32
    };
    Params {
        pitch: cell("TerrainFollowPitch"),
        roll: cell("TerrainFollowRoll"),
        precision: cell("TerrainFollowPrecision") as i32,
        space: paragon_core::game::combat::attack::reach::per_space_of(data, row),
        height: 0.0,
    }
}

/// The height above the creature where the precision-1 rays start (`CCCreature::GetHeight(0)`, 0x006A1A30).
fn height(data: &InstallData, row: i32, object: Option<TiltObjectItem<'_, '_>>) -> f32 {
    use paragon_core::world::area::apr_base_height;
    let Some(object) = object else {
        return apr_base_height(data, row, gender(None));
    };
    paragon_core::world::objects::object_height(
        data,
        object.object,
        object.place,
        object.model,
        object.creature,
        None,
        true,
    )
}

/// The (pitch, roll) in degrees of a creature at `at` with the orientation vector `orientation` (the object's +0x130),
/// clamped to its limits: the rule is core's; the normals are the physics scene's.
fn target(
    ground: &Ground,
    p: Params,
    at: Vec3,
    orientation: CoreVec3,
    limits: (f32, f32),
    precision: i32,
) -> (f32, f32) {
    tilt_rules::target(
        |a| {
            ground
                .ground_height(a.to_array())
                .map(|h| CoreVec3::from_array(h.normal))
        },
        p,
        at.core(),
        orientation,
        limits,
        precision,
    )
}

/// Each body's tilt, in the client pass.
fn tilt(
    install: Option<Res<Install>>,
    ground: Option<Res<Ground>>,
    mode: Option<Res<GameModeController>>,
    mut frame: Tilting,
    mut known: Local<HashMap<i32, Params>>,
    mut states: Local<HashMap<i32, i32>>,
) {
    let (Some(install), Some(ground), Some(mode)) = (install, ground, mode) else {
        return;
    };
    let mode = mode.mode();
    let data = InstallData::new(&install.0, None);
    let frame_dt = frame.time.delta_secs();
    for (parent, mut body, mut transform) in &mut frame.bodies {
        let parent = parent.parent();
        let Ok((place, drawn, walker, clips, gate, object)) = frame.creatures.get(parent) else {
            continue;
        };
        let sync_active = object
            .and_then(|draws| frame.aligns.get(draws.0).ok())
            .is_some_and(|sync| sync.is_rate_positive() || sync.is_rate_negative());
        if sync_active {
            continue;
        }
        if body.sync_posed {
            body.set_sync_posed(false);
            if transform.translation != Vec3::ZERO {
                transform.translation = Vec3::ZERO;
            }
            if transform.rotation != Quat::IDENTITY {
                transform.rotation = Quat::IDENTITY;
            }
        }
        let clips = clips.and_then(|_| frame.rows.of(parent));
        // Watch placement and animation state changes even on throttled frames.
        let rot_changed = body.seen_at.is_none() || body.seen_rot != place.rotation;
        let yaw = if rot_changed {
            place.rotation.to_euler(EulerRot::ZXY).0
        } else {
            body.seen_yaw
        };
        let pos_changed = body.seen_at.is_some_and(|was| was != place.translation);
        let yaw_changed = body.seen_at.is_some() && body.seen_yaw != yaw;
        if body.seen_at.is_none() || pos_changed || rot_changed || yaw_changed {
            if pos_changed || yaw_changed {
                body.tilt.mark_placement_dirty(false);
            }
            body.seen_at = Some(place.translation);
            body.seen_rot = place.rotation;
            body.seen_yaw = yaw;
        }
        if let Some(rows) = clips
            && rows.plays() != body.seen_plays
        {
            let prev = *states
                .entry(rows.previous())
                .or_insert_with(|| paragon_core::animation::rows::get_anim_state(&data, rows.previous()));
            let curr = *states
                .entry(rows.current())
                .or_insert_with(|| paragon_core::animation::rows::get_anim_state(&data, rows.current()));
            body.seen_plays = rows.plays();
            body.tilt.mark_placement_on_state_change(prev, curr);
        }
        let Some(dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame_dt) else {
            continue;
        };
        let object = object.and_then(|draws| frame.objects.get(draws.0).ok());
        let rate = rate(
            walker.map_or(tilt_rules::STATE_STANDING, |w| w.sound_state()),
            object
                .as_ref()
                .and_then(|o| o.creature)
                .is_some_and(|c| c.root_motion.is_root_motion_clip_held()),
        );
        let mut tilt = body.tilt;
        let moved = tilt.update(mode, true, rate, dt, || {
            let lying = clips.is_some_and(|rows| {
                let state = *states
                    .entry(rows.current())
                    .or_insert_with(|| paragon_core::animation::rows::get_anim_state(&data, rows.current()));
                state == paragon_core::animation::rows::STATE_LYING
            });
            let p = *known
                .entry(drawn.0)
                .or_insert_with(|| params(&install.0, &data, drawn.0));
            let (limits, precision) = limits_of(&p, lying);
            // Limits of 0 hold both angles to 0 without probing the ground (0x006A78F4).
            if limits == (0.0, 0.0) {
                return (0.0, 0.0);
            }
            let height = height(&data, drawn.0, object);
            let orientation = walker.map_or_else(|| crate::vector::orientation_of(place.rotation), |w| w.orientation);
            target(
                &ground,
                Params { height, ..p },
                place.translation,
                orientation,
                limits,
                precision,
            )
        });
        if tilt != body.tilt {
            body.tilt = tilt;
        }
        if let Some((pitch, roll)) = moved {
            let rotation = Quat::from_rotation_x(pitch.to_radians()) * Quat::from_rotation_y(roll.to_radians());
            if transform.rotation != rotation {
                transform.rotation = rotation;
            }
        }
    }
}

#[derive(bevy::ecs::query::QueryData)]
struct TiltObject {
    object: &'static Object,
    place: Option<&'static Place>,
    model: Option<&'static ModelState>,
    creature: Option<&'static CreatureData>,
}

#[derive(SystemParam)]
struct Tilting<'w, 's> {
    time: Res<'w, Time>,
    bodies: Query<'w, 's, (&'static ChildOf, &'static mut Body, &'static mut Transform)>,
    creatures: Query<
        'w,
        's,
        (
            &'static Transform,
            &'static DrawnAs,
            Option<&'static Walker>,
            Option<&'static ClipSet>,
            Option<&'static crate::creature::update_gate::UpdateGate>,
            Option<&'static Draws>,
        ),
        Without<Body>,
    >,
    objects: Query<'w, 's, TiltObject>,
    aligns: Query<'w, 's, &'static paragon_core::animation::sync_align::SyncAlign>,
    rows: crate::creature::clipset::Rows<'w, 's>,
}
