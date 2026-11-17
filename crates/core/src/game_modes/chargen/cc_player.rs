//! `CCPlayer`'s part in character generation: `ResetForCharGen` and `CreateHeroFromChargen`.

/// `CCPlayer::ResetForCharGen` (0x0069E120), which the creation screen's `CharGenResetCreature` runs (0x00738410, the call at
/// 0x0073848E) as its first scene starts: the play time back to 0 (`ResetPlayTime` 0x0069D2B0, the call at 0x0069E124), the
/// hero deleted where there is one (its deleting destructor, slot 0, at 0x0069E14B; none skips it, 0x0069E141), the pool and
/// the party deleted (`DestroyParty` 0x0069DDA0) and a new party made (`CreateParty(-1)` 0x0069D200), then the hero made
/// afresh as a new game makes it (`LoadFromSavegame(NULL)` 0x0069DBB0 with no game loading: `CreateHero(-1, no record,
/// NULL)` 0x0069D910, [`crate::game::party::player::create_hero`]: `load_template` lays [`crate::game::party::player::DEFAULT_PLAYER`]
/// over the new creature and answers whether it could, the hero deleted where it could not; then
/// [`crate::game::party::player::load_from_savegame`]: `RaiseEntryEvents` 0x0069DA70 where the party's hero is there, none
/// where the template's load left none). Answers the new hero's id, which is no object once a failed load has deleted it.
pub fn reset_for_char_gen(
    world: &mut crate::world::World,
    load_template: impl FnOnce(&mut crate::world::World, u32) -> bool,
) -> u32 {
    world.reset_play_time();
    let old = world.hero();
    if world.get(old).is_some() {
        world.destroy(old);
    }
    crate::game::party::player::destroy_party(world);
    world.create_party();
    crate::game::party::player::create_hero(world, load_template);
    let hero = world.hero();
    // The rest of `LoadFromSavegame(NULL)` (0x0069E161): the party's hero must be there for its entry events; the answer
    // is dropped (the exe's call returns nothing, 0x0069E166).
    crate::game::party::player::load_from_savegame(world);
    hero
}

/// script.ldf's `EVENT_TYPE_IMPORT_HERO`, which a whole import queues to the module (`CreateHeroFromChargen` 0x0069DF10
/// stores it at 0x0069E0C4).
pub const IMPORT_HERO: i32 = 0x35;

/// What a save gives `CreateHeroFromChargen`: whether it has the hero's record (`GetPlayerCharCharStruct` 0x00643420) and the
/// party's (`GetPartyListStruct` 0x00642F60), the two it must have.
pub struct SavedHero {
    pub has_hero: bool,
    pub has_party: bool,
}

/// `CCPlayer::CreateHeroFromChargen` (0x0069DF10, the body of `SaveLoadProxy::ImportHeroFromSave`'s import): a saved hero
/// put in place of the creation screen's, whole or for its looks alone.
/// - The save must have the hero's record and the party's (0x0069DF57, 0x0069DF70), else nothing is done.
/// - The hero is deleted where there is one (0x0069DF90), the pool and the party deleted and a new party made
///   (`DestroyParty` 0x0069DDA0, `CreateParty(-1)` 0x0069D200), and the hero made from the record (`CreateHero(-1, record,
///   NULL)` 0x0069D910, [`crate::game::party::player::create_hero`]: `load_hero` lays the template, the record's
///   ([`crate::game::party::player::hero_template`]), and the saved creature over the new one and answers whether that worked;
///   `CreateHero` deletes a hero that failed, and 0x0069DFCA tests what it answered).
/// - A party left with no member (`CCParty` 0x0062F9D0 at 0x0069DFC1: the record's follower state did not make the hero
///   one) gets the hero as one: its script player_core (0x0069DFCE, creature +0x26C) and `SetFollowerState(hero, ACTIVE)`
///   (0x0069E015); one still empty fails (0x0069E023). The world's hero counts as ACTIVE until a state is set, which the
///   exe's new party does not: a hero with no state set is the exe's empty party.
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
    let old = world.hero();
    if world.get(old).is_some() {
        world.destroy(old);
    }
    crate::game::party::player::destroy_party(world);
    world.create_party();
    let made = crate::game::party::player::create_hero(world, load_hero).is_some();
    let hero = world.hero();
    let joined = |w: &crate::world::World| {
        let set = w.get(hero).is_some_and(|h| h.state.contains_key("follower_state"));
        crate::game::party::membership::members(w)
            .into_iter()
            .any(|m| w.get(m).is_some() && (m != hero || set))
    };
    if !joined(world) {
        if made {
            if let Some(h) = world.get_mut(hero) {
                h.script = "player_core".into();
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
    // The hero the party names (`CCParty::GetHero` 0x0062F390 as an object, 0x0069E057) must be the one made (0x0069E060,
    // 0x0069E068).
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
    let mut event = crate::scripting::events::EventData::new(IMPORT_HERO);
    event.creator = hero;
    event.target = module;
    // `AIMaster::AddEventDeltaTime(0, 0, .., module, 10, event)` (0x0069E0F3): due now, behind the events due with it, and
    // waiting while the world is held.
    world.add_event_delta_time(module, 0, 0, event, None);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_modes::chargen::tests_support::ENTER_EVENT;
    use crate::game_modes::chargen::tests_support::STATE_ACTIVE;
    use crate::game_modes::chargen::tests_support::saved;

    /// A whole import (`CreateHeroFromChargen` 0x0069DF10, 0x0069E02E not taken) puts the saved hero in creation's place
    /// with its party's save loaded, and tells the module: ENTER and IMPORT_HERO (0x0069E0F3) from the new hero.
    #[test]
    fn a_whole_import_replaces_the_hero_and_tells_the_module() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        let mut party_loaded = false;
        let made = create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| party_loaded = true);
        assert!(made);
        assert_ne!(w.hero(), old);
        assert!(w.get(old).is_none());
        assert!(party_loaded, "CCParty::LoadFromSave");
        assert!(w.has_queued(IMPORT_HERO) && w.has_queued(8));
    }

    /// The looks alone (0x0069E073 taken) replace the hero but load no party and tell the module nothing.
    #[test]
    fn the_looks_alone_load_no_party_and_raise_nothing() {
        let mut w = crate::world::World::default();
        let mut party_loaded = false;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |_, _| true,
            |_| party_loaded = true
        ));
        assert!(!party_loaded);
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(8));
    }

    /// `CCPlayer::CreateParty` (0x0069D200): the plot manager made afresh (`EnsurePlotManager` 0x0062EBC0 at 0x0069D26A) keeps
    /// none of the replaced party's flags, and flags restored after it stay.
    #[test]
    fn create_party_0x0069d200_makes_a_fresh_plot_manager() {
        let mut w = crate::world::World::default();
        w.plots.load(&[("old_plot".to_owned(), [3, 0, 0, 0])]);
        reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.plots.write_to_save().is_empty());
        w.plots.load(&[("new_plot".to_owned(), [1, 0, 0, 0])]);
        assert_eq!(w.plots.write_to_save(), [("new_plot".to_owned(), [1, 0, 0, 0])]);
    }

    /// `CCPlayer::CreateParty` (0x0069D200): MapZoom 1.0 (FLD1 at 0x0069D26F) and LegendVisible false (push 0 at 0x0069D289).
    #[test]
    fn create_party_0x0069d200_resets_the_map_zoom_and_legend() {
        let mut w = crate::world::World::default();
        w.map_zoom = 0.25;
        w.legend_visible = true;
        reset_for_char_gen(&mut w, |_, _| true);
        assert_eq!(w.map_zoom, 1.0);
        assert!(!w.legend_visible);
    }

    /// `CCParty::GetHero` (0x0062F390) after `CreateHeroFromChargen` (0x0069DF10) put a new hero in: the new one, not the old.
    #[test]
    fn get_hero_0x0062f390_answers_the_hero_last_put_in() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        let mut made = crate::scripting::value::OBJECT_INVALID;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |_, hero| {
                made = hero;
                true
            },
            |_| {}
        ));
        assert_ne!(made, old);
        assert_eq!(w.hero(), made);
    }

    const STATE_AVAILABLE: i32 = 2;

    /// `CreateHeroFromChargen` (0x0069DF10): a save without the hero's record (0x0069DF57) answers false and changes
    /// nothing: the old hero and party stay, no hero is made.
    #[test]
    fn create_hero_from_chargen_0x0069df57_without_the_hero_record_changes_nothing() {
        let mut w = crate::world::World::default();
        let (old, party) = (w.hero(), w.party());
        let mut asked = false;
        let no_hero = SavedHero {
            has_hero: false,
            has_party: true,
        };
        assert!(!create_hero_from_chargen(
            &mut w,
            no_hero,
            false,
            |_, _| {
                asked = true;
                true
            },
            |_| {}
        ));
        assert!(!asked, "no hero made");
        assert_eq!((w.hero(), w.party()), (old, party));
        assert!(w.get(old).is_some() && w.get(party).is_some());
        assert!(!w.has_queued(IMPORT_HERO));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a save without the party's record (0x0069DF70) answers false and changes nothing.
    #[test]
    fn create_hero_from_chargen_0x0069df70_without_the_party_record_changes_nothing() {
        let mut w = crate::world::World::default();
        let (old, party) = (w.hero(), w.party());
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        assert!(!create_hero_from_chargen(&mut w, no_party, false, |_, _| true, |_| {}));
        assert_eq!((w.hero(), w.party()), (old, party));
        assert!(w.get(old).is_some() && w.get(party).is_some());
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a hero whose making failed answers false (0x0069E060), with no party load and
    /// no events.
    #[test]
    fn create_hero_from_chargen_0x0069e060_a_failed_hero_fails_the_import() {
        let mut w = crate::world::World::default();
        let mut party_loaded = false;
        assert!(!create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| false,
            |_| party_loaded = true
        ));
        assert!(!party_loaded, "an empty party fails at 0x0069E023, before the load");
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER_EVENT));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a hero the record leaves out of the party (0x0069DFC8 not taken) gets
    /// player_core (0x0069DFEB) and ACTIVE (0x0069E015), joining the party.
    #[test]
    fn create_hero_from_chargen_0x0069e015_a_hero_left_out_joins_as_player_core() {
        let mut w = crate::world::World::default();
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |w, h| {
                crate::game::party::membership::restore_follower_state(w, h, STATE_AVAILABLE);
                w.get_mut(h).unwrap().script = "other".into();
                true
            },
            |_| {}
        ));
        let hero = w.hero();
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert_eq!(w.get(hero).unwrap().script, "player_core");
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a hero the record makes a member (0x0069DFC8 taken) keeps its own script.
    #[test]
    fn create_hero_from_chargen_0x0069dfc8_a_member_keeps_its_script() {
        let mut w = crate::world::World::default();
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |w, h| {
                crate::game::party::membership::restore_follower_state(w, h, STATE_ACTIVE);
                w.get_mut(h).unwrap().script = "other".into();
                true
            },
            |_| {}
        ));
        let hero = w.hero();
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert_eq!(w.get(hero).unwrap().script, "other");
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a whole import loads the save's party (`LoadFromSave` 0x0069E03B); the looks
    /// alone do not (0x0069E02E).
    #[test]
    fn create_hero_from_chargen_0x0069e02e_only_a_whole_import_loads_the_party() {
        for (appearance_only, loads) in [(false, true), (true, false)] {
            let mut w = crate::world::World::default();
            let mut party_loaded = false;
            assert!(create_hero_from_chargen(
                &mut w,
                saved(),
                appearance_only,
                |_, _| true,
                |_| party_loaded = true
            ));
            assert_eq!(party_loaded, loads);
        }
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a whole import raises ENTER to the module from the new hero
    /// (`RaiseEntryEvents` 0x0069E07C) and queues IMPORT_HERO to the module from the hero (0x0069E0C4, 0x0069E0D6).
    #[test]
    fn create_hero_from_chargen_0x0069e0f3_queues_enter_and_import_hero_to_the_module() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        assert!(create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| {}));
        let (hero, module) = (w.hero(), w.module());
        let waiting: Vec<_> = w
            .pending_events()
            .into_iter()
            .map(|(to, q)| (to, q.event.kind, q.event.creator, q.event.target))
            .collect();
        assert_eq!(
            waiting,
            [(module, ENTER_EVENT, hero, module), (module, IMPORT_HERO, hero, module)]
        );
    }

    /// `CreateHeroFromChargen` (0x0069DF10): with no module (0x0069E090 taken) no IMPORT_HERO is queued, and the import
    /// still answers true.
    #[test]
    fn create_hero_from_chargen_0x0069e090_without_a_module_queues_no_import_hero() {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.destroy(module);
        w.truncate_queue(0);
        assert!(create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| {}));
        assert!(!w.has_queued(IMPORT_HERO));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): the looks alone (0x0069E073) raise nothing and answer true.
    #[test]
    fn create_hero_from_chargen_0x0069e073_the_looks_alone_raise_nothing() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        assert!(create_hero_from_chargen(&mut w, saved(), true, |_, _| true, |_| {}));
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER_EVENT));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): the party's hero as an object (0x0069E057) must be the hero made (0x0069E066);
    /// one gone by then fails the import, with no events.
    #[test]
    fn create_hero_from_chargen_0x0069e066_the_partys_hero_must_be_the_one_made() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        assert!(!create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| true,
            |w| {
                let h = w.hero();
                w.destroy(h);
            }
        ));
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER_EVENT));
    }

    /// `ResetForCharGen` (0x0069E120): `ResetPlayTime` (0x0069E124) puts the play time back to 0, whatever was played.
    #[test]
    fn reset_for_char_gen_0x0069e124_resets_the_play_time() {
        let mut w = crate::world::World::default();
        w.tick(30.0);
        assert!(w.play_time() as i32 > 0);
        reset_for_char_gen(&mut w, |_, _| true);
        assert_eq!(w.play_time() as i32, 0);
    }

    /// `ResetForCharGen` (0x0069E120): the party's hero is deleted (0x0069E14B) and a new one made in its place.
    #[test]
    fn reset_for_char_gen_0x0069e14b_deletes_the_old_hero() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.get(old).is_none());
        assert_ne!(hero, old);
    }

    /// `ResetForCharGen` (0x0069E120): with no hero creature (0x0069E141 taken) the party and the hero are still made afresh.
    #[test]
    fn reset_for_char_gen_0x0069e141_without_a_hero_still_makes_party_and_hero() {
        let mut w = crate::world::World::default();
        let (old, party) = (w.hero(), w.party());
        w.destroy(old);
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.get(hero).is_some() && w.is_hero(hero));
        assert_eq!(w.hero(), hero);
        assert_ne!(w.party(), party);
    }

    /// `ResetForCharGen` (0x0069E120): `CreateParty(-1)` (0x0069E158) makes a new party: empty purse, no plots, map zoom 1,
    /// no legend.
    #[test]
    fn reset_for_char_gen_0x0069e158_makes_a_new_party() {
        let mut w = crate::world::World::default();
        let party = w.party();
        w.get_mut(party).unwrap().state.insert("money", 250);
        w.plots.load(&[("plot".to_owned(), [1, 0, 0, 0])]);
        w.map_zoom = 0.5;
        w.legend_visible = true;
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        let new = w.party();
        assert_ne!(new, party);
        assert!(
            w.get(new)
                .is_some_and(|p| p.kind == crate::world::state::object::ObjectType::Party)
        );
        assert_eq!(w.money(hero), 0);
        assert!(w.plots.write_to_save().is_empty());
        assert_eq!((w.map_zoom, w.legend_visible), (1.0, false));
    }

    /// `ResetForCharGen` (0x0069E120): `LoadFromSavegame(NULL)` (0x0069E161) makes a fresh hero with its template laid
    /// over it: the party's hero, its only member, CharType 1.
    #[test]
    fn reset_for_char_gen_0x0069e161_makes_a_fresh_hero_with_its_template() {
        let mut w = crate::world::World::default();
        let mut laid_on = None;
        let hero = reset_for_char_gen(&mut w, |_, h| {
            laid_on = Some(h);
            true
        });
        assert_eq!(laid_on, Some(hero));
        assert_eq!(w.hero(), hero);
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert!(w.is_hero(hero));
    }

    /// `ResetForCharGen` (0x0069E120): where the template's load fails, `CreateHero` deletes the hero (0x0069DA38), so
    /// `LoadFromSavegame` fails (0x0069DD41) and no ENTER is raised.
    #[test]
    fn reset_for_char_gen_0x0069dd41_no_hero_left_raises_nothing() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        let hero = reset_for_char_gen(&mut w, |_, _| false);
        assert!(w.get(hero).is_none());
        assert!(!w.has_queued(ENTER_EVENT));
    }

    /// `CCParty::LoadFromSave` (0x0062F320) with no party block (0x0062F32E taken) loads neither the plot manager nor the
    /// inventory: the import refuses such a save before the party's load is reached.
    #[test]
    fn load_from_save_0x0062f320_without_the_party_block_loads_nothing() {
        let mut w = crate::world::World::default();
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        let mut party_loaded = false;
        assert!(!create_hero_from_chargen(
            &mut w,
            no_party,
            false,
            |_, _| true,
            |_| party_loaded = true
        ));
        assert!(!party_loaded);
    }

    /// `CCParty::LoadFromSave` (0x0062F320): the plot manager the new party makes afresh (`EnsurePlotManager` 0x0062EBC0) takes
    /// the save's stored flags (`PlotManager::Load` 0x0075E300); none of the replaced party's plots stay.
    #[test]
    fn load_from_save_0x0062f320_loads_the_plot_manager_into_the_new_party() {
        let mut w = crate::world::World::default();
        w.plots.load(&[("old_plot".to_owned(), [1, 0, 0, 0])]);
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| true,
            |w| w.plots.load(&[("saved_plot".to_owned(), [5, 0, 0, 0])])
        ));
        assert_eq!(w.plots.write_to_save(), [("saved_plot".to_owned(), [5, 0, 0, 0])]);
    }

    /// `CCParty::LoadFromSave` (0x0062F320): the inventory (slot 0x70, 0x0062F378) loads into the new party whether or not the
    /// plot manager's struct was there, and the replaced party's recipes are gone.
    #[test]
    fn load_from_save_0x0062f320_loads_the_inventory_without_a_plot_manager() {
        let mut w = crate::world::World::default();
        let old_party = w.party();
        w.recipes.push(7);
        let mut loaded_into = crate::scripting::value::OBJECT_INVALID;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| true,
            |w| {
                loaded_into = w.party();
                w.recipes.push(3);
            }
        ));
        assert_ne!(loaded_into, old_party);
        assert_eq!(loaded_into, w.party());
        assert_eq!(w.recipes, [3]);
        assert!(w.plots.write_to_save().is_empty());
    }

    /// A save without the hero's record or the party's (0x0069DF57, 0x0069DF70) changes nothing; a hero whose record
    /// cannot be laid over fails the import (0x0069E060).
    #[test]
    fn an_import_without_its_records_or_its_hero_fails() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        assert!(!create_hero_from_chargen(&mut w, no_party, false, |_, _| true, |_| {}));
        assert_eq!(w.hero(), old, "nothing deleted");
        assert!(!create_hero_from_chargen(&mut w, saved(), false, |_, _| false, |_| {}));
        assert!(!w.has_queued(IMPORT_HERO));
    }
}
