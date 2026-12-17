//! SetObjectActive's handler, a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::queue;
use crate::game::effects::engine_adds;
use crate::game::effects::shimmer;
use crate::game::performing;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::machine::Machine;
use crate::world::creature::appearance;
use crate::world::objects::script_commands;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // COMMAND_SETACTIVE (140: `00676068 PUSH 0x6618b0 / PUSH 0x8c` in InitializeCommands 0x00675210), 0x006618B0.
    pub(crate) fn set_object_active(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetObjectActive(oObject, bActive, nAnimation = 0, nVFX = 0). A disabled object's commands are cleared, as
        // script.ldf says. The object's top effect animation priority is read first (0x006618B0 calls
        // `GetTopEffectAnimationPriority` 0x0079F270): above 0 it skips the clip, the Wait and the vfx.
        let o = m.pop_object()?;
        let active = m.pop_int()? != 0;
        let animation = opt_int(m, args, 3, 0)?;
        let vfx = opt_int(m, args, 4, 0)?;
        // Improvement over the exe. Kal'Hirol's ambient fight script places
        // and activates the team only if the previous scene has fully retired.
        // It also forwards ENTER to trigger_core, whose generic encounter loop
        // can wake individual apparitions at their offstage positions (100 m
        // below the floor). Only the scene owner can start them at their marks.
        // Keep the generic handler's other work and all normal encounters intact.
        if active
            && m.script.eq_ignore_ascii_case("trigger_core")
            && self
                .game
                .world
                .script_state(m.caller)
                .is_some_and(|s| s.script.eq_ignore_ascii_case("ltl300tr_ap0_ambient_fight"))
            && self
                .game
                .world
                .script_state(o)
                .is_some_and(|s| s.script.eq_ignore_ascii_case("ltl300cr_apparition_core"))
        {
            return Ok(());
        }
        // `GetObjectById` (0x005D5BE0, called at 0x00661958): an area, the module or the party answers null as no
        // object does, and nothing is done (0x00661961): `World::object`.
        let Some(object) = self.game.world.object(o) else {
            return Ok(());
        };
        let Some(activity) = self.game.world.activity(o) else {
            return Ok(());
        };
        // IsActive (slot 0x6C) is false during a pending deactivation. A second deactivation then does
        // nothing, while activation clears the pending commands (0x00661996, 0x00661A95).
        if activity.is_active() == active {
            return Ok(());
        }
        let kind = object.kind;
        let pending = activity.deactivating;
        // GetTopEffectAnimationPriority, called at 0x00661977.
        let priority = self
            .game
            .world
            .effects(o)
            .and_then(crate::game::effects::animation::top_animation_effect) // 0x00661977
            .map_or(0, crate::game::effects::animation::animation_priority); // 0x00661977
        let animated = animation != 0 && priority <= 0; // 0x006619C3/0x006619CB, 0x00661AA0/0x00661AA8
        if active {
            // The pending animated deactivation (+0x421) is ended by clearing every command first (0x006619A2).
            if pending {
                let tables = self.game.tables;
                // ClearAllCommands(1, 1) called at 0x006619AA
                self.game.world.clear_all_commands_with(tables, o, true, true);
            }
            // slot 0x140(1), with the tables: a creature's activation snaps it
            script_commands::set_active(&mut self.game, o, true);
            if animated {
                // Slot 0xB0 at 0x006619F0 is called on every CCObject, including placeables.
                crate::animation::play::played(self.game.world, self.game.tables, o, animation, 1.0, -1.0, true);
            }
        } else if animated {
            // A command of type 0xE (PlayAnimation) with the animation, static, queued at the front, and the object
            // made non-interactive (0x00661AA8). The pending-deactivation byte +0x421 is set below, after the
            // deactivation visual effect is applied, and the object goes inactive when that command ends
            // (`PlayAnimationEnd` 0x00746E80 calls slot 0x140(0) once +0x421 was set: `World::command_ended`).
            let play = crate::game::commands::CommandData {
                kind: crate::game::commands::PLAY_ANIMATION,
                ints: vec![animation],
                is_static: true,
                ..crate::game::commands::CommandData::default()
            };
            // QueueCommand(play, 1, -1) called at 0x00661B16
            queue::queue_new_command(&mut self.game, o, play, -1, true);
            shimmer::set_object_interactive(&mut self.game, o, false); // SetObjectInteractive(0), 0x0069BA70
        } else {
            // A creature in the active party is not deactivated: CCCreature's SetActive(false) (0x006B5D90) only
            // clears its +0x421 when IsFollower (0x00631830) holds it (0x006B5D9C-0x006B5DC6, DAOLib
            // dev/PARTY.md), so it stays active with its commands.
            script_commands::set_active(&mut self.game, o, false); // slot 0x140(0), called at 0x00661B40
        }
        if !animated {
            return Ok(());
        }
        // AnimationLength (0x00694E50 at 0x00661A0F and 0x00661B9E) measures the requested row, not
        // Play's replacement or transition chain. Placeables have their own appearance table and tree.
        let ms = if active || vfx != 0 {
            let world = &*self.game.world;
            let tables = self.game.tables;
            let seconds = world.model_state(o).and_then(|model| match kind {
                ObjectType::Creature => {
                    tables.animation_length(model.appearance, appearance::gender(world.creature(o)), animation)
                }
                ObjectType::Placeable => tables.placeable_animation_length(model.appearance, animation),
                _ => None,
            });
            let body = seconds.is_some() || world.playing_rows(o).is_some();
            let named = body && seconds.is_none() && crate::animation::rows::get_anim_name(tables, animation).is_some();
            crate::animation::animation_length(body, animation, seconds, named)
        } else {
            0
        };
        if active {
            // Even a bodyless object queues the static Wait (0 ms). The command remains observable to
            // scripts. BlendLength (0x00694FE0 at 0x00661A23) takes a fifth in whole milliseconds.
            let wait = crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ints: vec![ms - performing::blend_length(ms, performing::BLEND_CODE_FIFTH)],
                is_static: true,
                ..crate::game::commands::CommandData::default()
            };
            queue::queue_new_command(&mut self.game, o, wait, -1, true); // 0x00661A79
        }
        // Improvement over the exe (#524): vanilla `ScriptCommand::SETACTIVE` (0x006618B0) sets `deactivationPending = 1`
        // (+0x421, 0x00661B1F) before calling `AddEffect` (0x00661BD6), causing `EffectsManager::ApplyEffect`
        // (0x007A0E30) to see `CCObject::IsActive()` (0x00699FA0: `active && !pending`) return false and skip
        // `ApplyVisualEffect` (0x007A00A0), suppressing the deactivation VFX requested by shipped scripts (e.g.
        // `cir300pt_fade_*.ncs`, `cir300cr_sloth_fight.ncs`). Applying the visual while the object is still active,
        // then marking `deactivating = true`, plays the deactivation visual while keeping general inactive-holder
        // rules in `game::effects::life::application` intact.
        if vfx != 0 {
            // Duration type 2, 0x00661B99 in 0x006618B0, the effect type 4 made at 0x00661B7A.
            engine_adds::apply_visual_effect(&mut self.game, o, vfx, 2, ms, 0); // 0x006618B0: 0x00661B7A
        }
        if !active && let Some(x) = self.game.world.activity_mut(o) {
            x.deactivating = true;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;

    use crate::scripting::commands::world::tests_support::tests::DEACTIVATE_ANIMATION;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};

    struct Clips(Option<f32>);
    impl crate::world::game::Data for Clips {
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::tables::anim_base::ID && column == "AnimName" && row == DEACTIVATE_ANIMATION)
                .then(|| "disappear".into())
        }
        fn has_animation(&self, _: &crate::world::World, _: u32, row: i32) -> Option<bool> {
            Some(row == DEACTIVATE_ANIMATION && self.0.is_some())
        }
        fn placeable_animation_length(&self, _: i32, row: i32) -> Option<f32> {
            assert_eq!(row, DEACTIVATE_ANIMATION);
            self.0
        }
    }

    #[test]
    fn animated_placeable_activation_queues_a_static_wait_and_the_full_visual() {
        use crate::animation::play::Played;
        use crate::game::commands::WAIT;
        use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
        use crate::world::state::object::ObjectType;

        for (clip, wait_ms, visual_ms) in [(Some(0.503), 403, 503), (None, 0, 0)] {
            let (mut w, area) = world();
            let id = w.add(ObjectType::Placeable, "barrier", "", area, Vec3::ZERO);
            w.set_active(id, false);
            let args = [
                Value::Object(id),
                Value::Int(1),
                Value::Int(DEACTIVATE_ANIMATION),
                Value::Int(1533),
            ];
            crate::test_support::call_with_data(&mut w, Some(&Clips(clip)), id, SET_OBJECT_ACTIVE, &args, 4)
                .0
                .unwrap();
            let played = w.take_told::<Played>();
            assert_eq!(played.len(), usize::from(clip.is_some()));
            if let Some(play) = played.first() {
                assert_eq!((play.object, play.row), (id, DEACTIVATE_ANIMATION));
            }
            let wait = w.orders(id).unwrap().commands.front().unwrap();
            assert_eq!((wait.kind, wait.is_static, wait.int(0)), (WAIT, true, wait_ms));
            let visual = w
                .effects(id)
                .unwrap()
                .valid()
                .find(|e| e.kind == crate::game::effects::TYPE_VISUAL_EFFECT)
                .unwrap();
            assert_eq!(
                (visual.creator, visual.duration_type, visual.duration_ms),
                (id, 2, visual_ms)
            );
        }
    }

    #[test]
    fn animated_placeable_deactivation_finishes_with_or_without_a_clip() {
        use crate::game::carry_out::step_object_commands;
        use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
        use crate::scripting::events::end_finished_command;
        use crate::world::state::object::ObjectType;

        for seconds in [Some(0.5), None] {
            let (mut w, area) = world();
            let id = w.add(ObjectType::Placeable, "barrier", "", area, Vec3::ZERO);
            let args = [
                Value::Object(id),
                Value::Int(0),
                Value::Int(DEACTIVATE_ANIMATION),
                Value::Int(0),
            ];
            crate::test_support::call(&mut w, id, SET_OBJECT_ACTIVE, &args);
            let data = Clips(seconds);
            let tick = |w: &mut crate::world::World| {
                end_finished_command(w, &data, id);
                step_object_commands(&mut crate::game::Game::new(w, &data, None), id, 100.0);
            };
            tick(&mut w);
            if seconds.is_some() {
                tick(&mut w);
                tick(&mut w);
                let a = w.activity(id).unwrap();
                assert!(a.active && a.deactivating);
            }
            for _ in 0..7 {
                tick(&mut w);
            }
            let a = w.activity(id).unwrap();
            assert!(!a.active && !a.deactivating);
            assert!(w.orders(id).unwrap().current.is_none());
        }
    }

    /// SetObjectActive(o, FALSE, animation) that plays its animation makes the object non-interactive through
    /// `CCObject::SetObjectInteractive(0)` (0x0069BA70, from 0x00661AA8), the whole function: with the byte clear no
    /// slot 0x94 answers yes, so the object's interactive marker (its innate type 2 effects) is ended
    /// (`RemoveInnateType2Effects` 0x0069B830) and no script or player sees it on an object that is going away.
    #[test]
    fn set_object_active_0x006618b0_an_animated_deactivation_ends_the_interactive_marker() {
        use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
        const MARKER: i32 = crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        *w.effects_mut(c).unwrap() = vec![crate::game::effects::EffectData {
            id: 1,
            kind: MARKER,
            duration_type: crate::game::effects::DURATION_INNATE,
            ..Default::default()
        }]
        .into();
        let args = [
            Value::Object(c),
            Value::Int(0),
            Value::Int(DEACTIVATE_ANIMATION),
            Value::Int(0),
        ];
        crate::test_support::call(&mut w, c, SET_OBJECT_ACTIVE, &args);
        assert!(w.activity(c).unwrap().deactivating, "the animation plays");
        assert_eq!(i32::from(w.standing(c).unwrap().interaction.interactive), 0);
        assert!(
            w.effects(c).unwrap().iter().all(|e| e.kind != MARKER || e.invalid),
            "the marker ended"
        );
    }
}
