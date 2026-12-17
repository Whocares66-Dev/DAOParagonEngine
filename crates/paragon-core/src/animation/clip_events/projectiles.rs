//! Projectile marks on a creature's attack and ability clips.

use crate::game::Game;
use crate::game::combat::{ability, attack::reach};
use crate::game::commands::{ATTACK, USE_ABILITY};
use crate::game::effects::projectiles::{launch_projectile, load_projectile};

/// CCCreature::OnAnimEventProjectileLoad (0x006B6F60). Read the current command and equipment
/// when the mark is crossed. An interrupted shot has no command to supply the projectile.
pub(super) fn load(game: &mut Game<'_>, shooter: u32) {
    let Some(command) = game.world.orders(shooter).and_then(|o| o.current.as_ref()) else {
        return;
    };
    let target = command.object(0);
    let point = command.vectors.first().copied().unwrap_or_default();
    let (row, ability) = match command.kind {
        ATTACK => (reach::ranged_projectile(game, shooter).unwrap_or(0), None),
        USE_ABILITY => {
            let Some(ability) = ability::AbilityRow::read(game.tables, command.int(0)) else {
                return;
            };
            // Aimed talents use the equipped ammunition. Other casts use their own row.
            (reach::ability_projectile(game, shooter, &ability), Some(ability))
        }
        _ => return,
    };
    if row != 0 {
        load_projectile(game.world, game.tables, shooter, target, point, row, ability.as_ref());
    } else if ability.is_some() {
        // An ability with no projectile raises its impact at load (0x006B7323).
        ability::animation_impact(game.world, game.tables, shooter, "");
    }
}

/// CCCreature::RaiseProjectileLaunched (0x006AFA40) reads the oldest projectile's cast
/// record before CCObject::RaiseProjectileLaunched (0x006985A0) pops it and spends ammunition.
pub(super) fn launch(game: &mut Game<'_>, shooter: u32) {
    let record = game
        .world
        .loaded_shots(shooter)
        .and_then(|shots| shots.queue.first())
        .and_then(|&id| game.world.projectile(id))
        .and_then(|shot| shot.ability);
    if let Some(id) = ability::projectile_launched(game, shooter, record.as_ref()) {
        launch_projectile(game, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::clip_events::hand_out_clip_events;
    use crate::game::combat::CastRecord;
    use crate::game::combat::attack::tests_support::Table;
    use crate::game::commands::CommandData;
    use crate::game::commands::contract_tests::{Stage, recorder};
    use crate::game::effects::projectiles::Phase;
    use crate::game::items::{BITM_BASE, ItemData, ItemTemplate, SLOT_RANGEDAMMO};
    use crate::math::Vec3;
    use crate::tables::abi_base;
    use crate::test_support::{Tables, declare_recorded};
    use crate::world::state::object::ObjectType;

    const TALENT: i32 = 42;
    const ARROWS: i32 = 51;
    const ARCANE_BOLT: i32 = 200254;
    const FLAME_BLAST: i32 = 10001;
    const ROWS: Tables = Tables {
        ints: &[
            (abi_base::ID, "AbilityType", ARCANE_BOLT, 2),
            (abi_base::ID, "TargetType", ARCANE_BOLT, 4),
            (abi_base::ID, "Range", ARCANE_BOLT, 4),
            (abi_base::ID, "Flags", ARCANE_BOLT, 0),
            (abi_base::ID, "CastAnim", ARCANE_BOLT, 246),
            (abi_base::ID, "Projectile", ARCANE_BOLT, 137),
            (abi_base::ID, "Crust_ID", ARCANE_BOLT, 2),
            (abi_base::ID, "AbilityType", FLAME_BLAST, 2),
            (abi_base::ID, "TargetType", FLAME_BLAST, 126),
            (abi_base::ID, "Range", FLAME_BLAST, 2),
            (abi_base::ID, "Flags", FLAME_BLAST, 0),
            (abi_base::ID, "CastAnim", FLAME_BLAST, 246),
            (abi_base::ID, "Projectile", FLAME_BLAST, 0),
            (abi_base::ID, "AbilityType", TALENT, 1),
            (abi_base::ID, "TargetType", TALENT, 1),
            (abi_base::ID, "Range", TALENT, 2),
            (abi_base::ID, "Flags", TALENT, 1),
            (abi_base::ID, "Projectile", TALENT, 99),
            (BITM_BASE, "Projectile", ARROWS, 11),
            (crate::tables::prj_base::ID, "Simulation", 11, 1),
        ],
        floats: &[
            (crate::tables::prj_base::ID, "InitialSpeed", 11, 35.0),
            (crate::tables::prj_base::ID, "InitialSpeed", 137, 5.0),
        ],
        ..Tables::NONE
    };

    fn casting(ability: i32) -> (Stage, u32, CastRecord) {
        let mut s = Stage::new();
        let shooter = s.creature(Vec3::ZERO);
        s.show(shooter);
        let cast = CastRecord {
            ability,
            target: s.creature(Vec3::Y * 8.0),
            point: Vec3::Y * 7.0,
            ..CastRecord::RESET
        };
        s.w.orders_mut(shooter).unwrap().current = Some(CommandData {
            kind: USE_ABILITY,
            ints: vec![cast.ability],
            objects: vec![cast.target],
            vectors: vec![cast.point],
            ..Default::default()
        });
        s.w.creature_data_mut(shooter).cast = cast;
        declare_recorded(&mut s.w, shooter);
        (s, shooter, cast)
    }

    fn mark(s: &mut Stage, shooter: u32, id: u32) {
        s.raise(shooter, id, "");
        let mut scripts = Table([(ability::ABILITY_CORE.to_owned(), recorder(Vec::new()))].into());
        hand_out_clip_events(&mut Game::new(&mut s.w, &ROWS, Some(&mut scripts)), &mut s.heard);
    }

    #[test]
    fn spell_marks_load_and_launch_arcane_bolt_before_the_next_command_step() {
        let (mut s, caster, cast) = casting(ARCANE_BOLT);
        // mh_c.stf_spl_d_cst.evt: 9 at 0.17 s, 10 at 0.93 s. The client pass
        // processes each before the projectile manager and the AI event drain.
        mark(&mut s, caster, 9);
        let held = &s.w.loaded_shots(caster).unwrap().queue;
        assert_eq!(held.len(), 1);
        let id = held[0];
        let shot = s.w.projectile(id).unwrap();
        assert_eq!((shot.phase, shot.kind, shot.ability), (Phase::Held, 137, Some(cast)));
        assert_eq!(shot.caster_hook, 2);
        assert!(!shot.from_ammunition);
        assert_eq!(s.w.creature_data(caster).cast, CastRecord::RESET);
        assert_eq!(s.ran(caster, ability::PROJECTILE_LAUNCHED), 0);

        mark(&mut s, caster, 10);
        assert_eq!(s.w.projectile(id).unwrap().phase, Phase::Flying);
        assert!(s.w.loaded_shots(caster).unwrap().queue.is_empty());
        assert_eq!(s.ran(caster, ability::PROJECTILE_LAUNCHED), 1);
        assert!(!s.queued().iter().any(|(_, e)| e.kind == ability::ABILITY_CAST_IMPACT));
    }

    #[test]
    fn spell_marks_queue_flame_blast_once_at_load_before_the_event_drain() {
        let (mut s, caster, cast) = casting(FLAME_BLAST);
        // Same cast clip, projectile row 0: the load calls RaiseAbilityImpact(null).
        mark(&mut s, caster, 9);
        let queued = s.queued();
        let impacts: Vec<_> = queued
            .iter()
            .filter(|(_, e)| e.kind == ability::ABILITY_CAST_IMPACT)
            .map(|(to, e)| (*to, e.data.ints()[0], e.target))
            .collect();
        assert_eq!(impacts, [(caster, FLAME_BLAST, cast.target)]);
        assert!(s.w.loaded_shots(caster).unwrap().queue.is_empty());

        mark(&mut s, caster, 10);
        assert_eq!(s.w.creature_data(caster).cast.hits, cast.hits + 1);
        assert_eq!(s.ran(caster, ability::PROJECTILE_LAUNCHED), 0);
        assert!(!s.queued().iter().any(|(_, e)| e.kind == ability::ABILITY_CAST_IMPACT));
    }

    #[test]
    fn aimed_talent_loads_equipped_ammo_and_runs_ability_core_only_at_release() {
        let (mut s, shooter, cast) = casting(TALENT);
        let arrows = s.w.add(ObjectType::Item, "arrows", "", 0, Vec3::ZERO);
        let mut item = ItemData::of(&ItemTemplate {
            base_item: ARROWS,
            stack: 2,
            ..Default::default()
        });
        item.owner = shooter;
        s.w.insert_part(arrows, item);
        s.w.holdings_mut(shooter)
            .unwrap()
            .equipped
            .insert(SLOT_RANGEDAMMO, arrows);

        mark(&mut s, shooter, 9);
        let id = s.w.loaded_shots(shooter).unwrap().queue[0];
        let shot = s.w.projectile(id).unwrap();
        assert_eq!((shot.phase, shot.kind, shot.ability), (Phase::Held, 11, Some(cast)));
        assert_eq!((shot.target, shot.point), (cast.target, cast.point));
        assert_eq!(s.w.creature_data(shooter).cast, CastRecord::RESET);
        assert_eq!(s.w.item(arrows).unwrap().stack, 2);
        assert_eq!(s.ran(shooter, ability::PROJECTILE_LAUNCHED), 0);

        mark(&mut s, shooter, 10);
        assert_eq!(s.w.projectile(id).unwrap().phase, Phase::Flying);
        assert_eq!(s.w.item(arrows).unwrap().stack, 1);
        assert_eq!(s.ran(shooter, ability::PROJECTILE_LAUNCHED), 1);
        assert!(s.w.loaded_shots(shooter).unwrap().queue.is_empty());
    }

    #[test]
    fn aimed_talent_without_ammunition_raises_impact_only_on_a_visible_load() {
        let (mut s, shooter, cast) = casting(TALENT);
        s.hide(shooter);
        mark(&mut s, shooter, 9);
        s.show(shooter);
        mark(&mut s, shooter, 10);
        assert_eq!(s.w.creature_data(shooter).cast, cast);
        assert_eq!(s.ran(shooter, ability::PROJECTILE_LAUNCHED), 0);
        mark(&mut s, shooter, 9);
        assert!(s.w.loaded_shots(shooter).unwrap().queue.is_empty());
        assert_eq!(s.w.creature_data(shooter).cast.hits, cast.hits + 1);
        assert!(
            s.queued()
                .iter()
                .any(|(receiver, e)| *receiver == shooter && e.kind == ability::ABILITY_CAST_IMPACT)
        );
    }
}
