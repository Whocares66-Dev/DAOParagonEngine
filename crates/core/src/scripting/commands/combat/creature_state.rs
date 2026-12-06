//! The script commands' handlers of a creature's body in combat (SetAppearanceType, IsMoving, the body bag, SetDead, PlayAdditiveAnimation), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat;
use crate::game::combat::body_bag;
use crate::game::combat::body_bag::get_creature_body_bag;
use crate::game::combat::decay;
use crate::game::items::equipment;
use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn set_appearance_type(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetAppearanceType (0x00674C80, DAOLib dev/script_commands/bio_appearance.md), on
        // a creature alone: only -1 (back to the original row) or a row above 0, taken as
        // its low 16 bits. bSetAsOriginal with a row makes it the original first; the same
        // row as now changes nothing. The row is not checked against apr_base, and the
        // racial type is not touched. A row whose kind the creature's animation base cannot
        // take is refused (`Data::model_takes_appearance`); a row taken goes through
        // `SetAppearance`.
        // The third argument is popped only where 3 are given (0x00674CE6), else 0.
        // Left: a failed pop's -639 (0x00674CC2: `pop_*`'s Err
        // aborts the script the same); a creature with no appearance record (0x00674D37:
        // none in the script world); the copy's allocation and deletion (0x00674D62,
        // 0x00674E74: the row is written directly); the head morph handle (+0x1E4) cleared
        // for a new row (0x00674DB2, 0x00674E32: the host's model resource). And the
        // creature that may not build its model (+0x7B4 clear, 0x00674E09), whose own
        // appearance is only sized to the row (0x00674E2D) with no `SetAppearance`: the
        // script world keeps no such byte (equipment.rs's `set_appearance`), so its row is
        // taken here too, but through `set_appearance`; with the byte set and no animation
        // base, the exe's `SetAppearance` answers at once (0x006C1452) and the row stays.
        let o = m.pop_object()?;
        let id = m.pop_int()?;
        let as_original = (if args >= 3 { m.pop_int()? } else { 0 }) != 0;
        if !(id == -1 || id > 0) {
            return Ok(());
        }
        let row = id & 0xFFFF;
        // The animation base is made once, at the creature's load (`CCCreature::ReadFields` 0x006C0780: `CreateAnimBase`
        // 0x00694DB0 with `GetModelKind` of the appearance it has read, `AnimBase::Create` 0x00A61770, which makes none
        // for a kind of 0), and no later call makes another for a creature: the kind mask it gives (+0x10) is that of
        // the first row, whatever the creature becomes after, and a creature whose first row has no kind has no base
        // and no test (0x00674DEB: the base's virtual 0x60, called at 0x00674DE7, answers none).
        let Some(appearance) = self.game.world.model_state(o).map(|m| m.appearance) else {
            return Ok(()); // GetCreatureById 0x005D58C0 at 0x00674D20
        };
        let Some(cd) = self.game.world.creature_mut(o) else {
            return Ok(()); // GetCreatureById 0x005D58C0 at 0x00674D20
        };
        let first = *cd.first_appearance.get_or_insert(appearance);
        // `SetOriginalType` (0x00747B40 at 0x00674D4E) comes first, before the row's compare and the model's test, so
        // the original is kept even where the row is the same or the model refuses it.
        let original = cd.original_appearance.get_or_insert(appearance);
        if as_original && id > 0 {
            *original = row;
        }
        let original = *original;
        // 0x00674D57: the popped value's low 16 bits against the row (+0x58); -1's 0xFFFF is no row, so -1 goes on
        // even where the original is the row already.
        if id > 0 && row == appearance {
            return Ok(());
        }
        let before = appearance;
        // The copy's row (0x00674D9F for -1, the original +0x5A; 0x00674DA7 for a row).
        let target = if id == -1 { original } else { row };
        // A loaded model whose kind bits do not overlap the copy's (0x00674DF6 to 0x00674E04: `(base +0x10) &
        // GetModelKind(copy)` zero) is left as it is, the creature's row too.
        if !self.game.tables().model_takes_appearance(first, target).unwrap_or(true) {
            return Ok(());
        }
        if let Some(m) = self.game.world.model_state_mut(o) {
            m.appearance = target;
        }
        // The copy sized to the row with the creature's gender (`CopyFrom` 0x0074A610 at 0x00674D8B, then
        // `SizeFromAprBase` 0x00748A40 at 0x00674D9F or 0x00674DA7), which `SetAppearance` copies in.
        let data = self.game.tables();
        crate::world::creature::appearance::size_from_apr_base(self.game.world, data, o);
        // `SetAppearance` (CALL 0x006C1400 at 0x00674E1B, unforced): a changed row has the modal check, the
        // stuck projectiles' removal and the visuals stopped, then the model built again with the change.
        equipment::set_appearance(&mut self.game, o, target != before); // CALL at 0x00674E1B
        Ok(())
    }

    // IsMoving 0x00666550: handler (DAOLib dev/script_commands)
    pub(crate) fn is_moving(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsMoving (0x00666550): a creature (`GetCreatureById`, 0x00666582) whose mover's state (+0xB20, the movement
        // controller's +0xF0) is not 0 (`CMP [EAX+0xB20], EDX` at 0x0066658D, `SETNZ`): walking, running, stopping or
        // turning in place, whatever drives it, not only a move command. The host keeps those creatures in
        // `World::moving` as its walkers move.
        let o = m.pop_object()?;
        let moving = self
            .game
            .world
            .get(o)
            .is_some_and(|c| c.kind == ObjectType::Creature && self.game.world.moving(o));
        m.push(Value::Int(moving.into()));
        Ok(())
    }

    // Death and bodies.
    pub(crate) fn get_can_die_permanently(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetCanDiePermanently (0x006645A0, spells_combat.md): a creature not in the party
        // pool whose template's NoPermDeath (+0xBD8, `Profile::no_permanent_death`) is 0; anything not a creature FALSE. Death is not consulted. The pool is
        // `CCParty::IsInPartyPool` (0x006316F0, called at 0x0066460B), which holds the hero too.
        let o = m.pop_object()?;
        let can = combat::is_creature(self.game.world, o)
            && !membership::in_pool(self.game.world, o)
            && self
                .game
                .world
                .creature(o)
                .is_some_and(|c| !c.profile.no_permanent_death);
        m.push(Value::Int(can.into()));
        Ok(())
    }

    // GetCreatureBodyBag 0x0065F3D0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_creature_body_bag(&mut self, m: &mut Machine) -> Result<(), String> {
        // The body bag SpawnBodyBag recorded (the exe's CCCreature +0x790), a destroyed one's id too; else none.
        let o = m.pop_object()?;
        m.push(Value::Object(get_creature_body_bag(self.game.world, o)));
        Ok(())
    }

    // SpawnBodyBag 0x0065E3A0: handler (DAOLib dev/script_commands)
    pub(crate) fn spawn_body_bag(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let o = m.pop_object()?;
        // SpawnBodyBag 672: bForce is popped only for more than 1 argument (0x0065E3D6).
        let force = (if args >= 2 { m.pop_int()? } else { 0 }) != 0;
        body_bag::spawn_body_bag(&mut self.game, o, force);
        Ok(())
    }

    // PlayAdditiveAnimation(object, animation, bForceRestart): the animation row asked of the
    // creature for the host to play over what it does (the hit reaction's 103, an override
    // layer: lib-agent-2, anim2-hits).
    // The first argument is on top, as for every command (rules_core 0x678e pushes 0, 103,
    // then the target).
    pub(crate) fn play_additive_animation(&mut self, m: &mut Machine) -> Result<(), String> {
        // PLAYOVERLAYANIMATION (0x00659300): GetObjectById must find the object (0x00659375); the row's state tests
        // (the playing animation's State 1 declines, 0x00659387: `performing::script_command_play_overlay_animation`;
        // the clip an override or additive one, a weight not 0 unless forced: 0x00696B50) are asked by the host,
        // which holds the animations.
        let o = m.pop_object()?;
        let row = m.pop_int()?;
        let force = m.pop_int()? != 0; // 0x00659358
        if self.game.world.get(o).is_some() {
            self.game.world.tell(crate::animation::play::AdditivePlay {
                creature: o,
                row,
                force,
            });
        }
        Ok(())
    }

    // SetBodybagDecayDelay (0x0066BE50, case 0x2BA at 0x0066C118): only a placeable (the object's slot 0x24, `JZ` at
    // 0x0066C123) that is a body bag (+0x600, `JZ` at 0x0066C134) whose creature (+0x664) `GetCreatureById` (0x005D58C0,
    // `JZ` at 0x0066C14A) finds has that creature's decay delay set (0x0069F360 at 0x0066C153; decay.rs). Anything
    // else, a creature given itself too, nothing: a creature's own cases do not take 0x2BA (0x0066BF6C).
    pub(crate) fn set_bodybag_decay_delay(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, ms) = Self::pop_object_property_value(m, args)?;
        let creature = self
            .game
            .world
            .get(o)
            .filter(|b| b.kind == ObjectType::Placeable)
            .and(self.game.world.placeable(o))
            .filter(|h| h.container.is_body_bag != 0)
            .and_then(|h| h.container.lootable_object)
            .filter(|&c| combat::is_creature(self.game.world, c));
        if let Some(creature) = creature {
            decay::set_decay_delay(self.game.world, creature, f64::from(ms)); // CALL 0x0069F360 at 0x0066C153
        }
        Ok(())
    }
}
