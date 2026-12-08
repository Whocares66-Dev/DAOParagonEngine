/// The effects' and combat's tests lodged here (the commands' contract tests, open list item 22).
mod commands_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
    use crate::test_support::{call, creature, world};
    use crate::{
        game::commands::{ATTACK, CommandData},
        world::World,
    };

    /// `EffectsManager::ApplyEffectType2` (0x007A01A0, 0x007A01CD): the type 2 effect's visual starts only with the
    /// LootShimmer option on; its own int 0 is written the row 0x47B either way (`MOV ECX,ESI` at 0x007A01B3: the
    /// effect's arrays, not the engine's), whatever the script gave there, and the visual made copies it into engine
    /// int 2 (0x007A00EA..0x007A00F5) and is handed to the host.
    #[test]
    fn apply_effect_type_2_0x007a01a0_starts_its_visual_only_with_loot_shimmer_on() {
        use crate::game::effects::shimmer::SHIMMER_ROW;

        use crate::scripting::value::Value::{Engine as E, Float, Int, Object};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let shown = |w: &mut World, on: bool| {
            w.interface_mut().loot_shimmer = on;
            let id = crate::world::state::engine_structures::EngineData::Effect(crate::game::effects::EffectData {
                kind: 2,
                script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                    ints: vec![77],
                    ..crate::game::data_arrays::Lists::default()
                }),
                ..Default::default()
            });
            let effect = E(crate::scripting::value::Engine::new(0x13, id));
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[Int(1), effect, Object(c), Float(0.0), Object(hero), Int(0)],
            );
            let e = w
                .effects(c)
                .unwrap()
                .iter()
                .rev()
                .find(|e| e.kind == 2)
                .unwrap()
                .clone();
            assert_eq!(e.script.ints().first(), Some(&SHIMMER_ROW));
            let handed = {
                let shown = w.visuals().shown();
                w.visuals_mut().forget_shown();
                shown
            };
            (
                e.engine.ints().get(2).copied().unwrap_or(0),
                handed == [(c, e.id, SHIMMER_ROW)],
            )
        };
        assert_eq!(shown(&mut w, false), (0, false));
        assert_eq!(shown(&mut w, true), (SHIMMER_ROW, true));
    }

    /// `CCCreature::PlayMissEvadeReaction` (0x006AAE20) counts the attacker's waiting commands (the list at +0x2CC,
    /// size +0x2D4, 0x006AAEC6): `StartNextCommand` (0x0073C7D0) pops the head into the command under way, so an
    /// attacker mid-attack with nothing queued after it counts 0 and the idle target may evade; one more queued behind
    /// it counts 1 and the target may not.
    #[test]
    fn play_miss_evade_reaction_0x006aae20_counts_only_the_waiting_commands() {
        use crate::game::performing::{evade_allowed, waiting_commands};
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, Vec3::ZERO);
        let attack = || CommandData {
            kind: ATTACK,
            ..CommandData::default()
        };
        w.add_command(attacker, attack());
        assert_eq!(waiting_commands(&w, attacker), 1);
        w.start_next(attacker, &crate::game::NoTables);
        assert!(w.orders(attacker).unwrap().current.is_some());
        assert_eq!(waiting_commands(&w, attacker), 0);
        assert!(evade_allowed(None, waiting_commands(&w, attacker), false));
        w.add_command(attacker, attack());
        assert!(!evade_allowed(None, waiting_commands(&w, attacker), false));
    }

    /// `CCCreature::PlayMissEvadeReaction` (0x006AAE20): 176 on an even rand() and 181 on an odd one, whatever the
    /// clips (0x006AAFBA to 0x006AAFD2); the facing test takes the 3-D way to the attacker normalised, then
    /// `Vector3::AngleBetween` on the ground against the orientation vector, so a height difference alone does not
    /// refuse, and an attacker on the target's own spot is at (1, 0, 0).
    #[test]
    fn play_miss_evade_reaction_0x006aae20_draws_the_row_by_parity_and_faces_on_the_ground() {
        use crate::game::performing::{evade_faces, evade_row};
        /// Fixture: rand() draws, one even and one odd.
        const EVEN: u32 = 4;
        /// Fixture: an odd rand() draw.
        const ODD: u32 = 7;
        /// Fixture: an attacker straight ahead of a target facing north, and well above it.
        const AHEAD_ABOVE: Vec3 = Vec3::new(0.0, 2.0, 3.0);
        /// Fixture: an attacker 45 degrees off to the side.
        const AT_45: Vec3 = Vec3::new(2.0, 2.0, 0.0);
        use crate::game::performing::{EVADE_V1, EVADE_V2};
        assert_eq!((evade_row(EVEN), evade_row(ODD)), (EVADE_V2, EVADE_V1));
        let north = Vec3::new(0.0, 1.0, 0.0);
        // Straight ahead and well above: the angle on the ground is 0.
        assert!(evade_faces(Vec3::ZERO, AHEAD_ABOVE, north));
        // 45 degrees off to the side refuses.
        assert!(!evade_faces(Vec3::ZERO, AT_45, north));
        // On the target's spot the way is (1, 0, 0): 90 degrees from north, so refused; from east, faced.
        assert!(!evade_faces(Vec3::ZERO, Vec3::ZERO, north));
        assert!(evade_faces(Vec3::ZERO, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)));
    }
}

mod orders_tests {
    use super::super::Orders;
    use crate::game::commands::{CommandData, WAIT};
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// An item made, with a wait queued.
    fn waiting(w: &mut World) -> u32 {
        let item = w.add(ObjectType::Item, "i", "", OBJECT_INVALID, Vec3::ZERO);
        w.add_command(
            item,
            CommandData {
                kind: WAIT,
                ..Default::default()
            },
        );
        item
    }

    /// The types of the commands queued on the object of id `id`, none for an id naming no object.
    fn queued(w: &World, id: u32) -> Option<Vec<i32>> {
        w.orders(id).map(|o| o.commands.iter().map(|c| c.kind).collect())
    }

    /// When an object is made it shall have no command queued, under way or finished; a command queued on it shall be
    /// found by the object's id, on the object's own entity; once the object is destroyed its id shall find no
    /// commands.
    #[test]
    fn an_objects_commands_are_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let made = w.add(ObjectType::Item, "made", "", OBJECT_INVALID, Vec3::ZERO);
        let fresh = w.orders(made).expect("made with its commands");
        assert!(fresh.commands.is_empty() && fresh.current.is_none() && fresh.previous.is_none());
        assert_eq!(fresh.command_result, 0);
        let item = waiting(&mut w);
        assert_eq!(queued(&w, item), Some(vec![WAIT]));
        let entity = w.entity_of(item).unwrap();
        assert_eq!(
            w.ecs().get::<Orders>(entity).map(|o| o.commands.len()),
            Some(1),
            "on its entity"
        );
        w.destroy(item);
        assert_eq!(queued(&w, item), None, "gone with the object");
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring the
    /// commands it has.
    #[test]
    fn a_world_moved_in_brings_each_objects_commands() {
        let mut made = World::default();
        let item = waiting(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(queued(world, item), Some(vec![WAIT]));
    }
}
