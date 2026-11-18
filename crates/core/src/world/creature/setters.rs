//! `CCCreature`'s small setters.

use crate::world::state::object::ObjectType;

/// `CCCreature::SetGender` (0x006A68C0, from SetCreatureGender 0x0065A470 at 0x0065A56E), after the gender is stored on the
/// creature's appearance (`CAppearance::SetGender` at 0x006A68CF, the gender its caller stored): where the creature is
/// the party's leader (party +0x1E8 against the creature's id, 0x006A68F2), the talk tables are ordered by its gender
/// (`CTlkTable::SetGender`, 0x006A6904 and 0x006A691A), female for 2, as `SetPartyLeader` orders them.
pub(crate) fn set_gender(world: &mut crate::world::World, o: u32) {
    if crate::game::party::membership::leader(world) != o {
        return; // JNZ at 0x006A68F5
    }
    let female = world
        .get(o)
        .is_some_and(|c| crate::world::creature::appearance::gender(c) == crate::gui::portrait::GENDER_FEMALE); // CMP [ECX + 0x50], 2 at 0x006A68FD
    world.party_state.talk_female = Some(female);
}

/// `CCCreature::SetIsStatue` (0x0069F4A0, from SetCreatureIsStatue 0x0066BE50): the statue byte (+0xC94, the state "statue") is
/// written first, whichever way (0x0069F4A9), with no test of the value it held. A creature made a statue has everything it was
/// doing ended, `ClearAllCommands(1, 1)` (0x0069F4B7, the hard clear: what is not static dropped, the command under way ended
/// as cleared, a static one too). Then its animation is paused (slot 0x4C at 0x0069F4C9), its next animation (`GetNextAnimation` 0x00695700, AnimBase +0x140)
/// played again from its start (slot 0xB0 `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1) and its speed set to 0 (slot 0x58 at
/// 0x0069F500); made a creature again, it is unpaused (0x0069F515) and its speed set back to 1 (0x0069F524). The clips are the
/// host's: the change is queued for it ([`crate::world::World::statues`]). The update's statue block, which a statue skips, is the turn's
/// [`Turn::statue_block`](crate::frame::Turn::statue_block). Nothing for a thing that is not a creature.
pub fn set_is_statue(world: &mut crate::world::World, o: u32, statue: bool) {
    let Some(x) = world.get_mut(o).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    x.insert_state("statue", i32::from(statue)); // MOV byte [ESI + 0xC94], AL at 0x0069F4A9
    if statue {
        // PUSH 1 / PUSH 1 / CALL 0x0073C930 at 0x0069F4B3: hard and and_static, a static command under way ended too.
        world.clear_all_commands_with(o, true, true);
    }
    // Slot 0x4C, the creature's `SetAnimationPaused`: paused at 0x0069F4C9, unpaused at 0x0069F515.
    set_animation_paused(world, o, statue);
    world.statues.push((o, statue));
}

/// `CCCreature::SetAnimationPaused` (0x0069F590, the creature's slot 0x4C): the object's pause first (`CCObject::
/// SetAnimationPaused` 0x00695380, at 0x0069F599: the animation's time scale, `AnimBase::SetAnimationPaused` 0x00A5D820,
/// held as [`crate::game::combat::CreatureData::animation_paused`], which the host's clips read, and written to the root
/// motion record's second rate), then the
/// creature's look-at: disabled when it pauses (`LookAt::Disable` 0x006C9E60 at 0x0069F5AC), enabled when it resumes
/// (`LookAt::Enable` 0x006CAB00 at 0x0069F5B6). The look-at is the host's: each is queued for it in the order of the calls
/// ([`crate::world::World::look_at_switches`]), so a pause and a resume of one frame end as the later one.
pub fn set_animation_paused(world: &mut crate::world::World, o: u32, paused: bool) {
    if let Some(c) = world.get_mut(o) {
        c.creature.animation_paused = paused;
        c.creature.root_motion.set_paused(paused);
    }
    world.look_at_switches.push((o, !paused));
}

/// `CCCreature::ForScript_SetClassRank` (0x006B6120): the creature's class list (+0x544) walked in order for the first entry of
/// `class`: a `rank` of 0 takes it out where it stands (`RemoveAt`), any other sets its rank in place; with none found, a rank
/// other than 0 is added at the end (`push_back`) and 0 does nothing. Its callers: the script command `SetClassRank`
/// (0x0065F490) and the creature's load, once for each entry of SavegameCreatureClassRankList (`CCCreature::LoadFromStruct`
/// 0x006BE980, CALL 0x006BEF48). Anything not a creature: nothing.
pub fn set_class_rank(world: &mut crate::world::World, creature: u32, class: i32, rank: i32) {
    let Some(o) = world.get_mut(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return;
    };
    let ranks = &mut o.creature.class_ranks;
    match ranks.iter().position(|&(c, _)| c == class) {
        Some(at) if rank == 0 => {
            ranks.remove(at);
        }
        Some(at) => ranks[at].1 = rank,
        None if rank != 0 => ranks.push((class, rank)),
        None => {}
    }
}
