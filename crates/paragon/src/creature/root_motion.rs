//! A clip's root motion (#353): while a start, stop or turn clip plays with root motion, its `.gad`'s gob channels place
//! and turn the creature, not the movement controller (DAOLib #287 reads the file; dev/ANIMATION.md, the reading of
//! #351; paragon-agent-2's reading of the controller, movement/walk.rs).
//!
//! `ApplyRootMotion` (0x006A3150) puts the creature at its start place plus the clip's gob translation at the clip's
//! time, turned by the facing it started with and scaled (absolute, not a step), and its facing at the start's plus the
//! gob's turn, scaled. The clip's time runs at its play rate (dt x RootMotion +0x30 x +0x6C; a turn's rate is
//! min(1.3, length x 120 / angle)). It ends at the `.gad`'s own length (4009), or when the clip is stopped or its tree
//! removed (StopAnimation 0x00A606B0, 0x00A606E3). While it holds, the controller's facing change this frame turns the
//! clip's base (RootMotion +0x10/+0x20 through 0x00A65E60), but only for a clip with no turn of its own (0x006BBA83): in
//! a turn, or a start of 90 or 180 degrees, the clip's rotation is the turn (DAOLib dev/ANIMATION.md, d517ac9).
//!
//! A sync or effect victim's clip with a gob track moves it too (the knockdown's fall and get-up, a death): the clip's
//! placement (`ApplyAnimationPlacement` 0x007A3370, from `PlayClipTimed` 0x007A4D50) gives the root motion a target place
//! and yaw that `RootMotion::Update` (0x00A65ED0) lerps to over [`paragon_core::sync::end_ms`], and the result goes
//! through the movement controller's step (`ApplyRootMotion`'s vtable 0x11c, `movement::walk::controller_move`), so walls
//! stop it.
//!
//! The movement controller (movement/walk.rs) starts it ([`RootMotion::start`]) with the scales it chooses from the clip's
//! [`totals`], writes no position while it holds, and takes the creature back when the component is gone (removed at the clip's end, or by a stop).

use bevy::prelude::*;
use daolib_sys::{Gad, Index};
use paragon_core::animation::sync_align::SyncRequest;
use paragon_core::movement::{controller_ms, lerp_yaw, plain_placement, root_motion_update};
use std::sync::{Arc, Mutex, OnceLock};

/// A clip's root motion as the controller needs it before the clip plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GadTotals {
    /// Seconds.
    pub length: f32,
    /// The length of its end gob translation, metres.
    pub travel: f32,
    /// Its end turn, degrees (toward -x positive, as Quaternion::Yaw).
    pub end_yaw: f32,
}

/// A clip's `.gad` of the install (`<clip>.gad` beside `<clip>.ani`), read once a run; none for a clip without one.
pub fn gad(install: &Index, clip_file: &str) -> Option<Arc<Gad>> {
    type Cache = OnceLock<Mutex<std::collections::HashMap<String, Option<Arc<Gad>>>>>;
    static GADS: Cache = OnceLock::new();
    let stem = clip_file.strip_suffix(".ani").unwrap_or(clip_file).to_ascii_lowercase();
    let mut map = GADS.get_or_init(Default::default).lock().ok()?;
    map.entry(stem.clone())
        .or_insert_with(|| {
            let bytes = install.read(&format!("{stem}.gad")).ok()?;
            Gad::parse(&bytes)
                .map_err(|e| warn!("{stem}.gad: {e}"))
                .ok()
                .map(Arc::new)
        })
        .clone()
}

/// The clip's length in whole milliseconds: the length field (4009) times the double 1000.0 at 0x00AEBC00, `ftol`ed.
fn gad_length_ms(gad: &Gad) -> i32 {
    (gad.length() * MS_PER_SECOND) as i32
}

/// The yaw (degrees) at or under which a clip does not turn: the float at 0x00B58C98 `HasGobYaw` compares against (0x00A3953A).
const GOB_YAW_EPSILON: f32 = 1e-6;

/// `AnimClip::HasGobYaw` (0x00A394F0, from `UpdateMovement` 0x006BBA83): the yaw (degrees, `Quaternion::Yaw` 0x004EE310, called
/// at 0x00A39528) of the absolute gob rotation sampled at the clip's length in ms (`GetLengthMs` 0x00A38ED0, `GetGobRotation`
/// 0x00A38F70 at 0x00A3951A), with no first-key turn taken off, is above [`GOB_YAW_EPSILON`] in absolute value; false where
/// there is no rotation track or no key (0x00A39521).
fn has_gob_yaw(gad: &Gad) -> bool {
    // `GetLengthMs` is called at 0x00A394F9, `GetGobRotation` at 0x00A3951A and `Quaternion::Yaw` at 0x00A39528; `UpdateMovement`
    // calls `HasGobYaw` at 0x006BBA83.
    let at_length = paragon_core::movement::ms_seconds(gad_length_ms(gad));
    gad.orientation_at(at_length).is_some_and(rotation_turns)
}

/// The comparison of `HasGobYaw` on a sampled rotation (x, y, z, w): its yaw's absolute value above the epsilon (0x00A39540).
fn rotation_turns([x, y, z, w]: [f32; 4]) -> bool {
    paragon_core::animation::quat::Quat::from_xyzw(x, y, z, w).yaw().abs() > GOB_YAW_EPSILON
}

/// The double at 0x00AEBC00 that the clip's length is multiplied by (at 0x006A327D in `ApplyRootMotion`).
const MS_PER_SECOND: f32 = 1000.0;

/// A clip's totals (the summary DAOLib's `SummaryOf` gives), where it moves the creature at all.
pub fn totals(install: &Index, clip_file: &str) -> Option<GadTotals> {
    let gad = gad(install, clip_file).filter(|g| g.has_gob_anim())?;
    Some(GadTotals {
        length: gad.length(),
        travel: Vec3::from_array(gad.travel()).length(),
        end_yaw: gad.yaw_degrees(),
    })
}

/// `MovementController::StopClipTravelLeft` (0x00A636B0) for a creature: the travel its transition clip has left, 0 where
/// the controller has no anim controller, its `speed` (+0xE0) is not above 0 or there is no clip (the rule is
/// `paragon_core::movement::stop_clip_travel_left`). `clip` is the clip's `.gad` (see [`gad`]) and `playhead` its time in
/// seconds: 0 for the clip the anim controller names by id (the stop chosen, `GetTransitionClipId` 0x00A69BA0), the held
/// clip's own time when the controller is stopping (state 3, `AnimBase` +0xBC ms of the clip at +0xC0), none (`clip` None)
/// otherwise. A `.gad` with no gob track gives 0.
pub fn stop_clip_travel_left(has_anim: bool, speed: f32, clip: Option<(&Gad, f32)>) -> f32 {
    paragon_core::movement::stop_clip_travel_left(
        has_anim,
        speed,
        clip.map(|(gad, playhead)| (gad.travel(), gad.position_at(playhead))),
    )
}

/// A creature moved by a clip's root motion.
#[derive(Component)]
pub struct RootMotion {
    /// The clip held (+0x40); none for a swing's lunge, which runs with no clip (+0x6A).
    gad: Option<Arc<Gad>>,
    /// The animation table's row of the clip held (the clip object's +0xC, which `ClearTransition` 0x00A6A2B0 compares with
    /// the transition row at 0x00A6A2CA), where the clip is a transition's; none for any other.
    clip_row: Option<i32>,
    /// The root motion's place (RootMotion +0): where it started, moved toward the placement's target while that lerps.
    from: Vec3,
    /// The facing it started with, radians (the creature's, a model looking along +y at 0), the controller's turns since
    /// added where the clip turns.
    facing: f32,
    translation_scale: f32,
    yaw_scale: f32,
    /// The clip's time in whole milliseconds (`RootMotion` +0x3C, an integer: each update adds `ftol(ms x rate)`, so a step's
    /// fraction of a millisecond is lost; the pose clip itself plays on float time), and the rate it runs at (the clip's play
    /// rate, +0x30 x +0x6C).
    time_ms: i32,
    rate: f32,
    turns: bool,
    /// A placement's lerp, where the clip was played with one.
    lerp: Option<Lerp>,
    /// The controller's facing change this frame, radians, to turn the clip's base by (consumed each frame).
    pub facing_delta: f32,
}

impl RootMotion {
    /// The clip's root motion from the creature's place and facing now, scaled by the controller's translation and yaw
    /// scales, its time running at the clip's play rate.
    pub fn start(gad: Arc<Gad>, from: Vec3, facing: f32, translation_scale: f32, yaw_scale: f32, rate: f32) -> Self {
        let turns = has_gob_yaw(&gad); // 0x006BBA83, in UpdateMovement
        Self {
            gad: Some(gad),
            clip_row: None,
            from,
            facing,
            translation_scale,
            yaw_scale,
            time_ms: 0,
            rate,
            turns,
            lerp: None,
            facing_delta: 0.0,
        }
    }

    /// Names the row of the clip held (a transition clip's).
    pub fn of_row(mut self, row: i32) -> Self {
        self.clip_row = Some(row);
        self
    }

    /// `CCObject::IsRootMotionClipHeld` (0x00695670): the animation set's +0xC0 is a clip (a lunge holds none).
    pub fn is_root_motion_clip_held(&self) -> bool {
        self.gad.is_some()
    }

    /// The row of the clip held, where it was named ([`of_row`](Self::of_row)).
    pub fn clip_row(&self) -> Option<i32> {
        self.clip_row
    }

    /// `EndShared`'s `animation +0xE8..+0xEA = 0` (0x00746AE8 region): the placement's ease flags off, so its position and yaw
    /// stop easing to the target; the clip held, its time and the place reached stay (`paragon_core::RootHold::end_shared`).
    pub fn clear_flags(&mut self) {
        self.lerp = None;
    }

    /// A melee swing's lunge (`CCCreature::StartRootMotionLunge` 0x006A3C50, `paragon_core::swing_lunge`): no clip held, the
    /// no-clip byte +0x6A and the ease-position byte +0x68 set, the target the attacker's ring place, the end 500 ms. The swing's
    /// clip was just played, so `RootMotion::Start` (0x00A65BD0, at that play) has set the clock to 0, the place (+0) to the
    /// position the play passed (the creature's) and the rate (+0x30) to the play's (`rate`, the swing's speed); it leaves the
    /// target and +0x68..+0x6A alone. `RootMotion::Update` (0x00A65ED0) eases the place
    /// toward the target by the share of the time left and, with no clip, answers that place; `ApplyRootMotion` (0x006A3150)
    /// steps the creature there through its controller (vtable +0x11C), the facing unchanged. Its flags last until the
    /// command's end (`EndShared`), the place holding once reached.
    pub fn lunge(from: Vec3, facing: f32, target: Vec3, end_ms: i32, rate: f32) -> Self {
        Self {
            gad: None,
            clip_row: None,
            from,
            facing,
            translation_scale: 1.0,
            yaw_scale: 1.0,
            time_ms: 0,
            rate,
            turns: false,
            lerp: Some(Lerp {
                target: Some(target),
                yaw: None,
                end_ms,
                time_ms: 0,
            }),
            facing_delta: 0.0,
        }
    }

    /// The root motion of a victim's clip, its output stepped by the movement controller: lerped to the placement's
    /// `target` place and `yaw` (radians), where it has them, by `end_ms`.
    pub fn placed(mut self, target: Option<Vec3>, yaw: Option<f32>, end_ms: i32) -> Self {
        self.lerp = Some(Lerp {
            target,
            yaw,
            end_ms,
            time_ms: 0,
        });
        self
    }

    /// `RootMotion::Rebase` (0x00A661E0) with the creature's place `at` (0x006A3150's call from `SyncAlign::SetRate` 0x007C1690 for a
    /// negative rate): with a clip held, the root motion's place is moved so that the clip's translation at its time, turned by the
    /// frame and scaled, ends at `at`; with none, nothing.
    pub fn rebase(&mut self, at: Vec3) {
        let Some(gad) = self.gad.as_ref() else { return };
        let t = paragon_core::movement::ms_seconds(self.time_ms.min(gad_length_ms(gad)));
        let gob = gad.position_at(t).map_or(Vec3::ZERO, Vec3::from_array);
        self.from = at - Quat::from_rotation_z(self.frame(gad)) * (gob * self.translation_scale);
    }

    /// The turn the clip's translation is expressed in: a placement's target yaw, else the facing it started with turned by what the
    /// yaw scale adds to the clip's end turn (RootMotion +0x10, 0x00A65D10).
    fn frame(&self, gad: &Gad) -> f32 {
        match self.lerp.as_ref().and_then(|l| l.yaw) {
            Some(yaw) => yaw,
            None => self.facing + gad.yaw_degrees().to_radians() * (self.yaw_scale - 1.0),
        }
    }

    /// The place and facing at `t` seconds into the clip. The translation's frame is the base turned by what the yaw
    /// scale adds to the clip's end turn, end_yaw x (scale - 1) (RootMotion +0x20, 0x00A65D10), so a start scaled to a
    /// wider angle sets off along the scaled way.
    fn at(&self, t: f32) -> (Vec3, f32) {
        let Some(gad) = self.gad.as_ref() else {
            // No clip (a lunge): the place itself, the facing kept (0x00A65ED0's no-clip tail).
            return (self.from, self.facing);
        };
        let gob = gad.position_at(t).map_or(Vec3::ZERO, Vec3::from_array);
        // A placement's target yaw is the translation's frame (RootMotion::Update builds it from +0x60 when +0x69 is set).
        let frame = self.frame(gad);
        let place = self.from + Quat::from_rotation_z(frame) * (gob * self.translation_scale);
        let yaw = gad.orientation_at(t).map_or(0.0, |q| {
            Quat::from_xyzw(q[0], q[1], q[2], q[3]).to_euler(EulerRot::ZYX).0
        });
        (place, self.facing + yaw * self.yaw_scale)
    }
}

/// A placement's lerp (`RootMotion` +0x50 the target place, +0x60 the target yaw, +0x68 and +0x69 their flags, +0x64 the
/// end time, +0x3C the time in ms).
#[derive(Clone, Copy, Debug)]
struct Lerp {
    target: Option<Vec3>,
    yaw: Option<f32>,
    end_ms: i32,
    time_ms: i32,
}

/// One update's lerp of a place toward its target (`RootMotion::Update` 0x00A65ED0), the rule in paragon_core::movement.
pub fn lerp_toward(from: Vec3, target: Vec3, ms: i32, time_ms: i32, end_ms: i32) -> Vec3 {
    Vec3::from(paragon_core::movement::lerp_toward(
        from.to_array(),
        target.to_array(),
        ms,
        time_ms,
        end_ms,
    ))
}

/// The root motion's frame in `Update`: the movement controller runs before it (its stop or turn begun or cut, its
/// facing change written), and the creature's place and facing are final after it. The body tilt (`UpdateBodyTilt`
/// 0x006A7AE0, after the movement in `RefreshIsInParty` 0x006BD4D0) runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootMotionSet;

pub struct RootMotionPlugin;

impl Plugin for RootMotionPlugin {
    fn build(&self, app: &mut App) {
        // `UpdateMovement`'s (slot 0x110 of the client pass), so before the world's pass (`run_scripts`) as the controller is.
        app.add_systems(
            Update,
            apply
                .in_set(RootMotionSet)
                .in_set(crate::frame::WorldPassSet)
                .before(crate::scripting::run_scripts),
        )
        .add_systems(
            Update,
            apply_sync
                .after(apply)
                .in_set(RootMotionSet)
                .in_set(crate::frame::WorldPassSet)
                .before(crate::scripting::run_scripts),
        );
    }
}

/// Each creature placed and turned by its clip's root motion; at the clip's end the component removed. A dead creature without
/// a capsule is placed plainly (`plain_placed`): `MoveTo` calls `UpdateController` (CALL 0x006B6880 at 0x006BBC93), which moves a
/// creature `CreatePhysicsController` (CALL 0x006B1ED0 at 0x006B5ECD, `SetActive`) gave no controller by `SetPosition`.
#[allow(clippy::type_complexity)]
fn apply(
    mut commands: Commands,
    time: Res<Time>,
    mut script: ResMut<crate::scripting::ScriptWorld>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    install: Option<Res<crate::world::level::Install>>,
    mut moved: Query<
        (
            Entity,
            &mut RootMotion,
            &mut Transform,
            Option<&mut crate::world::level::Walker>,
            Option<&crate::scripting::ScriptObject>,
            Option<&crate::creature::update_gate::UpdateGate>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
    others: Query<(&crate::scripting::ScriptObject, &Transform), Without<RootMotion>>,
) {
    // Held with the world, as the movement controller that began it is (movement/walk.rs; inferred: the engine's anim
    // update under a held world is not read).
    if script.0.world_held() {
        return;
    }
    let frame = time.delta_secs();
    let data = install
        .as_deref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    // Where each creature stands, for the controller's step to meet them.
    let mut positions: std::collections::HashMap<u32, [f32; 3]> = others
        .iter()
        .map(|(o, at)| (o.0, at.translation.to_array()))
        .chain(
            moved
                .iter()
                .filter_map(|(_, _, at, _, o, _)| o.map(|o| (o.0, at.translation.to_array()))),
        )
        .collect();
    // What the sync-aligns' rates asked of the root motion (`SyncAlign::SetRate` 0x007C1690): the ease flags off, or the clip
    // re-based to the creature's place.
    let requests = std::mem::take(&mut script.bypass_change_detection().0.sync_requests);
    for (entity, mut motion, mut transform, walker, object, gate) in &mut moved {
        let mut reset = false;
        if let Some(o) = object {
            for request in requests.iter() {
                match request {
                    SyncRequest::ClearRootMotionFlags(id) if *id == o.0 => motion.clear_flags(),
                    SyncRequest::RebaseRootMotion(id) if *id == o.0 => motion.rebase(transform.translation),
                    // `ResetRootMotion` (0x006A2150 -> `RootMotion::Reset` 0x00A65CF0): a clip held is let go with the clock,
                    // the end time and the flags, and a root motion with none runs nothing (`RootHold::runs`), so the
                    // component goes; with no clip held (a lunge) the reset does nothing.
                    SyncRequest::ResetRootMotion(id) if *id == o.0 && motion.is_root_motion_clip_held() => {
                        commands.entity(entity).remove::<RootMotion>();
                        reset = true;
                    }
                    _ => {}
                }
            }
        }
        if reset {
            continue;
        }
        // `ApplyRootMotion` (0x006A3150) steps by the dt its caller `CCCreature::UpdateMovement` (0x006BB890, slot 0x110 of
        // `RefreshIsInParty` 0x006BD4D0) was given: the creature's own, after `ThrottleUpdate` (0x006A5200). A throttled frame
        // returns before the movement (0x006BD4D0 dispatches the clip events and ends), so the root motion does not step.
        let Some(dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame) else {
            continue;
        };
        // The controller's turn this frame, for a clip that does not turn by itself.
        let delta = std::mem::take(&mut motion.facing_delta);
        if !motion.turns {
            motion.facing += delta;
        }
        // `ApplyRootMotion` (0x006A3150) gives `RootMotion::Update` (0x00A65ED0) `ftol(dt x 1000)` whole milliseconds, which it
        // takes `ftol(ms x rate)` of: a step under 1 does nothing at all, and the time (+0x3C) is an integer.
        let ms = controller_ms(dt);
        let Some(update) = root_motion_update(ms, motion.rate) else {
            continue;
        };
        motion.time_ms += update.step_ms;
        if let Some(mut lerp) = motion.lerp {
            lerp.time_ms = motion.time_ms;
            if let Some(target) = lerp.target {
                motion.from = lerp_toward(motion.from, target, update.lerp_ms, lerp.time_ms, lerp.end_ms);
            }
            if let Some(yaw) = lerp.yaw {
                motion.facing = lerp_yaw(motion.facing, yaw, update.lerp_ms, lerp.time_ms, lerp.end_ms); // 0x00A65F63
            }
            motion.lerp = Some(lerp);
        }
        // Its last frame is applied before it ends (RootMotion::Update clamps the time to `GetLengthMs` 0x00A38ed0, the length
        // truncated to milliseconds), so the clip's whole travel is made.
        // `GetLengthMs` 0x00A38ED0: the length field (4009) times the double [0x00AEBC00] (1000.0, at 0x00A38F0B), `ftol`ed.
        // A lunge holds no clip (0x00A65ED0 runs on +0x6A with +0x40 null, its time never clamped): it ends with its flags,
        // at its command's end ([`RootMotion::clear_flags`]).
        let length_ms = motion.gad.as_ref().map_or(i32::MAX, |g| (g.length() * 1000.0) as i32);
        let t = paragon_core::movement::ms_seconds(motion.time_ms.min(length_ms));
        if motion.time_ms > length_ms || (motion.gad.is_none() && motion.lerp.is_none()) {
            commands.entity(entity).remove::<RootMotion>();
        }
        // A creature whose sync-align has a rate is moved by it, not by the clip (`ApplyRootMotion` 0x006A3150 takes the sync pose for
        // the goal when the record's rate is not 0, 0x006A32AE-0x006A32DA; [`apply_sync`]): the clip's time and lerp above run on.
        if object.is_some_and(|o| script.0.sync_rate_runs(o.0)) {
            continue;
        }
        let (place, facing) = motion.at(t);
        let plain = object.is_some_and(|o| {
            paragon_core::movement::plain_placed(
                &mut script.bypass_change_detection().0,
                data.as_ref().map(|d| d as &dyn paragon_core::Data),
                o.0,
            )
        });
        let place = match (ground.as_deref(), object, walker) {
            // A dead creature without a capsule is placed plainly (`paragon_core::movement::plain_placed`): `CreatePhysicsController`
            // (0x006B1ED0) builds none for one dead whose decay behaviour is not 2, and `UpdateController` (0x006B6880) then
            // moves it by `CCObject::SetPosition`; the death's animation event turns the controller of the others off
            // (`CCCreature::DisableControllerCollision` 0x006A0DF0, +0x420 set; `controller_off`, scripting/death.rs), after
            // which `ApplyRootMotion` (0x006A3150) places it plainly at the ground z too (DAOLib dev/ANIMATION.md, "+0x420, the
            // controller turned off"). So the corpse is not pushed up a table or out of a wall: Niall's body
            // (cir230ar_tower_level_4, placed dead at (-1.6, -3.4)) lay at z 0.8 to 1.3 and a metre off on the table, where the
            // game keeps it at its placement.
            (g, Some(object), walker) if plain => {
                if let Some(mut walker) = walker {
                    walker.facing = facing;
                }
                let here = transform.translation;
                // One placed dead (CREATURE_SPAWN_DEAD 1) never had a capsule (`has_controller`: local int 11, 0x006B1F5F):
                // MoveTo (0x006BBB70) goes to UpdateController (0x006B6880), whose no-capsule branch places nothing unless
                // +0x7B0 is set (INFERRED: that it is not, for a corpse), so its die clip's translation does not move it. The
                // game keeps Niall's body where the area places it, z 0 and all.
                if script
                    .0
                    .get(object.0)
                    .is_some_and(|o| o.locals.ints.get(paragon_core::SPAWN_DEAD).copied().unwrap_or(0) == 1)
                {
                    continue;
                }
                let z = g.map_or(here.z, |g| g.walk_height(here.to_array(), [here.x, here.y]));
                let placed = Vec3::from(plain_placement(place.to_array(), z));
                positions.insert(object.0, placed.to_array());
                placed
            }
            // Whatever the clip (0x006A34BD: with +0x420 clear the target, z the ground cache's +0x1C0, goes through the
            // controller's MoveTo, vtable +0x11C): a start's, a stop's or a turn's too, not only a victim's.
            (Some(ground), Some(object), Some(mut walker)) => {
                let stepped = crate::movement::walk::controller_move(
                    ground,
                    script.bypass_change_detection(),
                    data.as_ref().map(|d| d as &dyn paragon_core::Data),
                    object.0,
                    &positions,
                    transform.translation,
                    place.truncate(),
                    &mut walker,
                    dt,
                );
                walker.facing = facing;
                positions.insert(object.0, stepped.to_array());
                stepped
            }
            (_, _, walker) => {
                if let Some(mut walker) = walker {
                    walker.facing = facing;
                }
                place
            }
        };
        transform.translation = place;
        transform.rotation = Quat::from_rotation_z(facing);
    }
}

/// The sync-align's part of `ApplyRootMotion` (0x006A3150, [`paragon_core::World::sync_root_pose`]): each creature whose record has a rate
/// is moved to the pose the pair's alignment gives (a rate above 0: the model's "root" node onto the bound creature's hook, `AdjustRootMotion`
/// 0x007C1B70; below 0: back toward the creature's own place, `StepToGoal` 0x007C1880) by the controller (`MoveTo`, vtable +0x11C, 0x006A34BD),
/// or plainly where its manual placement is set (`SetPosition`, 0x006A34CA: a deathblow's attacker), and turned (`SetOrientation`, 0x006A34F9);
/// a reverse is then stepped again and ends at the place (0x006A35AB, 0x006A35EF). The model's own place stands for the creature's (one
/// drawn place; the exe sets the model apart with the slots 0x10 and 0x1C at 0x006A35CC-0x006A35E1).
#[allow(clippy::type_complexity)]
fn apply_sync(
    time: Res<Time>,
    mut script: ResMut<crate::scripting::ScriptWorld>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    install: Option<Res<crate::world::level::Install>>,
    mut creatures: Query<
        (
            &crate::scripting::ScriptObject,
            &mut Transform,
            Option<&mut crate::world::level::Walker>,
            Option<&crate::creature::update_gate::UpdateGate>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
) {
    if script.0.world_held() {
        return;
    }
    let running: Vec<u32> = script
        .0
        .sync_aligns
        .keys()
        .copied()
        .filter(|&id| script.0.sync_rate_runs(id))
        .collect();
    if running.is_empty() {
        return;
    }
    let frame = time.delta_secs();
    let data = install
        .as_deref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let mut positions: std::collections::HashMap<u32, [f32; 3]> = creatures
        .iter()
        .map(|(o, at, ..)| (o.0, at.translation.to_array()))
        .collect();
    for (object, mut transform, walker, gate) in &mut creatures {
        if !running.contains(&object.0) {
            continue;
        }
        let Some(dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame) else {
            continue;
        };
        let start = transform.translation;
        let facing = transform.rotation.to_euler(EulerRot::ZYX).0;
        let model = (
            start.to_array(),
            paragon_core::animation::quat::Quat::from_xyzw(
                transform.rotation.x,
                transform.rotation.y,
                transform.rotation.z,
                transform.rotation.w,
            ),
        );
        let Some(step) =
            script
                .bypass_change_detection()
                .0
                .sync_root_pose(object.0, dt, model, start.to_array(), facing)
        else {
            continue;
        };
        let goal = Vec3::from_array(step.goal);
        let plain = paragon_core::movement::plain_placed(
            &mut script.bypass_change_detection().0,
            data.as_ref().map(|d| d as &dyn paragon_core::Data),
            object.0,
        );
        let mut walker = walker;
        let placed = match (ground.as_deref(), walker.as_deref_mut()) {
            (g, _) if plain => {
                let z = g.map_or(start.z, |g| g.walk_height(start.to_array(), [goal.x, goal.y]));
                Vec3::from(plain_placement(goal.to_array(), z))
            }
            (Some(ground), Some(walker)) => crate::movement::walk::controller_move(
                ground,
                &mut script,
                data.as_ref().map(|d| d as &dyn paragon_core::Data),
                object.0,
                &positions,
                start,
                goal.truncate(),
                walker,
                dt,
            ),
            _ => goal,
        };
        if let Some(walker) = walker.as_deref_mut() {
            walker.facing = step.facing;
        }
        positions.insert(object.0, placed.to_array());
        transform.translation = placed;
        transform.rotation = Quat::from_rotation_z(step.facing);
        let ground_z = ground.as_deref().map_or(placed.z, |g| g.height(placed.to_array()));
        script
            .bypass_change_detection()
            .0
            .sync_reverse_step(object.0, dt, model, start.to_array(), ground_z, facing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `HasGobYaw` (0x00A394F0): a rotation sampled at the clip's length that is not a yaw (identity, or a pitch alone) is no turn;
    /// a quarter turn about z is one, whatever the first key was.
    #[test]
    fn has_gob_yaw_tests_the_absolute_rotation_at_the_length() {
        let half = std::f32::consts::FRAC_PI_4.sin_cos();
        assert!(!rotation_turns([0.0, 0.0, 0.0, 1.0]));
        assert!(
            !rotation_turns([half.0, 0.0, 0.0, half.1]),
            "a pitch about x is not a yaw"
        );
        assert!(rotation_turns([0.0, 0.0, half.0, half.1]));
    }

    /// The walk's stop to the pause, from the install: 0.813 m over 1.033 s, no turn; played from (10, 0) facing -x
    /// (a quarter turn), halfway it is partway along -x, at the end ~0.81 m out.
    #[test]
    fn a_stop_moves_the_creature_along_its_facing() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let t = totals(&install, "mh_m.mov_wf_p_lfoot.ani").expect("a stop moves");
        assert!((t.travel - 0.813).abs() < 0.02 && t.end_yaw.abs() < 1.0, "{t:?}");
        assert!(totals(&install, "mh_m.mov_wf.ani").is_none());
        let gad = gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("gad");
        let motion = RootMotion::start(
            gad,
            Vec3::new(10.0, 0.0, 0.0),
            std::f32::consts::FRAC_PI_2,
            1.0,
            1.0,
            1.0,
        );
        let (half, _) = motion.at(t.length / 2.0);
        let (end, facing) = motion.at(t.length);
        assert!(half.x < 10.0 && half.x > end.x, "{half} {end}");
        assert!((end.x - (10.0 - 0.813)).abs() < 0.05 && end.y.abs() < 0.05, "{end}");
        assert!((facing - std::f32::consts::FRAC_PI_2).abs() < 0.02);
    }

    /// The travel left of a clip at its start is its whole travel, and none past its end; none for no clip or speed.
    #[test]
    fn a_clips_travel_left_shrinks_along_it() {
        let game = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        if !game.join("bin_ship").exists() {
            return;
        }
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let gad = gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("gad");
        let whole = stop_clip_travel_left(true, 3.0, Some((&gad, 0.0)));
        let half = stop_clip_travel_left(true, 3.0, Some((&gad, gad.length() / 2.0)));
        assert!((whole - 0.813).abs() < 0.02, "{whole}");
        assert!(half < whole && half > 0.0, "{half}");
        assert_eq!(stop_clip_travel_left(true, 0.0, Some((&gad, 0.0))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 3.0, None), 0.0);
    }
}
