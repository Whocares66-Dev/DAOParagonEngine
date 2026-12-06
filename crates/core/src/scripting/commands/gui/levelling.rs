//! The level-up and character generation script commands' handlers (SetAutoLevelUp, GetMaxLevel, StartCharGen, CharGen_ClearAbilityList), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::abilities::giving;
use crate::game_modes::chargen::gui_char_gen_base;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::exptable;
use crate::world::properties;
use crate::world::state::object::ObjectType;

/// The experience property, properties.gda's row whose Max caps the levels (`CCParty::CCParty` 0x0063A3C0 reads row
/// 0x13 at 0x0063B7A5).
const EXPERIENCE: i32 = 19;

impl Functions<'_> {
    // SetAutoLevelUp 0x0066B900.
    pub(crate) fn set_auto_level_up(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetAutoLevelUp (0x00719B10, DAOLib dev/script_commands/inventory.md): the int as
        // given on the creature's party data (tested at +0x1B4, whose quick bars are here: the hero has it, a creature
        // that left the pool keeps it), which a member of the party pool gets at its join: the pool join
        // 0x0063A020 calls SetAutoLevelUp at 0x0063A0C1, before EnsureCreatureAbilities at 0x0063A11C makes the data, so on a
        // first join it does nothing (inventory.md); nothing for a creature without the data.
        // The handler (0x0066B900): the object, then the int (a cell of another kind fails the command, -639: the jumps
        // to 0x0066B91E), then the creature by `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B956), so an id the party
        // data's map still holds after its creature was destroyed changes nothing.
        let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B915
        let auto = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x0066B93C
        let creature = self.game.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature); // CALL 0x005D58C0 at 0x0066B94F
        if creature && self.game.world.interface().quickbars.contains_key(&o) {
            // ForScript_SetAutoLevelUp, CALL 0x00719B10 at 0x0066B96E; its party-data test at 0x00719B17
            self.game.world.interface_mut().auto_level_up.insert(o, auto);
        }
        Ok(())
    }

    pub(crate) fn get_max_level(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetMaxLevel (0x00662F00, inventory.md): the last row index of the experience table
        // (164) whose XP is at most properties.gda's (98) Max for experience (row 19), as the
        // party's constructor works it out.
        // As `CCParty::CCParty` (0x0063B76E-0x0063B801) stores it at +0xC4: 0 unless both tables are found and the
        // Max cell read (0x0063B78D-0x0063B7AD); then the rows from index 0, each passed while its XP cell is read
        // (0x0063B7DD) and at most the cap truncated (`_ftol2_sse`, `JG` at 0x0063B7F2), the last passed kept.
        let d = self.game.tables();
        let level = match (crate::tables::properties::max(d, EXPERIENCE), exptable::ids(d)) {
            (Some(cap), Some(rows)) => {
                let cap = cap as i32;
                let mut level = 0;
                for (i, id) in (0..).zip(rows) {
                    match exptable::xp(d, id) {
                        Some(xp) if xp <= cap => level = i,
                        _ => break,
                    }
                }
                level
            }
            _ => 0,
        };
        m.push(Value::Int(level));
        Ok(())
    }

    // CharGen_ClearAbilityList 0x0066A0D0.
    pub(crate) fn char_gen_clear_ability_list(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // CharGen_ClearAbilityList (0x0071F160, DAOLib dev/script_commands/spells_combat.md): a creature's abilities
        // of a type removed, by abi_base's AbilityType: 0 for the vectors of talents, spells and skills (1 to 3, the
        // vector of 4 skipped: 0x0071F18B), 1 to 3 that one alone; any other kind nothing (0x0071F17C: the loop
        // starts and ends at 0). Each vector is emptied from its front by `RemoveAbility(ability, type, 0, 1)` (0x0071EF00,
        // the call at 0x0071F1D0), the abilities in the order given ([`crate::game::abilities::held`]); the creature must
        // be a creature (0x0066A126), the vectors emptied by `ForScript_CharGen_ClearAbilityList` (the call at 0x0066A141).
        let o = m.pop_object()?;
        // CHARGEN_CLEARABILITYLIST 0x0066A0D0: the kind is popped for more than 1 argument alone (`CMP argc,1 / JLE`
        // at 0x0066A106), else 0.
        let kind = if args > 1 { m.pop_int()? } else { 0 };
        use crate::game::abilities::held::AbilityType;
        let vectors: &[AbilityType] = match kind {
            0 => &[AbilityType::Talent, AbilityType::Spell, AbilityType::Skill],
            1 => &[AbilityType::Talent],
            2 => &[AbilityType::Spell],
            3 => &[AbilityType::Skill],
            _ => &[],
        };
        if self.game.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
            for &vector in vectors {
                // The list's first ability removed until the list is empty (the call at 0x0071F1D0).
                while let Some(&ability) = self.game.world.abilities(o).and_then(|c| c.of_type(vector).first()) {
                    giving::remove_ability(
                        &mut self.game,
                        o,
                        ability,
                        vector,
                        "",
                        crate::game::abilities::giving::Removal::CharGenClear,
                    );
                }
            }
        }
        Ok(())
    }

    pub(crate) fn start_char_gen(&mut self, m: &mut Machine) -> Result<(), String> {
        // StartCharGen(oCreature, nMode, bImportEnabled) (0x0066B0E0, DAOLib dev/CHARGEN.md): mode 0 publishes the
        // creature as `CharGenCreature`, gives it to the creation screen (GUI screen 1) and asks for game mode 11 (character
        // creation); mode 1 gives it to the level-up screen (0x2E). The screens are the host's, which takes the request and
        // shows the one the mode's enter shows (a creation already made, as PARAGON_NEW_GAME makes one, opens none).
        let creature = m.pop_object()?;
        let mode = m.pop_int()?;
        let import_enabled = m.pop_int()? != 0;
        // Creation (mode 0) is skipped in a run started with the command line's runcutscene (EclipseGame +0x251, `CMP` at
        // 0x0066B19D), which also sets the byte tested before it (0x0066B18B): DebugOptions' SkipCharGen (ClientOptions
        // +0x5F4, the options at +0x57C and the attribute at their +0x78, registered 0 by 0x006F8A80 at 0x006F8EB9), set to
        // 1 by the options' load under +0x251 (0x005E66C5). The whole test is `mode != 0 || (+0x250 == 0 && !SkipCharGen
        // && +0x251 == 0)`. Left: that byte as DragonAge.ini's [DebugOptions] SkipCharGen gives it (registered false;
        // Paragon keeps DebugOptions at their registered values), and the first test, EclipseGame +0x250 (0x0066B173),
        // the `capturemovie` start's, which Paragon has not.
        if mode == 0 && self.game.tables().run_cutscene_launch() {
            return Ok(());
        }
        // No creature of that id: nothing is done (`0066b1bd` after GetCreatureById 0x005D58C0, which answers a creature
        // alone), so no screen is asked for and no import flag stored.
        if self
            .game
            .world
            .get(creature)
            .is_none_or(|c| c.kind != crate::world::state::object::ObjectType::Creature)
        {
            return Ok(());
        }
        // A level-up of a creature whose auto level-up is on (`CCCreatureStats::GetAutoLevelUp` 0x0071A1F0 at 0x0066B1E3,
        // 0 without party data) is sent AutoLevelUpMessage (0x0064DC30) to the "GUILevelUp" token's object, the level-up
        // screen, whose handler (`GUICharGenBase::HandleMessage_AutoLevelUpMessage` 0x007FCF60) delivers CHARGEN_AUTOLEVEL
        // to the module at once, inside this command (`Messages::Send` 0x004D20C0 at 0x0066B22C). Then it ends (the jump at
        // 0x0066B2C2): no screen and no mode. For the party's hero (0x0066B253) the exe then records the story so far
        // (`SaveGame::RecordStorySoFarLevelUp` 0x00646740, through the app's save game, which it always has), after the
        // online telemetry ('GAME' 'LAUT', 0x0047D4D0), which Paragon does not send (no online service).
        let auto = mode == 1
            && self
                .game
                .world
                .interface()
                .auto_level_up
                .get(&creature)
                .is_some_and(|a| *a != 0);
        if auto {
            let module = self.game.world.module();
            let event = gui_char_gen_base::handle_message_auto_level_up_message(module, creature);
            self.run_event_script(module, event); // Messages::Send, CALL 0x004D20C0 at 0x0066B22C
            if creature == self.game.world.hero() {
                let tables = self.game.tables();
                self.game.world.record_story_so_far_level_up(Some(tables));
            }
            return Ok(());
        }
        // The import button is the creation screen's alone (0x0066B0E0: stored only for mode 0).
        if mode == 0 {
            self.game.world.interface_mut().chargen_import_enabled = import_enabled;
        }
        self.game.world.interface_mut().start_chargen = Some((creature, mode));
        self.game.print(format!("gui: character creation, mode {mode}"));
        // The mode's level-up byte (+0x84) is whether this is a level-up (`SETZ CL` at 0x0066B374, stored at 0x0066B377), for any
        // mode, then character creation's mode asked for, unforced (`SetGameMode(0xB, 0, 0)`, the CALL at 0x0066B38D): it
        // goes on the controller's stack and is taken where the mode allows (`World::takes_request_now`).
        self.game.world.interface_mut().chargen.level_up = mode == 1;
        self.game.world.set_game_mode(GameMode::CharGen, false);
        Ok(())
    }

    pub(crate) fn set_can_level_up(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetCanLevelUp (0x00662EA0): the flag argument is popped (where the call has it: `Functions::call`) and unused; the creature's flag (+0xB84, GetCanLevelUp and
        // the quickbar's PortraitLevelUp) is worked out from its points by `CCCreature::UpdateCanLevelUp` (0x006ACA10).
        let o = m.pop_object()?;
        // SETCANLEVELUP 0x00662EA0 (registered as 0x2F8: `00679063 PUSH 0x662ea0 / PUSH 0x2f8 / CALL 0x0064dd40`, at
        // 0x00679068): `00662ec5 CMP dword ptr [ESP+0xc],0x2 / JL 0x00662ee0`.
        (if args >= 2 { m.pop_int()? } else { 0 });
        properties::update_can_level_up(self.game.world, o);
        Ok(())
    }

    // GetCanLevelUp (0x0066B8A0): the creature's level-up byte (+0xB84, `UpdateCanLevelUp` 0x006ACA10's) as 0 or 1
    // (`MOVZX` at 0x0066B8DE), 0 for an id `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B8D1) does not answer as a
    // creature, one destroyed whose id the flag's set still holds too. A cell that is no object fails the command
    // (`JNZ` at 0x0066B8B2 not taken). Left: the failed pop's code, -638 here (0x0066B8B4) where other handlers give
    // -639: a failed pop is an `Err` with no code and aborts the script alike for either; and the push's failure
    // (-639, 0x0066B8ED..0x0066B8F6), the VM stack unable to grow: `Machine::push` grows a `Vec` and cannot fail.
    pub(crate) fn get_can_level_up(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B8AB
        let creature = self.game.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature); // CALL 0x005D58C0 at 0x0066B8CA
        let ui = self.game.world.interface();
        m.push(Value::Int((creature && ui.can_level_up.contains(&o)).into())); // StackPushInteger, CALL 0x00A2D650 at 0x0066B8E8
        Ok(())
    }

    // GetAutoLevelUp (0x0066B980): the party data's attribute (`CCCreatureStats::GetAutoLevelUp` 0x0071A1F0, called at
    // 0x0066B9CC), 0 for an id `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B9B9) does not answer as a creature and
    // for a creature without party data (+0x1B4 null, the `JZ` at 0x0071A1F8; the quick bars here), whatever value was
    // kept for the id. A cell that is no object fails the command (-639, `JNZ` at 0x0066B99A not taken).
    // Left: the null test on the creature's stats (`SmartData::Attribute::Get` 0x0053CC40 of +0x7C4, the `JZ` at
    // 0x0066B9C8): a creature here always has its stats, they are the `Object`'s own fields; and the push's failure
    // (-639, 0x0066B9DF..0x0066B9E8), the VM stack unable to grow: `Machine::push` grows a `Vec` and cannot fail.
    pub(crate) fn get_auto_level_up(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B993
        let creature = self.game.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature); // CALL 0x005D58C0 at 0x0066B9B2
        let auto = if creature {
            self.game.world.interface().auto_level_up_of(o) // CALL 0x0071A1F0 at 0x0066B9CC
        } else {
            0
        };
        m.push(Value::Int(auto)); // StackPushInteger, CALL 0x00A2D650 at 0x0066B9DA
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// GetCanLevelUp run by the hero over `cell`, after a 5 pushed below it: whether it succeeded, and the stack it left.
    fn get_can_level_up_run(w: &mut crate::world::World, cell: Value) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::GET_CAN_LEVEL_UP;
        use crate::scripting::machine::{Machine, Op, Script};
        let ops = vec![
            Op::Const(I(5)),
            Op::Const(cell),
            Op::Action {
                command: GET_CAN_LEVEL_UP,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    /// A creature given `points` attribute points (property 34, base) and run through SetCanLevelUp, which works the flag
    /// out (`UpdateCanLevelUp` 0x006ACA10).
    fn leveller(w: &mut crate::world::World, area: u32, points: f32) -> u32 {
        let c = crate::test_support::creature(w, area, 0, crate::math::Vec3::ZERO);
        set_points(w, c, points);
        c
    }

    fn set_points(w: &mut crate::world::World, c: u32, points: f32) {
        use crate::scripting::commands::names::SET_CAN_LEVEL_UP;
        w.properties_mut(c)
            .unwrap()
            .store(34, crate::world::properties::BASE, points);
        let hero = w.hero();
        crate::test_support::call(w, hero, SET_CAN_LEVEL_UP, &[Value::Object(c), I(1)]);
    }

    /// 0x0066B8D9..0x0066B8DE: the creature's +0xB84 byte, 0 or 1: set where its points add to more than 0, clear where none.
    #[test]
    fn get_can_level_up_0x0066b8a0_answers_the_creatures_flag() {
        let (mut w, area) = crate::test_support::world();
        let up = leveller(&mut w, area, 1.0);
        let not = leveller(&mut w, area, 0.0);
        assert_eq!(
            get_can_level_up_run(&mut w, Value::Object(up)),
            (true, vec![I(5), I(1)])
        );
        assert_eq!(
            get_can_level_up_run(&mut w, Value::Object(not)),
            (true, vec![I(5), I(0)])
        );
    }

    /// The command reads the stored byte: points spent are seen only after the flag is worked out again (SetCanLevelUp).
    #[test]
    fn get_can_level_up_0x0066b8a0_reads_the_stored_flag_not_the_points() {
        let (mut w, area) = crate::test_support::world();
        let c = leveller(&mut w, area, 2.0);
        w.properties_mut(c)
            .unwrap()
            .store(34, crate::world::properties::BASE, 0.0);
        assert_eq!(
            get_can_level_up_run(&mut w, Value::Object(c)).1,
            [I(5), I(1)],
            "not yet worked out"
        );
        set_points(&mut w, c, 0.0);
        assert_eq!(get_can_level_up_run(&mut w, Value::Object(c)).1, [I(5), I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B8D1): 0 (ESI zeroed at 0x0066B8C8) for a placeable, an id with no
    /// object, OBJECT_INVALID and a creature destroyed after its flag was set.
    #[test]
    fn get_can_level_up_0x0066b8a0_anything_not_a_creature_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface_mut().can_level_up.insert(p);
        let gone = leveller(&mut w, area, 1.0);
        assert_eq!(get_can_level_up_run(&mut w, Value::Object(gone)).1, [I(5), I(1)]);
        w.destroy(gone);
        for o in [p, gone, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            assert_eq!(
                get_can_level_up_run(&mut w, Value::Object(o)),
                (true, vec![I(5), I(0)]),
                "{o:#x}"
            );
        }
    }

    /// A top cell that is no object (`StackPopObject` fails, `JNZ` at 0x0066B8B2 not taken) fails the command (0x0066B8B4).
    #[test]
    fn get_can_level_up_0x0066b8a0_a_cell_that_is_no_object_fails() {
        let (mut w, _) = crate::test_support::world();
        assert!(!get_can_level_up_run(&mut w, I(3)).0);
        assert!(!get_can_level_up_run(&mut w, Value::String("x".into())).0);
    }

    /// One cell popped, one int pushed: the 5 below the argument is kept.
    #[test]
    fn get_can_level_up_0x0066b8a0_pops_one_and_pushes_one() {
        let (mut w, area) = crate::test_support::world();
        let c = leveller(&mut w, area, 1.0);
        let (ok, stack) = get_can_level_up_run(&mut w, Value::Object(c));
        assert!(ok);
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], I(5));
    }

    /// SetCanLevelUp run by the hero over `cells` (the first on top, after a 5 pushed below them) with `args` arguments:
    /// whether it succeeded, and the stack it left.
    fn set_can_level_up_run(w: &mut crate::world::World, cells: &[Value], args: u8) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::SET_CAN_LEVEL_UP;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops = vec![Op::Const(I(5))];
        ops.extend(cells.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: SET_CAN_LEVEL_UP,
            args,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    /// A creature with `points` attribute points (base), its flag not yet worked out.
    fn with_attribute_points(w: &mut crate::world::World, area: u32, points: f32) -> u32 {
        use crate::gui::levelup::ATTRIBUTE_POINTS;
        let c = crate::test_support::creature(w, area, 0, crate::math::Vec3::ZERO);
        w.properties_mut(c)
            .unwrap()
            .store(ATTRIBUTE_POINTS, crate::world::properties::BASE, points);
        c
    }

    /// `UpdateCanLevelUp` (CALL 0x006ACA10 at 0x00662EF5): the creature's flag is worked out from its points, on where
    /// they add to more than 0, and turned off again once they are spent.
    #[test]
    fn set_can_level_up_0x00662ea0_works_the_flag_out_from_the_points() {
        use crate::gui::levelup::ATTRIBUTE_POINTS;
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 2.0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(c), I(1)], 2).0);
        assert!(w.interface().can_level_up.contains(&c));
        w.properties_mut(c)
            .unwrap()
            .store(ATTRIBUTE_POINTS, crate::world::properties::BASE, 0.0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(c), I(1)], 2).0);
        assert!(!w.interface().can_level_up.contains(&c));
    }

    /// The int popped at 0x00662ED7 is never read: TRUE leaves a creature with no points off, FALSE turns one with points
    /// on.
    #[test]
    fn set_can_level_up_0x00662ea0_the_flag_argument_is_unused() {
        let (mut w, area) = crate::test_support::world();
        let none = with_attribute_points(&mut w, area, 0.0);
        let some = with_attribute_points(&mut w, area, 1.0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(none), I(1)], 2).0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(some), I(0)], 2).0);
        assert!(!w.interface().can_level_up.contains(&none));
        assert!(w.interface().can_level_up.contains(&some));
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x00662EF1): a placeable, OBJECT_INVALID or an id with no object is
    /// left alone, its stored flag kept, and the command succeeds, pushing nothing.
    #[test]
    fn set_can_level_up_0x00662ea0_anything_not_a_creature_is_left_alone() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface_mut().can_level_up.insert(p);
        for o in [p, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            w.forget_told::<crate::gui::LevelUpNotice>();
            assert_eq!(
                set_can_level_up_run(&mut w, &[Value::Object(o), I(0)], 2),
                (true, vec![I(5)]),
                "{o:#x}"
            );
            assert!(
                crate::gui::interface_queues::level_up_notices_told(&w).is_empty(),
                "{o:#x}"
            );
        }
        assert!(w.interface().can_level_up.contains(&p));
    }

    /// `CMP argc,2 / JL 0x00662ee0` at 0x00662EC5: a one-argument call pops the object alone, works the flag out, and
    /// leaves the cell below it on the stack.
    #[test]
    fn set_can_level_up_0x00662ea0_one_argument_pops_the_object_alone() {
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 1.0);
        assert_eq!(set_can_level_up_run(&mut w, &[Value::Object(c)], 1), (true, vec![I(5)]));
        assert!(w.interface().can_level_up.contains(&c));
        // An int under the object stays, not taken as the flag.
        let d = with_attribute_points(&mut w, area, 1.0);
        assert_eq!(
            set_can_level_up_run(&mut w, &[Value::Object(d), I(7)], 1),
            (true, vec![I(5), I(7)])
        );
        assert!(w.interface().can_level_up.contains(&d));
    }

    /// A top cell that is no object (`JNZ` at 0x00662EBA not taken) or, with two arguments, a second that is no int (`JZ`
    /// at 0x00662EDE) fails the command (-639, 0x00662EBC) before the flag is worked out.
    #[test]
    fn set_can_level_up_0x00662ea0_a_failed_pop_fails_the_command() {
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 1.0);
        assert!(!set_can_level_up_run(&mut w, &[I(3), I(1)], 2).0);
        assert!(!set_can_level_up_run(&mut w, &[Value::Object(c), Value::String("x".into())], 2).0);
        assert!(!w.interface().can_level_up.contains(&c));
    }

    /// SetAutoLevelUp run by the hero over `cells` (after a 5 pushed below them): whether it succeeded, and the stack it left.
    fn set_auto_level_up_run(w: &mut crate::world::World, cells: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::SET_AUTO_LEVEL_UP;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops = vec![Op::Const(I(5))];
        ops.extend(cells.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: SET_AUTO_LEVEL_UP,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    fn get_auto_level_up(w: &mut crate::world::World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::names::GET_AUTO_LEVEL_UP,
            &[Value::Object(o)],
        )
    }

    /// A creature with the party's per-member data (+0x1B4, the quick bars here).
    fn member(w: &mut crate::world::World, area: u32) -> u32 {
        let c = crate::test_support::creature(w, area, 0, crate::math::Vec3::ZERO);
        w.interface_mut().quickbars.insert(c, Default::default());
        c
    }

    /// ForScript_SetAutoLevelUp (CALL 0x00719B10 at 0x0066B96E): the int as given on the party data, read back by GetAutoLevelUp;
    /// a later call replaces it.
    #[test]
    fn set_auto_level_up_0x0066b900_stores_the_int_as_given() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        for v in [1, 2, -3, 0] {
            let (ok, _) = set_auto_level_up_run(&mut w, &[Value::Object(c), I(v)]);
            assert!(ok);
            assert_eq!(get_auto_level_up(&mut w, c), [I(v)]);
        }
    }

    /// No party data (`JZ` at 0x00719B17): nothing stored, GetAutoLevelUp still 0.
    #[test]
    fn set_auto_level_up_0x0066b900_a_creature_without_party_data_is_left_alone() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, _) = set_auto_level_up_run(&mut w, &[Value::Object(c), I(1)]);
        assert!(ok);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
        assert!(!w.interface().auto_level_up.contains_key(&c));
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B956): a placeable, an id with no object and a destroyed creature
    /// whose party data's entry is still held change nothing; the command succeeds.
    #[test]
    fn set_auto_level_up_0x0066b900_anything_not_a_creature_changes_nothing() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface_mut().quickbars.insert(p, Default::default());
        let gone = member(&mut w, area);
        w.destroy(gone);
        w.interface_mut().quickbars.insert(gone, Default::default());
        for o in [p, gone, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            let (ok, stack) = set_auto_level_up_run(&mut w, &[Value::Object(o), I(1)]);
            assert!(ok, "{o:#x}");
            assert_eq!(stack, [I(5)]);
            assert!(!w.interface().auto_level_up.contains_key(&o), "{o:#x}");
        }
    }

    /// A first cell that is no object (`JNZ` at 0x0066B91C not taken) fails the command, -639 (0x0066B91E); nothing set.
    #[test]
    fn set_auto_level_up_0x0066b900_a_first_cell_no_object_fails() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        let (ok, _) = set_auto_level_up_run(&mut w, &[I(c as i32), I(1)]);
        assert!(!ok);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
    }

    /// A second cell that is no int (`JZ 0x0066B91E` at 0x0066B943) fails the command with -639; nothing set.
    #[test]
    fn set_auto_level_up_0x0066b900_a_second_cell_no_int_fails() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        let (ok, _) = set_auto_level_up_run(&mut w, &[Value::Object(c), Value::Float(1.0)]);
        assert!(!ok);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
    }

    /// `XOR EAX,EAX` at 0x0066B973: 0 answered, nothing pushed, the cell below the arguments kept.
    #[test]
    fn set_auto_level_up_0x0066b900_pushes_nothing() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        let (ok, stack) = set_auto_level_up_run(&mut w, &[Value::Object(c), I(1)]);
        assert!(ok);
        assert_eq!(stack, [I(5)]);
    }

    /// GetAutoLevelUp run by the hero over `cell`, after a 5 pushed below it: whether it succeeded, and the stack it left.
    fn get_auto_level_up_run(w: &mut crate::world::World, cell: Value) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::GET_AUTO_LEVEL_UP;
        use crate::scripting::machine::{Machine, Op, Script};
        let ops = vec![
            Op::Const(I(5)),
            Op::Const(cell),
            Op::Action {
                command: GET_AUTO_LEVEL_UP,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    /// `CCCreatureStats::GetAutoLevelUp` (0x0071A1F0, CALL at 0x0066B9CC): a creature with party data answers its value as
    /// set, whatever int it is; one never set answers 0.
    #[test]
    fn get_auto_level_up_0x0066b980_answers_the_party_datas_value() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)], "never set");
        for v in [1, 2, 7, -1, 0] {
            set_auto_level_up_run(&mut w, &[Value::Object(c), I(v)]);
            assert_eq!(get_auto_level_up(&mut w, c), [I(v)]);
        }
    }

    /// No party data (+0x1B4 null, the `JZ` at 0x0071A1F8): 0, even with a value kept for the id.
    #[test]
    fn get_auto_level_up_0x0066b980_a_creature_without_party_data_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        w.interface_mut().auto_level_up.insert(c, 2);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B9B9): 0 for a placeable, an id with no object, OBJECT_INVALID and a
    /// creature destroyed after its value was set, the value and the party data's entry kept for the id.
    #[test]
    fn get_auto_level_up_0x0066b980_anything_not_a_creature_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface_mut().quickbars.insert(p, Default::default());
        w.interface_mut().auto_level_up.insert(p, 1);
        let gone = member(&mut w, area);
        set_auto_level_up_run(&mut w, &[Value::Object(gone), I(2)]);
        assert_eq!(get_auto_level_up(&mut w, gone), [I(2)]);
        w.destroy(gone);
        w.interface_mut().quickbars.insert(gone, Default::default());
        w.interface_mut().auto_level_up.insert(gone, 2);
        for o in [p, gone, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            assert_eq!(
                get_auto_level_up_run(&mut w, Value::Object(o)),
                (true, vec![I(5), I(0)]),
                "{o:#x}"
            );
        }
    }

    /// A top cell that is no object (`StackPopObject` fails, `JNZ` at 0x0066B99A not taken) fails the command, -639 (0x0066B99C).
    #[test]
    fn get_auto_level_up_0x0066b980_a_cell_that_is_no_object_fails() {
        let (mut w, _) = crate::test_support::world();
        assert!(!get_auto_level_up_run(&mut w, I(3)).0);
        assert!(!get_auto_level_up_run(&mut w, Value::Float(1.0)).0);
    }

    /// One cell popped, one int pushed: the 5 below the argument is kept.
    #[test]
    fn get_auto_level_up_0x0066b980_pops_one_and_pushes_one() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        set_auto_level_up_run(&mut w, &[Value::Object(c), I(1)]);
        assert_eq!(
            get_auto_level_up_run(&mut w, Value::Object(c)),
            (true, vec![I(5), I(1)])
        );
    }
}
