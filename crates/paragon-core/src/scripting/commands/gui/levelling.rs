//! The level-up and character generation script commands' handlers (SetAutoLevelUp, GetMaxLevel, StartCharGen,
//! CharGen_ClearAbilityList), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::abilities::giving;
use crate::game_modes::chargen::gui_char_gen_base;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::exptable;
use crate::world::properties;

/// The experience property, properties.gda's row whose Max caps the levels (`CCParty::CCParty` 0x0063A3C0 reads row
/// 0x13 at 0x0063B7A5).
const EXPERIENCE: i32 = 19;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    // SetAutoLevelUp 0x0066B900.
    pub(crate) fn set_auto_level_up(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetAutoLevelUp (0x00719B10, DAOLib dev/script_commands/inventory.md): the int as
        // given on the creature's party data (tested at +0x1B4, whose quick bars are here: the hero has it, a creature
        // that left the pool keeps it), which a member of the party pool gets at its join: the pool join
        // 0x0063A020 calls SetAutoLevelUp at 0x0063A0C1, before EnsureCreatureAbilities at 0x0063A11C makes the data,
        // so on a first join it does nothing (inventory.md); nothing for a creature without the data.
        // The handler (0x0066B900): the object, then the int (a cell of another kind fails the command, -639: the jumps
        // to 0x0066B91E), then the creature by `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B956), so an id the
        // party data's map still holds after its creature was destroyed changes nothing.
        let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B915
        let auto = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x0066B93C
        if self.is_creature(o) && self.game.world.interface().quickbars.contains_key(&o) {
            // ForScript_SetAutoLevelUp, CALL 0x00719B10 at 0x0066B96E; its party-data test at 0x00719B17
            self.game.world.interface_mut().auto_level_up.insert(o, auto);
        }
        Ok(())
    }

    pub(crate) fn get_max_level(&self, m: &mut Machine) -> Result<(), String> {
        // GetMaxLevel (0x00662F00, inventory.md): the last row index of the experience table
        // (164) whose XP is at most properties.gda's (98) Max for experience (row 19), as the
        // party's constructor works it out.
        // As `CCParty::CCParty` (0x0063B76E-0x0063B801) stores it at +0xC4: 0 unless both tables are found and the
        // Max cell read (0x0063B78D-0x0063B7AD); then the rows from index 0, each passed while its XP cell is read
        // (0x0063B7DD) and at most the cap truncated (`_ftol2_sse`, `JG` at 0x0063B7F2), the last passed kept.
        let d = self.game.tables;
        let level = match (
            crate::tables::properties::max(d, EXPERIENCE),
            d.m2da_rows(exptable::ID, ""),
        ) {
            (Some(cap), Some(count)) => {
                let cap = cap as i32;
                let rows = (0..count).filter_map(|i| d.m2da_row_id(exptable::ID, i, ""));
                (0..)
                    .zip(rows)
                    .take_while(|&(_, id)| exptable::xp(d, id).is_some_and(|xp| xp <= cap))
                    .last()
                    .map_or(0, |(i, _)| i)
            }
            _ => 0,
        };
        m.push(Value::Int(level));
        Ok(())
    }

    // CharGen_ClearAbilityList 0x0066A0D0.
    pub(crate) fn char_gen_clear_ability_list(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        use crate::game::abilities::held::AbilityType;

        // CharGen_ClearAbilityList (0x0071F160, DAOLib dev/script_commands/spells_combat.md): a creature's abilities
        // of a type removed, by abi_base's AbilityType: 0 for the vectors of talents, spells and skills (1 to 3, the
        // vector of 4 skipped: 0x0071F18B), 1 to 3 that one alone; any other kind nothing (0x0071F17C: the loop
        // starts and ends at 0). Each vector is emptied from its front by `RemoveAbility(ability, type, 0, 1)`
        // (0x0071EF00, the call at 0x0071F1D0), the abilities in the order given ([`crate::game::abilities::held`]);
        // the creature must be a creature (0x0066A126), the vectors emptied by `ForScript_CharGen_ClearAbilityList`
        // (the call at 0x0066A141).
        let o = m.pop_object()?;
        // CHARGEN_CLEARABILITYLIST 0x0066A0D0: the kind is popped for more than 1 argument alone (`CMP argc,1 / JLE`
        // at 0x0066A106), else 0.
        let kind = opt_int(m, args, 2, 0)?;
        let vectors: &[AbilityType] = match kind {
            0 => &[AbilityType::Talent, AbilityType::Spell, AbilityType::Skill],
            1 => &[AbilityType::Talent],
            2 => &[AbilityType::Spell],
            3 => &[AbilityType::Skill],
            _ => &[],
        };
        if self.is_creature(o) {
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
        // creature as `CharGenCreature`, gives it to the creation screen (GUI screen 1) and asks for game mode 11
        // (character creation); mode 1 gives it to the level-up screen (0x2E). The screens are the host's, which takes
        // the request and shows the one the mode's enter shows (a creation already made, as PARAGON_NEW_GAME makes one,
        // opens none).
        let creature = m.pop_object()?;
        let mode = m.pop_int()?;
        let import_enabled = m.pop_int()? != 0;
        // Creation (mode 0) is skipped in a run started with the command line's runcutscene (EclipseGame +0x251, `CMP`
        // at 0x0066B19D), which also sets the byte tested before it (0x0066B18B): DebugOptions' SkipCharGen
        // (ClientOptions +0x5F4, the options at +0x57C and the attribute at their +0x78, registered 0 by 0x006F8A80 at
        // 0x006F8EB9), set to 1 by the options' load under +0x251 (0x005E66C5). The whole test is `mode != 0 || (+0x250
        // == 0 && !SkipCharGen && +0x251 == 0)`. Left: that byte as DragonAge.ini's [DebugOptions] SkipCharGen gives it
        // (registered false; Paragon keeps DebugOptions at their registered values), and the first test, EclipseGame
        // +0x250 (0x0066B173), the `capturemovie` start's, which Paragon has not.
        if mode == 0 && self.game.tables.run_cutscene_launch() {
            return Ok(());
        }
        // No creature of that id: nothing is done (`0066b1bd` after GetCreatureById 0x005D58C0, which answers a
        // creature alone), so no screen is asked for and no import flag stored.
        if !self.is_creature(creature) {
            return Ok(());
        }
        // A level-up of a creature whose auto level-up is on (`CCCreatureStats::GetAutoLevelUp` 0x0071A1F0 at
        // 0x0066B1E3, 0 without party data) is sent AutoLevelUpMessage (0x0064DC30) to the "GUILevelUp" token's object,
        // the level-up screen, whose handler (`GUICharGenBase::HandleMessage_AutoLevelUpMessage` 0x007FCF60) delivers
        // CHARGEN_AUTOLEVEL to the module at once, inside this command (`Messages::Send` 0x004D20C0 at 0x0066B22C).
        // Then it ends (the jump at 0x0066B2C2): no screen and no mode. For the party's hero (0x0066B253) the exe then
        // records the story so far (`SaveGame::RecordStorySoFarLevelUp` 0x00646740, through the app's save game, which
        // it always has), after the online telemetry ('GAME' 'LAUT', 0x0047D4D0), which Paragon does not send (no
        // online service).
        let auto = mode == 1 && self.game.world.interface().auto_level_up_of(creature) != 0;
        if auto {
            let module = self.game.world.module();
            let event = gui_char_gen_base::handle_message_auto_level_up_message(module, creature);
            self.run_event_script(module, event); // Messages::Send, CALL 0x004D20C0 at 0x0066B22C
            if creature == self.game.world.hero() {
                let tables = self.game.tables;
                self.game.world.record_story_so_far_level_up(tables);
            }
            return Ok(());
        }
        // The import button is the creation screen's alone (0x0066B0E0: stored only for mode 0).
        if mode == 0 {
            self.game.world.interface_mut().chargen_import_enabled = import_enabled;
        }
        self.game.world.interface_mut().start_chargen = Some((creature, mode));
        self.game.print(format!("gui: character creation, mode {mode}"));
        // The mode's level-up byte (+0x84) is whether this is a level-up (`SETZ CL` at 0x0066B374, stored at
        // 0x0066B377), for any mode, then character creation's mode asked for, unforced (`SetGameMode(0xB, 0, 0)`, the
        // CALL at 0x0066B38D): it goes on the controller's stack and is taken where the mode allows
        // (`World::takes_request_now`).
        self.game.world.interface_mut().chargen.level_up = mode == 1;
        self.game.world.set_game_mode(GameMode::CharGen, false);
        Ok(())
    }

    pub(crate) fn set_can_level_up(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetCanLevelUp (0x00662EA0): the flag argument is popped (where the call has it, below) and
        // unused; the creature's flag (+0xB84, GetCanLevelUp and the quickbar's PortraitLevelUp) is worked out from its
        // points by `CCCreature::UpdateCanLevelUp` (0x006ACA10).
        let o = m.pop_object()?;
        // SETCANLEVELUP 0x00662EA0 (registered as 0x2F8: `00679063 PUSH 0x662ea0 / PUSH 0x2f8 / CALL 0x0064dd40`, at
        // 0x00679068): `00662ec5 CMP dword ptr [ESP+0xc],0x2 / JL 0x00662ee0`.
        opt_int(m, args, 2, 0)?;
        properties::update_can_level_up(self.game.world, o);
        Ok(())
    }

    // GetCanLevelUp (0x0066B8A0): the creature's level-up byte (+0xB84, `UpdateCanLevelUp` 0x006ACA10's) as 0 or 1
    // (`MOVZX` at 0x0066B8DE), 0 for an id `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B8D1) does not answer as a
    // creature, one destroyed whose id the flag's set still holds too. A cell that is no object fails the command
    // (`JNZ` at 0x0066B8B2 not taken). Left: the failed pop's code, -638 here (0x0066B8B4) where other handlers give
    // -639: a failed pop is an `Err` with no code and aborts the script alike for either; and the push's failure
    // (-639, 0x0066B8ED..0x0066B8F6), the VM stack unable to grow: `Machine::push` grows a `Vec` and cannot fail.
    pub(crate) fn get_can_level_up(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B8AB
        let creature = self.is_creature(o); // CALL 0x005D58C0 at 0x0066B8CA
        let ui = self.game.world.interface();
        // StackPushInteger, CALL 0x00A2D650 at 0x0066B8E8
        m.push(Value::Int((creature && ui.can_level_up.contains(&o)).into()));
        Ok(())
    }

    // GetAutoLevelUp (0x0066B980): the party data's attribute (`CCCreatureStats::GetAutoLevelUp` 0x0071A1F0, called at
    // 0x0066B9CC), 0 for an id `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B9B9) does not answer as a creature and
    // for a creature without party data (+0x1B4 null, the `JZ` at 0x0071A1F8; the quick bars here), whatever value was
    // kept for the id. A cell that is no object fails the command (-639, `JNZ` at 0x0066B99A not taken).
    // Left: the null test on the creature's stats (`SmartData::Attribute::Get` 0x0053CC40 of +0x7C4, the `JZ` at
    // 0x0066B9C8): a creature here always has its stats, they are the `Object`'s own fields; and the push's failure
    // (-639, 0x0066B9DF..0x0066B9E8), the VM stack unable to grow: `Machine::push` grows a `Vec` and cannot fail.
    pub(crate) fn get_auto_level_up(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B993
        let auto = if self.is_creature(o) {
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
    use crate::gui::levelup::ATTRIBUTE_POINTS;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{GET_AUTO_LEVEL_UP, GET_CAN_LEVEL_UP, SET_AUTO_LEVEL_UP, SET_CAN_LEVEL_UP};
    use crate::scripting::contract_tests::call_counted;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::creature;
    use crate::world::World;
    use crate::world::properties::BASE;
    use crate::world::state::object::ObjectType;

    /// `command` run by the hero over `cells` (the first on top, after a 5 pushed below them) with `args` arguments:
    /// whether it succeeded, and the stack it left.
    fn over_five(w: &mut World, command: u16, cells: &[Value], args: u8) -> (bool, Vec<Value>) {
        let mut cells = cells.to_vec();
        cells.push(I(5));
        let hero = w.hero();
        let ran = call_counted(w, hero, command, args, &cells);
        (ran.ok(), ran.stack)
    }

    fn get_can_level_up_run(w: &mut World, cell: Value) -> (bool, Vec<Value>) {
        over_five(w, GET_CAN_LEVEL_UP, &[cell], 1)
    }

    fn set_can_level_up_run(w: &mut World, cells: &[Value], args: u8) -> (bool, Vec<Value>) {
        over_five(w, SET_CAN_LEVEL_UP, cells, args)
    }

    fn set_auto_level_up_run(w: &mut World, cells: &[Value]) -> (bool, Vec<Value>) {
        over_five(w, SET_AUTO_LEVEL_UP, cells, 2)
    }

    fn get_auto_level_up_run(w: &mut World, cell: Value) -> (bool, Vec<Value>) {
        over_five(w, GET_AUTO_LEVEL_UP, &[cell], 1)
    }

    fn placeable(w: &mut World, area: u32) -> u32 {
        w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
    }

    /// A creature with `points` attribute points (base), its flag not yet worked out.
    fn with_attribute_points(w: &mut World, area: u32, points: f32) -> u32 {
        let c = creature(w, area, 0, Vec3::ZERO);
        w.properties_mut(c).unwrap().store(ATTRIBUTE_POINTS, BASE, points);
        c
    }

    /// A creature given `points` attribute points (base) and run through SetCanLevelUp, which works the flag out
    /// (`UpdateCanLevelUp` 0x006ACA10).
    fn leveller(w: &mut World, area: u32, points: f32) -> u32 {
        let c = with_attribute_points(w, area, points);
        set_can_level_up_run(w, &[O(c), I(1)], 2);
        c
    }

    /// 0x0066B8D9..0x0066B8DE: the creature's +0xB84 byte, 0 or 1: set where its points add to more than 0, clear where
    /// none. One cell popped, one int pushed: the 5 below the argument is kept.
    #[test]
    fn get_can_level_up_0x0066b8a0_answers_the_creatures_flag() {
        let (mut w, area) = crate::test_support::world();
        let up = leveller(&mut w, area, 1.0);
        let not = leveller(&mut w, area, 0.0);
        assert_eq!(get_can_level_up_run(&mut w, O(up)), (true, vec![I(5), I(1)]));
        assert_eq!(get_can_level_up_run(&mut w, O(not)), (true, vec![I(5), I(0)]));
    }

    /// The command reads the stored byte: points spent are seen only after the flag is worked out again
    /// (SetCanLevelUp).
    #[test]
    fn get_can_level_up_0x0066b8a0_reads_the_stored_flag_not_the_points() {
        let (mut w, area) = crate::test_support::world();
        let c = leveller(&mut w, area, 2.0);
        w.properties_mut(c).unwrap().store(ATTRIBUTE_POINTS, BASE, 0.0);
        assert_eq!(get_can_level_up_run(&mut w, O(c)).1, [I(5), I(1)], "not yet worked out");
        set_can_level_up_run(&mut w, &[O(c), I(1)], 2);
        assert_eq!(get_can_level_up_run(&mut w, O(c)).1, [I(5), I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B8D1): 0 (ESI zeroed at 0x0066B8C8) for a placeable, an id
    /// with no object, OBJECT_INVALID and a creature destroyed after its flag was set.
    #[test]
    fn get_can_level_up_0x0066b8a0_anything_not_a_creature_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let p = placeable(&mut w, area);
        w.interface_mut().can_level_up.insert(p);
        let gone = leveller(&mut w, area, 1.0);
        assert_eq!(get_can_level_up_run(&mut w, O(gone)).1, [I(5), I(1)]);
        w.destroy(gone);
        for o in [p, gone, OBJECT_INVALID, 0x7FFF_0000] {
            assert_eq!(get_can_level_up_run(&mut w, O(o)), (true, vec![I(5), I(0)]), "{o:#x}");
        }
    }

    /// A top cell that is no object (`StackPopObject` fails, `JNZ` at 0x0066B8B2 not taken) fails the command
    /// (0x0066B8B4).
    #[test]
    fn get_can_level_up_0x0066b8a0_a_cell_that_is_no_object_fails() {
        let (mut w, _) = crate::test_support::world();
        assert!(!get_can_level_up_run(&mut w, I(3)).0);
        assert!(!get_can_level_up_run(&mut w, Value::String("x".into())).0);
    }

    /// `UpdateCanLevelUp` (CALL 0x006ACA10 at 0x00662EF5): the creature's flag is worked out from its points, on where
    /// they add to more than 0, and turned off again once they are spent.
    #[test]
    fn set_can_level_up_0x00662ea0_works_the_flag_out_from_the_points() {
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 2.0);
        assert!(set_can_level_up_run(&mut w, &[O(c), I(1)], 2).0);
        assert!(w.interface().can_level_up.contains(&c));
        w.properties_mut(c).unwrap().store(ATTRIBUTE_POINTS, BASE, 0.0);
        assert!(set_can_level_up_run(&mut w, &[O(c), I(1)], 2).0);
        assert!(!w.interface().can_level_up.contains(&c));
    }

    /// The int popped at 0x00662ED7 is never read: TRUE leaves a creature with no points off, FALSE turns one with
    /// points on.
    #[test]
    fn set_can_level_up_0x00662ea0_the_flag_argument_is_unused() {
        let (mut w, area) = crate::test_support::world();
        let none = with_attribute_points(&mut w, area, 0.0);
        let some = with_attribute_points(&mut w, area, 1.0);
        assert!(set_can_level_up_run(&mut w, &[O(none), I(1)], 2).0);
        assert!(set_can_level_up_run(&mut w, &[O(some), I(0)], 2).0);
        assert!(!w.interface().can_level_up.contains(&none));
        assert!(w.interface().can_level_up.contains(&some));
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x00662EF1): a placeable, OBJECT_INVALID or an id with no object is
    /// left alone, its stored flag kept, and the command succeeds, pushing nothing.
    #[test]
    fn set_can_level_up_0x00662ea0_anything_not_a_creature_is_left_alone() {
        let (mut w, area) = crate::test_support::world();
        let p = placeable(&mut w, area);
        w.interface_mut().can_level_up.insert(p);
        for o in [p, OBJECT_INVALID, 0x7FFF_0000] {
            w.forget_told::<crate::gui::LevelUpNotice>();
            assert_eq!(
                set_can_level_up_run(&mut w, &[O(o), I(0)], 2),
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
        assert_eq!(set_can_level_up_run(&mut w, &[O(c)], 1), (true, vec![I(5)]));
        assert!(w.interface().can_level_up.contains(&c));
        // An int under the object stays, not taken as the flag.
        let d = with_attribute_points(&mut w, area, 1.0);
        assert_eq!(set_can_level_up_run(&mut w, &[O(d), I(7)], 1), (true, vec![I(5), I(7)]));
        assert!(w.interface().can_level_up.contains(&d));
    }

    /// A top cell that is no object (`JNZ` at 0x00662EBA not taken) or, with two arguments, a second that is no int
    /// (`JZ` at 0x00662EDE) fails the command (-639, 0x00662EBC) before the flag is worked out.
    #[test]
    fn set_can_level_up_0x00662ea0_a_failed_pop_fails_the_command() {
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 1.0);
        assert!(!set_can_level_up_run(&mut w, &[I(3), I(1)], 2).0);
        assert!(!set_can_level_up_run(&mut w, &[O(c), Value::String("x".into())], 2).0);
        assert!(!w.interface().can_level_up.contains(&c));
    }

    fn get_auto_level_up(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(w, hero, GET_AUTO_LEVEL_UP, &[O(o)])
    }

    /// A creature with the party's per-member data (+0x1B4, the quick bars here).
    fn member(w: &mut World, area: u32) -> u32 {
        let c = creature(w, area, 0, Vec3::ZERO);
        w.interface_mut().quickbars.insert(c, Default::default());
        c
    }

    /// ForScript_SetAutoLevelUp (CALL 0x00719B10 at 0x0066B96E): the int as given on the party data, read back by
    /// GetAutoLevelUp; a later call replaces it. `XOR EAX,EAX` at 0x0066B973: 0 answered, nothing pushed, the cell
    /// below the arguments kept.
    #[test]
    fn set_auto_level_up_0x0066b900_stores_the_int_as_given() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        for v in [1, 2, -3, 0] {
            assert_eq!(set_auto_level_up_run(&mut w, &[O(c), I(v)]), (true, vec![I(5)]));
            assert_eq!(get_auto_level_up(&mut w, c), [I(v)]);
        }
    }

    /// No party data (`JZ` at 0x00719B17): nothing stored, GetAutoLevelUp still 0.
    #[test]
    fn set_auto_level_up_0x0066b900_a_creature_without_party_data_is_left_alone() {
        let (mut w, area) = crate::test_support::world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(set_auto_level_up_run(&mut w, &[O(c), I(1)]).0);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
        assert!(!w.interface().auto_level_up.contains_key(&c));
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B956): a placeable, an id with no object and a destroyed
    /// creature whose party data's entry is still held change nothing; the command succeeds.
    #[test]
    fn set_auto_level_up_0x0066b900_anything_not_a_creature_changes_nothing() {
        let (mut w, area) = crate::test_support::world();
        let p = placeable(&mut w, area);
        w.interface_mut().quickbars.insert(p, Default::default());
        let gone = member(&mut w, area);
        w.destroy(gone);
        w.interface_mut().quickbars.insert(gone, Default::default());
        for o in [p, gone, OBJECT_INVALID, 0x7FFF_0000] {
            assert_eq!(
                set_auto_level_up_run(&mut w, &[O(o), I(1)]),
                (true, vec![I(5)]),
                "{o:#x}"
            );
            assert!(!w.interface().auto_level_up.contains_key(&o), "{o:#x}");
        }
    }

    /// A first cell that is no object (`JNZ` at 0x0066B91C not taken) fails the command, -639 (0x0066B91E), and so does
    /// a second cell that is no int (`JZ 0x0066B91E` at 0x0066B943); nothing set.
    #[test]
    fn set_auto_level_up_0x0066b900_a_failed_pop_fails() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        for cells in [[I(c as i32), I(1)], [O(c), Value::Float(1.0)]] {
            assert!(!set_auto_level_up_run(&mut w, &cells).0, "{cells:?}");
            assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
        }
    }

    /// `CCCreatureStats::GetAutoLevelUp` (0x0071A1F0, CALL at 0x0066B9CC): a creature with party data answers its value
    /// as set, whatever int it is; one never set answers 0. One cell popped, one int pushed: the 5 below the argument
    /// is kept.
    #[test]
    fn get_auto_level_up_0x0066b980_answers_the_party_datas_value() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        assert_eq!(
            get_auto_level_up_run(&mut w, O(c)),
            (true, vec![I(5), I(0)]),
            "never set"
        );
        for v in [1, 2, 7, -1, 0] {
            set_auto_level_up_run(&mut w, &[O(c), I(v)]);
            assert_eq!(get_auto_level_up_run(&mut w, O(c)), (true, vec![I(5), I(v)]));
        }
    }

    /// No party data (+0x1B4 null, the `JZ` at 0x0071A1F8): 0, even with a value kept for the id.
    #[test]
    fn get_auto_level_up_0x0066b980_a_creature_without_party_data_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.interface_mut().auto_level_up.insert(c, 2);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B9B9): 0 for a placeable, an id with no object,
    /// OBJECT_INVALID and a creature destroyed after its value was set, the value and the party data's entry kept for
    /// the id.
    #[test]
    fn get_auto_level_up_0x0066b980_anything_not_a_creature_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let p = placeable(&mut w, area);
        w.interface_mut().quickbars.insert(p, Default::default());
        w.interface_mut().auto_level_up.insert(p, 1);
        let gone = member(&mut w, area);
        set_auto_level_up_run(&mut w, &[O(gone), I(2)]);
        assert_eq!(get_auto_level_up(&mut w, gone), [I(2)]);
        w.destroy(gone);
        w.interface_mut().quickbars.insert(gone, Default::default());
        w.interface_mut().auto_level_up.insert(gone, 2);
        for o in [p, gone, OBJECT_INVALID, 0x7FFF_0000] {
            assert_eq!(get_auto_level_up_run(&mut w, O(o)), (true, vec![I(5), I(0)]), "{o:#x}");
        }
    }

    /// A top cell that is no object (`StackPopObject` fails, `JNZ` at 0x0066B99A not taken) fails the command, -639
    /// (0x0066B99C).
    #[test]
    fn get_auto_level_up_0x0066b980_a_cell_that_is_no_object_fails() {
        let (mut w, _) = crate::test_support::world();
        assert!(!get_auto_level_up_run(&mut w, I(3)).0);
        assert!(!get_auto_level_up_run(&mut w, Value::Float(1.0)).0);
    }

    /// StartCharGen (0x0066B0E0) for a level-up (mode 1) asks `CCCreatureStats::GetAutoLevelUp` (0x0071A1F0, the CALL
    /// at 0x0066B1E3), which answers 0 for a creature without party data whatever value is kept for its id: that
    /// creature is given to the level-up screen. A member whose value is set is levelled by CHARGEN_AUTOLEVEL instead,
    /// with no screen; one whose value is 0 gets the screen.
    #[test]
    fn start_char_gen_0x0066b0e0_levels_automatically_only_a_creature_with_party_data() {
        use crate::scripting::commands::names::START_CHAR_GEN;
        const LEVEL_UP: i32 = 1;
        struct Row {
            case: &'static str,
            party_data: bool,
            kept: i32,
            screen: bool,
        }
        #[rustfmt::skip]
        let rows = [
            Row { case: "no party data, a value kept for the id", party_data: false, kept: 1, screen: true },
            Row { case: "a member, auto level-up on", party_data: true, kept: 1, screen: false },
            Row { case: "a member, auto level-up off", party_data: true, kept: 0, screen: true },
        ];
        for Row {
            case,
            party_data,
            kept,
            screen,
        } in rows
        {
            let (mut w, area) = crate::test_support::world();
            let c = if party_data {
                member(&mut w, area)
            } else {
                creature(&mut w, area, 0, Vec3::ZERO)
            };
            w.interface_mut().auto_level_up.insert(c, kept);
            let hero = w.hero();
            crate::test_support::call(&mut w, hero, START_CHAR_GEN, &[O(c), I(LEVEL_UP), I(0)]);
            let asked = w.interface().start_chargen;
            assert_eq!(asked, screen.then_some((c, LEVEL_UP)), "{case}");
            assert_eq!(w.interface().chargen.level_up, screen, "{case}");
        }
    }
}
