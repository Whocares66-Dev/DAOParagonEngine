//! `CCPlayer`'s part in character generation: `ResetForCharGen` and `CreateHeroFromChargen`.

fn replace_party_and_hero(
    world: &mut crate::world::World,
    load_template: impl FnOnce(&mut crate::world::World, u32) -> bool,
) -> Option<u32> {
    let old = world.hero();
    if world.get(old).is_some() {
        world.destroy(old);
    }
    crate::game::party::player::destroy_party(world);
    world.create_party();
    crate::game::party::player::create_hero(world, load_template)
}

/// `CCPlayer::ResetForCharGen` (0x0069E120), which the creation screen's `CharGenResetCreature` runs (0x00738410, the
/// call at 0x0073848E) as its first scene starts: the play time back to 0 (`ResetPlayTime` 0x0069D2B0, the call at
/// 0x0069E124), the hero deleted where there is one (its deleting destructor, slot 0, at 0x0069E14B; none skips it,
/// 0x0069E141), the pool and the party deleted (`DestroyParty` 0x0069DDA0) and a new party made (`CreateParty(-1)`
/// 0x0069D200), then the hero made afresh as a new game makes it (`LoadFromSavegame(NULL)` 0x0069DBB0 with no game
/// loading: `CreateHero(-1, no record, NULL)` 0x0069D910, [`crate::game::party::player::create_hero`]: `load_template`
/// lays [`crate::game::party::player::DEFAULT_PLAYER`] over the new creature and answers whether it could, the hero
/// deleted where it could not; then [`crate::game::party::player::load_from_savegame`]: `RaiseEntryEvents` 0x0069DA70
/// where the party's hero is there, none where the template's load left none). Answers the new hero's id, which is no
/// object once a failed load has deleted it.
pub fn reset_for_char_gen(
    world: &mut crate::world::World,
    load_template: impl FnOnce(&mut crate::world::World, u32) -> bool,
) -> u32 {
    world.reset_play_time();
    replace_party_and_hero(world, load_template);
    let hero = world.hero();
    // The rest of `LoadFromSavegame(NULL)` (0x0069E161): the party's hero must be there for its entry events; the
    // answer is dropped (the exe's call returns nothing, 0x0069E166).
    crate::game::party::player::load_from_savegame(world);
    hero
}

/// script.ldf's `EVENT_TYPE_IMPORT_HERO`, which a whole import queues to the module (`CreateHeroFromChargen` 0x0069DF10
/// stores it at 0x0069E0C4).
pub const IMPORT_HERO: i32 = crate::scripting::event_types::import_hero::KIND;

/// What a save gives `CreateHeroFromChargen`: whether it has the hero's record (`GetPlayerCharCharStruct` 0x00643420)
/// and the party's (`GetPartyListStruct` 0x00642F60), the two it must have.
pub struct SavedHero {
    pub has_hero: bool,
    pub has_party: bool,
}

/// `CCPlayer::CreateHeroFromChargen` (0x0069DF10, the body of `SaveLoadProxy::ImportHeroFromSave`'s import): a saved
/// hero put in place of the creation screen's, whole or for its looks alone.
/// - The save must have the hero's record and the party's (0x0069DF57, 0x0069DF70), else nothing is done.
/// - The hero is deleted where there is one (0x0069DF90), the pool and the party deleted and a new party made
///   (`DestroyParty` 0x0069DDA0, `CreateParty(-1)` 0x0069D200), and the hero made from the record (`CreateHero(-1,
///   record, NULL)` 0x0069D910, [`crate::game::party::player::create_hero`]: `load_hero` lays the template, the
///   record's ([`crate::game::party::player::hero_template`]), and the saved creature over the new one and answers
///   whether that worked; `CreateHero` deletes a hero that failed, and 0x0069DFCA tests what it answered).
/// - A party left with no member (`CCParty` 0x0062F9D0 at 0x0069DFC1: the record's follower state did not make the hero
///   one) gets the hero as one: its script player_core (0x0069DFCE, creature +0x26C) and `SetFollowerState(hero,
///   ACTIVE)` (0x0069E015); one still empty fails (0x0069E023).
/// - The whole import (`appearance_only` false, 0x0069E02E) loads the save's party (`CCParty::LoadFromSave` 0x0062F320:
///   `load_party`, the plot manager and the inventory), then raises the hero's entry events (`RaiseEntryEvents`
///   0x0069DA70) and, where there is a module (0x0069E090), queues IMPORT_HERO to it from the hero through
///   `AddEventDeltaTime(0, 0, ..)` (0x0069E0F3: due now, waiting while the world is held); the looks alone do neither
///   (0x0069E073). The hero the party names must be the one made (0x0069E068), else false.
pub fn create_hero_from_chargen(
    world: &mut crate::world::World,
    saved: SavedHero,
    appearance_only: bool,
    load_hero: impl FnOnce(&mut crate::world::World, u32) -> bool,
    load_party: impl FnOnce(&mut crate::world::World),
) -> bool {
    if !saved.has_hero || !saved.has_party {
        return false;
    }
    let made = replace_party_and_hero(world, load_hero).is_some();
    let hero = world.hero();
    // The active party's count (0x0062F9D0 at 0x0069DFC1).
    let joined = |w: &crate::world::World| !crate::game::party::membership::members(w).is_empty();
    if !joined(world) {
        if made {
            // The script set over the template's (`eventScriptName = player_core, eventScriptSet = 1`, 0x0069DFCE).
            if let Some(h) = world.script_state_mut(hero) {
                h.script = "player_core".into();
                h.script_set = true;
            }
            crate::game::party::membership::set_follower_state(world, hero, crate::game::party::membership::ACTIVE);
        }
        if !joined(world) {
            return false;
        }
    }
    if !appearance_only {
        load_party(world);
    }
    // The hero the party names (`CCParty::GetHero` 0x0062F390 as an object, 0x0069E057) must be the one made
    // (0x0069E060, 0x0069E068).
    if !made || world.hero() != hero || world.get(hero).is_none() {
        return false;
    }
    if appearance_only {
        return true;
    }
    crate::game::party::player::raise_entry_events(world, hero);
    // No module: no IMPORT_HERO (0x0069E090).
    let module = world.module();
    if world.get(module).is_none() {
        return true;
    }
    let event = crate::scripting::event_types::import_hero::create_hero(hero);
    // `AIMaster::AddEventDeltaTime(0, 0, .., module, 10, event)` (0x0069E0F3): due now, behind the events due with it,
    // and waiting while the world is held.
    world.add_event_now_by(crate::game::party::player::PLAYER_ID, module, event);
    true
}
