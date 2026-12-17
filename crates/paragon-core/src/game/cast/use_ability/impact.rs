use super::{Casting, UseHost, current_of};
use crate::game::Game;
/// A creature's health, for the trace: property 7.
const PROPERTY_HEALTH: i32 = 7;

impl Casting {
    pub(super) fn impact(&self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        let health = current_of(game.world, target, PROPERTY_HEALTH);
        if self.row.cast_anim > 0 {
            // Consume one mark per impact, including empty strings and simultaneous hits.
            let text = game
                .world
                .orders_mut(object)
                .and_then(|orders| orders.cast_impact_texts.next())
                .unwrap_or_default();
            let raised = crate::game::combat::ability::animation_impact(game.world, game.tables, object, &text);
            host.say(format!(
                "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} of its cast clip (raised {raised}) at {target} (health {health:?})"
            ));
            return;
        }
        // No cast clip: the use raises its impact itself (sub-action 8, 0x007A7440), from the cast record CAST_START's
        // SetAbilityResult filled, not from the use. No projectile flies, so no hook node is read.
        crate::game::combat::ability::cast_impact(game, object);
        host.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} at {target} (health {health:?})"
        ));
    }
}
