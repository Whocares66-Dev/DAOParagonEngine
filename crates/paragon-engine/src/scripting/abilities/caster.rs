//! Read and animate the caster’s body.

use crate::scripting::performer::{Performer, weapons::play_stance};
use bevy::prelude::*;
use paragon_core::world::World;

/// A carrier's creature's own components for the frame (a caster's, an attacker's): its clips and drawing.
pub(in crate::scripting) struct Caster<'a> {
    pub(in crate::scripting) at: &'a Transform,
    /// The trees its animations are looked up by (its weapon set's among them), where it has a body.
    pub(in crate::scripting) tree: Option<crate::world::level::ClipTree>,
    pub(in crate::scripting) walker: &'a mut crate::world::level::Walker,
    pub(in crate::scripting) drawing: Option<Entity>,
}

impl Caster<'_> {
    pub(in crate::scripting) fn performer<'w>(&self, world: &'w World) -> Option<&'w Performer> {
        world.ecs().get::<Performer>(self.drawing?)
    }

    /// `0x007A4F90` with its overlay clear, as the use's sub-action 8 and the attack's `AttackPrepare` (0x007A6150)
    /// call it: weapons not as asked get sub-action 48 (`DrawOrSheathe` 0x007A26E0, done at once while the other half's
    /// overlay has weight: `stance_already`), whose clip's length is answered; weapons as asked only have the combat
    /// trees set to match, where the combat flag +0xB29 is not already the wanted state (0x007A509F, once
    /// `WeaponsDrawn` agrees with the wanted state, 0x007A4FDD) and the weapon set record is none (0x007A5099,
    /// 0x007A50CC, [`paragon_core::game::performing::as_asked_trees`]).
    pub(super) fn full_stance(
        &self,
        world: &mut World,
        data: &dyn paragon_core::world::game::Data,
        object: u32,
        drawn: bool,
    ) -> Option<f32> {
        let combat = &world.creature(object)?.combat;
        if combat.weapons_drawn() == drawn {
            let has_weapon_set = combat.weapon_set() != paragon_core::game::combat::combat_data::WeaponSet::None;
            // 0x007A509F, 0x007A50CC: weapons as asked leave the trees alone where the combat flag already is
            // (`stance_wanted`) or the creature has a weapon set record, else the combat trees follow.
            if let Some(mut performer) = world.ecs_mut().get_mut::<Performer>(self.drawing?)
                && let Some(on) =
                    paragon_core::game::performing::as_asked_trees(performer.stance_wanted, drawn, has_weapon_set)
            {
                performer.stance_wanted = on;
            }
            return None;
        }
        if let Some(drawing) = self.drawing {
            return play_stance(world, data, object, drawn, drawing);
        }
        if let Some(o) = world.creature_mut(object) {
            o.combat
                .set_weapons_drawn(drawn, paragon_core::game::combat::combat_data::DrawnHand::Both);
        }
        None
    }
}
