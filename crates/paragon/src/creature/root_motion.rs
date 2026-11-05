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
//! and yaw that `RootMotion::Update` (0x00A65ED0) lerps to over [`paragon_script::sync::end_ms`], and the result goes
//! through the movement controller's step (`ApplyRootMotion`'s vtable 0x11c, `movement::walk::controller_move`), so walls
//! stop it.
//!
//! The movement controller (movement/walk.rs) starts it ([`RootMotion::start`]) with the scales it chooses from the clip's
//! [`totals`], writes no position while it holds, and takes the creature back when the component is gone (removed at the clip's end, or by a stop).

use bevy::prelude::*;
use daolib_sys::{Gad, Index};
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

/// A clip's totals (the summary DAOLib's `SummaryOf` gives), where it moves the creature at all.
pub fn totals(install: &Index, clip_file: &str) -> Option<GadTotals> {
    let gad = gad(install, clip_file).filter(|g| g.has_gob_anim())?;
    Some(GadTotals {
        length: gad.length(),
        travel: Vec3::from_array(gad.travel()).length(),
        end_yaw: gad.yaw_degrees(),
    })
}

/// A creature moved by a clip's root motion.
#[derive(Component)]
pub struct RootMotion {
    gad: Arc<Gad>,
    /// The root motion's place (RootMotion +0): where it started, moved toward the placement's target while that lerps.
    from: Vec3,
    /// The facing it started with, radians (the creature's, a model looking along +y at 0), the controller's turns since
    /// added where the clip turns.
    facing: f32,
    translation_scale: f32,
    yaw_scale: f32,
    /// The clip's time, seconds, and the rate it runs at (the clip's play rate).
    time: f32,
    rate: f32,
    turns: bool,
    /// A placement's lerp, where the clip was played with one.
    lerp: Option<Lerp>,
    /// Whether the creature's place is the movement controller's step toward the root motion's (a victim's), not a
    /// plain write (a stop's).
    pub by_controller: bool,
    /// The controller's facing change this frame, radians, to turn the clip's base by (consumed each frame).
    pub facing_delta: f32,
}

impl RootMotion {
    /// The clip's root motion from the creature's place and facing now, scaled by the controller's translation and yaw
    /// scales, its time running at the clip's play rate.
    pub fn start(gad: Arc<Gad>, from: Vec3, facing: f32, translation_scale: f32, yaw_scale: f32, rate: f32) -> Self {
        let turns = gad.yaw_degrees().abs() > 1e-3;
        Self {
            gad,
            from,
            facing,
            translation_scale,
            yaw_scale,
            time: 0.0,
            rate,
            turns,
            lerp: None,
            by_controller: false,
            facing_delta: 0.0,
        }
    }

    /// The root motion of a victim's clip, its output stepped by the movement controller: lerped to the placement's
    /// `target` place and `yaw` (radians), where it has them, by `end_ms`.
    pub fn placed(mut self, target: Option<Vec3>, yaw: Option<f32>, end_ms: i32) -> Self {
        self.by_controller = true;
        self.lerp = Some(Lerp {
            target,
            yaw,
            end_ms,
            time_ms: 0,
        });
        self
    }

    /// The place and facing at `t` seconds into the clip. The translation's frame is the base turned by what the yaw
    /// scale adds to the clip's end turn, end_yaw x (scale - 1) (RootMotion +0x20, 0x00A65D10), so a start scaled to a
    /// wider angle sets off along the scaled way.
    fn at(&self, t: f32) -> (Vec3, f32) {
        let gob = self.gad.position_at(t).map_or(Vec3::ZERO, Vec3::from_array);
        // A placement's target yaw is the translation's frame (RootMotion::Update builds it from +0x60 when +0x69 is set).
        let frame = match self.lerp.as_ref().and_then(|l| l.yaw) {
            Some(yaw) => yaw,
            None => self.facing + self.gad.yaw_degrees().to_radians() * (self.yaw_scale - 1.0),
        };
        let place = self.from + Quat::from_rotation_z(frame) * (gob * self.translation_scale);
        let yaw = self.gad.orientation_at(t).map_or(0.0, |q| {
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

/// One update's lerp of a place toward its target (`RootMotion::Update` 0x00A65ED0): while the time is before the end, the
/// share of what is left that this step's `ms` is of the time left, at most 1.
pub fn lerp_toward(from: Vec3, target: Vec3, ms: i32, time_ms: i32, end_ms: i32) -> Vec3 {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    from + (target - from) * share
}

/// The same for the yaw (radians): the shortest turn to the target (`Quaternion::Yaw` of target x conjugate) by the share.
fn lerp_yaw(from: f32, target: f32, ms: i32, time_ms: i32, end_ms: i32) -> f32 {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    let delta = (target - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    if delta.abs() < 1e-6 { from } else { from + delta * share }
}

/// The root motion's frame in `Update`: the movement controller runs before it (its stop or turn begun or cut, its
/// facing change written), and the creature's place and facing are final after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootMotionSet;

pub struct RootMotionPlugin;

impl Plugin for RootMotionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, apply.in_set(RootMotionSet));
    }
}

/// Each creature placed and turned by its clip's root motion; at the clip's end the component removed.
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
    let dt = time.delta_secs();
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
                .filter_map(|(_, _, at, _, o)| o.map(|o| (o.0, at.translation.to_array()))),
        )
        .collect();
    for (entity, mut motion, mut transform, walker, object) in &mut moved {
        // The controller's turn this frame, for a clip that does not turn by itself.
        let delta = std::mem::take(&mut motion.facing_delta);
        if !motion.turns {
            motion.facing += delta;
        }
        let rate = motion.rate;
        if let Some(mut lerp) = motion.lerp {
            // Whole milliseconds, none of them a step (`RootMotion::Update`: `ftol(dt x 1000) < 1` returns at once).
            let ms = (dt * rate * 1000.0) as i32;
            if ms < 1 {
                continue;
            }
            lerp.time_ms += ms;
            if let Some(target) = lerp.target {
                motion.from = lerp_toward(motion.from, target, ms, lerp.time_ms, lerp.end_ms);
            }
            if let Some(yaw) = lerp.yaw {
                motion.facing = lerp_yaw(motion.facing, yaw, ms, lerp.time_ms, lerp.end_ms);
            }
            motion.time = lerp.time_ms as f32 / 1000.0;
            motion.lerp = Some(lerp);
        } else {
            motion.time += dt * rate;
        }
        let length = motion.gad.length();
        // Its last frame is applied before it ends (RootMotion::Update), so the clip's whole travel is made.
        let t = motion.time.min(length);
        if motion.time >= length {
            commands.entity(entity).remove::<RootMotion>();
        }
        let (place, facing) = motion.at(t);
        let place = match (motion.by_controller, ground.as_deref(), object, walker) {
            // A dead creature has no capsule to step: 0x006B1ED0 builds none for one dead (health 0, DecayBehaviour not 2),
            // and the death turns the controller off at its animation event (CCCreature::DisableControllerCollision
            // 0x006A0DF0, +0x420 set), after which ApplyRootMotion (0x006A3150) places it by a plain `CCObject::SetPosition` at
            // the ground z, no collision (DAOLib dev/ANIMATION.md, "+0x420, the controller turned off"; COMBAT.md,
            // "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED"). So the corpse is not pushed up a table or out of a wall: Niall's
            // body (cir230ar_tower_level_4, placed dead at (-1.6, -3.4)) lay at z 0.8 to 1.3 and a metre off on the table,
            // where the game keeps it at its placement. INFERRED (#169): that a corpse killed in a fight is a plain placement
            // from the start of its die clip (the animation event's time is not read), and that one placed dead takes
            // UpdateController's no-capsule branch (0x006B6880) as a plain placement too.
            (true, g, Some(object), walker) if script.0.creature_dead(object.0) => {
                if let Some(mut walker) = walker {
                    walker.facing = facing;
                }
                let here = transform.translation;
                // One placed dead (CREATURE_SPAWN_DEAD 1) never had a capsule (0x006B1ED0 returns early for a dead creature):
                // MoveTo (0x006BBB70) goes to UpdateController (0x006B6880), whose no-capsule branch places nothing unless
                // +0x7B0 is set (INFERRED: that it is not, for a corpse), so its die clip's translation does not move it. The
                // game keeps Niall's body where the area places it, z 0 and all.
                if script
                    .0
                    .get(object.0)
                    .is_some_and(|o| o.locals.ints.get(paragon_script::SPAWN_DEAD).copied().unwrap_or(0) == 1)
                {
                    continue;
                }
                let z = g.map_or(here.z, |g| g.walk_height(here.to_array(), [here.x, here.y]));
                let placed = plain_placement(place, z);
                positions.insert(object.0, placed.to_array());
                placed
            }
            (true, Some(ground), Some(object), Some(mut walker)) => {
                let stepped = crate::movement::walk::controller_move(
                    ground,
                    script.bypass_change_detection(),
                    data.as_ref().map(|d| d as &dyn paragon_script::Data),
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
            (_, _, _, walker) => {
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

/// `CCObject::SetPosition` without the controller (0x006A3150's `+0x420` set branch): the root motion's x and y at the ground's z,
/// whatever z the clip's translation gives (the new z is the ground under the place before the step).
fn plain_placement(place: Vec3, ground_z: f32) -> Vec3 {
    place.truncate().extend(ground_z)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A corpse is placed plainly (ApplyRootMotion 0x006A3150, +0x420 set): the clip's x and y, the ground's z, never a z
    /// the clip or a table under it gives.
    #[test]
    fn a_dead_creatures_root_motion_is_a_plain_placement_at_the_ground() {
        let at = plain_placement(Vec3::new(-1.5, -3.3, 0.83), 0.0);
        assert_eq!(at, Vec3::new(-1.5, -3.3, 0.0));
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

    #[test]
    fn the_lerp_closes_on_its_target_by_the_end_time() {
        let (from, target) = (Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0));
        // A step of 17 ms with 341 ms left covers a twentieth of the way; the last step, all that is left.
        let p = lerp_toward(from, target, 17, 17, 341);
        assert!((p.x - 3.0 * 17.0 / 324.0).abs() < 1e-5, "{p}");
        assert_eq!(lerp_toward(from, target, 400, 17, 341), target);
        // Past the end it holds.
        assert_eq!(lerp_toward(Vec3::X, target, 17, 341, 341), Vec3::X);
        // Frames of 17 ms reach the target at the end.
        let (mut at, mut ms) = (from, 0);
        while ms < 341 {
            ms += 17;
            at = lerp_toward(at, target, 17, ms, 341);
        }
        assert!((at - target).length() < 1e-4, "{at}");
    }

    #[test]
    fn the_yaw_takes_the_shortest_way() {
        let y = lerp_yaw(3.0, -3.0, 50, 50, 100);
        assert!((y - (std::f32::consts::TAU - 3.0)).abs() < 1e-4, "{y}");
    }
}
