//! The attack command's host (DAOLib dev/COMBAT.md, "The attack command"). The command's rule is core's
//! (`paragon_core::game::swing::carry_out`: the steps of the approach, the preparation, the turn and the blow, run by
//! the creature's command step); what it asks of the attacker's body and of the scene is answered here, over the
//! carriers' shared host (abilities.rs's `Host`), built by the command step's host (commands.rs,
//! `CommandHost::attacking`). Side turn attacks use the same PlayAnimation sub-action as other placed clips.
//! A shot's arrow is its own world object from its load (core's
//! `game::effects::projectiles`), flown with every other projectile (abilities.rs's `abilities_frame`) and drawn by
//! render/arrows.rs. A swing whose clip file cannot be opened has no event 1 to land at, so its impact comes at
//! `IMPACT_AT` of the swing (swing.rs; the engine's is the clip's animation event 1, which every shipped swing clip
//! has).

use super::abilities::Host;
use paragon_core::game::swing::carry_out::AttackHost;

#[derive(Default)]
struct SwingRows(std::sync::OnceLock<std::sync::Arc<[i32]>>);

/// The rows a creature is given clips for, for its swings: those the table's hit, miss and backstab rows play, and the
/// side turn attacks'. Cached per install so runtime mod override reloads (`Index::clear_kept`) invalidate it.
pub fn swings(install: &paragon_assets::Index) -> std::sync::Arc<[i32]> {
    let cached = install.kept(SwingRows::default);
    cached
        .0
        .get_or_init(|| {
            // And the side turn attacks' (`AttackPendingTurn` 0x007A3440: 179 and 180), which are swings with their
            // own events.
            let mut rows = paragon_core::game::combat::attack::swing_row::swing_animations(
                &super::install_data::InstallData::new(install, None),
            );
            rows.extend([
                paragon_core::game::combat::attack::turn_toward::PENDING_TURN_RIGHT,
                paragon_core::game::combat::attack::turn_toward::PENDING_TURN_LEFT,
            ]);
            rows.into()
        })
        .clone()
}

/// Whether a use sees its target (`Combat::LineOfSight`, 0x0067C750), shared by a ranged attack's approach (sub-action
/// 15), a projectile ability's (the same sub-action, its flag 7), their shot and aim steps and a placeable's use: the
/// ray `paragon_core::game::combat::attack::line_of_sight::attack_sight_ray` gives (to a creature its eye to eye, mask
/// 0x24; to a placeable its strike point, mask 4 or 0x24 for an area transition), cast over the level's collision with
/// the target ignored. None (an object gone, or the user in no area) is not seen; clear where the level has no
/// collision.
pub(super) fn shot_sight(
    ground: Option<&crate::movement::ground::Ground>,
    ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>,
    target: u32,
) -> bool {
    ground.is_none_or(|g| {
        ray.is_some_and(|r| g.attack_sight(r.from.to_array(), r.to.to_array(), target, r.end.to_array(), r.mask))
    })
}

impl AttackHost for Host<'_, '_> {
    fn stamps_soft(&self) -> bool {
        self.body.walker.controller.stamps_soft()
    }

    fn built_dual_wield(&self) -> bool {
        let performer = self.body.performer.as_deref().expect("an attacker has a performer");
        performer.dual_wield
    }
}

/// The installed rules force a finisher against a rank 4 target under 4% health.
/// Bare hands cannot start the paired command, but the swing still has its damage effect.
#[test]
fn unarmed_finisher_lands_through_the_swing_impact() {
    use paragon_core::game::combat::HEALTH;
    use paragon_core::game::combat::attack::{RESULT_HIT, swing};
    use paragon_core::game::commands::{ATTACK, CommandData, DEATHBLOW};
    use paragon_core::game::party::membership;
    use paragon_core::math::Vec3;
    use paragon_core::world::properties::{PropertyValue, read_property_tables};
    use paragon_core::world::state::object::ObjectType;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut world = paragon_core::world::World::default();
    let cache = super::ScriptCache::default();
    super::with_world_functions(&mut world, &install, &cache, None, |f| {
        let game = &mut f.game;
        let w = &mut *game.world;
        read_property_tables(w, game.tables);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let attacker = w.add(ObjectType::Creature, "attacker", "", area, Vec3::ZERO);
        let target = w.add(ObjectType::Creature, "target", "", area, Vec3::new(1.0, 0.0, 0.0));
        for id in [attacker, target] {
            w.model_state_mut(id).unwrap().appearance = 15; // Human
            w.store_property(id, HEALTH, PropertyValue::Base, 100.0);
        }
        w.script_state_mut(attacker).unwrap().script = "player_core".into();
        w.script_state_mut(target).unwrap().script = "creature_core".into();
        w.standing_mut(target).unwrap().allegiance.group = 1;
        membership::set_follower_state(w, attacker, membership::ACTIVE);
        w.store_property(attacker, HEALTH, PropertyValue::Current, 100.0);
        w.store_property(attacker, 9, PropertyValue::Base, 100.0); // Attack
        w.store_property(attacker, 1, PropertyValue::Base, 50.0); // Strength
        w.creature_mut(target).unwrap().profile.rank = 4;
        w.store_property(target, HEALTH, PropertyValue::Current, 1.0);
        w.add_command(
            attacker,
            CommandData {
                kind: ATTACK,
                objects: vec![target],
                ..Default::default()
            },
        );
        w.start_next(attacker, game.tables);
        let pending = swing::attack_pending(game, attacker, target, false);
        let orders = game.world.orders(attacker).unwrap();
        assert_ne!(orders.commands.front().map(|c| c.kind), Some(DEATHBLOW));
        let hand = pending.expect("the unarmed attack stays current").hands[0];
        assert_eq!((hand.result, hand.target), (RESULT_HIT, target));
        assert!(game.world.pending_death(target).is_none());
        assert_eq!(game.world.health_of(target), 1);
        assert_eq!(
            swing::on_anim_event_attack_impact(game, attacker, ""),
            Some((target, RESULT_HIT))
        );
        let done =
            paragon_core::scripting::events::dispatch(game.world, game.scripts.as_deref_mut().unwrap(), game.tables);
        assert_eq!(
            game.world.pending_death(target).map(|d| d.killer),
            Some(attacker),
            "{done:?}"
        );
        paragon_core::game::carry_out::step_object_commands(game, target, 16.0);
        assert!(game.world.creature_dead(target), "{done:?}");
    });
}
