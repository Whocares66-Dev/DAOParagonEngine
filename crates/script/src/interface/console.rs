//! The console's commands (`DEBUG_ConsoleCommand`).

use crate::vm::functions::Functions;
use crate::vm::machine::Machine;

impl Functions<'_> {
    /// The console's Execute (slot 4, 0x008425C0, the console 0x008445D0; DAOLib dev/script_commands/actionsys.md,
    /// DEBUG_ConsoleCommand, read 2026-10-29 by lib-agent-2): an empty line answers ""; otherwise the line is split at its
    /// first whitespace (space, tab or newline, 0x00AF029C), the command word lower-cased and looked up among the registered ones,
    /// which the shipped exe has three of (`RegisterConsoleCommand` 0x00844920's call sites): `refreshmoduleresources`,
    /// `addrecipe` and `runscript`, each handed the text after the whitespace. Any other answers
    /// `ERROR: Cannot execute function "<the whole line>"` (0x00B2B128 and 0x00B2B16C, joined at 0x008427D4). With the
    /// flag 0 the console prints the answer (its slot 12): there is no console here, so it is logged.
    pub(crate) fn console_command(&mut self, line: &str) -> Result<String, String> {
        const SPACE: [char; 3] = [' ', '\t', '\n'];
        if line.is_empty() {
            return Ok(String::new());
        }
        let (word, rest) = line.split_once(SPACE).unwrap_or((line, ""));
        let answer = match word.to_ascii_lowercase().as_str() {
            // 0x00616A90: answers its line. The module's resources are not cached here (the host reads the install's on
            // each load), so there is nothing to refresh [I: the refresh itself was not read].
            "refreshmoduleresources" => "Module Resources Refreshed".to_owned(),
            // 0x00616C70: the answer is first the usage; with a non-empty argument (0x004C0E80) and the party's inventory
            // (party +0x20C) the argument's int (ForScript_StringToInt) is learnt (`Inventory::LearnRecipe` 0x007408B0:
            // appended unless known) and the answer is "Added recipe %d".
            "addrecipe" => {
                if rest.is_empty() || self.world.get(self.world.party()).is_none() {
                    "AddRecipe [recipe ID]".to_owned()
                } else {
                    let id = crate::vm::functions::leading_int(rest);
                    if !self.world.recipes.contains(&id) {
                        self.world.recipes.push(id);
                    }
                    format!("Added recipe {id}")
                }
            }
            // 0x006D8130 (read here, GOG): the script is the argument up to its first whitespace; "<it>.ncs" not found
            // (Resources::Find 0x004C5E40 at 0x006D8277) answers "Failure: No such script" (0x00B11444); else it is run
            // at once (`CVirtualMachine::RunScript` 0x00A31E70 at 0x006D8409) on the controlled creature
            // (`[[app+0xD0]+0x5C]`, valid when not -1), with no event, and the answer is "Success" (0x00ADE42C) whatever
            // the run did. With no module (0x005D4FC0) it answers "FAILURE" (0x00B03B0C), which a running script never
            // meets. Not done: the text after the script's name is set as a module local string (0x00703E30 at
            // 0x006D83ED) [I: the variable's name was not read].
            "runscript" => {
                let name = rest.split_once(SPACE).map_or(rest, |(name, _)| name);
                let caller = crate::party::controlled(self.world);
                let found = self
                    .scripts
                    .as_deref_mut()
                    .and_then(|scripts| scripts.load(name).map(|script| (script, scripts)));
                match found {
                    None => "Failure: No such script".to_owned(),
                    Some((script, scripts)) => {
                        let mut inner = Functions {
                            world: &mut *self.world,
                            log: Vec::new(),
                            event: None,
                            scripts: Some(scripts),
                            data: self.data,
                        };
                        let mut machine = Machine::default();
                        machine.caller = caller;
                        let result = machine.run(&script, &mut inner);
                        self.log.append(&mut inner.log);
                        result.map_err(|e| format!("in {e}"))?;
                        "Success".to_owned()
                    }
                }
            }
            _ => format!("ERROR: Cannot execute function \"{line}\""),
        };
        self.log.push(format!("console: {line}: {answer}"));
        Ok(answer)
    }
}
