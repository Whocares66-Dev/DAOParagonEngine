//! The attack command's host (DAOLib dev/COMBAT.md, "The attack command"). The command's rule is core's
//! (`paragon_core::swing::carry_out`: the approach, the draw, the turn, COMMAND_PENDING, the swing or the shot and its
//! end); what it asks of the attacker's body and of the scene is answered here, over the carriers' shared host
//! (abilities.rs's `Host`): the swing's clip picked from table 104 and played, the root motions a lunge and a side turn
//! attack ask for, the arrow shown at the hand and heard as it leaves. A shot's arrow flies as its own object once loosed
//! (`fly_arrows`, core's rule too), drawn and heard through `Arrows`. A swing whose clip file cannot be opened has no
//! event 1 to land at, so its impact comes at `IMPACT_AT` of the swing (swing.rs; the engine's is the clip's animation
//! event 1, which every shipped swing clip has).

use super::abilities::{Caster, Host};
use super::install_data::InstallData;
use super::performer::{BLEND, Performer, TABLE_ANIMATIONS};
use super::{ScriptCache, ScriptTrace, ScriptWorld, with_functions};
use crate::creature::clipset::ClipSet;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::World;
use paragon_core::swing::Shot;
use paragon_core::swing::carry_out::AttackHost;
use std::time::Duration;

// The rules and the state are paragon-core's (`approach`, `swing`); these names stay for the app's other files.
pub(super) use paragon_core::approach::TIMEOUT;
pub(crate) use paragon_core::approach::{fighting, is_in_combat, quick_stall};
pub use paragon_core::swing::SwingEvents;
pub(super) use paragon_core::swing::{AttackState, CombatAnimTable};

/// The combat animation table (table 104) as the install has it, read once (`CombatAnimTable::Load` 0x00A3B240 runs once, in
/// the sub-action handler's constructor).
pub fn combat_anims(install: &daolib_sys::Index) -> &'static CombatAnimTable {
    static TABLE: std::sync::OnceLock<CombatAnimTable> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| CombatAnimTable::load(&super::install_data::InstallData::new(install, None)))
}

/// The rows a creature is given clips for, for its swings: those the table's hit, miss and backstab rows play, and the side
/// turn attacks'.
pub fn swings(install: &daolib_sys::Index) -> &'static [i32] {
    static ROWS: std::sync::OnceLock<Vec<i32>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        // And the side turn attacks' (`AttackPendingTurn` 0x007A3440: 179 and 180), which are swings with their own events.
        let mut rows = combat_anims(install).swing_animations();
        rows.extend([paragon_core::PENDING_TURN_RIGHT, paragon_core::PENDING_TURN_LEFT]);
        rows
    })
}

/// A swing clip's events: when the blow lands (1 AttackImpact) and when its target reacts (2
/// AttackImpactReaction), seconds into the clip. Every `mh_c.*_atk_v*` clip has event 1, the two-handers' too
/// (tw_atk_v1 to v3 at 1.27, 1.20, 1.07 s, sw_atk_v1 and v2 at 0.97 and 1.20: lib-agent-2, cbt-ev Q4, which corrects
/// ANIMATION.md); the half-swing stand-in is only for a clip whose file cannot be read.
pub fn swing_events(install: &daolib_sys::Index, file: &str) -> SwingEvents {
    let _phase = daolib_sys::profile::phase("swing_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    SwingEvents::of(events.iter().map(|e| (e.id, e.time, e.text.as_str())))
}

/// Whether a use sees its target (`Combat::LineOfSight`, 0x0067C750), shared by a ranged attack's approach (sub-action 15),
/// a projectile ability's (the same sub-action, its flag 7), their shot and aim steps and a placeable's use: the ray
/// `paragon_core::attack_sight_ray` gives (to a creature its eye to eye, mask 0x24; to a placeable its strike point, mask 4 or
/// 0x24 for an area transition), cast over the level's collision with the target ignored. None (an object gone, or the user
/// in no area) is not seen; clear where the level has no collision.
pub(super) fn shot_sight(
    ground: Option<&crate::movement::ground::Ground>,
    ray: Option<paragon_core::SightRay>,
    target: u32,
) -> bool {
    ground.is_none_or(|g| {
        ray.is_some_and(|r| g.attack_sight(r.from.to_array(), r.to.to_array(), target, r.end.to_array(), r.mask))
    })
}

/// A root motion an attack asks for, put on the creature once the frame's commands are done (commands.rs).
pub(super) enum MotionAsk {
    /// A swing's lunge to the attacker's ring place (`paragon_core::swing_lunge`), its root motion at the swing clip's rate.
    Lunge { object: u32, to: Vec3, rate: f32 },
    /// A clip played with an animation placement (`ApplyAnimationPlacement` 0x007A3370): the side turn attack's yaw.
    Placed {
        object: u32,
        row: i32,
        seconds: f32,
        placement: paragon_core::sync::Placement,
    },
    /// The partner's opposite-side clip an interaction's step plays on it (`InteractWithObject` 0x007A6EA0 through
    /// `PlayClipWithPlacement` 0x007A6C10, placed only for a non-initiator in phase 0).
    PartnerClip {
        object: u32,
        row: i32,
        looping: bool,
        placement: Option<paragon_core::sync::Placement>,
    },
}

impl MotionAsk {
    pub(super) fn object(&self) -> u32 {
        match self {
            Self::Lunge { object, .. } | Self::Placed { object, .. } | Self::PartnerClip { object, .. } => *object,
        }
    }
}

/// What an attack needs of the frame besides the attacker's own components.
pub(super) struct Attacking<'a> {
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
    pub(super) now: f32,
    /// The frame's milliseconds, the creature's own (`Time`).
    pub(super) ms: f32,
    pub(super) grid: Option<&'a mut crate::movement::walk::Grid>,
    pub(super) world: &'a mut ScriptWorld,
    pub(super) install: &'a daolib_sys::Index,
    pub(super) cache: &'a mut ScriptCache,
    pub(super) talks: Option<&'a crate::conversation::dialogue::Talks>,
    pub(super) trace: &'a mut ScriptTrace,
    pub(super) log: bool,
    /// The projectiles' sounds of the frame, written once the creatures are done.
    pub(super) shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    /// The arrows of the frame, for their drawing (arrows.rs).
    pub(super) arrows: &'a mut Vec<crate::render::arrows::ArrowSeen>,
    /// The root motions asked for this frame ([`MotionAsk`]).
    pub(super) motions: &'a mut Vec<MotionAsk>,
}

impl Attacking<'_> {
    /// One frame of a creature's attack (core's `AttackState::carry_out`), this frame and `body` its host. The state is
    /// the performer's between frames and the rule's own while it runs.
    pub(super) fn carry_out(&mut self, object: u32, body: &mut Body<'_>) {
        let Some(state) = body.performer.attack.take() else {
            return;
        };
        let mut attacker = Caster {
            at: body.at,
            tree: None,
            walker: &mut *body.walker,
            performer: Some(&mut *body.performer),
            player: Some(&mut *body.player),
            transitions: Some(&mut *body.transitions),
        };
        let mut host = Host {
            ground: self.ground,
            now: self.now,
            ms: self.ms,
            grid: self.grid.as_deref_mut(),
            install: self.install,
            talks: self.talks,
            trace: &mut *self.trace,
            log: self.log,
            body: &mut attacker,
            own: Shown {
                shots: &mut *self.shots,
                arrows: &mut *self.arrows,
                motions: &mut *self.motions,
            },
        };
        let left = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            state.carry_out(f, &mut host, object)
        });
        body.performer.attack = left;
    }

    /// The shooter's arrows away, each a frame of its flight (0x007E9170, DAOLib dev/COMBAT.md:152): it re-reads its aim, moves
    /// toward it at the flight's speed and sweeps the step (0x007E8C10, `paragon_core::Flying::update`); a stop makes the
    /// swing's hits BLOCKED and the impact comes at once, at the hit point. At the planned impact an arrow not yet there
    /// finishes its path. A miss flies on to its far point until something stops it (its impact) or it passes 1000 m (none,
    /// 0x007E9630). The command that shot it has nothing to do with it any more.
    pub(super) fn fly_arrows(&mut self, object: u32, performer: &mut Performer) {
        let now = self.now;
        let mut away = std::mem::take(&mut performer.arrows_away);
        let data = InstallData::new(self.install, self.talks);
        let mut functions = paragon_core::Functions::new(&mut self.world.0);
        functions.data = Some(&data);
        let mut host = Arrows {
            ground: self.ground,
            trace: &mut *self.trace,
            log: self.log,
            shots: &mut *self.shots,
            arrows: &mut *self.arrows,
        };
        paragon_core::swing::fly_arrows(&mut functions, &mut host, &mut away, object, now);
        performer.arrows_away.append(&mut away);
    }
}

/// What the arrows' flight (core's `swing::fly_arrows`) asks of its host: the level's ray, the frame's arrows for their
/// drawing and the projectiles' sounds.
struct Arrows<'a> {
    ground: Option<&'a crate::movement::ground::Ground>,
    trace: &'a mut ScriptTrace,
    log: bool,
    shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    arrows: &'a mut Vec<crate::render::arrows::ArrowSeen>,
}

impl paragon_core::swing::ArrowsHost for Arrows<'_> {
    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    fn arrow_ray(
        &self,
        from: paragon_core::math::Vec3,
        to: paragon_core::math::Vec3,
        mask: u32,
    ) -> Option<(paragon_core::math::Vec3, paragon_core::Struck)> {
        self.ground
            .and_then(|g| g.arrow_ray(from.to_array(), to.to_array(), mask))
            .map(|(at, struck)| (paragon_core::math::Vec3::from_array(at), struck))
    }

    fn seen(
        &mut self,
        shooter: u32,
        shot: &Shot,
        before: paragon_core::math::Vec3,
        at: paragon_core::math::Vec3,
        aim: paragon_core::math::Vec3,
        sight: paragon_core::swing::ArrowSight,
    ) {
        let at = at.glam();
        // The way the arrow points is its flight's own (core's `Flying::heading`: `CProjectile::UpdateFlying` 0x007E9170
        // turns the model along its velocity each update that does not end the flight, and it stays so after). An arrow
        // brought to its target before it ever flew has none: the exe's still has the rotation of the node it was held at
        // (`CProjectile::Launch` 0x007E80E0), which is not posed here, and the drawing points it along its step, else
        // toward its aim.
        let flown = shot.arrow.map(|a| a.heading().glam()).filter(|h| *h != Vec3::ZERO);
        let heading = flown
            .or_else(|| (at - before.glam()).try_normalize())
            .or_else(|| (aim.glam() - at).try_normalize())
            .unwrap_or(Vec3::Y);
        let phase = match sight {
            paragon_core::swing::ArrowSight::Arrived { target, kept, hook } => {
                crate::render::arrows::ArrowPhase::Arrived {
                    at,
                    heading,
                    target,
                    kept,
                    hook,
                }
            }
            paragon_core::swing::ArrowSight::Flying => crate::render::arrows::ArrowPhase::Flying { at, heading },
        };
        self.arrows.push(crate::render::arrows::ArrowSeen {
            shooter,
            key: shot.key,
            row: shot.row,
            phase,
        });
    }

    fn met_wall(&mut self, shooter: u32, target: u32, row: i32, at: paragon_core::math::Vec3, surface: i32) {
        self.shots.push(crate::audio::creature_sound::ProjectileSound {
            shooter,
            target,
            row,
            phase: crate::audio::creature_sound::ProjectilePhase::Wall { at: at.glam(), surface },
        });
    }

    fn arrived(&mut self, shooter: u32, target: u32, row: i32, hit: bool) {
        self.shots.push(crate::audio::creature_sound::ProjectileSound {
            shooter,
            target,
            row,
            phase: crate::audio::creature_sound::ProjectilePhase::Arrived { hit },
        });
    }
}

/// What an attack's own questions need of the frame beside the carriers' host: where its arrows are shown and heard, and
/// where its root motions are asked.
pub(super) struct Shown<'a> {
    shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    arrows: &'a mut Vec<crate::render::arrows::ArrowSeen>,
    motions: &'a mut Vec<MotionAsk>,
}

impl Host<'_, '_, Shown<'_>> {
    /// The attacker's performer: an attack is carried out only for a creature that has one (its state is kept there
    /// between frames, commands.rs), with its player and its clips.
    fn performer(&self) -> &Performer {
        match self.body.performer.as_deref() {
            Some(performer) => performer,
            None => unreachable!("an attacker has a performer"),
        }
    }

    /// The attacker's own components, as the other commands' steps take them.
    fn attacker(&mut self) -> Body<'_> {
        let body = &mut *self.body;
        match (
            body.performer.as_deref_mut(),
            body.player.as_deref_mut(),
            body.transitions.as_deref_mut(),
        ) {
            (Some(performer), Some(player), Some(transitions)) => Body {
                performer,
                player,
                transitions,
                at: body.at,
                walker: &mut *body.walker,
            },
            _ => unreachable!("an attacker has a performer"),
        }
    }
}

impl AttackHost for Host<'_, '_, Shown<'_>> {
    fn stop_movement(&mut self) {
        self.body.walker.stop_movement(true);
    }

    fn stand_at_end(&mut self) {
        self.attacker().stand();
    }

    fn pause_at_end(&mut self) {
        self.attacker().stand_blended(PAUSE_ROW);
    }

    fn play_at(&mut self, row: i32, speed: f32, fade: Option<f32>) {
        let Body {
            performer,
            player,
            transitions,
            ..
        } = self.attacker();
        if let Some(&(node, _)) = performer.clips.get(&row) {
            let fade = fade.map_or(BLEND, Duration::from_secs_f32);
            transitions.play(player, row, node, fade).set_speed(speed);
        }
    }

    fn play_pause(&mut self) {
        let Body {
            performer,
            player,
            transitions,
            ..
        } = self.attacker();
        transitions.play(player, PAUSE_ROW, performer.pause, BLEND).repeat();
    }

    fn swing_events(&self, row: i32) -> Option<SwingEvents> {
        let performer = self.performer();
        let (node, _) = performer.clips.get(&row).copied()?;
        performer.swing_events.get(&node).cloned()
    }

    fn pick_swing(&mut self, random: &mut paragon_core::random::Randoms, result: i32, mask: u8) -> i32 {
        let table = combat_anims(self.install);
        let Body { performer, .. } = self.attacker();
        performer.pick_swing(table, result, mask, random)
    }

    fn built_dual_wield(&self) -> bool {
        self.performer().dual_wield
    }

    fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32 {
        use paragon_core::Data;
        let install = self.install;
        let data = InstallData::new(install, self.talks);
        let tree = super::approach::clip_tree_of(world, object);
        let clips = &self.performer().clips;
        // A row the creature's trees lack but which has an AnimName is -1 s (0x00A5F7FB, core's `get_node_length_by_id`), not 0.
        let node = |r: i32| -> i32 {
            let seconds = clips.get(&r).map(|c| c.1).or_else(|| {
                tree.as_ref()
                    .and_then(|t| data.animation_length(t.appearance, t.gender, r))
            });
            let named = data
                .m2da_string(TABLE_ANIMATIONS, "AnimName", r, "")
                .is_some_and(|n| !n.is_empty());
            paragon_core::animation::get_node_length_by_id(r, seconds, named)
        };
        let looping = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", r, "").unwrap_or(0) & 1 != 0;
        let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
        let file = |r: i32| {
            tree.as_ref()
                .and_then(|t| super::performer::tree_file(install, t, clips.trees(), r))
        };
        paragon_core::movement::ms_seconds(paragon_core::animation::animation_step_length(
            &paragon_core::animation::StepRows {
                length_ms: &node,
                has_node: &|r| clips.contains_key(&r),
                loops: &looping,
                transition_to: &next,
                event_ms: &|r, id| file(r).and_then(|f| super::performer::clip_event_ms(install, &f, id as u32)),
                killer: paragon_core::killer_rows(world, object),
            },
            row,
        ))
    }

    fn lunge(&mut self, object: u32, to: paragon_core::math::Vec3, rate: f32) {
        self.own.motions.push(MotionAsk::Lunge {
            object,
            to: to.glam(),
            rate,
        });
    }

    fn placed(&mut self, object: u32, row: i32, seconds: f32, placement: paragon_core::sync::Placement) {
        self.own.motions.push(MotionAsk::Placed {
            object,
            row,
            seconds,
            placement,
        });
    }

    fn evade(&mut self, target: u32) {
        let Body { performer, .. } = self.attacker();
        performer.evade_for = Some(target);
    }

    fn arrow_held(&mut self, shooter: u32, key: u32, row: i32) {
        self.own.arrows.push(crate::render::arrows::ArrowSeen {
            shooter,
            key,
            row,
            phase: crate::render::arrows::ArrowPhase::Held,
        });
    }

    fn arrow_launched(
        &mut self,
        shooter: u32,
        target: u32,
        row: i32,
        from: paragon_core::math::Vec3,
        to: paragon_core::math::Vec3,
        seconds: f32,
    ) {
        self.own.shots.push(crate::audio::creature_sound::ProjectileSound {
            shooter,
            target,
            row,
            phase: crate::audio::creature_sound::ProjectilePhase::Launched {
                from: from.glam(),
                to: to.glam(),
                seconds,
            },
        });
    }

    fn arrow_away(&mut self, arrow: paragon_core::swing::ArrowAway) {
        let Body { performer, .. } = self.attacker();
        performer.arrows_away.push(arrow);
    }
}

/// An attacker's own components for the frame.
pub(super) struct Body<'a> {
    pub(super) performer: &'a mut Performer,
    pub(super) player: &'a mut AnimationPlayer,
    pub(super) transitions: &'a mut ClipSet,
    pub(super) at: &'a Transform,
    pub(super) walker: &'a mut crate::world::level::Walker,
}

impl Body<'_> {
    /// The exe's stop (`Commands::EndShared` 0x00746A0C: `RequestStop` 0x00A63AC0 unless the keys drive it, `paragon_core::end_shared`),
    /// its pause playing where it was already standing; a walker that was moving goes to state 3 and the walk system plays its
    /// stop clip and then hands to the pause.
    pub(super) fn stand(&mut self) {
        self.walker.stop_movement(!self.walker.driven);
        if self.walker.motion == crate::movement::transition::Motion::Idle {
            let pause = self.performer.pause;
            self.transitions.play(self.player, PAUSE_ROW, pause, BLEND).repeat();
        }
    }

    /// Stopped where it is, the clip of row `row` played with the blend code -2.0: a fade over a fifth of the clip's
    /// length (CCCreature::Play 0x006AA7E0 through slot 44); the usual blend where the creature has no such clip.
    fn stand_blended(&mut self, row: i32) {
        self.walker.path.clear();
        self.walker.next = 0;
        let (row, (node, length)) = self
            .performer
            .clips
            .get(&row)
            .map_or((PAUSE_ROW, (self.performer.pause, 0.0)), |&clip| (row, clip));
        let blend = if length > 0.0 {
            Duration::from_secs_f32(length * 0.2)
        } else {
            BLEND
        };
        self.transitions.play(self.player, row, node, blend).repeat();
    }
}

/// The animation row of a creature's pause (anim_base row 1).
const PAUSE_ROW: i32 = 1;
