//! Read local and current effect values from an object's script state.

use crate::game::effects::script_commands::null_effect;
use crate::game::effects::{life, record, script_commands};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::OBJECT_INVALID;

impl Functions<'_> {
    // GetLocalEffect 0x00657670: handler (DAOLib dev/script_commands)
    pub(crate) fn get_local_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetLocalEffect (`ScriptBackend::ForScript_GetLocalEffect` 0x00703210): the object popped, then the name. No
        // such object (GetGameObjectById null, `JZ` at 0x00657721), or one with no variable table: the null effect
        // pushed (EDI's 0 at 0x006576BC). Only three classes keep a table: an area by its type byte (4, +0x260 at
        // 0x00657733), the module (3, +0x394 at 0x00657746) and a `CCObject` by its cast (slot +0x18, +0x2E0 at
        // 0x00657760); the party, a world map or a pin has none (`JZ` at 0x00657755, `ObjectType::has_script_state`).
        // Else a copy of the variable's effect (`CGameEffect_copy` 0x00A65130), or, with no variable of that name, a
        // new `CGameEffect(0)` (0x00703287): type 0, id 0, its creator the constructor's -1 (0x00A652FD). Not ported:
        // the VM's error codes for a failed pop or push (0x006576D8, 0x006577B7), which are `?` here; `operator new`
        // answering null (0x007032A3), which Rust's allocation never does; the key built from the name (0x00657777) and
        // the frees (0x006577CA, 0x004C0DB0), which the map and ownership do.
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        let Some(o) = self.game.world.kept_script_state(object) else {
            m.push(null_effect());
            return Ok(());
        };
        let e = match o.locals.effects.get(&*name).cloned() {
            Some(e) => e,
            None => record::new_effect(self.game.world, self.game.tables, 0, OBJECT_INVALID),
        };
        m.push(script_commands::effect_value(e));
        Ok(())
    }

    // SetLocalEffect 0x00657800: handler (DAOLib dev/script_commands)
    pub(crate) fn set_local_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetLocalEffect (`ScriptBackend::ForScript_SetLocalEffect` 0x007040C0): the object popped, the name, then
        // the effect. No such object (GetGameObjectById null, `JZ` at 0x006578C4), or one with no variable table,
        // stores nothing: only an area by its type byte (4, +0x260 at 0x006578D6), the module (3, +0x394 at
        // 0x006578E7) and a `CCObject` by its cast (slot +0x18, +0x2E0 at 0x00657901) keep one; the party, a world
        // map or a pin has none (`JZ` at 0x006578F6, `ObjectType::has_script_state`).
        // Not ported: the VM's error codes for a failed pop (0x00657865, 0x00657890), which are `?` here; the key
        // built from the name (0x0065791D) and the frees (0x0065794A, 0x004C0DB0), which the map and ownership do.
        // Left: the null effect (an `effect` variable never assigned), which the exe hands on unchecked
        // (0x00657927) and both copies read through (`MOV EAX,[EDI+0x20]` at 0x00A65169, `MOV EDX,[ECX+0x4]` at
        // 0x007023D6): a crash under a name found. Here it is stored as an empty effect (`pop_effect`).
        // ForScript_SetLocalEffect (0x007040C0): a declared name only (`FindOrCreateVariable` 0x00703BF0 with
        // create 0, `PUSH 0x0` at 0x0065792D), as the other setters; the effect stored as a copy
        // (`CGameEffect_copy` 0x00A65130 into a new one, `operator=` 0x007023D0 over one already there).
        self.set_local_with(m, script_commands::pop_effect, |l, name, e| {
            crate::scripting::commands::store(&mut l.effects, name, e);
        })
    }

    // GetCurrentEffect 0x006604D0: handler (DAOLib dev/script_commands)
    #[expect(
        clippy::unnecessary_wraps,
        reason = "script command handlers return the handler table's Result type"
    )]
    pub(crate) fn get_current_effect(&self, m: &mut Machine) -> Result<(), String> {
        // GetCurrentEffect (ScriptCommand::GETCURRENTEFFECT 0x006604D0): a copy of the effect 0 of the calling
        // object's own current event where that is an APPLY_EFFECT or REMOVE_EFFECT one ([`Self::current_effect`]),
        // so a script run on the object by no event of its own (Deprecated_ExecuteScript) inside one reads it too;
        // with no event, any other, or no such object, the null effect (the `edi = 0` default pushed through
        // structure 3 at 0x00660561; effect_access.md), which GetEffectType reads as -1 and IsEffectValid as 0.
        let e = life::current_effect(self.game.world, m.caller).cloned();
        m.push(e.map_or_else(null_effect, script_commands::effect_value));
        Ok(())
    }

    // SetIsCurrentEffectValid 0x00660580: handler (DAOLib dev/script_commands)
    pub(crate) fn set_is_current_effect_valid(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetIsCurrentEffectValid (ScriptCommand::SETISCURRENTEFFECTVALID 0x00660580): the effect found as
        // GetCurrentEffect finds it (0x00660580's lookup is 0x006604D0's, [`Self::current_effect`]: effect 0 of the
        // caller's own APPLY_EFFECT or REMOVE_EFFECT event) has its invalid word set to "the value is 0" (`SETZ` at
        // 0x0066063A, `SetInvalidWord` 0x00424030 at 0x00660640), whatever ran the event: so GetCurrentEffect's copy
        // reads it after. Copies handed to another script also carry this raise's answer.
        let valid = m.pop_int()? != 0;
        if life::current_effect(self.game.world, m.caller).is_some()
            && let Some(event) = self
                .game
                .world
                .script_state_mut(m.caller)
                .and_then(|o| o.current_event_mut())
        {
            event.effects[0].invalid = !valid;
            if let Some(answer) = &event.effect_validity {
                answer.set(valid);
            } else if let Some(answer) = self.game.world.effect_events_mut().valid.as_mut() {
                // Direct calls with a result slot. During script delivery the slot
                // is empty until the corresponding event returns.
                *answer = valid;
            }
        }
        Ok(())
    }
}
