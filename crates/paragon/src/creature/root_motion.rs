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
//! The movement controller (movement/walk.rs) starts it ([`RootMotion::start`]) with the scales it chooses from the clip's
//! [`totals`], writes no position while it holds, and takes the creature back on [`RootMotionEnded`].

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
            facing_delta: 0.0,
        }
    }

    /// The place and facing at `t` seconds into the clip. The translation's frame is the base turned by what the yaw
    /// scale adds to the clip's end turn, end_yaw x (scale - 1) (RootMotion +0x20, 0x00A65D10), so a start scaled to a
    /// wider angle sets off along the scaled way.
    fn at(&self, t: f32) -> (Vec3, f32) {
        let gob = self.gad.position_at(t).map_or(Vec3::ZERO, Vec3::from_array);
        let frame = self.facing + self.gad.yaw_degrees().to_radians() * (self.yaw_scale - 1.0);
        let place = self.from + Quat::from_rotation_z(frame) * (gob * self.translation_scale);
        let yaw = self.gad.orientation_at(t).map_or(0.0, |q| {
            Quat::from_xyzw(q[0], q[1], q[2], q[3]).to_euler(EulerRot::ZYX).0
        });
        (place, self.facing + yaw * self.yaw_scale)
    }
}

/// A root motion ended: run out (`cut` false), or its component removed by the controller or a stop (`cut` true).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootMotionEnded {
    pub entity: Entity,
    pub cut: bool,
}

/// The creatures whose root motion ran out this frame, so their removal is not reported as a cut.
#[derive(Resource, Default)]
struct RanOut(Vec<Entity>);

/// The root motion's frame in `Update`: the movement controller runs before it (its stop or turn begun or cut, its
/// facing change written), and the creature's place and facing are final after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootMotionSet;

pub struct RootMotionPlugin;

impl Plugin for RootMotionPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<RootMotionEnded>()
            .init_resource::<RanOut>()
            .add_systems(Update, (apply, ended).chain().in_set(RootMotionSet));
    }
}

/// Each creature placed and turned by its clip's root motion; at the clip's end the component removed.
fn apply(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut ran_out: ResMut<RanOut>,
    script: Res<crate::scripting::ScriptWorld>,
    mut moved: Query<
        (
            Entity,
            &mut RootMotion,
            &mut Transform,
            Option<&mut crate::world::level::Walker>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
) {
    // Held with the world, as the movement controller that began it is (movement/walk.rs; inferred: the engine's anim
    // update under a held world is not read).
    if script.0.world_held() {
        return;
    }
    let dt = time.delta_secs();
    for (entity, mut motion, mut transform, walker) in &mut moved {
        // The controller's turn this frame, for a clip that does not turn by itself.
        let delta = std::mem::take(&mut motion.facing_delta);
        if !motion.turns {
            motion.facing += delta;
        }
        motion.time += dt * motion.rate;
        let length = motion.gad.length();
        // Its last frame is applied before it ends (RootMotion::Update), so the clip's whole travel is made.
        let t = motion.time.min(length);
        if motion.time >= length {
            ran_out.0.push(entity);
            commands.entity(entity).remove::<RootMotion>();
        }
        let (place, facing) = motion.at(t);
        transform.translation = place;
        transform.rotation = Quat::from_rotation_z(facing);
        if let Some(mut walker) = walker {
            walker.facing = facing;
        }
    }
}

/// [`RootMotionEnded`] for each removal, however it came.
fn ended(
    mut removed: RemovedComponents<RootMotion>,
    mut ran_out: ResMut<RanOut>,
    mut out: MessageWriter<RootMotionEnded>,
) {
    for entity in removed.read() {
        let cut = !ran_out.0.contains(&entity);
        out.write(RootMotionEnded { entity, cut });
    }
    ran_out.0.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The walk's stop to the pause, from the install: 0.813 m over 1.033 s, no turn; played from (10, 0) facing -x
    /// (a quarter turn), halfway it is partway along -x, at the end ~0.81 m out.
    #[test]
    fn a_stop_moves_the_creature_along_its_facing() {
        let game = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        if !game.join("bin_ship").exists() {
            return;
        }
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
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
}
