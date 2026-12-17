//! The script commands' handlers of a creature's presentation (EnableWeaponTrail, SetPhysicsController, SetSoundSet,
//! SetLookAtEnabled, CreatePool), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::ai::movement;
use crate::game::party::selection;
use crate::gui::PHYSICS_DISABLED;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::placement;

impl Functions<'_> {
    // EnableWeaponTrail 0x0065E420 (the creature's +0xB6D byte).
    pub(crate) fn enable_weapon_trail(&mut self, m: &mut Machine) -> Result<(), String> {
        // EnableWeaponTrail (0x006A01B0): the flag (+0xB6D) is kept, and the weapons told, only where the creature has
        // an animation base (the virtual 0x60 of its +0x70, tested at 0x006A01C0): one made once at its load for a
        // first appearance row whose model kind is not 0 (`AnimBase::Create` 0x00A61770, as `SetAppearanceType` reads
        // it: `Data::model_takes_appearance` answers none for a row with no kind). The host switches its weapons'
        // trails at each run ([`TrailsEnabled`](crate::rendering::weapon_trail::TrailsEnabled)).
        let o = m.pop_object()?;
        let on = m.pop_int()? != 0;
        let data = self.game.tables;
        if let Some(appearance) = self.game.world.model_state(o).map(|m| m.appearance)
            && let Some(cd) = self.game.world.creature_mut(o)
        {
            let first = cd.first_appearance.unwrap_or(appearance);
            let has_base = data.model_takes_appearance(first, first).is_some(); // the virtual 0x60 call at 0x006A01BC
            if has_base {
                cd.weapon_trail = on;
                let told = crate::rendering::weapon_trail::TrailsEnabled { creature: o, on };
                self.game.world.tell(told);
            }
        }
        Ok(())
    }

    pub(crate) fn set_physics_controller(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetPhysicsController (0x0066BE50, case at 0x0066C01D; DAOLib dev/script_commands/effect_access.md, the key
        // read in dev/COMBAT.md "PHYSICS_DISABLED"): on a creature alone, its local PHYSICS_DISABLED (the engine's
        // well-known variable {0, 0xB}) set to !bEnable through ForScript_SetLocalInt (0x0066C046), then the
        // capsule controller (+0x770) built or destroyed, and the controller's interaction count set to 1 or 0.
        // The write's create flag is 0 (effect_access.md "The create flag": the finder 0x00703BF0 adds a record
        // only on a miss with create set, 0x00703C08), so 839 never creates PHYSICS_DISABLED: it writes it only
        // where the creature already has it (the template loader 0x00704240 and the engine's 0x007BC4DB and
        // 0x007F457A create it), and builds or removes the controller either way.
        // The controller is computed from the creature's state (`has_controller`), so for a creature that has the
        // variable the destroy (0x0069EDC0 at 0x0066C088) is the variable's write; the build
        // (`CreatePhysicsController(-1, -1)`, CALL 0x006B1ED0 at 0x0066C06D) is asked only of a creature that had none
        // before the write (`CMP [ESI+0x770], 0` at 0x0066C052), its snap where its gates now let it build one.
        // Left: the destroy for a creature with no PHYSICS_DISABLED to write. The exe frees its capsule (+0x770) all
        // the same, until the next build; `has_controller` keeps no capsule of its own to free and goes on answering
        // from the gates, so such a creature is only taken out of the controllers' interaction (the count's 0, below).
        let (o, enable) = Self::pop_object_property_value(m, args)?;
        let enable = enable != 0;
        if !self.is_creature(o) {
            return Ok(()); // the creature cast, slot 0x10 at 0x0066BEB8
        }
        let had = placement::has_controller(self.game.world, self.game.tables, o);
        if let Some(c) = self
            .game
            .world
            .script_state_mut(o)
            .filter(|c| c.locals.ints.contains_key(PHYSICS_DISABLED))
        {
            c.locals.ints.insert(PHYSICS_DISABLED.into(), i32::from(!enable)); // CALL 0x00703DB0 at 0x0066C046
        }
        if enable && !had {
            self.game.world.create_physics_controller(self.game.tables, o); // CALL 0x006B1ED0 at 0x0066C06D
        }
        // `SetControllerInteractionCount` (0x0069EBB0) with 1 (0x0066C076) or 0 (0x0066C091).
        movement::set_controller_interaction_count(self.game.world, o, i32::from(enable));
        Ok(())
    }

    pub(crate) fn set_sound_set(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetSoundSet(oCreature, sSoundSet) (`ScriptCommand::SETSOUNDSET` 0x00664350): the object, then the string;
        // a creature (GetCreatureById) takes it as its set and its default (`ForScript_SetSoundSet`, flag 1).
        let o = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        crate::world::creature::set_sound_set::set_sound_set(self.game.world, o, &name, true);
        Ok(())
    }

    pub(crate) fn set_look_at_enabled(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetLookAtEnabled(oCreature, bEnabled) (case 0x325 of 0x0066BE50, into `CCCreature::SetLookAtEnabled`
        // 0x0069EA50): the look-at applies it, on its next update (the byte +0x76C). A case of the creature cast alone
        // (slot 0x10 at 0x0066BEB8, `JZ` at 0x0066BEC2): any other object falls through to cases that do not take
        // 0x325, and nothing is asked. The flag is any non-zero (`SETNZ` at 0x0066BFDF).
        let (o, enabled) = Self::pop_object_property_value(m, args)?;
        let enabled = enabled != 0;
        if self.is_creature(o)
            && let Some(look) = self.game.world.look_at(o)
        {
            look.set_look_at_enabled(enabled); // CALL 0x0069EA50 at 0x0066BFE3
        }
        Ok(())
    }

    // CreatePool (0x006598D0, DAOLib dev/script_commands/objects.md): the pool in the area of the controlled
    // creature (`World::create_pool`; its creatures come at the load's step 5, `create::create_pool_creatures`). A
    // failed pop fails the command (-639, 0x00659937); with no controlled
    // creature, or one whose area is no area, `CCArea::CreatePool` is not called and the script gets FALSE
    // (`JZ` at 0x00659965).
    pub(crate) fn create_pool_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let template = m.stack_pop_resource()?; // StackPopResource, 0x0065991D
        let size = m.pop_int()?; // StackPopInteger, 0x0065994D
        let area = selection::get_controlled_creature_area(self.game.world); // CALL 0x005D6B30 at 0x0065995C
        // CALL 0x00687410 at 0x00659981
        let world = &mut *self.game.world;
        let made = area.is_some_and(|area| world.get(area).is_some() && world.create_pool(area, &template, size));
        m.push(Value::Int(made.into())); // StackPushInteger, 0x00659992
        Ok(())
    }
}

/// `ScriptCommand::CREATEPOOL` (0x006598D0): the template resource and the size popped, the pool asked of the
/// controlled creature's area (`CCArea::CreatePool` 0x00687410), its answer pushed.
#[cfg(test)]
mod create_pool_tests {
    use crate::gui::GameMode;
    use crate::scripting::commands::names::CREATE_POOL;
    use crate::scripting::contract_tests::{Ran, call, res, st};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Float as F, Int as I};
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::pool::EMPTY_SLOT;
    use crate::world::state::object::ObjectType;

    /// CreatePool run by the hero with `args` (the first on top).
    fn run(w: &mut World, args: &[Value]) -> Ran {
        let hero = w.hero();
        call(w, hero, CREATE_POOL, args)
    }

    /// A top cell that is no resource fails the command (StackPopResource at 0x0065991D, -639 at 0x00659937); the
    /// resource comes first, the size under it, and a size that is no int fails the command (JZ at 0x00659954): no
    /// pool either way.
    #[test]
    fn create_pool_0x006598d0_fails_on_a_template_that_is_no_resource_or_a_size_that_is_no_int() {
        for (cells, case) in [
            ([st("wolf.utc"), I(3)], "a template that is no resource"),
            ([res("wolf.utc"), F(3.0)], "a size that is no int"),
            ([I(3), res("wolf.utc")], "the resource is popped first"),
        ] {
            let (mut w, area) = world();
            w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
            assert!(!run(&mut w, &cells).ok(), "{case}");
            assert_eq!(w.pool(area, "wolf.utc"), None, "{case}");
        }
    }

    /// No controlled creature, or one whose area is no area (`GetControlledCreatureArea` 0x005D6B30 null, JZ at
    /// 0x00659965): CCArea::CreatePool is not called and FALSE is pushed, even in the loading mode.
    #[test]
    fn create_pool_0x006598d0_pushes_false_without_a_controlled_creatures_area() {
        let (mut w, area) = world();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        let hero = w.hero();
        w.party_state_mut().selection.put(&[]);
        let ran = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(0)]);
        assert_eq!(w.pool(area, "wolf.utc"), None);

        w.party_state_mut().selection.put(&[hero]);
        let module = w.module();
        w.put_in_area(hero, module); // an object that is no area
        assert_ne!(w.get(module).map(|o| o.kind), Some(ObjectType::Area));
        let ran = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(0)]);
        assert_eq!(w.pool(module, "wolf.utc"), None);
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }

    /// With the controlled creature in an area the pool is opened there, `size` slots empty, and CreatePool's answer
    /// pushed: TRUE the first time, FALSE for a template already pooled (0x00687410), and nothing in another area.
    #[test]
    fn create_pool_0x006598d0_opens_the_pool_in_the_controlled_creatures_area() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), crate::math::Vec3::ZERO);
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        let ran = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(1)]);
        assert_eq!(w.pool(area, "wolf.utc"), Some(&[EMPTY_SLOT; 3][..]));
        assert_eq!(w.pool(other, "wolf.utc"), None);
        assert_eq!(run(&mut w, &[res("wolf.utc"), I(3)]).stack, [I(0)], "that pool exists");
    }

    /// CreatePool's refusals come back as FALSE: outside the loading mode, and for a size outside 1 to 50 (0x00687410).
    #[test]
    fn create_pool_0x006598d0_pushes_create_pools_refusal() {
        let (mut w, area) = world();
        assert_eq!(
            run(&mut w, &[res("wolf.utc"), I(3)]).stack,
            [I(0)],
            "not the loading mode"
        );
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        assert_eq!(run(&mut w, &[res("wolf.utc"), I(51)]).stack, [I(0)]);
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }
}

#[cfg(test)]
mod tests {
    use crate::audio::sound_set::loads_asked;
    use crate::scripting::commands::names::{ENABLE_WEAPON_TRAIL, SET_SOUND_SET};
    use crate::scripting::contract_tests::{Given, Ran, action, calling, run, run_given, st};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Runs `SetSoundSet` (182) with `cells` pushed in order (the last is the top: the creature), then pushes `after`.
    /// The steps asked before are cleared first, so the steps told are this call's alone.
    fn set_sound_set(w: &mut World, cells: &[Value], after: &[Value]) -> Ran {
        w.forget_told::<crate::gui::sound::SoundRequest>();
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(action(SET_SOUND_SET, 2));
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let hero = w.hero();
        run(w, hero, ops)
    }

    /// The creature's set and default set, "" for none.
    fn sound_sets(w: &World, o: u32) -> (String, String) {
        w.creature(o)
            .map_or_default(|c| (c.voice.sound_set.clone(), c.voice.default_sound_set.clone()))
    }

    /// `SetSoundSet` (0x00664350): a first cell that is no object fails the command (-639, `JNZ` at 0x006643AD not
    /// taken), and so does a second cell that is no string (-639, `JNZ` at 0x006643CD not taken): no set changes and no
    /// load is asked.
    #[test]
    fn set_sound_set_0x00664350_fails_on_a_creature_that_is_no_object_or_a_name_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = sound_sets(&w, hero);
        for cells in [[st("ss_new"), I(3)], [I(4), Value::Object(hero)]] {
            assert!(!set_sound_set(&mut w, &cells, &[]).ok(), "{cells:?}");
            assert_eq!(sound_sets(&w, hero), before);
            assert!(loads_asked(&w).is_empty());
        }
    }

    /// `SetSoundSet` (0x00664350): an object that is no creature (`GetCreatureById` 0x005D58C0 null, `JZ` at
    /// 0x006643F5) takes nothing.
    #[test]
    fn set_sound_set_0x00664350_does_nothing_for_an_object_that_is_no_creature() {
        let (mut w, _) = crate::test_support::world();
        let chest = w.add(ObjectType::Placeable, "chest", "", 1, crate::math::Vec3::ZERO);
        assert!(set_sound_set(&mut w, &[st("ss_new"), Value::Object(chest)], &[]).ok());
        assert_eq!(sound_sets(&w, chest), (String::new(), String::new()));
        assert!(loads_asked(&w).is_empty());
    }

    /// `SetSoundSet` (0x00664350): a creature is given the name as its set and, with the flag 1 (`PUSH 0x1` at
    /// 0x006643F7), as its default (`ForScript_SetSoundSet` 0x006BD0E0: +0x96C, +0x988), and the set's load is asked
    /// (0x006BD182). The command answers 0 (`XOR EAX,EAX` at 0x00664412) and pushes nothing: the script goes on.
    #[test]
    fn set_sound_set_0x00664350_gives_a_creature_the_set_and_its_default() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let ran = set_sound_set(&mut w, &[st("ss_new"), Value::Object(hero)], &[I(8)]);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(8)]);
        assert_eq!(sound_sets(&w, hero), ("ss_new".to_owned(), "ss_new".to_owned()));
        assert_eq!(loads_asked(&w), [(hero, "ss_new".to_owned())]);
    }

    /// `SetSoundSet` (0x00664350) over `ForScript_SetSoundSet` (0x006BD0E0): a name equal to the creature's set (exact,
    /// at 0x006BD12D) changes nothing, the default included, and asks no load; one in another case is a new set.
    #[test]
    fn set_sound_set_0x00664350_the_same_set_changes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.creature_data_mut(hero).voice.sound_set = "ss_a".to_owned();
        w.creature_data_mut(hero).voice.default_sound_set = "ss_b".to_owned();
        assert!(set_sound_set(&mut w, &[st("ss_a"), Value::Object(hero)], &[]).ok());
        assert_eq!(sound_sets(&w, hero), ("ss_a".to_owned(), "ss_b".to_owned()));
        assert!(loads_asked(&w).is_empty());
        assert!(set_sound_set(&mut w, &[st("SS_A"), Value::Object(hero)], &[]).ok());
        assert_eq!(sound_sets(&w, hero), ("SS_A".to_owned(), "SS_A".to_owned()));
        assert_eq!(loads_asked(&w), [(hero, "SS_A".to_owned())]);
    }

    /// `SetSoundSet` (0x00664350) over `ForScript_SetSoundSet` (0x006BD0E0): an empty name is stored as the set and the
    /// default, but loads nothing (0x006BD173).
    #[test]
    fn set_sound_set_0x00664350_an_empty_name_is_stored_and_loads_nothing() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.creature_data_mut(hero).voice.sound_set = "ss_a".to_owned();
        assert!(set_sound_set(&mut w, &[st(""), Value::Object(hero)], &[]).ok());
        assert_eq!(sound_sets(&w, hero), (String::new(), String::new()));
        assert!(loads_asked(&w).is_empty());
    }

    /// EnableWeaponTrail (0x0065E420) over the cells given (the first is the top), with two arguments.
    fn enable_weapon_trail(w: &mut World, cells: &[Value]) -> Ran {
        let mut ops = calling(ENABLE_WEAPON_TRAIL, 2, cells);
        ops.push(Op::Retn);
        let given = Given {
            tables: Some(&EveryModelHasAKind),
            ..Given::default()
        };
        run_given(w, OBJECT_INVALID, ops, given)
    }

    /// A host whose every appearance row has a model kind, so every creature has an animation base.
    struct EveryModelHasAKind;

    impl crate::world::game::Data for EveryModelHasAKind {
        fn model_takes_appearance(&self, _: i32, _: i32) -> Option<bool> {
            Some(true)
        }
    }

    /// StackPopObject (0x0065E43D) then StackPopInteger (0x0065E45C): either failing returns -639 (0x0065E446) and the
    /// script fails, the creature's flag untouched.
    #[test]
    fn enable_weapon_trail_0x0065e420_fails_the_script_when_a_pop_fails() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        for cells in [
            vec![],
            vec![I(1), Value::Object(hero)],
            vec![Value::Object(hero), Value::Float(1.0)],
        ] {
            assert!(!enable_weapon_trail(&mut w, &cells).ok(), "{cells:?}");
        }
        assert!(!w.creature_data(hero).weapon_trail);
    }

    /// A creature (GetCreatureById 0x0065E46F) is given `nEnable != 0` (SETNZ at 0x0065E47D) through
    /// ForScript_EnableWeaponTrail (0x0065E483): any non-zero on, 0 off. The two arguments are popped and nothing
    /// pushed: the cell beneath them stays. Each run switches the weapons held (0x006A01B0 calls 0x00A676F0 with no
    /// test of the byte +0xB6D), so a run that repeats the creature's setting is told the host too.
    #[test]
    fn enable_weapon_trail_0x0065e420_gives_a_creature_the_flag_as_a_bool() {
        use crate::rendering::weapon_trail::TrailsEnabled;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let runs = [(7, true), (0, false), (-1, true), (1, true)];
        for (flag, on) in runs {
            let ran = enable_weapon_trail(&mut w, &[Value::Object(hero), I(flag), I(5)]);
            assert!(ran.ok());
            assert_eq!(ran.stack, [I(5)]);
            assert_eq!(w.creature_data(hero).weapon_trail, on, "{flag}");
        }
        let told: Vec<_> = w.told_iter::<TrailsEnabled>().copied().collect();
        let asked: Vec<_> = runs.map(|(_, on)| TrailsEnabled { creature: hero, on }).into();
        assert_eq!(told, asked);
    }

    /// An id that is no creature skips the call (JZ at 0x0065E476) and still answers 0 (0x0065E488): the script goes
    /// on.
    #[test]
    fn enable_weapon_trail_0x0065e420_does_nothing_for_no_creature() {
        let (mut w, area) = crate::test_support::world();
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, crate::math::Vec3::ZERO);
        assert!(enable_weapon_trail(&mut w, &[Value::Object(placeable), I(1)]).ok());
        assert!(w.creature(placeable).is_none_or(|c| !c.weapon_trail));
        assert!(enable_weapon_trail(&mut w, &[Value::Object(OBJECT_INVALID), I(1)]).ok());
    }
}
