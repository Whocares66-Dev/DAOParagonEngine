//! A creature's projectile drawn as the engine's `CProjectile` draws it (DAOLib dev/EFFECTS.md, "5. A projectile at
//! impact"; dev/COMBAT.md, "An arrow's flight"): an arrow's prj_base ModelName (`w_arr_la01a_0` for row 1) made at the
//! shot's ProjectileLoad and held at the shooter's Prop01 (0x007E6F70, at (0, 0, ProjectileOffset) in the node, the
//! main hand's bitm_base cell, with the ammunition's crust effect placed on it), detached at ProjectileFire
//! (0x007E80E0), then moved each update and turned along its velocity (0x007E9170). An ability can hold its projectile at its Crust_ID until launch. Each
//! is core's world object (`paragon_core::game::effects::projectiles`), read each frame. At the arrival (0x007E90B0,
//! told by the projectile manager's update: abilities.rs's `abilities_frame`) it is made a child of the object it ends
//! on at that object's aim hook (0x007E79D0), or left where it stopped; it stays prj_base's ImpactTimeout and fades
//! with AlphaFade (render/vfx/projectile.rs's `Landed`, states 3 and 4), then is deleted. Its sounds are
//! creature_sound.rs's (`ProjectileSound`).
//!
//! The projectiles no creature owns (FireProjectile and FireHomingProjectile, 0x00661C70; a placeable's shot,
//! 0x00751410) are drawn by [`draw_fired`]: the model at the object's place, turned along its flight, and its crust
//! effect (+0x4AC) placed on it (0x007E6F70).

use bevy::prelude::*;
use paragon_core::game::combat::projectile_manager::{ProjectilesCleared, StuckRemoval};
use paragon_data::tables::Tables;

mod creature;
mod fired;
mod lifecycle;
use creature::draw_arrows;
use fired::draw_fired;
use lifecycle::{arrow_trails, clear_drawings, fade_arrows, remove_projectiles, stop_attached_effect, unstick_arrows};

#[cfg(test)]
mod tests;

/// m2da_base's Projectiles (`PRJ_`, worksheet 4, matching `ProjectileEntry::Load` 0x007E68C0).
const PROJECTILES: i32 = paragon_core::tables::prj_base::ID;

/// One frame of a creature's projectile, read from its world object each frame ([`draw_arrows`]) or told at its arrival
/// (`abilities_frame`). `key` is the projectile's object id.
#[derive(Message, Clone, Copy, Debug)]
pub struct ArrowSeen {
    pub shooter: u32,
    pub key: u32,
    /// The prj_base row.
    pub row: i32,
    /// Its crust effect (+0x4AC), 0 for none.
    pub crust: i32,
    pub phase: ArrowPhase,
}

#[derive(Clone, Copy, Debug)]
pub enum ArrowPhase {
    /// GetCasterHoldNode (0x007E6DA0) selects Prop01 for 0 or the numbered crust hook.
    /// The offset is in the node's frame (AttachToHoldNode, 0x007E6F70).
    Held { at: Vec3, caster_hook: i32 },
    /// In flight at `at` (the game's space), its velocity's way `heading`.
    Flying { at: Vec3, heading: Vec3 },
    /// Arrived at `at`. `target` is the object it sticks in (the creature it hit, or an object that stopped it), none
    /// for a wall, a miss's flight or a row that does not stay (`paragon_core::game::effects::projectiles::arrive`,
    /// 0x007E90FF); `kept` where it stays where it stopped (its result 5 or 3), else it is put into the target at its
    /// hook.
    Arrived {
        at: Vec3,
        heading: Vec3,
        target: Option<u32>,
        kept: bool,
        /// The target's crust hook it sticks to (+0x4A8, `projectile_manager::start_hook`).
        hook: u32,
    },
}

/// A projectile's crust effect (+0x4AC, none for 0) placed on it once, a visual effect row owned by it at scale 1
/// (`VfxManager::Place` from 0x007E7062), asked the frame after its model is made, once its nodes are drawn.
fn place_crust(commands: &mut Commands, entity: Entity, crust: i32, placed: &mut bool) {
    *placed = true;
    if crust != 0 {
        commands
            .entity(entity)
            .insert(crate::render::vfx::PlacedEffect(i64::from(crust)));
    }
}

pub(crate) fn register(app: &mut App) {
    app.add_message::<ArrowSeen>()
        .add_message::<StuckRemoval>()
        .add_message::<ProjectilesCleared>()
        .add_systems(
            Update,
            (
                draw_arrows
                    .after(crate::frame::WorldPassSet)
                    .before(crate::frame::ModeUpdateSet),
                draw_fired
                    .after(crate::frame::WorldPassSet)
                    .before(crate::frame::ModeUpdateSet),
                unstick_arrows.after(draw_arrows),
                clear_drawings.after(draw_arrows).after(draw_fired),
                remove_projectiles.after(clear_drawings),
                crate::world::level::drawing::draw_models
                    .after(draw_arrows)
                    .after(draw_fired),
                fade_arrows,
                stop_attached_effect.after(draw_arrows).after(draw_fired),
                arrow_trails.after(crate::world::level::drawing::draw_models),
            )
                .in_set(crate::frame::WorldLiveSet),
        );
}

/// Whether `entity` is a live world projectile drawing (`Drawn` or `Fired`), excluded from paperdoll clones.
pub(crate) fn is_projectile(entity: EntityRef<'_>) -> bool {
    entity.contains::<creature::Drawn>() || entity.contains::<fired::Fired>()
}

#[cfg(test)]
pub(crate) fn test_drawn_projectile() -> impl Bundle {
    creature::Drawn::new(0, 0, 1, 0, false)
}

/// prj_base's ModelName of a row, none where it names none.
fn model_of(install: &paragon_assets::Index, row: i32) -> Option<String> {
    install
        .worksheet_cell(PROJECTILES, row, "ModelName")
        .ok()
        .and_then(|c| c.text().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned))
}
