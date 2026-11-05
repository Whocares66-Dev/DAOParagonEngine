//! A creature's head and eyes turned toward what it looks at, as the engine's look-at does it
//! (lib-agent-2, animlayer section 3 and face-eyes: `CCCreature::GetLookAt` 0x0069E9D0, the
//! `look_at` table 229, `PartLookAtController::Update` 0x007F53E0).
//!
//! The Head takes the direction to the target relative to the creature's facing, and the Eyes what
//! the head's turn leaves of it, each limited to what it may turn (the head 45 degrees of yaw and 10 of pitch, the eyes 20 and
//! 10), and turns toward it at its own speed (the eyes 360 degrees a second, the head 20 to 200 by
//! how far there is to go, both times a multiplier). The yaw is played as the time in a 6 s
//! additive clip (-45 to +45 degrees across it), the pitch as the weights of the centre, up and down
//! clips (`mh_o.headmid`, `headhigh`, `headlow`, and `eyemid`, `eyehigh`, `eyelow`).
//!
//! Where the engine adds those clips to the pose, this reads their keys and adds them itself, to the
//! bones after the animation has been written, the clips' play nodes not being in the creature's
//! graph. An additive clip's key is a turn in the bone's parent's frame, put on as `delta * pose`
//! (the sampler 0x00545020 through 0x008111E0, dev/ANIMATION.md "Additive and override clips"): on
//! the eyes, whose rest is a 120 degree turn, a delta on the other side turns them about another axis
//! (the eyes rolled up and aside, much white showing).
//!
//! The limit is one on the whole turn, blended by its axis (`limited`, ANIMATION.md "Clamp").
//!
//! Targets (automatic mode, 0x006CAD80), its slots tried in order, the first that is in front of the
//! creature and near enough: slot 1, a conversation's (no limit): at a line with no cut the speaker and
//! the controlled creature look at each other (ShowLine 0x0068E250, `SetLookAtTarget` 0x0069EAA0) until
//! the conversation ends; slot 3, a glance at the controlled creature within 5 m, from a decision made
//! every 1.5 to 4 s (70 % to look at it when not looking, half to keep looking when it was), which the
//! controlled creature makes none of. The attack target (slot 0) and slot 2 are not given yet.
//!
//! A creature a cut binds has its look-at put back to neutral and switched off (0x007F2460: 0x006CAB90,
//! `+0x16C = 0`), and on again, from neutral at a multiplier of 1, when it is let go (0x007F2800); in a
//! conversation that is at its end. Meanwhile only the cut's head tracking (action 28) turns it, toward
//! the eyes of the actor it names, and it holds where it was left between. The frame it turns from is the actor's as the
//! cut has it now: each step of an actor with a head tracking (0x007D8610 → 0x007D0850) hands the look-at the actor's
//! current place and orientation (0x007D07A0 → 0x006CA040: +0xE0 and +0x100, the reference +0xF0 their product with
//! +0x110), whatever its realign flags, which change only +0x110 (#348: a facing kept from the conversation's first cut
//! turned Gorim's head away from the hero in the next).

use crate::conversation::cutscene::{Acting, Cutscenes};
use crate::conversation::dialogue::Dialogue;
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::app::AnimationSystems;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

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
/// The height of a creature's eyes over its feet, where the engine takes the midpoint of its eye bones
/// (0x006A1BF0).
const EYE_HEIGHT: f32 = 1.6;

/// A creature's look-at: its clips' keys, where it looks, and its glances.
#[derive(Component)]
pub struct LookAt {
    head: Clips,
    eyes: Clips,
    head_part: Part,
    eyes_part: Part,
    /// The object a conversation has it look at (slot 1), the one it glances at (slot 3), and the
    /// milliseconds to its next glance decision.
    talk: Option<u32>,
    target: Option<u32>,
    next: f32,
    /// Whether a cut has bound it, its look-at off until it is let go, and the start of the cut's head
    /// tracking it follows.
    bound: bool,
    track: Option<f32>,
    /// Whether the look-at is on (the engine's mode 1; mode 0 does nothing, LookAt::Apply 0x006CA990): a command's end
    /// puts it off when the current animation has DisableLookAt and on otherwise (`CCCreature::ResumeLookAt` 0x006A0040), and
    /// the commands ended on the creature it has seen.
    on: bool,
    /// Whether a conversation had it as a participant last frame (~Conversation resumes each, 0x007F1040).
    in_conv: bool,
    /// Whether it had a target last frame, for the multiplier drawn as one is acquired or lost.
    had: bool,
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
            let clip = crate::creature::anim::read_clip(install, &file).ok()?;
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
        talk: None,
        target: None,
        next: 0.0,
        bound: false,
        track: None,
        on: true,
        in_conv: false,
        had: false,
        multiplier: 1.0,
        rng: seed | 1,
        written: HashMap::default(),
    })
}

#[cfg(test)]
impl crate::creature::figure::Holds for LookAt {
    fn held(&self) -> Vec<Entity> {
        [&self.head, &self.eyes]
            .into_iter()
            .flat_map(|c| c.set.iter().flatten().map(|(bone, _)| *bone))
            .chain(self.written.keys().copied())
            .collect()
    }
}

#[cfg(test)]
impl LookAt {
    /// A look-at whose head clips key these bones, for the tests of the systems that read a figure.
    pub fn for_test(bones: &[Entity]) -> Self {
        let keyed = |bones: &[Entity]| -> Keyed {
            bones
                .iter()
                .map(|b| (*b, vec![(0.0, Quat::IDENTITY), (1.0, Quat::from_rotation_z(0.2))]))
                .collect()
        };
        let clips = |bones: &[Entity]| Clips {
            set: [keyed(bones), keyed(bones), keyed(bones)],
            length: 1.0,
        };
        Self {
            head: clips(bones),
            eyes: clips(&[]),
            head_part: Part {
                speed: -1.0,
                ..Part::default()
            },
            eyes_part: Part {
                speed: -1.0,
                ..Part::default()
            },
            talk: None,
            target: None,
            next: 0.0,
            bound: false,
            track: None,
            on: true,
            in_conv: false,
            had: false,
            multiplier: 1.0,
            rng: 7,
            written: HashMap::default(),
        }
    }
}

impl LookAt {
    /// The next of the creature's random numbers, 0 to 1.
    /// The look-at put back to neutral, as a creature's death hook does (`SEffectsHolder_OnDeath` 0x006B3620, for a SimulateDeath's
    /// holder): no conversation partner, no glance, no cut's tracking, both parts looking straight ahead and none turning.
    pub fn neutral(&mut self) {
        self.talk = None;
        self.target = None;
        self.track = None;
        self.had = false;
        self.head_part = Part {
            yaw: 0.0,
            pitch: 0.0,
            speed: -1.0,
        };
        self.eyes_part = Part {
            yaw: 0.0,
            pitch: 0.0,
            speed: -1.0,
        };
    }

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

/// A yaw and a pitch as one turn, yaw about z then pitch about x (0x004EE200).
fn turn_of((yaw, pitch): (f32, f32)) -> Quat {
    Quat::from_euler(EulerRot::ZXY, yaw, pitch, 0.0)
}

/// The target (yaw, pitch) limited as the controller limits its target quaternion (`PartLookAtController::Update`
/// 0x007F53E0, 0x007F5456 to 0x007F54E9; lib-agent-2, DAOLib dev/ANIMATION.md "Clamp"): one limit on the whole
/// rotation's angle, `a * MaxAllowedYaw + (1 - a) * MaxAllowedPitch`, where `a` is |z| of the normalised cross product
/// of the neutral and the target direction (the constant at 0x00C11C80 is (0, 0, 1)), so a turn about the vertical
/// takes the yaw limit, one about a horizontal axis the pitch limit and a slanted one the blend. A rotation whose
/// |w| is under cos(limit / 2) is rebuilt about its own axis at the limit (0x004CBC40); there are no separate yaw and
/// pitch clamps. INFERRED (#169): that the direction crossed with the target's is the neutral forward (+y), the
/// quaternion being relative to the creature's facing.
fn limited(target: (f32, f32), limits: &Limits) -> (f32, f32) {
    let q = turn_of(target);
    let axis = Vec3::Y.cross(q * Vec3::Y).normalize_or_zero();
    let a = axis.z.abs();
    let limit = (a * limits.yaw.to_radians() + (1.0 - a) * limits.pitch.to_radians()).min(std::f32::consts::PI);
    if q.w.abs() >= (limit / 2.0).cos() {
        return target;
    }
    let about = Vec3::new(q.x, q.y, q.z).normalize_or_zero() * q.w.signum();
    let rebuilt = Quat::from_axis_angle(about, limit);
    let (yaw, pitch, _) = rebuilt.to_euler(EulerRot::ZXY);
    (yaw, pitch)
}

/// A part turned toward a target (yaw, pitch) as `PartLookAtController::Update` does: the target
/// limited to what the part may turn, the speed from the angle left (rising only while the turn
/// lasts), a step that reaches the target snapping to it.
fn turn(part: &mut Part, target: (f32, f32), limits: &Limits, multiplier: f32, dt: f32) {
    let (yaw, pitch) = limited(target, limits);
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
            // Each clip's delta on the left of what is there (0x008111E0: Q = slerp(I, q, w) * Q).
            let delta = Quat::IDENTITY.slerp(sample(keys, time), weight);
            let entry = out.entry(*bone).or_insert(Quat::IDENTITY);
            *entry = delta * *entry;
        }
    }
    out.into_iter().collect()
}

/// The conversation's pair at a line with no cut: its speaker and the controlled creature, each the
/// other's slot 1 (ShowLine 0x0068E60A-0x0068E6EB; the controlled creature is 0x0068D270's).
fn talk_pair(dialogue: Option<&Dialogue>, world: &ScriptWorld, player: u32) -> Option<(u32, u32)> {
    let dialogue = dialogue?;
    let (_, _, line, _) = dialogue.current_line()?;
    if line.cutscene {
        return None;
    }
    Some((dialogue.speaker(world)?, player))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn look_at(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    dialogue: Option<Res<Dialogue>>,
    cutscenes: Option<Res<Cutscenes>>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut LookAt)>,
    creatures: Query<(Option<&ScriptObject>, Has<Acting>)>,
    install: Option<Res<crate::world::level::Install>>,
    mut performers: Query<(&mut crate::scripting::performer::Performer, &ClipSet)>,
    controlled: Query<&ScriptObject, With<crate::movement::follow::Controlled>>,
    mut bones: Query<&mut Transform, Without<LookAt>>,
) {
    let dt = time.delta_secs().min(0.1);
    let leader = controlled.iter().next().map(|o| o.0);
    // The creature the glances go to: the controlled one (0x005D5CA0), the hero where none is.
    let player = leader.unwrap_or_else(|| world.0.hero());
    let talking = dialogue.as_ref().is_some_and(|d| d.is_playing());
    let pair = talk_pair(dialogue.as_deref(), &world, player);
    // A cut's head tracking, by the entity that tracks: the action and where the actor it looks at has its eyes.
    let tracks: HashMap<Entity, (crate::conversation::cutscene::Headtrack, Option<Vec3>)> = cutscenes
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .map(|p| p.headtracks())
        .unwrap_or_default()
        .into_iter()
        .map(|(entity, track, target)| {
            let eyes = target.and_then(|t| bones.get(t).map(|b| b.translation).ok());
            (entity, (track, eyes.map(|p| p + Vec3::Z * EYE_HEIGHT)))
        })
        .collect();
    for (of, mut look) in &mut figures {
        // The creature the look-at is the figure's of: its place and facing, its object, whether a cut acts it.
        let entity = of.0;
        let (Ok((object, acting)), Ok(at)) = (creatures.get(entity), bones.get(entity).copied()) else {
            continue;
        };
        let object = object.map(|o| o.0);
        // The current animation's row, followed every frame; ResumeLookAt reads it (0x006A0040).
        let row = performers
            .get_mut(entity)
            .ok()
            .and_then(|(mut p, t)| p.current_row(t.main()));
        // ResumeLookAt (0x006A0040): the animation's DisableLookAt puts the look-at to neutral and off
        // (ResetToNeutralNoRestart 0x006CAB40); otherwise it goes on (CCreatureAnimController::Resume 0x006CAB00, which
        // does nothing in mode 1 or 2). Run where the engine runs it: a command's end (EndShared 0x00746900), the end of a
        // conversation for each participant (Conversation::~Conversation 0x007F1040) and a cut's letting go
        // (Conversation::ReleaseLookAt 0x007F2800).
        let mut resume = false;
        if let Some(o) = object {
            resume |= world.0.commands_ended.contains(&o);
        }
        // A script's or a paralysis's request (SetLookAtEnabled; SetAnimationPaused): off at neutral, or resumed.
        let mut disabled = false;
        if let Some(o) = object {
            for &(_, enabled) in world.0.look_at_asked.iter().filter(|(who, _)| *who == o) {
                disabled = !enabled;
                resume |= enabled;
            }
        }
        let dead = object.is_some_and(|o| world.0.creature_dead(o));
        let eye = at.translation + Vec3::Z * EYE_HEIGHT;
        let facing_now = at.rotation.to_euler(EulerRot::ZXY).0;
        // Slot 1: set at each line with no cut, cleared for every participant at the conversation's end
        // (0x007F108A).
        let was_talking = look.talk.is_some();
        match (pair, object) {
            (Some((speaker, other)), Some(me)) if me == speaker && other != speaker => look.talk = Some(other),
            (Some((speaker, other)), Some(me)) if me == other && other != speaker => look.talk = Some(speaker),
            _ if !talking => look.talk = None,
            _ => {}
        }
        resume |= was_talking && look.talk.is_none();
        // ~Conversation resumes each participant, not only those given slot 1 (0x007F1040).
        let in_conv = talking && (look.talk.is_some() || look.in_conv);
        resume |= look.in_conv && !talking;
        look.in_conv = in_conv;
        if disabled {
            look.on = false;
            look.eyes_part = Part {
                speed: -1.0,
                ..Part::default()
            };
            look.head_part = look.eyes_part;
        }
        // Bound by a cut: back to neutral at once and off (0x007F2460, once in a conversation); let go (the cut
        // over, and its conversation): on again from neutral at a multiplier of 1 (0x007F2800).
        if acting && !look.bound {
            look.bound = true;
            look.track = None;
            look.eyes_part = Part {
                speed: -1.0,
                ..Part::default()
            };
            look.head_part = look.eyes_part;
        } else if look.bound && !acting && !talking {
            look.bound = false;
            look.track = None;
            look.multiplier = 1.0;
            look.had = false;
            look.eyes_part = Part {
                speed: -1.0,
                ..Part::default()
            };
            look.head_part = look.eyes_part;
            // ResetToNeutral leaves it on, then ResumeLookAt follows.
            look.on = true;
            resume = true;
        }
        if resume && let (Some(install), Some(row)) = (install.as_deref(), row) {
            if crate::scripting::performer::disables_look_at(&install.0, row) {
                look.on = false;
                look.eyes_part = Part {
                    speed: -1.0,
                    ..Part::default()
                };
                look.head_part = look.eyes_part;
            } else {
                look.on = true;
            }
        } else if resume {
            look.on = true;
        }
        // The frame it turns from, bound or not, is the creature's facing now (0x007D0850 each step of a cut's head
        // tracking: +0x100 the actor's orientation). Inferred: the realign offset (+0x110, 0x006CA450's fifth output or
        // 0x004CC020's constant) taken as no turn.
        let facing = facing_now;
        // The yaw from the creature's facing and the pitch to a point.
        let angles = |p: Vec3| {
            let d = p - eye;
            let yaw = (f32::atan2(-d.x, d.y) - facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            (yaw, f32::atan2(d.z, d.truncate().length()))
        };
        let mut hold = false;
        // A cut's head tracking begins with a Resume (0x007D0D00), whatever the last row disabled.
        if look.bound && acting && tracks.get(&entity).is_some_and(|(t, _)| look.track != Some(t.start)) {
            look.on = true;
        }
        let aim = if !look.on {
            // Off (mode 0): LookAt::Apply does nothing, the parts at neutral.
            hold = true;
            None
        } else if look.bound {
            // A cut's head tracking (0x007D0D00): from its start the look-at is on again (Resume) at the action's
            // speed as its multiplier, toward the target actor's eyes with no test of distance or side; with no
            // target, toward neutral. With none live it holds where it is, the creature's own update being off.
            match acting.then(|| tracks.get(&entity)).flatten() {
                Some(&(track, eyes)) => {
                    if look.track != Some(track.start) {
                        look.track = Some(track.start);
                        look.multiplier = track.speed;
                    }
                    eyes.map(angles)
                }
                None => {
                    hold = true;
                    None
                }
            }
        } else if dead {
            None
        } else {
            // The glance decision: every 1.5 to 4 s, 70 % to look at the player when not looking, and half to go
            // on looking when looking; the controlled creature has none.
            look.next -= dt * 1000.0;
            if leader.is_some() && leader == object {
                look.target = None;
            } else if look.next <= 0.0 {
                let roll = look.random() * 100.0;
                let looking = look.target == Some(player);
                let want = if looking { roll < 35.0 } else { roll < 70.0 };
                look.target = want.then_some(player);
                look.next = 1500.0 + look.random() * 2500.0;
            }
            // The slots in order, the first whose object is near enough (slot 1 with no limit, slot 3 within 5 m)
            // and in front of the creature (a positive dot with its forward axis, 0x008D8B60).
            let aim = [(look.talk, f32::INFINITY), (look.target, 5.0)]
                .into_iter()
                .filter_map(|(id, limit)| {
                    let t = world.0.get(id.filter(|&t| Some(t) != object)?)?;
                    let p = Vec3::from_array(t.position) + Vec3::Z * EYE_HEIGHT;
                    (p.distance(eye) <= limit).then(|| angles(p))
                })
                .find(|(yaw, _)| yaw.abs() < std::f32::consts::FRAC_PI_2);
            // The multiplier on the turn speeds, drawn as a target is acquired (0.75 to 1) or lost (0.4 to 0.6,
            // globals rows 3 to 6).
            if aim.is_some() != look.had {
                let r = look.random();
                look.multiplier = if aim.is_some() { 0.75 + r * 0.25 } else { 0.4 + r * 0.2 };
            }
            look.had = aim.is_some();
            aim
        };
        let target = aim.map_or((0.0, 0.0), |(yaw, pitch)| {
            (
                yaw.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
                pitch.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
            )
        });
        let multiplier = look.multiplier;
        let look = &mut *look;
        if !hold {
            // The parts in the engine's order, the head before the eyes (0x006CA990), each handed what the one
            // before left: the target times the conjugate of where that part now is (0x006CA150), so the eyes
            // turn only by what the head does not.
            turn(&mut look.head_part, target, &HEAD, multiplier, dt);
            let rest = turn_of(target) * turn_of((look.head_part.yaw, look.head_part.pitch)).conjugate();
            let (yaw, pitch, _) = rest.to_euler(EulerRot::ZXY);
            turn(&mut look.eyes_part, (yaw, pitch), &EYES, multiplier, dt);
        }
        let mut deltas_now = deltas(&look.head, &look.head_part);
        deltas_now.extend(deltas(&look.eyes, &look.eyes_part));
        for (bone, delta) in deltas_now {
            let Ok(mut transform) = bones.get_mut(bone) else {
                continue;
            };
            // The animation wrote the bone anew, or did not: where it still holds what was written
            // last, the delta that was is taken off first.
            let base = match look.written.get(&bone) {
                Some((out, last)) if transform.rotation == *out => last.inverse() * *out,
                _ => transform.rotation,
            };
            let out = delta * base;
            transform.rotation = out;
            look.written.insert(bone, (out, delta));
        }
    }
    // What was asked this frame is seen (drained without waking what watches the world).
    let asked = world.bypass_change_detection();
    asked.0.commands_ended.clear();
    asked.0.look_at_asked.clear();
}

#[cfg(test)]
mod clamp_tests {
    use super::*;

    fn angle_of(t: (f32, f32)) -> f32 {
        2.0 * turn_of(t).w.abs().clamp(0.0, 1.0).acos()
    }

    /// A turn about the vertical takes the yaw limit, one about a horizontal axis the pitch limit, a slanted one the blend.
    #[test]
    fn the_limit_blends_by_the_axis() {
        let (yaw, pitch) = (HEAD.yaw.to_radians(), HEAD.pitch.to_radians());
        let vertical = limited((1.5, 0.0), &HEAD);
        assert!(
            (angle_of(vertical) - yaw).abs() < 1e-3,
            "vertical: {}",
            angle_of(vertical)
        );
        let horizontal = limited((0.0, 1.0), &HEAD);
        assert!(
            (angle_of(horizontal) - pitch).abs() < 1e-3,
            "horizontal: {}",
            angle_of(horizontal)
        );
        let slanted = limited((1.0, 1.0), &HEAD);
        let angle = angle_of(slanted);
        assert!(angle > pitch + 1e-3 && angle < yaw - 1e-3, "slanted: {angle}");
        // Inside the limit nothing changes.
        assert_eq!(limited((0.1, 0.05), &HEAD), (0.1, 0.05));
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{change_shape, dangling, draw};

    /// The look-at turns the bones of the figure it is a component of, through shape changes: the new figure's turns its own,
    /// and no list on the creature is left holding the old.
    #[test]
    fn a_look_at_runs_through_shape_changes() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ScriptWorld>()
            .add_systems(Update, look_at);
        let creature = app.world_mut().spawn(Transform::IDENTITY).id();
        let mut drawn = draw(app.world_mut(), creature, false);
        for frame in 0..8 {
            if frame == 3 || frame == 5 {
                drawn = change_shape(app.world_mut(), creature, frame == 5);
            }
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(16));
            app.update();
            let head = app.world().get::<Transform>(drawn.bones[0]).unwrap().rotation;
            assert!(head != Quat::IDENTITY, "frame {frame}: the head is turned by the clip");
        }
        assert!(dangling(app.world_mut()).is_empty());
    }
}
