//! `CCCreature`'s small setters.

/// `CCCreature::SetGender` (0x006A68C0, from SetCreatureGender 0x0065A470 at 0x0065A56E), after the gender is stored on
/// the creature's appearance (`CAppearance::SetGender` at 0x006A68CF, the gender its caller stored): where the creature
/// is the party's leader (party +0x1E8 against the creature's id, 0x006A68F2), the talk tables are ordered by its
/// gender (`CTlkTable::SetGender`, 0x006A6904 and 0x006A691A), female for 2, as `SetPartyLeader` orders them: inside
/// the call ([`crate::game::party::membership::order_talk_tables`]).
pub(crate) fn set_gender(world: &mut crate::world::World, o: u32) {
    if crate::game::party::membership::leader(world.party_state()) != o {
        return; // JNZ at 0x006A68F5
    }
    let female = crate::world::creature::appearance::gender(world.creature(o)) == crate::gui::portrait::GENDER_FEMALE; // CMP [ECX + 0x50], 2 at 0x006A68FD
    crate::game::party::membership::order_talk_tables(world, female);
}

/// `CCCreature::SetIsStatue` (0x0069F4A0, from SetCreatureIsStatue 0x0066BE50): the statue byte (+0xC94, the state
/// "statue") is written first, whichever way (0x0069F4A9), with no test of the value it held. A creature made a statue
/// has everything it was doing ended, `ClearAllCommands(1, 1)` (0x0069F4B7, the hard clear: what is not static dropped,
/// the command under way ended as cleared, a static one too). Then its animation is paused (slot 0x4C at 0x0069F4C9),
/// its next animation (`GetNextAnimation` 0x00695700, AnimBase +0x140) played again from its start (slot 0xB0
/// `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1) and its movement speed multiplier set to 0 (slot 0x58 at 0x0069F500,
/// `SetMovementSpeedMultiplier` 0x006A3700: a statue ordered to move stands); made a creature again, it is unpaused
/// (0x0069F515) and its multiplier set back to 1 (0x0069F524), whatever its movement rate effects had made it. The
/// clips are the host's: each call tells it a [`StatueChange`], whatever the byte held, as each call plays. The update's statue block, which a statue skips, is
/// the turn's [`Turn::statue_block`](crate::frame::Turn::statue_block). Nothing for a thing that is not a creature. The
/// clear's ends do their work over `tables` (`World::command_completed`).
pub fn set_is_statue(world: &mut crate::world::World, tables: &dyn crate::world::game::Data, o: u32, statue: bool) {
    let Some(x) = world.creature_mut(o) else {
        return;
    };
    x.statue.is_statue = statue; // MOV byte [ESI + 0xC94], AL at 0x0069F4A9
    x.speed_multiplier = Some(if statue { 0.0 } else { 1.0 }); // slot 0x58 at 0x0069F500, 0x0069F524
    if statue {
        // PUSH 1 / PUSH 1 / CALL 0x0073C930 at 0x0069F4B3: hard and and_static, a static command under way ended too.
        world.clear_all_commands_with(tables, o, true, true);
    }
    // Slot 0x4C, the creature's `SetAnimationPaused`: paused at 0x0069F4C9, unpaused at 0x0069F515.
    set_animation_paused(world, o, statue);
    world.tell(StatueChange { creature: o, statue });
}

/// What one call of `CCCreature::SetIsStatue` (0x0069F4A0) asks of the creature's clips, told to the host
/// ([`crate::world::World::tell`]) in the order of the calls: a statue's (`statue`) next animation played again from
/// its start (slot 0xB0's `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1) and its clips paused (0x0069F4C9); a creature's
/// again unpaused (0x0069F515). A message, not a component's state:
/// the exe plays at each call with no test of the byte it held (0x0069F4A9), so a second freeze replays and a thaw of a
/// creature thaws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct StatueChange {
    /// The creature whose byte was written.
    pub creature: u32,
    /// Made a statue (true) or a creature again (false).
    pub statue: bool,
}

/// `CCCreature::SetAnimationPaused` (0x0069F590, the creature's slot 0x4C): the object's pause first (`CCObject::
/// SetAnimationPaused` 0x00695380, at 0x0069F599: the animation's time scale, `AnimBase::SetAnimationPaused`
/// 0x00A5D820, held as [`crate::game::combat::CreatureData::animation_paused`], which the host's clips read, and
/// written to the root motion record's second rate), then the creature's look-at: disabled when it pauses
/// (`LookAt::Disable` 0x006C9E60 at 0x0069F5AC), enabled when it resumes (`LookAt::Enable` 0x006CAB00 at 0x0069F5B6).
/// The look-at is the host's: each is a call on the creature's record of it in the order of the calls
/// ([`crate::world::World::look_at`]), so a pause and a resume of one frame end as the later one.
pub fn set_animation_paused(world: &mut crate::world::World, o: u32, paused: bool) {
    if let Some(c) = world.creature_mut(o) {
        c.animation_paused = paused;
        c.root_motion.set_paused(paused);
    }
    let Some(look) = world.look_at(o) else {
        return;
    };
    if paused {
        look.disable();
    } else {
        look.enable();
    }
}

/// `CCCreature::ForScript_SetClassRank` (0x006B6120): the creature's class list (+0x544) walked in order for the first
/// entry of `class`: a `rank` of 0 takes it out where it stands (`RemoveAt`), any other sets its rank in place; with
/// none found, a rank other than 0 is added at the end (`push_back`) and 0 does nothing. Its callers: the script
/// command `SetClassRank` (0x0065F490) and the creature's load, once for each entry of SavegameCreatureClassRankList
/// (`CCCreature::LoadFromStruct` 0x006BE980, CALL 0x006BEF48). Anything not a creature: nothing.
pub fn set_class_rank(world: &mut crate::world::World, creature: u32, class: i32, rank: i32) {
    let Some(o) = world.creature_mut(creature) else {
        return;
    };
    let ranks = &mut o.class_ranks;
    match ranks.iter().position(|&(c, _)| c == class) {
        Some(at) if rank == 0 => {
            ranks.remove(at);
        }
        Some(at) => ranks[at].1 = rank,
        None if rank != 0 => ranks.push((class, rank)),
        None => {}
    }
}
