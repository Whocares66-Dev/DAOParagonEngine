//! The attack script commands' handlers (SetAttackResult, SetAttackDuration, SetAimLoopDuration, GetAttackImpactDamageEffect), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat::attack::RESULT_MISS;
use crate::game::effects::EFFECT;
use crate::game::effects::script_commands;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::SET_ATTACK_DURATION;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::state::engine_structures::EngineData;

impl Functions<'_> {
    pub(crate) fn set_attack_result(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetAttackResult (`ScriptCommand::SETATTACKRESULT` 0x0065DE40, read 2026-11-06): only for a creature with a
        // current command whose object 0 is not -1 (any command, finished or not); per hand the result and that
        // target; for a result other than a miss with an effect of a type (+0x24) not 0, the hand's effect is the
        // effect's own id (+0x20) and a copy is kept (`CCCombatData::StoreImpactEffect` 0x007C3840); else the
        // hand's effect is left as it was (-1 after a command's end). Disassembly: 0x0065DF14 `JZ 0x0065e00d` (no
        // creature), 0x0065DF25 (`GetCurrentCommand` null), 0x0065DF38 `CMP ESI, -0x1; JZ` (object 0 is -1); per hand
        // 0x0065DF48/0x0065DF4F +4 and +0 written, 0x0065DF51 `CMP result, 0x3; JZ`, 0x0065DF5C effect null, 0x0065DF60
        // `CMP [ECX + 0x24], 0` (its type), then 0x0065DF6A `MOV [EAX + 0x8], [ECX + 0x20]` and 0x0065DFA0 the store; the
        // off hand the same at 0x0065DFAC-0x0065E008.
        let attacker = m.pop_object()?;
        let result1 = m.pop_int()?;
        let effect1 = script_commands::pop_effect(self.game.world, m)?;
        let result2 = m.pop_int()?;
        let effect2 = script_commands::pop_effect(self.game.world, m)?;
        let Some(o) = self.game.world.get_mut(attacker) else {
            return Ok(());
        };
        let Some(target) = o
            .current
            .as_ref()
            .and_then(|c| c.objects.first().copied())
            .filter(|t| *t != OBJECT_INVALID)
        else {
            return Ok(());
        };
        // `GetCreatureById` (0x005D58C0) at the head: an object that is no creature is left alone (0x0065DF14).
        let Some(c) = o.creature_data_mut() else {
            return Ok(());
        };
        for (hand, (result, effect)) in [(result1, effect1), (result2, effect2)].into_iter().enumerate() {
            let record = &mut c.attack.hands[hand];
            record.result = result;
            record.target = target;
            if result != RESULT_MISS && effect.kind != 0 {
                record.effect = effect.id;
                c.combat.store_impact_effect(effect);
            }
        }
        Ok(())
    }

    /// The handler of `SET_ATTACK_DURATION | SET_AIM_LOOP_DURATION` (`ScriptCommand::SetAttackOrAimLoopDuration` 0x00659D30):
    /// the creature's combat record keeps the seconds as whole milliseconds; an object that is no creature
    /// (`GetCreatureById` at 0x00659D93 null) is left alone.
    pub(crate) fn set_attack_duration(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let object = m.pop_object()?;
        let seconds = m.pop_float()?;
        if let Some(c) = self.game.world.creature_mut(object) {
            if command == SET_ATTACK_DURATION {
                c.combat.set_attack_duration(seconds);
            } else {
                c.combat.set_aim_loop_duration(seconds);
            }
        }
        Ok(())
    }

    pub(crate) fn get_attack_impact_damage_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetAttackImpactDamageEffect (0x0065E180): the kept effect of that id, else an
        // empty one. It is taken, not copied: the store's getter (0x007C3770, finding it by `CCCombatData::FindImpactEffect` 0x007C36E0 on the effect's id) removes the effect
        // from its list (std::remove and erase, 0x004E9640) and the command deletes it after the
        // script's copy is made, so a second impact event for the same effect (a clip with two
        // AttackImpact at one time, the bear's atk_v3) finds none and strikes for nothing; seen in
        // Eluvian, a pair of impacts and one damage.
        let attacker = m.pop_object()?;
        let id = m.pop_int()?;
        let e = self
            .game
            .world
            .creature_mut(attacker)
            .and_then(|o| o.combat.take_impact_effect(id))
            .unwrap_or_default();
        let kept = self.game.world.keep(EngineData::Effect(e));
        m.push(Value::Engine(Engine { kind: EFFECT, id: kept }));
        Ok(())
    }
}
