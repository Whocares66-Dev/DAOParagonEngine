//! A creature's head and eyes turned toward what it looks at, as the engine's look-at does it
//! (lib-agent-2, animlayer section 3 and face-eyes: `CCCreature::GetLookAt` 0x0069E9D0, the
//! `look_at` table 229, `PartLookAtController::Update` 0x007F53E0).
//!
//! Each of the Head and the Eyes takes the direction to the target relative to the creature's
//! facing, limited to what it may turn (the head 45 degrees of yaw and 10 of pitch, the eyes 20 and
//! 10), and turns toward it at its own speed (the eyes 360 degrees a second, the head 20 to 200 by
//! how far there is to go, both times a multiplier). The yaw is played as the time in a 6 s
//! additive clip (-45 to +45 degrees across it), the pitch as the weights of the centre, up and down
//! clips (`mh_o.headmid`, `headhigh`, `headlow`, and `eyemid`, `eyehigh`, `eyelow`).
//!
//! Where the engine adds those clips to the pose, this reads their keys and adds them itself, to the
//! bones after the animation has been written (they are deltas about the bones' own frames), the
//! clips' play nodes not being in the creature's graph.
//!
//! Targets (automatic mode): the creature glances at the hero when it is within 5 m, from a decision
//! made every 1.5 to 4 s (70 % to look at the hero when it was not looking, half to keep looking when
//! it was); the player-controlled creature has none. A conversation's partner and a script's target
//! are not given yet.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::app::AnimationSystems;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use daolib_sys::Clip;

/// The bones the look turns, by name in lower case.
pub const BONES: [&str; 5] = ["neck", "neck1", "head", "eye_left", "eye_right"];

pub struct LookAtPlugin;

impl Plugin for LookAtPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            look_at.after(AnimationSystems).before(TransformSystems::Propagate),
        );
    }
}

/// One of the keyed rotations of a look clip: its bone, and its keys by time.
type Keyed = Vec<(Entity, Vec<(f32, Quat)>)>;

/// The three clips of a part: centre, up and down, each its length.
struct Clips {
    set: [Keyed; 3],
    length: f32,
}

/// What a part turned (head or eyes) is doing: where it looks now (yaw and pitch from the creature's
/// facing, radians) and the speed it turns at, -1 for none begun.
#[derive(Default, Clone, Copy)]
struct Part {
    yaw: f32,
    pitch: f32,
    speed: f32,
}

/// The limits and speeds of a part: `look_at` table 229's rows (Eyes, Head), in degrees and degrees a
/// second: the most it may turn in yaw and pitch, and its speed from the angle left to turn.
struct Limits {
    yaw: f32,
    pitch: f32,
    slow: (f32, f32),
    fast: (f32, f32),
}

const EYES: Limits = Limits {
    yaw: 20.0,
    pitch: 10.0,
    slow: (10.0, 360.0),
    fast: (25.0, 360.0),
};
const HEAD: Limits = Limits {
    yaw: 45.0,
    pitch: 10.0,
    slow: (20.0, 20.0),
    fast: (55.0, 200.0),
};
/// The clips' sweep and the pitch that gives a clip full weight (table 229's animation range).
const ANIMATION_RANGE: f32 = 45.0;

/// A creature's look-at: its clips' keys, where it looks, and its glances.
#[derive(Component)]
pub struct LookAt {
    head: Clips,
    eyes: Clips,
    head_part: Part,
    eyes_part: Part,
    /// The object it looks at, and the milliseconds to its next decision.
    target: Option<u32>,
    next: f32,
    /// The multiplier on its turn speeds (0.75 to 1 on acquiring a target, 0.4 to 0.6 on losing one).
    multiplier: f32,
    rng: u32,
    /// What it wrote to each bone last and the delta that was, to take the delta off again where the
    /// animation did not write the bone anew.
    written: HashMap<Entity, (Quat, Quat)>,
}

/// The look-at of a creature drawn with these bones (by name in lower case), where its trees have
/// the six clips (anim_base 4, 5, 6 the head's centre, up and down; 12, 13, 14 the eyes').
pub fn make(
    install: &daolib_sys::Index,
    appearance: i32,
    gender: i32,
    bones: &HashMap<String, Entity>,
    seed: u32,
) -> Option<LookAt> {
    let clips = |rows: [i32; 3]| -> Option<Clips> {
        let mut length = 0.0;
        let mut set: [Keyed; 3] = Default::default();
        for (i, row) in rows.into_iter().enumerate() {
            let file = install.anim_clip(appearance, gender, row)?;
            let clip = install.read(&file).and_then(|b| Clip::parse(&b)).ok()?;
            length = clip.length;
            set[i] = clip
                .channels
                .iter()
                .filter(|c| c.is_rotation)
                .filter_map(|c| {
                    let bone = *bones.get(&c.node.to_ascii_lowercase())?;
                    let keys = c
                        .keys
                        .iter()
                        .map(|(t, q)| (*t, Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()))
                        .collect();
                    Some((bone, keys))
                })
                .collect();
        }
        Some(Clips { set, length })
    };
    let (head, eyes) = (clips([4, 5, 6])?, clips([12, 13, 14])?);
    info!(
        "look-at: {} head and {} eye bones keyed of {} found",
        head.set[0].len(),
        eyes.set[0].len(),
        bones.len()
    );
    Some(LookAt {
        head,
        eyes,
        head_part: Part {
            speed: -1.0,
            ..Part::default()
        },
        eyes_part: Part {
            speed: -1.0,
            ..Part::default()
        },
        target: None,
        next: 0.0,
        multiplier: 1.0,
        rng: seed | 1,
        written: HashMap::default(),
    })
}

impl LookAt {
    /// The next of the creature's random numbers, 0 to 1.
    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng % 10_000) as f32 / 10_000.0
    }
}

/// A key's rotation at a time, the keys' ends held.
fn sample(keys: &[(f32, Quat)], t: f32) -> Quat {
    match keys.iter().position(|k| k.0 >= t) {
        None => keys.last().map_or(Quat::IDENTITY, |k| k.1),
        Some(0) => keys[0].1,
        Some(i) => {
            let (a, b) = (keys[i - 1], keys[i]);
            let span = (b.0 - a.0).max(1e-6);
            a.1.slerp(b.1, ((t - a.0) / span).clamp(0.0, 1.0))
        }
    }
}

/// A part turned toward a target (yaw, pitch) as `PartLookAtController::Update` does: the target
/// limited to what the part may turn, the speed from the angle left (rising only while the turn
/// lasts), a step that reaches the target snapping to it.
fn turn(part: &mut Part, target: (f32, f32), limits: &Limits, multiplier: f32, dt: f32) {
    let (yaw, pitch) = (
        target.0.clamp(-limits.yaw.to_radians(), limits.yaw.to_radians()),
        target.1.clamp(-limits.pitch.to_radians(), limits.pitch.to_radians()),
    );
    let (dy, dp) = (yaw - part.yaw, pitch - part.pitch);
    let left = (dy * dy + dp * dp).sqrt();
    if left < 1e-4 {
        part.yaw = yaw;
        part.pitch = pitch;
        part.speed = -1.0;
        return;
    }
    let degrees = left.to_degrees();
    let t = ((degrees - limits.slow.0) / (limits.fast.0 - limits.slow.0).max(1e-3)).clamp(0.0, 1.0);
    let candidate = (limits.slow.1 + (limits.fast.1 - limits.slow.1) * t).to_radians() * multiplier;
    part.speed = part.speed.max(candidate);
    let step = part.speed * dt;
    if step >= left {
        part.yaw = yaw;
        part.pitch = pitch;
        part.speed = -1.0;
    } else {
        part.yaw += dy * step / left;
        part.pitch += dp * step / left;
    }
}

/// The rotation a part's clips add at a yaw and pitch: the yaw the time in the clips (-45 degrees at
/// their start to +45 at their end, from 1/30 s), the pitch the weights of the up or the down clip
/// and the centre's the rest.
fn deltas(clips: &Clips, part: &Part) -> Vec<(Entity, Quat)> {
    let range = ANIMATION_RANGE.to_radians();
    let u = ((part.yaw / range + 1.0) / 2.0).clamp(0.0, 1.0);
    let time = u * (clips.length - 1.0 / 30.0) + 1.0 / 30.0;
    let lean = (part.pitch / range).clamp(-1.0, 1.0);
    let weights = [1.0 - lean.abs(), lean.max(0.0), (-lean).max(0.0)];
    let mut out: HashMap<Entity, Quat> = HashMap::default();
    for (set, weight) in clips.set.iter().zip(weights) {
        if weight <= 0.0 {
            continue;
        }
        for (bone, keys) in set {
            let delta = Quat::IDENTITY.slerp(sample(keys, time), weight);
            let entry = out.entry(*bone).or_insert(Quat::IDENTITY);
            *entry *= delta;
        }
    }
    out.into_iter().collect()
}

#[allow(clippy::too_many_arguments)]
fn look_at(
    time: Res<Time>,
    world: Res<ScriptWorld>,
    mut creatures: Query<(&ScriptObject, &Transform, &mut LookAt)>,
    controlled: Query<&ScriptObject, With<crate::follow::Controlled>>,
    mut bones: Query<&mut Transform, Without<LookAt>>,
) {
    let dt = time.delta_secs().min(0.1);
    let hero = world.0.hero();
    let leader = controlled.iter().next().map(|o| o.0);
    for (object, at, mut look) in &mut creatures {
        let Some(me) = world.0.get(object.0) else { continue };
        let dead = world.0.creature_dead(object.0);
        let eye = Vec3::from_array(me.position) + Vec3::Z * 1.6;
        let facing = at.rotation.to_euler(EulerRot::ZXY).0;
        // The decision (0x006CAD80): every 1.5 to 4 s, 70 % to look at the hero when not looking, and
        // half to go on looking when looking; a candidate that is not within 5 m is none.
        look.next -= dt * 1000.0;
        if look.next <= 0.0 {
            let roll = look.random() * 100.0;
            let looking = look.target == Some(hero);
            let want = if looking { roll < 35.0 } else { roll < 70.0 };
            let before = look.target;
            look.target = want.then_some(hero);
            if look.target != before {
                let r = look.random();
                look.multiplier = if look.target.is_some() {
                    0.75 + r * 0.25
                } else {
                    0.4 + r * 0.2
                };
            }
            look.next = 1500.0 + look.random() * 2500.0;
        }
        let aim = if leader == Some(object.0) || dead || object.0 == hero {
            None
        } else {
            look.target
                .and_then(|t| world.0.get(t))
                .map(|t| Vec3::from_array(t.position) + Vec3::Z * 1.6)
                .filter(|p| p.distance(eye) <= 5.0)
        };
        let target = aim.map_or((0.0, 0.0), |p| {
            let d = p - eye;
            let yaw = (f32::atan2(-d.x, d.y) - facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            let pitch = f32::atan2(d.z, d.truncate().length());
            (
                yaw.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
                pitch.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
            )
        });
        let multiplier = look.multiplier;
        let look = &mut *look;
        turn(&mut look.eyes_part, target, &EYES, multiplier, dt);
        turn(&mut look.head_part, target, &HEAD, multiplier, dt);
        let mut deltas_now = deltas(&look.head, &look.head_part);
        deltas_now.extend(deltas(&look.eyes, &look.eyes_part));
        for (bone, delta) in deltas_now {
            let Ok(mut transform) = bones.get_mut(bone) else {
                continue;
            };
            // The animation wrote the bone anew, or did not: where it still holds what was written
            // last, the delta that was is taken off first.
            let base = match look.written.get(&bone) {
                Some((out, last)) if transform.rotation == *out => *out * last.inverse(),
                _ => transform.rotation,
            };
            let out = base * delta;
            transform.rotation = out;
            look.written.insert(bone, (out, delta));
        }
    }
}
