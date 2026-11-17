//! The attack script commands' handlers (SetAttackResult, SetAttackDuration, SetAimLoopDuration, GetAttackImpactDamageEffect), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::combat_data::KEPT_EFFECTS;
use crate::game::effects::EFFECT;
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
        let effect1 = self.pop_effect(m)?;
        let result2 = m.pop_int()?;
        let effect2 = self.pop_effect(m)?;
        let Some(o) = self.world.get_mut(attacker) else {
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
        let record = &mut o.creature.attack;
        for (hand, (result, effect)) in [(result1, effect1), (result2, effect2)].into_iter().enumerate() {
            record.hands[hand].result = result;
            record.hands[hand].target = target;
            if result != RESULT_MISS && effect.kind != 0 {
                record.hands[hand].effect = effect.id;
                record.effects.push((effect.id, effect));
                if record.effects.len() > KEPT_EFFECTS {
                    record.effects.remove(0);
                }
            }
        }
        Ok(())
    }

    /// The handler of `SET_ATTACK_DURATION | SET_AIM_LOOP_DURATION`.
    pub(crate) fn set_attack_duration(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // SetAttackDuration, SetAimLoopDuration: seconds for the swing the host plays.
        let object = m.pop_object()?;
        let seconds = m.pop_float()?;
        if let Some(o) = self.world.get_mut(object) {
            if command == SET_ATTACK_DURATION {
                o.creature.attack.duration = Some(seconds);
            } else {
                o.creature.attack.aim_loop = Some(seconds);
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
            .world
            .get_mut(attacker)
            .and_then(|o| {
                let kept = &mut o.creature.attack.effects;
                kept.iter().position(|(i, _)| *i == id).map(|at| kept.remove(at).1)
            })
            .unwrap_or_default();
        let kept = self.world.keep(EngineData::Effect(e));
        m.push(Value::Engine(Engine { kind: EFFECT, id: kept }));
        Ok(())
    }
}
