//! The effects of the projectiles: one that has arrived stays for its ImpactTimeout, then plays its model's cessation and
//! is deleted (`CProjectile`'s states 3 and 4, 0x007E6C60, 0x007E6B40, 0x007E6CB0), and the crust hook a projectile is held at.

use crate::creature::model_parts::CrustHook;
use crate::render::vfx::playing::{MOST_STEP, VisualEffect, stop};
use bevy::math::Affine3A;
use bevy::prelude::*;
use paragon_core::rendering::visual_effect::CESSATION;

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
    pub fn of_row(install: &daolib_sys::Index, row: i32) -> Self {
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
        let length = self.ceasing?;
        (self.alpha_fade && length - self.t <= ALPHA_FADE).then(|| (length - self.t.min(length)) / length.max(1e-6))
    }
}

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// The fade a projectile's removal ends with (AlphaFade's 0.75 s, 0x00B23A50).
const ALPHA_FADE: f32 = 0.75;

/// Each arrived projectile's stay, removal and fade; deleted at the end, its effect with it.
pub(crate) fn land_projectiles(
    mut commands: Commands,
    time: Res<Time>,
    mut landed: Query<(Entity, &mut Landed)>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
) {
    let step = time.delta_secs().min(MOST_STEP);
    for (owner, mut l) in &mut landed {
        l.t += step;
        match l.ceasing {
            None if l.t >= l.timeout => {
                // The removal: the model's cessation if its tree has one (its length in T),
                // at least 0.75 s with AlphaFade.
                let mut length: f32 = 0.0;
                for (entity, mut effect) in &mut effects {
                    if effect.owner != owner {
                        continue;
                    }
                    if let Some(clip) = &effect.asset.phases[CESSATION] {
                        length = length.max(clip.length);
                    }
                    if !effect.stopping {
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
                    for (_, mut effect) in &mut effects {
                        if effect.owner == owner {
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

/// Where a caster holds a projectile before its release (0x007E6DA0): the first of its crust
/// hooks of abi_base's Crust_ID, or with 0 its node `Prop01` (the right hand's): its place and
/// world rotation in the level's space, which the launch takes (0x007E80E0,
/// `paragon_core::game::combat::projectile::Flying::held_in`). None where the caster has neither.
pub fn hold_point(
    caster: Entity,
    crust: i32,
    children: &Query<&Children>,
    hooks: &Query<&CrustHook>,
    names: &Query<&Name>,
    globals: &Query<&GlobalTransform>,
    to_level: Affine3A,
) -> Option<(Vec3, Quat)> {
    let node = children.iter_descendants(caster).find(|e| {
        if crust > 0 {
            hooks.get(*e).is_ok_and(|h| i32::from(h.0) == crust)
        } else {
            names.get(*e).is_ok_and(|n| n.as_str().eq_ignore_ascii_case("Prop01"))
        }
    })?;
    let global = globals.get(node).ok()?;
    let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
    Some((to_level.transform_point3(global.translation()), turn))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    /// A frame's step that adds up exactly in binary, under [`MOST_STEP`].
    const STEP: f32 = 1.0 / 16.0;

    /// `count` frames of `seconds` of the world's clock through [`land_projectiles`]; a paused world's frame is 0.
    fn run(ecs: &mut World, seconds: f32, count: usize) {
        for _ in 0..count {
            ecs.resource_mut::<Time>().advance_by(Duration::from_secs_f32(seconds));
            ecs.run_system_once(land_projectiles).expect("the update");
        }
    }

    /// The per-frame pass that ends a projectile (`CProjectileManager::Update` 0x00679D20, from `ClientAIMaster::Update`
    /// 0x0064A2D0 only unpaused, with the world timer's frame) is the entity's own: an arrived one stays its ImpactTimeout,
    /// then fades over AlphaFade's length and is gone (states 3 and 4, 0x007E6C60, 0x007E6CB0), and a paused world's frames
    /// move neither.
    #[test]
    fn an_arrived_projectile_stays_fades_and_goes_on_the_world_clock_and_a_pause_holds_it() {
        let mut ecs = World::new();
        ecs.insert_resource(Time::<()>::default());
        let arrow = ecs
            .spawn(Landed {
                timeout: 1.0,
                alpha_fade: true,
                t: 0.0,
                ceasing: None,
            })
            .id();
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

    /// Below ImpactTimeout the projectile stays and its cessation does not begin (the `JP` at 0x007E6C94).
    #[test]
    fn update_impact_timer_below_the_timeout_begins_no_cessation() {
        let mut ecs = world();
        let arrow = arrived(&mut ecs, 1.0);
        run(&mut ecs, STEP, 15);
        let l = ecs.get::<Landed>(arrow).unwrap();
        assert_eq!(l.ceasing, None);
        assert_eq!(l.t, 15.0 * STEP);
    }

    /// The timer reaching ImpactTimeout exactly begins the cessation (`FCOMPP`, `TEST AH, 0x41` at 0x007E6C8D: equal
    /// counts), as does passing it.
    #[test]
    fn update_impact_timer_at_or_past_the_timeout_begins_the_cessation() {
        let mut ecs = world();
        let exact = arrived(&mut ecs, 1.0);
        let past = arrived(&mut ecs, 1.0 - STEP / 2.0);
        run(&mut ecs, STEP, 15);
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
                asset: std::sync::Arc::new(crate::render::vfx::asset::EffectAsset {
                    row: daolib_sys::EffectRow::default(),
                    tint: None,
                    effect: daolib_sys::Effect::default(),
                    emitters: Vec::new(),
                    phases: [None, None, None, None],
                    materials: Vec::new(),
                    splat_materials: Vec::new(),
                    meshes: Vec::new(),
                }),
                phase: CESSATION,
                presimulate: 0.0,
                time: 0.0,
                weight: 1.0,
                leaving: None,
                bound: Vec::new(),
                followed: Vec::new(),
                stop_after: None,
                removed: false,
                remote_attached: false,
                remote_removed: false,
                key: None,
                held: false,
                hold: false,
                stopping: true,
                nodes: Vec::new(),
                extra_nodes: Vec::new(),
                rest: Vec::new(),
                root,
                emitters: Vec::new(),
                step: 0.0,
                owner: arrow,
                objects: Default::default(),
                scale: 1.0,
                opacity: 1.0,
                cut_away: false,
                object_flags: 0,
                lights: Vec::new(),
                vfx_meshes: Vec::new(),
                shapes: Vec::new(),
                bones: Vec::new(),
                anchor: None,
                remote: None,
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
        run(&mut ecs, 0.0, 100);
        assert_eq!(ecs.get::<Landed>(arrow).unwrap().t, 13.0 * STEP);
        assert_eq!(opacity(&ecs, effect), alpha);
    }

    /// Without AlphaFade (the row's byte +0x3B 0, `JZ` at 0x007E6CD8) the model's alpha is never set, to the last frame.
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

    /// The alpha goes to the projectile's model (its slot +0x60's object, that one's slot +0x20, 0x007E6D1A..0x007E6D52):
    /// every effect the projectile owns, none of another's.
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
}
