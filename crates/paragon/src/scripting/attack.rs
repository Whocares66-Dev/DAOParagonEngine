//! The attack command's host (DAOLib dev/COMBAT.md, "The attack command"). The command's rule is core's
//! (`paragon_core::game::swing::carry_out`: the steps of the approach, the preparation, the turn and the blow, run by the
//! creature's command step); what it asks of the attacker's body and of the scene is answered here, over the carriers'
//! shared host (abilities.rs's `Host`), built by the command step's host (commands.rs, `CommandHost::attacking`): the swing's clip picked from table 104 and played, the root motions a lunge and a side turn
//! attack ask for, the arrow heard as it leaves. A shot's arrow is its own world object from its load (core's
//! `game::effects::projectiles`), flown with every other projectile (abilities.rs's `abilities_frame`) and drawn by
//! render/arrows.rs. A swing whose clip file cannot be opened has no
//! event 1 to land at, so its impact comes at `IMPACT_AT` of the swing (swing.rs; the engine's is the clip's animation
//! event 1, which every shipped swing clip has).

use super::abilities::Host;
use super::performer::{BLEND, Performer};
use crate::creature::clipset::ClipSet;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::game::swing::carry_out::AttackHost;
use paragon_core::world::World;
use std::time::Duration;

// The rules and the state are paragon-core's (`approach`, `swing`); these names stay for the app's other files.
use paragon_core::game::swing::CombatAnimTable;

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
        rows.extend([
            paragon_core::game::combat::attack::turn_toward::PENDING_TURN_RIGHT,
            paragon_core::game::combat::attack::turn_toward::PENDING_TURN_LEFT,
        ]);
        rows
    })
}

/// Whether a use sees its target (`Combat::LineOfSight`, 0x0067C750), shared by a ranged attack's approach (sub-action 15),
/// a projectile ability's (the same sub-action, its flag 7), their shot and aim steps and a placeable's use: the ray
/// `paragon_core::game::combat::attack::line_of_sight::attack_sight_ray` gives (to a creature its eye to eye, mask 0x24; to a placeable its strike point, mask 4 or
/// 0x24 for an area transition), cast over the level's collision with the target ignored. None (an object gone, or the user
/// in no area) is not seen; clear where the level has no collision.
pub(super) fn shot_sight(
    ground: Option<&crate::movement::ground::Ground>,
    ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>,
    target: u32,
) -> bool {
    ground.is_none_or(|g| {
        ray.is_some_and(|r| g.attack_sight(r.from.to_array(), r.to.to_array(), target, r.end.to_array(), r.mask))
    })
}

/// A root motion an attack asks for, put on the creature once the frame's commands are done (commands.rs).
pub(super) enum MotionAsk {
    /// A swing's lunge to the attacker's ring place (`paragon_core::game::combat::attack::swing::swing_lunge`), its root motion at the swing clip's rate.
    Lunge { object: u32, to: Vec3, rate: f32 },
    /// A clip played with an animation placement (`ApplyAnimationPlacement` 0x007A3370): the side turn attack's yaw.
    Placed {
        object: u32,
        row: i32,
        seconds: f32,
        placement: paragon_core::game::sync::Placement,
    },
    /// The partner's opposite-side clip an interaction's step plays on it (`InteractWithObject` 0x007A6EA0 through
    /// `PlayClipWithPlacement` 0x007A6C10, placed only for a non-initiator in phase 0), at the blend core chose.
    PartnerClip {
        object: u32,
        row: i32,
        blend: paragon_core::game::commands::animation::Blend,
        looping: bool,
        placement: Option<paragon_core::game::sync::Placement>,
    },
}

impl MotionAsk {
    pub(super) fn object(&self) -> u32 {
        match self {
            Self::Lunge { object, .. } | Self::Placed { object, .. } | Self::PartnerClip { object, .. } => *object,
        }
    }
}

/// What an attack's own questions need of the frame beside the carriers' host: where its arrows are heard, and where its
/// root motions are asked.
pub(super) struct Shown<'a> {
    pub(super) shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    pub(super) motions: &'a mut Vec<MotionAsk>,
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

    fn built_dual_wield(&self) -> bool {
        self.performer().dual_wield
    }

    fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32 {
        super::performer::stepping::step_seconds(self.install, self.talks, world, object, self.performer(), row)
    }

    fn lunge(&mut self, object: u32, to: paragon_core::math::Vec3, rate: f32) {
        self.own.motions.push(MotionAsk::Lunge {
            object,
            to: to.glam(),
            rate,
        });
    }

    fn placed(&mut self, object: u32, row: i32, seconds: f32, placement: paragon_core::game::sync::Placement) {
        self.own.motions.push(MotionAsk::Placed {
            object,
            row,
            seconds,
            placement,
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
}

/// An attacker's own components for the frame.
pub(super) struct Body<'a> {
    pub(super) performer: &'a mut Performer,
    pub(super) player: &'a mut AnimationPlayer,
    pub(super) transitions: &'a mut ClipSet,
    pub(super) walker: &'a mut crate::world::level::Walker,
}

impl Body<'_> {
    /// Stopped where it is, the clip of row `row` played with the blend code -2.0: a fade over a fifth of the clip's
    /// length (CCCreature::Play 0x006AA7E0 through slot 44); the usual blend where the creature has no such clip.
    pub(super) fn stand_blended(&mut self, row: i32) {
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
pub(super) const PAUSE_ROW: i32 = 1;
