//! Phase transitions, effect timing, and burst events.

use super::{VisualEffect, end};
use crate::render::vfx::{asset::EffectAsset, emitter::EmitterSim};
use bevy::prelude::*;
use paragon_core::rendering::visual_effect::clip::PhaseClip;
use paragon_core::rendering::visual_effect::phases::{
    ClipEnd, ClipLengths, EffectLife, Phase, PhaseChange, Stop, TreeClips,
};

/// The blend rate a phase's clip fades in at and the duration's fades out at (the float 3.0 at 0x00AE7130: 0x007E995C,
/// 0x007E99DF): weight units a second, the tween linear (`ModelAnimationTree::SetWeight` 0x00813740 sets it with
/// `WeightTween::SetLinear` 0x00815130, which keeps the rate over the weight's distance as the fraction a second that
/// `Update` 0x008151F0 steps by), so a whole fade from 0 to 1 takes a third of a second.
pub(super) const BLEND_RATE: f32 = 3.0;

/// An object's frame delta (core's `scene_object::frame_delta`, `Object::GetFrameDelta` 0x005502D0) from the animation
/// manager's two (`AnimationManager::Update` 0x0080E280, `GetFrameDelta` 0x00810340), as the frame's `FrameStep` left
/// them on the animation clock: the game step, 0 while the manager is paused (its byte +0x94: core's
/// `WorldClock::animation_pause`, which the world clocks' changes set), or for an object with the real clock's flag
/// 0x2000 (`real_clock`) the pause-independent step, which goes on. The object's own speed (+0x2E8) is the one its
/// constructor gives, which nothing changes.
pub(crate) fn object_delta(animation: &Time<crate::frame::Animation>, real_clock: bool) -> f32 {
    use paragon_core::rendering::scene_object::{ANIMATION_SPEED, PAUSE_ANIMATE, frame_delta};
    let flags = if real_clock { PAUSE_ANIMATE } else { 0 };
    frame_delta(
        flags,
        animation.delta_secs(),
        animation.context().pause_independent_secs(),
        ANIMATION_SPEED,
    )
}

/// The duration's clip fading out as the cessation's fades in.
#[derive(Clone, Copy)]
pub(crate) struct Leaving {
    pub(super) time: f32,
    pub(super) weight: f32,
}

/// The clips an effect's tree has and their lengths as its files give them, as core's phases take them.
fn tree_of(asset: &EffectAsset) -> (TreeClips, ClipLengths) {
    let has = std::array::from_fn(|at| asset.phases[at].is_some());
    let seconds = std::array::from_fn(|at| asset.phases[at].as_ref().map_or(0.0, |c| c.seconds));
    (TreeClips::new(has), ClipLengths::new(seconds))
}

/// The life of an effect of `asset` as it is placed, held or not (core's `EffectLife::placed`).
pub(crate) fn life_of(asset: &EffectAsset, held: bool) -> EffectLife {
    let (tree, lengths) = tree_of(asset);
    EffectLife::placed(tree, lengths, held)
}

/// The life of a model played while its owner lasts (core's `EffectLife::kept`).
pub(crate) fn kept_life_of(asset: &EffectAsset) -> EffectLife {
    let (tree, lengths) = tree_of(asset);
    EffectLife::kept(tree, lengths)
}

/// What `FitDurationToVisual` (0x0079FA70) makes of an effect's duration for its visual (core's
/// `ClipLengths::fitted_duration`, which works in the exe's whole milliseconds), in the seconds the host plays by.
pub(crate) fn fitted_duration(asset: &EffectAsset, duration_type: i32, duration: f32) -> Option<(i32, f32)> {
    let ms = paragon_core::ai::ai_slice::ms_of(duration) as i32;
    tree_of(asset)
        .1
        .fitted_duration(duration_type, ms)
        .map(|(kind, ms)| (kind, ms as f32 / paragon_core::ai::ai_slice::MS_PER_SECOND))
}

impl VisualEffect {
    /// Plays a change of phase core made: the clip entered from its start at no weight (`PlayPhaseAnimation`
    /// 0x007E9950), the duration's left fading out where core says (`FadeOutPhaseAnimation` 0x007E99D0), the others
    /// left behind stopped outright.
    fn enter(&mut self, change: PhaseChange) {
        if change.fade_duration {
            self.leaving = Some(Leaving {
                time: self.time,
                weight: self.weight,
            });
        }
        self.time = 0.0;
        self.phase_start_pending = true;
        self.weight = 0.0;
    }

    /// Release the picker clone's crust. Opening poses immediately skip the first phase (0x0076545C).
    /// Core's EffectLife owns both transitions and whether a playing effect can be started again.
    #[cfg(any(feature = "gui", test))]
    pub(crate) fn release_held(&mut self, immediate: bool) {
        if let Some(change) = self.life.start_held() {
            self.enter(change);
        }
        if immediate {
            self.advance_playback();
        }
    }

    #[cfg(any(feature = "gui", test))]
    pub(super) fn advance_playback(&mut self) {
        let change = self.life.advance();
        self.enter(change);
    }
}

/// A stop that is not immediate (`VfxManager::StopEffect` 0x0079E3E0, core's `EffectLife::stop`); the immediate one is
/// [`end`]. Whether the effect went.
pub(crate) fn stop(commands: &mut Commands, entity: Entity, effect: &mut VisualEffect) -> bool {
    match effect.life.stop() {
        Stop::PlaysOut => false,
        Stop::Entered(change) => {
            effect.enter(change);
            false
        }
        Stop::Destroyed => {
            end(commands, entity);
            true
        }
    }
}

/// A burst event's arming: the emitters core's `trigger_emitter_burst` (0x00549800) picks by their emit type and their
/// item's name are armed (their +0x410).
pub(super) fn arm_bursts(emitters: &mut [EmitterSim], asset: &EffectAsset, name: &str) -> bool {
    use paragon_core::rendering::visual_effect::clip::trigger_emitter_burst;
    let unarmed = emitters.iter_mut().filter(|sim| !sim.is_armed()).filter_map(|sim| {
        let item = &asset.effect.items[sim.item()];
        Some((sim, (item.emitter.as_ref()?.kind, item.name.as_str())))
    });
    let mut armed = false;
    for sim in trigger_emitter_burst(unarmed, name) {
        sim.arm_burst();
        armed = true;
    }
    armed
}

/// Advances `effect`'s temporary timer, fade weights, phase time, clip events, and phase transitions by `step`.
/// Returns `false` if the effect ended and was despawned.
pub(super) fn step_effect(commands: &mut Commands, entity: Entity, effect: &mut Mut<VisualEffect>, step: f32) -> bool {
    // An instant effect made temporary runs out (AgeEffect 0x007A0B9E, its end 0x007A0A90).
    if let Some(left) = effect.stop_after {
        let remaining = left - step;
        if remaining <= 0.0 {
            effect.stop_after = None;
            effect.removed = true;
            if stop(commands, entity, effect) {
                return false;
            }
        } else if remaining.to_bits() != left.to_bits() {
            effect.stop_after = Some(remaining);
        }
    }
    // A frame's weights move before its times (0x00546B90: 0x100, then 1), by the rate (0x008151F0); a clip at no
    // weight is out of the blend (0x008149D0).
    let blend = BLEND_RATE * step;
    let weight = (effect.weight + blend).min(1.0);
    if weight.to_bits() != effect.weight.to_bits() {
        effect.weight = weight;
    }
    if let Some(leaving) = effect.leaving {
        let time = leaving.time + step;
        let weight = leaving.weight - blend;
        if weight <= 0.0 {
            effect.leaving = None;
        } else if time.to_bits() != leaving.time.to_bits() || weight.to_bits() != leaving.weight.to_bits() {
            effect.leaving = Some(Leaving { time, weight });
        }
    }
    let before = effect.time;
    let time = before + step;
    if time.to_bits() != before.to_bits() {
        effect.time = time;
    }
    let state = effect.bypass_change_detection();
    let asset = &state.asset;
    let Some(clip) = clip_of_phase(asset, state.life.phase()) else {
        return true;
    };
    let mut armed = false;
    if step > 0.0 {
        // A wrap has already fired its time-zero events, even when it left the clock exactly at zero.
        let entering = std::mem::take(&mut state.phase_start_pending) && before == 0.0;
        for (at, name) in &clip.events {
            if (*at > before && *at <= time) || (entering && *at == 0.0) {
                armed |= arm_bursts(&mut state.emitters, asset, name);
            }
        }
    }
    if time >= clip.length {
        // The clip's end (the animation system's event 13), which core's phases answer
        // (`DestroyEffectIfFinished` 0x0079E3A0).
        match state.life.clip_ended() {
            ClipEnd::Loops => {
                // Wrap into `[0, clip.length)` so steps >= `clip.length` cannot leave time unbounded
                // (`ModelAnimationTree::Entry::Advance` 0x00811BE0 wraps playhead modulo one cycle).
                state.time = if clip.length > 0.0 {
                    state.time.rem_euclid(clip.length)
                } else {
                    0.0
                };
                // Events at the duration's start (and any event spanned by a full cycle) fire again.
                let full_cycle = step > 0.0 && step >= clip.length;
                for (at, name) in &clip.events {
                    if *at <= state.time || (full_cycle && *at <= clip.length) {
                        arm_bursts(&mut state.emitters, asset, name);
                    }
                }
            }
            // The clips a phase leaves behind stop outright (0x007EAC30); its own starts at the blend rate.
            ClipEnd::Entered(change) => {
                state.enter(change);
                state.weight = blend.min(1.0);
            }
            ClipEnd::Destroyed => {
                effect.set_changed();
                end(commands, entity);
                return false;
            }
        }
        effect.set_changed();
    } else if armed {
        effect.set_changed();
    }
    true
}

/// The clip a phase plays in an effect's tree, where it has one.
pub(crate) fn clip_of_phase(asset: &EffectAsset, phase: Phase) -> Option<&PhaseClip> {
    asset.phases[phase.clip_slot()?].as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn short_looping_clip_wraps_cleanly_when_step_exceeds_clip_length() {
        let emitter = paragon_assets::Emitter {
            kind: 1,
            ..Default::default()
        };
        let short_loop = PhaseClip {
            length: 0.05,
            seconds: 0.05,
            channels: Vec::new(),
            events: vec![(0.0, String::new())],
            sampling: Default::default(),
        };
        let mut asset = EffectAsset {
            phases: [None, None, Some(short_loop), None],
            ..Default::default()
        };
        asset.effect.items = vec![paragon_assets::EffectItem {
            emitter: Some(emitter.clone()),
            ..Default::default()
        }];
        let asset = Arc::new(asset);
        let life = life_of(&asset, false);

        let mut world = World::new();
        let owner = world.spawn_empty().id();
        let mut effect = VisualEffect::new(asset, life, owner, owner);
        effect.emitters.push(EmitterSim::bare(0, &emitter));
        let entity = world.spawn(effect).id();

        let step_once = |world: &mut World, dt: f32| {
            use bevy::ecs::system::RunSystemOnce;
            world
                .run_system_once(move |mut commands: Commands, mut q: Query<&mut VisualEffect>| {
                    let mut effect = q.get_mut(entity).expect("effect alive");
                    assert!(step_effect(&mut commands, entity, &mut effect, dt));
                })
                .expect("step runs");
        };

        // Repeated steps of dt = 0.1 (> clip.length = 0.05) must keep time in [0, 0.05) and arm the burst.
        for _ in 0..5 {
            world.get_mut::<VisualEffect>(entity).unwrap().emitters[0] = EmitterSim::bare(0, &emitter);
            step_once(&mut world, 0.1);
            let e = world.get::<VisualEffect>(entity).unwrap();
            assert!(
                e.time >= 0.0 && e.time < 0.05,
                "looping clip time {} must stay in [0, 0.05)",
                e.time
            );
            assert!(e.emitters[0].is_armed(), "wrapped cycle must fire burst event");
        }

        // A subsequent small step inside the cycle must advance normally without refiring the t=0 burst.
        world.get_mut::<VisualEffect>(entity).unwrap().emitters[0] = EmitterSim::bare(0, &emitter);
        step_once(&mut world, 0.01);
        let e = world.get::<VisualEffect>(entity).unwrap();
        assert!(
            (e.time - 0.01).abs() < 1e-6,
            "time should advance to 0.01, got {}",
            e.time
        );
        assert!(
            !e.emitters[0].is_armed(),
            "t=0 burst must not refire on a small in-cycle step after a large dt wrap"
        );
    }
}
