//! The effects of the projectiles: one that has arrived stays for its ImpactTimeout, then plays its model's cessation
//! and is deleted (`CProjectile`'s states 3 and 4, 0x007E6C60, 0x007E6B40, 0x007E6CB0).

use crate::render::vfx::playing::{VisualEffect, stop};
use bevy::prelude::*;
use paragon_core::rendering::visual_effect::phases::Phase;
use paragon_data::tables::Tables;

/// A projectile arrived (scripting/abilities.rs), as `CProjectile`'s states 3 and 4 run it (0x007E6C60,
/// 0x007E6B40, 0x007E6CB0; lib-agent-2's reading): it stays where it stopped for prj_base's
/// ImpactTimeout, then plays its model's cessation, fading over the last 0.75 s with AlphaFade
/// (the cessation's length at least 0.75 s then), and is deleted, its particles with it.
#[derive(Component, Clone, Debug)]
pub struct Landed {
    pub timeout: f32,
    pub alpha_fade: bool,
    /// Seconds since it arrived, then since its removal began.
    pub t: f32,
    /// The removal's length once begun.
    pub ceasing: Option<f32>,
}

impl Landed {
    /// A projectile arrived as prj_base's row gives it: its ImpactTimeout and AlphaFade.
    pub fn of_row(install: &paragon_assets::Index, row: i32) -> Self {
        let cell = |column: &str| {
            install
                .worksheet_cell(PROJECTILES, row, column)
                .ok()
                .and_then(|c| c.number())
                .unwrap_or(0.0)
        };
        Self {
            timeout: cell("ImpactTimeout") as f32,
            alpha_fade: cell("AlphaFade") != 0.0,
            t: 0.0,
            ceasing: None,
        }
    }

    /// Its model's alpha while its removal fades it (state 4, 0x007E6CB0: the model's slot 0x20): as read, over the
    /// whole length, not the 0.75 s. None before the fade.
    pub fn alpha(&self) -> Option<f32> {
        self.alpha_at(self.t)
    }

    fn alpha_at(&self, time: f32) -> Option<f32> {
        let length = self.ceasing?;
        self.is_fading_at(time, length)
            .then(|| (length - time.min(length)) / length.max(1e-6))
    }

    fn is_fading_at(&self, time: f32, length: f32) -> bool {
        self.alpha_fade && length - time <= ALPHA_FADE
    }

    fn updates_effects_at(&self, time: f32) -> bool {
        match self.ceasing {
            None => time >= self.timeout,
            Some(length) => self.is_fading_at(time, length),
        }
    }
}

/// m2da_base's Projectiles (`PRJ_`, worksheet 4, matching `ProjectileEntry::Load` 0x007E68C0).
const PROJECTILES: i32 = paragon_core::tables::prj_base::ID;

/// The fade a projectile's removal ends with (AlphaFade's 0.75 s, 0x00B23A50).
const ALPHA_FADE: f32 = 0.75;

/// Each arrived projectile's stay, removal and fade; deleted at the end, its effect with it.
pub(crate) fn land_projectiles(
    mut commands: Commands,
    time: Res<Time>,
    clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    mut landed: Query<(Entity, &mut Landed)>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    mut owned: Local<Vec<(Entity, usize, Entity)>>,
) {
    if mode.as_deref().is_some_and(|m| !m.runs_world())
        || clock
            .as_deref()
            .is_some_and(paragon_core::world::state::timer::WorldClock::world_clocks_stopped)
    {
        return;
    }
    let step = time.delta_secs();
    owned.clear();
    if landed.iter().any(|(_, l)| l.updates_effects_at(l.t + step)) {
        // Scan effects once, then visit each projectile's effects in their original query order.
        owned.extend(effects.iter().enumerate().filter_map(|(order, (entity, effect))| {
            let (_, l) = landed.get(effect.owner).ok()?;
            l.updates_effects_at(l.t + step)
                .then_some((effect.owner, order, entity))
        }));
        owned.sort_unstable();
    }
    for (owner, mut l) in &mut landed {
        let next = l.t + step;
        if next.to_bits() != l.t.to_bits() {
            l.t = next;
        }
        let owned_effects = || {
            let first = owned.partition_point(|&(entity, _, _)| entity < owner);
            owned[first..]
                .iter()
                .take_while(move |&&(entity, _, _)| entity == owner)
                .map(|&(_, _, effect)| effect)
        };
        match l.ceasing {
            None if l.t >= l.timeout => {
                // The removal: the model's cessation if its tree has one (its length in T),
                // at least 0.75 s with AlphaFade.
                let mut length: f32 = 0.0;
                for entity in owned_effects() {
                    let Ok((_, mut effect)) = effects.get_mut(entity) else {
                        continue;
                    };
                    let cessation = crate::render::vfx::playing::clip_of_phase(&effect.asset, Phase::Cessation);
                    if let Some(clip) = cessation {
                        length = length.max(clip.length);
                    }
                    // `CProjectile::BeginCessation` (0x007E6B40) plays clip 503 (`vfxcessation`) only when the
                    // model's tree has one; without it, a kept model effect stays playing so `effect.opacity`
                    // fades its emitters and lights over `ALPHA_FADE` until `owner` despawns.
                    if !effect.life.is_stopping() && (!effect.life.lasts_while_its_owner() || cessation.is_some()) {
                        stop(&mut commands, entity, &mut effect);
                    }
                }
                if l.alpha_fade {
                    length = length.max(ALPHA_FADE);
                }
                l.ceasing = Some(length);
                l.t = 0.0;
            }
            Some(length) => {
                if let Some(alpha) = l.alpha() {
                    for entity in owned_effects() {
                        if let Ok((_, mut effect)) = effects.get_mut(entity)
                            && effect.opacity.to_bits() != alpha.to_bits()
                        {
                            effect.opacity = alpha;
                        }
                    }
                }
                if l.t >= length
                    && let Ok(mut e) = commands.get_entity(owner)
                {
                    e.try_despawn();
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    /// A frame's step that adds up exactly in binary.
    const STEP: f32 = 1.0 / 16.0;

    /// `count` frames of `seconds` of the world's clock through [`land_projectiles`]; a paused world's frame is 0.
    fn run(ecs: &mut World, seconds: f32, count: usize) {
        for _ in 0..count {
            ecs.resource_mut::<Time>().advance_by(Duration::from_secs_f32(seconds));
            ecs.run_system_once(land_projectiles).expect("the update");
        }
    }

    /// The per-frame pass that ends a projectile (`CProjectileManager::Update` 0x00679D20, from
    /// `ClientAIMaster::Update` 0x0064A2D0 only unpaused, with the world timer's frame) is the entity's own: an arrived
    /// one stays its ImpactTimeout, then fades over AlphaFade's length and is gone (states 3 and 4, 0x007E6C60,
    /// 0x007E6CB0), and a paused world's frames move neither.
    #[test]
    fn an_arrived_projectile_stays_fades_and_goes_on_the_world_clock_and_a_pause_holds_it() {
        let mut ecs = world();
        let arrow = arrived(&mut ecs, 1.0);
        run(&mut ecs, STEP, 15);
        assert_eq!(ecs.get::<Landed>(arrow).expect("staying").ceasing, None);
        // Paused: the stay does not run out however long the pause.
        run(&mut ecs, 0.0, 100);
        assert_eq!(ecs.get::<Landed>(arrow).expect("held").ceasing, None);
        run(&mut ecs, STEP, 1);
        assert_eq!(ecs.get::<Landed>(arrow).expect("ceasing").ceasing, Some(ALPHA_FADE));
        run(&mut ecs, 0.0, 100);
        assert!(ecs.get_entity(arrow).is_ok(), "a pause holds the fade too");
        run(&mut ecs, STEP, 11);
        assert!(
            ecs.get::<Landed>(arrow)
                .expect("fading")
                .alpha()
                .is_some_and(|a| a > 0.0)
        );
        run(&mut ecs, STEP, 1);
        assert!(ecs.get_entity(arrow).is_err(), "gone at the fade's end");
    }

    /// An arrived projectile whose stay is `timeout`, fading with AlphaFade.
    fn arrived(ecs: &mut World, timeout: f32) -> Entity {
        ecs.spawn(Landed {
            timeout,
            alpha_fade: true,
            t: 0.0,
            ceasing: None,
        })
        .id()
    }

    fn world() -> World {
        let mut ecs = World::new();
        ecs.insert_resource(Time::<()>::default());
        ecs
    }

    /// `CProjectile::UpdateImpactTimer` (0x007E6C60) adds the frame's step to the timer (0x007E6C67..0x007E6C79);
    /// a step of 0 leaves it where it was.
    #[test]
    fn update_impact_timer_adds_the_step_and_a_zero_step_leaves_the_timer() {
        let mut ecs = world();
        let arrow = arrived(&mut ecs, 1.0);
        run(&mut ecs, STEP, 3);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 3.0 * STEP);
        run(&mut ecs, 0.0, 50);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 3.0 * STEP);
    }

    /// The timer reaching ImpactTimeout exactly begins the cessation (`FCOMPP`, `TEST AH, 0x41` at 0x007E6C8D: equal
    /// counts), as does passing it.
    #[test]
    fn update_impact_timer_at_or_past_the_timeout_begins_the_cessation() {
        let mut ecs = world();
        let exact = arrived(&mut ecs, 1.0);
        let past = arrived(&mut ecs, 1.0 - STEP / 2.0);
        run(&mut ecs, STEP, 15);
        assert_eq!(ecs.get::<Landed>(exact).unwrap().t, 15.0 * STEP);
        assert_eq!(ecs.get::<Landed>(exact).unwrap().ceasing, None);
        assert_eq!(ecs.get::<Landed>(past).unwrap().ceasing, None);
        run(&mut ecs, STEP, 1);
        assert_eq!(ecs.get::<Landed>(exact).unwrap().ceasing, Some(ALPHA_FADE));
        assert_eq!(ecs.get::<Landed>(past).unwrap().ceasing, Some(ALPHA_FADE));
    }

    /// Steps of differing lengths add up: the stay ends on the frame whose running total first reaches ImpactTimeout.
    #[test]
    fn update_impact_timer_ends_the_stay_when_the_steps_sum_to_the_timeout() {
        let mut ecs = world();
        let arrow = arrived(&mut ecs, 0.25);
        for step in [STEP, STEP / 2.0, STEP / 2.0, STEP, STEP / 2.0] {
            run(&mut ecs, step, 1);
            assert_eq!(ecs.get::<Landed>(arrow).unwrap().ceasing, None);
        }
        run(&mut ecs, STEP / 2.0, 1);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().ceasing, Some(ALPHA_FADE));
    }

    /// A projectile whose cessation of `length` has begun, with AlphaFade or not, and an effect on its model at full
    /// opacity, its own entity (so the projectile's removal leaves it to read).
    fn ceasing(ecs: &mut World, length: f32, alpha_fade: bool) -> (Entity, Entity) {
        let arrow = ecs
            .spawn(Landed {
                timeout: 0.0,
                alpha_fade,
                t: 0.0,
                ceasing: Some(length),
            })
            .id();
        let root = ecs.spawn_empty().id();
        let effect = ecs
            .spawn(VisualEffect {
                root,
                ..VisualEffect::bare([None, None, None, None], arrow)
            })
            .id();
        (arrow, effect)
    }

    fn opacity(ecs: &World, effect: Entity) -> f32 {
        ecs.get::<VisualEffect>(effect).expect("the effect").opacity
    }

    /// `CProjectile::UpdateCessation` (0x007E6CB0) adds the frame's step to the cessation's timer (0x007E6CB7..
    /// 0x007E6CC9); a step of 0 moves neither the timer, the fade nor the end.
    #[test]
    fn update_cessation_adds_the_step_and_a_zero_step_holds_it() {
        let mut ecs = world();
        let (arrow, effect) = ceasing(&mut ecs, 1.0, true);
        run(&mut ecs, STEP, 13);
        let alpha = opacity(&ecs, effect);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 13.0 * STEP);
        ecs.clear_trackers();
        run(&mut ecs, 0.0, 100);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 13.0 * STEP);
        assert_eq!(opacity(&ecs, effect), alpha);
        assert!(!ecs.entity(arrow).get_ref::<Landed>().unwrap().is_changed());
        assert!(!ecs.entity(effect).get_ref::<VisualEffect>().unwrap().is_changed());
    }

    /// Without AlphaFade (the row's byte +0x3B 0, `JZ` at 0x007E6CD8) the model's alpha is never set, to the last
    /// frame.
    #[test]
    fn update_cessation_without_alpha_fade_sets_no_alpha() {
        let mut ecs = world();
        let (arrow, effect) = ceasing(&mut ecs, 1.0, false);
        run(&mut ecs, STEP, 15);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().alpha(), None);
        assert_eq!(opacity(&ecs, effect), 1.0);
        run(&mut ecs, STEP, 1);
        assert!(ecs.get_entity(arrow).is_err());
        assert_eq!(opacity(&ecs, effect), 1.0);
    }

    /// With AlphaFade no alpha is set while more than 0.75 s is left (the double at 0x00AF7EE8, `FCOMP`/`JP` at
    /// 0x007E6CE6), and one is from exactly 0.75 s left.
    #[test]
    fn update_cessation_fades_from_the_last_three_quarters_of_a_second() {
        let mut ecs = world();
        let (arrow, effect) = ceasing(&mut ecs, 2.0, true);
        run(&mut ecs, STEP, 19);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().alpha(), None);
        assert_eq!(opacity(&ecs, effect), 1.0);
        run(&mut ecs, STEP, 1);
        assert_eq!(2.0 - ecs.get::<Landed>(arrow).unwrap().t, ALPHA_FADE);
        assert!(ecs.get::<Landed>(arrow).unwrap().alpha().is_some());
    }

    /// The alpha is (length - min(timer, length)) / length (0x007E6CF3..0x007E6D35): the time left over the whole
    /// cessation, not over the 0.75 s, and 0 once the timer reaches or passes the length.
    #[test]
    fn update_cessation_alpha_is_the_time_left_over_the_whole_length() {
        let at = |t: f32| {
            Landed {
                timeout: 0.0,
                alpha_fade: true,
                t,
                ceasing: Some(2.0),
            }
            .alpha()
        };
        assert_eq!(at(1.25), Some(0.375));
        assert_eq!(at(1.5), Some(0.25));
        assert_eq!(at(2.0), Some(0.0));
        assert_eq!(at(3.0), Some(0.0));
    }

    /// The alpha goes to the projectile's model (its slot +0x60's object, that one's slot +0x20,
    /// 0x007E6D1A..0x007E6D52): every effect the projectile owns, none of another's.
    #[test]
    fn update_cessation_sets_the_alpha_on_the_projectiles_model() {
        let mut ecs = world();
        let (_, effect) = ceasing(&mut ecs, 2.0, true);
        let (_, other) = ceasing(&mut ecs, 4.0, true);
        run(&mut ecs, STEP, 20);
        assert_eq!(opacity(&ecs, effect), 0.375);
        assert_eq!(opacity(&ecs, other), 1.0);
    }

    /// Once the timer reaches the length, or passes it, the state becomes 2 (0x444, 0x007E6D54..0x007E6D69) and the
    /// projectile is removed; before, it stays.
    #[test]
    fn update_cessation_ends_the_projectile_at_or_past_its_length() {
        let mut ecs = world();
        let (exact, _) = ceasing(&mut ecs, 1.0, false);
        let (past, _) = ceasing(&mut ecs, 1.0 - STEP / 2.0, false);
        run(&mut ecs, STEP, 15);
        assert!(ecs.get_entity(exact).is_ok());
        assert!(ecs.get_entity(past).is_ok());
        run(&mut ecs, STEP, 1);
        assert!(ecs.get_entity(exact).is_err());
        assert!(ecs.get_entity(past).is_err());
    }

    /// The alpha is set before the end's test: on the frame an AlphaFade projectile's cessation ends its model is at 0.
    #[test]
    fn update_cessation_sets_alpha_zero_on_the_frame_it_ends() {
        let mut ecs = world();
        let (arrow, effect) = ceasing(&mut ecs, 1.0, true);
        run(&mut ecs, STEP, 15);
        assert_eq!(opacity(&ecs, effect), 1.0 / 16.0);
        run(&mut ecs, STEP, 1);
        assert!(ecs.get_entity(arrow).is_err());
        assert_eq!(opacity(&ecs, effect), 0.0);
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) skips `CProjectileManager::Update` when `worldClocksStopped` is set or
    /// the current game mode does not run the world, and steps by the full scaled `WorldTimer` delta without re-clamping
    /// to 0.1 s after `timeScale`.
    #[test]
    fn land_projectiles_respects_runs_world_world_clocks_stopped_and_scaled_steps() {
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::GameMode;
        use paragon_core::world::state::timer::WorldClock;

        let mut ecs = world();
        let mut clock = WorldClock::default();
        clock.set_held(true);
        let mut controller = GameModeController::default();
        controller.set_mode_for_test(GameMode::Explore);
        ecs.insert_resource(clock);
        ecs.insert_resource(controller);

        let arrow = arrived(&mut ecs, 0.5);
        // Cutscene hold (`world_clocks_stopped() == true`) freezes landed timers even when `Time` advances.
        run(&mut ecs, 0.25, 4);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 0.0);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().ceasing, None);

        // Non-world mode (`PartyPicker`) also freezes landed timers even when clocks are running.
        ecs.resource_mut::<WorldClock>().set_held(false);
        ecs.resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::PartyPicker);
        run(&mut ecs, 0.25, 4);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 0.0);

        // Running world applies scaled steps > 0.1 s without truncating back down to 0.1 s.
        ecs.resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        run(&mut ecs, 0.25, 1);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 0.25);
    }

    /// `CProjectile::BeginCessation` (0x007E6B40) / `UpdateCessation` (0x007E6CB0): a landed `alpha_fade`
    /// projectile's kept model effect without `vfxcessation` stays alive and fades its `opacity` smoothly over
    /// `ALPHA_FADE` instead of being immediately destroyed, while a kept model effect with `vfxcessation` enters
    /// cessation and a non-owner-bound effect without `vfxcessation` still stops immediately.
    #[test]
    fn kept_model_without_cessation_fades_out_instead_of_stopping_immediately() {
        use crate::render::vfx::asset::EffectAsset;
        use crate::render::vfx::playing::kept_life_of;
        use paragon_core::rendering::visual_effect::clip::PhaseClip;
        use std::sync::Arc;

        let clip = |seconds: f32| PhaseClip {
            length: seconds,
            seconds,
            channels: Vec::new(),
            events: Vec::new(),
            sampling: Default::default(),
        };

        let mut ecs = world();
        let arrow = arrived(&mut ecs, 0.25);

        let no_cessation_asset = Arc::new(EffectAsset {
            phases: [None, None, Some(clip(1.0)), None],
            ..Default::default()
        });
        let no_cessation_root = ecs.spawn_empty().id();
        let kept_no_cessation = ecs
            .spawn(VisualEffect::new(
                Arc::clone(&no_cessation_asset),
                kept_life_of(&no_cessation_asset),
                no_cessation_root,
                arrow,
            ))
            .id();

        let attached_root = ecs.spawn_empty().id();
        let non_kept_no_cessation = ecs
            .spawn(VisualEffect {
                root: attached_root,
                ..VisualEffect::bare([None, None, Some(clip(1.0)), None], arrow)
            })
            .id();

        // Advance to impact timeout expiry (0.25 s = 4 * STEP): cessation begins.
        run(&mut ecs, STEP, 4);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().ceasing, Some(ALPHA_FADE));

        // The non-owner-bound effect without cessation was stopped/destroyed immediately.
        assert!(ecs.get_entity(non_kept_no_cessation).is_err());

        // The kept model effect without cessation stays alive, unstopped, at full opacity on frame 0.
        let model = ecs
            .get::<VisualEffect>(kept_no_cessation)
            .expect("kept model effect must stay alive to fade out");
        assert!(!model.life.is_stopping());
        assert_eq!(model.life.phase(), Phase::Duration);
        assert_eq!(model.opacity, 1.0);

        // Over ALPHA_FADE (12 * STEP = 0.75 s), opacity fades smoothly from 1.0 down to 0.0.
        run(&mut ecs, STEP, 6);
        assert_eq!(opacity(&ecs, kept_no_cessation), 0.5);
        assert!(ecs.get_entity(arrow).is_ok());

        run(&mut ecs, STEP, 6);
        assert_eq!(opacity(&ecs, kept_no_cessation), 0.0);
        assert!(
            ecs.get_entity(arrow).is_err(),
            "owner despawns once ALPHA_FADE completes"
        );

        // A kept model effect WITH a `vfxcessation` clip DOES enter `Phase::Cessation` and extends `ceasing`.
        let with_cessation_arrow = arrived(&mut ecs, 0.25);
        let with_cessation_asset = Arc::new(EffectAsset {
            phases: [None, None, Some(clip(1.0)), Some(clip(1.25))],
            ..Default::default()
        });
        let with_cessation_root = ecs.spawn_empty().id();
        let kept_with_cessation = ecs
            .spawn(VisualEffect::new(
                Arc::clone(&with_cessation_asset),
                kept_life_of(&with_cessation_asset),
                with_cessation_root,
                with_cessation_arrow,
            ))
            .id();
        run(&mut ecs, STEP, 4);
        assert_eq!(ecs.get::<Landed>(with_cessation_arrow).unwrap().ceasing, Some(1.25));
        let ceasing_model = ecs.get::<VisualEffect>(kept_with_cessation).unwrap();
        assert!(ceasing_model.life.is_stopping());
        assert_eq!(ceasing_model.life.phase(), Phase::Cessation);
    }
}
