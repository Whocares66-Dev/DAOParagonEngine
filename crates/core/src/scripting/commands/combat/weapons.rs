//! The weapon script commands' handlers (GetWeaponStyle, the weapon's ratings, SwitchWeaponSet), each a slot of the
//! exe's `CVirtualMachineCommands` table.

use crate::game::combat;
use crate::game::combat::script_commands::WEAPON_DEFAULT;
use crate::game::items;
use crate::game::items::equipment;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{GET_WEAPON_ARMOR_PENETRATION, GET_WEAPON_BASE_DAMAGE};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    // Weapons and appearance.
    pub(crate) fn get_weapon_style(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetWeaponStyle (0x00668A20 to 0x006A3C30, DAOLib dev/script_commands/
        // spells_combat.md): the style of its combat animation set, 0 for anything not a
        // creature. The set is not kept: it is taken from the weapons in hand (items.rs).
        let (o, _, _) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(equipment::weapon_style(self.game.world, o)));
        Ok(())
    }

    pub(crate) fn deprecated_get_creature_strength_modifier(&self, m: &mut Machine) -> Result<(), String> {
        // DEPRECATED_GetCreatureStrengthModifier (0x0066A490, spells_combat.md): computes
        // nothing; 0 for a creature (which has its stats), -1 for anything else.
        let o = m.pop_object()?;
        m.push(Value::Int(if combat::is_creature(self.game.world, o) { 0 } else { -1 }));
        Ok(())
    }

    /// The handler of `GET_WEAPON_ATTACK_RATING | GET_WEAPON_BASE_DAMAGE | GET_WEAPON_ARMOR_PENETRATION`.
    pub(crate) fn get_weapon_attack_rating(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetWeaponAttackRating, GetWeaponBaseDamage, GetWeaponArmorPenetration: a bitm_base column of the hand's
        // weapon (items.rs). Their shared handler, 0x0066A3B0, starts its float answer at -0.1 (0x00B0839C) and its int
        // at -1, and keeps them for an attacker that is no creature (GetCreatureById 0x005D58C0), or with 703 a target
        // that is none (read by lib-agent-2, 2026-10-18, lib-agent-2-wstyle.md); 703's target is otherwise unused.
        let o = m.pop_object()?;
        let target = if command == GET_WEAPON_ARMOR_PENETRATION {
            Some(m.pop_object()?)
        } else {
            None
        };
        let main_hand = m.pop_int()? == 1;
        let valid =
            combat::is_creature(self.game.world, o) && target.is_none_or(|t| combat::is_creature(self.game.world, t));
        m.push(match (command, valid) {
            (GET_WEAPON_BASE_DAMAGE, false) => Value::Int(-1),
            (_, false) => Value::Float(WEAPON_DEFAULT),
            (GET_WEAPON_BASE_DAMAGE, true) => {
                Value::Int(equipment::weapon_column(self.game.world, self.game.tables(), o, main_hand, command) as i32)
            }
            _ => Value::Float(equipment::weapon_column(
                self.game.world,
                self.game.tables(),
                o,
                main_hand,
                command,
            )),
        });
        Ok(())
    }

    pub(crate) fn get_weapon_strength_modifier(&self, m: &mut Machine) -> Result<(), String> {
        // GetWeaponStrengthModifier: always -0.1. Its case in 0x0066A3B0 (0x0066A4B6) pops the hand, then looks up a
        // target it never popped (handle -1, always none) and so answers the handler's default float, -0.1
        // (0x00B0839C); the backend reading bitm_base's StrengthModifier (0x006A8770) is never reached (read by
        // lib-agent-2, 2026-10-18, lib-agent-2-wstyle.md; seen in play: -0.1 for a longsword and daggers, either hand).
        // No shipped script calls it.
        m.pop_object()?; // the creature, `StackPopObject` at the handler's head (0x0066A3B0)
        m.pop_int()?; // the hand, `StackPopInteger` in case 0x2BD
        m.push(Value::Float(WEAPON_DEFAULT));
        Ok(())
    }

    pub(crate) fn switch_weapon_set_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // `ScriptCommand::SWITCHWEAPONSET` (0x0065CCC0): pops the object, then the set; a creature
        // (`GetCreatureById` 0x005D58C0, called at 0x0065CCFF; anything else nothing, 0x0065CD06) goes to
        // `CCCreature::ForScript_SwitchWeaponSet` (0x006A8FA0, called at 0x0065CD0F, items.rs): a set below the
        // count is switched to, -1 the next after the active one, any other number nothing. Nothing is pushed.
        let o = m.pop_object()?;
        let set = m.pop_int()?;
        if combat::is_creature(self.game.world, o) {
            items::switch_weapon_set(&mut self.game, o, set);
        }
        Ok(())
    }
}
