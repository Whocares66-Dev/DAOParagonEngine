//! Apply effects to objects, locations and the party, and signal damage.

use crate::ai::ai_slice;
use crate::game::effects::record::prepare;
use crate::game::effects::{TYPE_DEATH, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY, TYPE_VISUAL_EFFECT, creator_of};
use crate::game::effects::{life, modify_property, record, script_commands};
use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::commands::names::REMOVE_EFFECT_MODIFY_PROPERTY;
use crate::scripting::machine::Machine;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn engine_apply_effect_on_object(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let duration_type = m.pop_int()?;
        let e = script_commands::pop_effect_or_null(m)?;
        let target = m.pop_object()?;
        let duration = m.pop_float()?;
        let creator = m.pop_object()?;
        // The ability is popped for more than 5 arguments alone (`5 < argc` at 0x0065CAB5), else it stays 0.
        let ability = opt_int(m, args, 6, 0)?;
        // A null effect: nothing applied (effect_access.md).
        let Some(mut e) = e else { return Ok(()) };
        // Only an object whose type byte (+0x14) is 6 (a creature), 10 (a placeable), 12 (an area of effect) or 4 (an
        // area, which GetObjectById 0x005D5BE0 never answers) takes it; for any other, or none, the effect is freed
        // (0x0065CAFB-0x0065CB07, 0x0065CB6B).
        if !self.game.world.get(target).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Creature | ObjectType::Placeable | ObjectType::AreaOfEffect
            )
        }) {
            return Ok(());
        }
        // A death effect on any target taken (type 7, `CMP [local_18+0x24],7` at 0x0065CB34) whose slot 0x168
        // (`is_immortal`: a creature's, immortal or in a deathblow; another kind's stored int) answers non-zero has
        // slot 0x16C(0) called (0x0065CB52: `set_immortal` 0, whose Health minimum write is the exe's property 7 write)
        // so it dies. The exe does it after Prepare; Prepare reads neither the immortal flag nor the health minimum, so
        // the order shows nothing. slot 0x168 at 0x0065CB40
        let immortal = crate::world::creature::immortal::is_immortal(self.game.world, target) != 0;
        if e.kind == TYPE_DEATH && immortal {
            crate::world::creature::immortal::set_immortal(self.game.world, target, 0);
        }
        prepare(self.game.world, &mut e, duration_type, duration, creator, ability);
        life::apply_effect_on_object(&mut self.game, target, e); // CALL 0x007A1A20 at 0x0065CB5C
        Ok(())
    }

    pub(crate) fn engine_apply_effect_at_location(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // Engine_ApplyEffectAtLocation (0x0065C830, effect_access.md): on the location's area, the effect prepared, its
        // vector 0 the position and 1 the orientation. The creator none makes the area the creator; any other must be
        // the area or an object in it, else the effect is dropped. An area of effect made there is the world's
        // (aoe.rs); a visual effect is kept on the area for the host to draw.
        let duration_type = m.pop_int()?;
        let e = script_commands::pop_effect_or_null(m)?;
        let l = crate::game::commands::script_commands::pop_location(m)?;
        let duration = m.pop_float()?;
        let creator = m.pop_object()?;
        let ability = opt_int(m, args, 6, 0)?;
        // A null effect copy: nothing (effect_access.md).
        let Some(mut e) = e else { return Ok(()) };
        if !self.is_area(l.area) {
            return Ok(());
        }
        let creator = if creator == OBJECT_INVALID { l.area } else { creator };
        let in_area = creator == l.area
            || self
                .game
                .world
                .get(creator)
                .zip(self.game.world.place(creator))
                .is_some_and(|(o, place)| o.kind != ObjectType::Module && place.area == l.area);
        if !in_area {
            return Ok(());
        }
        prepare(self.game.world, &mut e, duration_type, duration, creator, ability);
        // The location's two vectors as they are: its position (+0x0, `SetVector(0)` at 0x0065C986) and its orientation
        // (+0x10, `SetVector(1)` at 0x0065C9AF), (0, 0, 0) for a location whose orientation was never set.
        e.script.set_vectors(vec![l.position, l.vector()]);
        life::hold_effect(&mut self.game, l.area, e);
        Ok(())
    }

    pub(crate) fn apply_effect_visual_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // ApplyEffectVisualEffect (ScriptCommand::EFFECTVISUALEFFECT 0x0065D300, effect_access.md): a new visual effect
        // (`CGameEffect(4)` at 0x0065D3D2), no Prepare: the duration type its low byte (`MOVZX` at 0x0065D3ED, any
        // value kept), the row in int 0 (`SetInteger(0)` at 0x0065D3FE), the duration in whole milliseconds for any
        // duration type (times the double 1000.0 at 0x00AEBC00, `FISTP` truncating at 0x0065D423), the creator through
        // `SetCreatorFromObjectId` (0x0079F410 at 0x0065D438, [`creator_of`]), the ability as given (0x0065D441). It
        // goes on whatever `GetObjectById` (0x005D5BE0 at 0x0065D452) answers, anything but an area, the module or the
        // party (`ObjectType::is_object`), through the holder's AddEffect (0x007A1A20 at 0x0065D45F,
        // [`Self::hold_effect`]), its type not tested; for any other id it is freed (0x0065D481), made all the same:
        // the constructor took the game's next effect id (0x00A65334) before the target was looked up, so the effect
        // made after has the id past it. The visual's own start, an innate one under a death made no picture, is the
        // type-4 handler's (`visuals::make`, 0x007A00A0). The host draws it from the list. Not ported: the VM's error
        // code for a failed pop (0x0065D338), which is `?` here; `operator new` answering null (0x0065D3CC), which
        // Rust's allocation never does; the free (0x0065D481), which ownership does. Left: the duration's low dword
        // alone stored (0x0065D427), which differs from the whole only past 2^31 ms, some 24 days, a length no script
        // gives a visual.
        let creator = m.pop_object()?;
        let target = m.pop_object()?;
        let vfx = m.pop_int()?;
        let duration_type = i32::from(m.pop_int()? as u8);
        let duration = m.pop_float()?;
        let ability = m.pop_int()?;
        let creator = creator_of(self.game.world, creator);
        let mut e = record::new_effect(self.game.world, self.game.tables, TYPE_VISUAL_EFFECT, creator);
        e.duration_type = duration_type;
        e.duration_ms = ai_slice::ms_of(duration) as i32;
        e.ability = ability;
        e.script.set_ints(vec![vfx]);
        if self.game.world.get(target).is_some_and(|o| o.kind.is_object()) {
            life::hold_effect(&mut self.game, target, e);
        }
        Ok(())
    }

    /// The handler of `APPLY_EFFECT_MODIFY_PROPERTY | REMOVE_EFFECT_MODIFY_PROPERTY`.
    pub(crate) fn apply_effect_modify_property(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // On OBJECT_SELF, the creature whose effect script runs, not the effect's target;
        // any other effect, or an OBJECT_SELF not a creature, is ignored (0x0066B3C0,
        // effect_access.md). Validity is not checked; twice applied is twice added.
        let e = script_commands::pop_effect(m)?;
        if self.is_creature(m.caller) && (e.kind == TYPE_MODIFY_PROPERTY || e.kind == TYPE_DECREASE_PROPERTY) {
            let sign = if command == REMOVE_EFFECT_MODIFY_PROPERTY {
                -1.0
            } else {
                1.0
            };
            modify_property::modify_properties(&mut self.game, m.caller, &e, sign);
        }
        Ok(())
    }

    pub(crate) fn engine_apply_effect_on_party(&mut self, m: &mut Machine) -> Result<(), String> {
        // Engine_ApplyEffectOnParty (0x00672200, effect_access.md): prepared once, then a
        // copy (one id for all) to each member of the active party, the creator left out
        // if asked; the pool outside the party gets none. No dead or area test.
        let duration_type = m.pop_int()?;
        let e = script_commands::pop_effect_or_null(m)?;
        let duration = m.pop_float()?;
        let creator = m.pop_object()?;
        let ability = m.pop_int()?;
        let exclude_creator = m.pop_int()? != 0;
        // A null effect (an `effect` variable never assigned): nothing prepared, nothing applied (`JZ` at
        // 0x006722D4, past the members' walk).
        let Some(mut e) = e else { return Ok(()) };
        prepare(self.game.world, &mut e, duration_type, duration, creator, ability);
        let mut members = membership::members(self.game.world);
        if exclude_creator {
            members.retain(|&member| member != creator);
        }
        let Some((&last, earlier)) = members.split_last() else {
            return Ok(());
        };
        for &member in earlier {
            if self.game.world.get(member).is_some() {
                // ApplyEffectOnParty: CALL 0x007A1A20 at 0x006723C5
                life::apply_effect_on_object(&mut self.game, member, e.clone());
            }
        }
        if self.game.world.get(last).is_some() {
            life::apply_effect_on_object(&mut self.game, last, e);
        }
        Ok(())
    }

    pub(crate) fn signal_damage(&mut self, m: &mut Machine) -> Result<(), String> {
        // SignalDamage (oDamager, oTarget), 0x00662310: popped in that order, both creatures (`GetCreatureById`,
        // 0x0066235B-0x0066236D) or nothing; the rest of its gates (the target in the party, the damager hostile,
        // the one on screen and the other not) and the off-screen arrow are the host's floaty layer's
        // (`FloatyRequest::Damage`).
        let damager = m.pop_object()?;
        let target = m.pop_object()?;
        if self.is_creature(damager) && self.is_creature(target) {
            self.game
                .world
                .interface_mut()
                .floaties
                .push(crate::gui::FloatyRequest::Damage { damager, target });
        }
        Ok(())
    }
}
