//! The perception script commands' handlers (IsPerceiving, TriggerPerception, the perceived list, GetAttackTarget, GetCreaturesInMeleeRing), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat;
use crate::game::combat::melee_ring;
use crate::game::combat::perception;
use crate::game::combat::script_commands::{HOSTILE_ONLY_FLAG, VISUAL_RADIUS};
use crate::game::combat::{OBJECTS, hostile_to};
use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // Perception: the list is kept by perception.rs's update (the host calls it) and
    // TriggerPerception. GetNearestObject*'s nCheckPerceived reads the same set: membership
    // in the source creature's perceived list (+0xC18), creature.rs's `nearest`.
    // IsPerceiving (command 170, `ScriptCommand::IsPerceivingOrInAOE` 0x0066E040): the perceiver found by
    // `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066E08C), the other id only looked for in its perceived set
    // (`std::set::Contains` 0x008704D0 on +0xC18 at 0x0066E0AB), whatever it names, a creature gone too.
    pub(crate) fn is_perceiving(&mut self, m: &mut Machine) -> Result<(), String> {
        let a = m.pop_object()?;
        let b = m.pop_object()?;
        let creature = |id| self.game.world.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
        let yes = creature(a) && combat::creature_data(self.game.world, a).is_some_and(|c| c.perception.perceives(b));
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(crate) fn is_perceiving_hostiles(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // IsPerceivingHostiles (0x006AC230, DAOLib dev/script_commands/get_nearest.md):
        // any hostile in the creature's perception list; FALSE for anything not a
        // creature.
        let (o, _, _) = Self::pop_object_property(m, args)?;
        let creature = self.game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
        let yes = creature && perception::perceives_hostiles(self.game.world, o);
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(crate) fn is_party_perceiving_hostiles(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // IsPartyPerceivingHostiles (0x0062F9F0, get_nearest.md): the creature is only a
        // gate (FALSE unless it is a creature); the answer is the active party's, whoever
        // asks: any member perceiving a hostile. The pool outside the party is not asked.
        let (o, _, _) = Self::pop_object_property(m, args)?;
        let creature = self.game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
        let yes = creature
            && membership::members(self.game.world)
                .into_iter()
                .any(|p| perception::perceives_hostiles(self.game.world, p));
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(crate) fn trigger_perception(&mut self, m: &mut Machine) -> Result<(), String> {
        // `ScriptCommand::TRIGGERPERCEPTION` (0x0065A7B0): the perceiver (the first argument) a creature with an
        // area and a room (its room id +0x150 found by 0x0067B430), else 0. Then 0x006B32A0 on the perceiver:
        // 0 for itself or one already in its set (0x008704D0), and no event; else `CCCreature::CanPerceive`
        // (0x006A2BB0, read 2026-10-25 for #240 at 0x006A2BB9-0x006A2C9x): the other a creature in the same area
        // (+0x254), in a room the perceiver's room sees (0x00A285D0 on its +0x41C, `Data::room_views`), the
        // PERCEIVER NOT DEAD (its slot 0x1D0, 0x006A2C14-0x006A2C23), the other active (+0x70 slot 0x6C) and
        // not dead, and under 60.0 on the ground (0x0067A000, x and y alone); no sight test. Then
        // `CCCreature::AddPerceived` 0x006B3240 always raises EVENT_TYPE_PERCEPTION_APPEAR
        // (`CCCreature::SendPerceptionAppear` 0x006AFCF0) but puts the other in the perceived set (+0xC18) only
        // if it is not a stealthed hostile (CCCreature::IsStealthedHostileTo, 0x006A44D0): perception::trigger,
        // and answers 1 (DAOLib dev/COMBAT.md, dev/script_commands/get_nearest.md). The dead perceiver's test
        // matters at a fight's end (#240): rules_core's ATTACKED handler triggers perception both ways, and a
        // corpse struck must neither take its attacker into its list (which no update empties again: the
        // update skips a dead perceiver) nor get the APPEAR that puts a party member back in combat state.
        let a = m.pop_object()?;
        let b = m.pop_object()?;
        let creature = |id: u32| {
            let w = &self.game.world;
            w.get(id).filter(|o| o.kind == ObjectType::Creature).zip(w.place(id))
        };
        let seen = match (creature(a), creature(b)) {
            (Some((_, x_place)), Some((_, y_place))) => {
                let d = perception::distance_2d(x_place.position, y_place.position); // CALL 0x0067A000 at 0x006A2C88
                a != b
                    && !self.game.world.creature(a).is_some_and(|c| c.perception.perceives(b))
                    // The perceiver's area, `CCObject::Area` (0x00695180) as the handler finds it (0x0065A80C)
                    // and hands it on (0x006A2BB9: none, 0), and the other in it (+0x254, 0x006A2BF2).
                    && self.game.world.area(a).is_some()
                    && x_place.area == y_place.area
                    && self
                        .game.tables()
                        .room_views(self.game.world, a, b)
                        .unwrap_or(true)
                    && !self.game.world.creature_dead(a)
                    && self.game.world.activity(b).is_some_and(|a| a.is_active())
                    && !self.game.world.creature_dead(b)
                    && d < VISUAL_RADIUS
            }
            _ => false,
        };
        if seen {
            perception::trigger_perception(self.game.world, a, b);
        }
        m.push(Value::Int(seen.into()));
        Ok(())
    }

    // GetPerceivedCreatureList (GETPERCEIVEDCREATURELIST 0x00670D40 over ForScript_GetPerceivedCreatureList; an object that is no creature answers an empty array)
    pub(crate) fn get_perceived_creature_list(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetPerceivedCreatureList (COMMAND_GETPERCEIVEDCREATURELIST 0x00670D40): pops the object, then bHostile.
        let o = m.pop_object()?;
        // The filter is 0 (all) or 1 (the hostile); any other value answers an empty array (the test at 0x006B33C4).
        let filter = m.pop_int()?; // the handler pops it for 0x006B3330 (0x006B33C4)
        // The exe's list is a `std::set` of ids (+0xC18, ForScript_GetPerceivedCreatureList 0x006B3330): ascending, as
        // vanilla answers. The object found by `GetObjectById` (0x00670DC2) is asked for its creature (its slot
        // +0x10, null for any other object, the `JZ` at 0x00670DD8): anything not a creature, or no object,
        // keeps the empty vector made at 0x00670DAA and answers an empty array.
        let mut list = combat::creature_data(self.game.world, o)
            .filter(|_| combat::is_creature(self.game.world, o))
            .map_or(Vec::new(), |c| c.perception.perceived().collect());
        list.sort_unstable();
        let found = list
            .into_iter()
            // Every id of the set is pushed, a destroyed object's too until the perception update drops it (0x006B33CD:
            // push_back with no lookup of the object).
            .filter(|&p| match filter {
                0 => true,
                1 => hostile_to(self.game.world, o, p), // IsHostileTo, 0x006B33AC
                _ => false,
            })
            .map(Value::Object)
            .collect();
        m.push(Value::array(OBJECTS, found));
        Ok(())
    }

    // ClearPerceptionList 0x0065A870: handler (DAOLib dev/script_commands)
    pub(crate) fn clear_perception_list_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        perception::clear_perception_list(self.game.world, o);
        Ok(())
    }

    // GetAttackTarget (0x00655000): the combat data's +4; none for a non-creature or a creature that has
    // none (OBJECT_INVALID).
    pub(crate) fn get_attack_target(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let target = combat::creature_only_mut(self.game.world, o).and_then(|c| c.combat.attack_target());
        m.push(Value::Object(target.unwrap_or(OBJECT_INVALID)));
        Ok(())
    }

    pub(crate) fn get_creatures_in_melee_ring(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetCreaturesInMeleeRing: the perceived bodies standing on the owner's ring (melee_ring.rs).
        let owner = m.pop_object()?;
        let start = m.pop_float()?;
        let end = m.pop_float()?;
        // The filter runs for exactly 1 (`0x0067143E CMP [ESP+0x20],1 / JNZ`), not any nonzero flag.
        let hostile_only = m.pop_int()? == HOSTILE_ONLY_FLAG; // StackPopInteger called at 0x0067138F
        // GetCreaturesInMeleeRing 205 (0x006712F0): the ring is popped for more than 4 arguments alone (`0x006713A1`), else 0.
        let ring = if args > 4 { m.pop_int()? } else { 0 }; // StackPopInteger called at 0x006713AE
        let found = melee_ring::creatures_in_ring(self.game.world, owner, start, end, hostile_only, ring)
            .into_iter()
            .map(Value::Object)
            .collect();
        m.push(Value::array(OBJECTS, found));
        Ok(())
    }
}
