//! The effects of the projectiles: one that has arrived stays for its ImpactTimeout, then plays its model's cessation and
//! is deleted (`CProjectile`'s states 3 and 4, 0x007E6C60, 0x007E6B40, 0x007E6CB0), and the crust hook a projectile is held at.

use crate::creature::model_parts::CrustHook;
use paragon_core::visual_effect::CESSATION;
use crate::render::vfx::playing::{MOST_STEP, VisualEffect, stop};
use bevy::math::Affine3A;
use bevy::prelude::*;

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
/// hooks of abi_base's Crust_ID, or with 0 its node `Prop01` (the right hand's); in the level's
/// space. None where the caster has neither.
pub fn hold_point(
    caster: Entity,
    crust: i32,
    children: &Query<&Children>,
    hooks: &Query<&CrustHook>,
    names: &Query<&Name>,
    globals: &Query<&GlobalTransform>,
    to_level: Affine3A,
) -> Option<Vec3> {
    let node = children.iter_descendants(caster).find(|e| {
        if crust > 0 {
            hooks.get(*e).is_ok_and(|h| i32::from(h.0) == crust)
        } else {
            names.get(*e).is_ok_and(|n| n.as_str().eq_ignore_ascii_case("Prop01"))
        }
    })?;
    let at = globals.get(node).ok()?.translation();
    Some(to_level.transform_point3(at))
}
