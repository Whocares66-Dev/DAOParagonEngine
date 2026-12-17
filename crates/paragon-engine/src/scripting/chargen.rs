//! A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md): each of the screen's choices an
//! event run at once on the module, the hero object 0; and `PARAGON_NEW_GAME`'s new game, the hero made so and its
//! intro played.

use super::{ScriptCache, event_now, rules};
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::{CharGenEnd, CharGenEndStep};
use paragon_core::game_modes::chargen::{CHOICES, Chargen};
use paragon_core::world::World;

/// The character `c` ([`Chargen`]: what the choices are and the events they make) made on the script world: each
/// choice's event run, then the creation finished.
pub fn make_character(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    c: &Chargen,
) -> Result<Vec<String>, String> {
    let mut log = Vec::new();
    for kind in CHOICES {
        let (ints, strings) = c.choice(kind);
        log.extend(chargen_event(world, install, cache, talks, kind, ints, strings)?);
    }
    log.extend(finish_character(world, install, cache, talks, c)?);
    Ok(log)
}

/// One of the creation screen's events run at once on the module: the engine raises each as the screen's message
/// arrives, and sys_chargen applies it to the hero, from which the paperdoll is made again (DAOLib dev/CHARGEN.md).
pub fn chargen_event(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    kind: i32,
    ints: Vec<i32>,
    strings: Vec<String>,
) -> Result<Vec<String>, String> {
    let hero = world.hero();
    chargen_event_on(world, install, cache, talks, hero, kind, ints, strings)
}

/// The same for the creature the screen works on: the hero in creation, the creature levelling up in the level-up
/// screen (the engine's events carry the message's creature as object 0).
pub fn chargen_event_on(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    creature: u32,
    kind: i32,
    ints: Vec<i32>,
    strings: Vec<String>,
) -> Result<Vec<String>, String> {
    let module = world.module();
    let mut e = paragon_core::scripting::event_types::module_event::module_event(module, kind, vec![creature], ints);
    e.data.set_strings(strings);
    event_now(world, install, cache, talks, module, e).map_err(|e| format!("event {kind}: {e}"))
}

/// The rest of a character's making, after its choices of gender, race, class and background (which the screen has run
/// as they were made, or `make_character` does first): the voice, the attributes, the abilities, the name and the end.
pub fn finish_character(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    c: &Chargen,
) -> Result<Vec<String>, String> {
    let module = world.module();
    let hero = world.hero();
    let steps = c.finishing().into_iter().map(|(kind, ints, strings)| {
        let mut e = paragon_core::scripting::event_types::module_event::module_event(module, kind, vec![hero], ints);
        e.data.set_strings(strings);
        e
    });
    let mut log = Vec::new();
    for step in steps {
        let kind = step.kind;
        log.extend(event_now(world, install, cache, talks, module, step).map_err(|e| format!("event {kind}: {e}"))?);
    }
    // The end the movie's CharGenEnd makes: the hero, creation's mode (0), the exit point; no screen, so no paperdoll.
    let end = CharGenEnd {
        creature: hero,
        mode: 0,
        exit: c.exit_point(),
    };
    log.extend(end_character(world, install, cache, talks, &end, false, |_| {})?);
    Ok(log)
}

/// Creation's end (`CharGenEnd` in mode 0, 0x007FCA90, [`char_gen_end`]), and with its CHARGEN_END the hero joined to
/// the party. `host` as [`char_gen_end`]'s.
pub fn end_character(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    message: &CharGenEnd,
    paperdoll: bool,
    host: impl FnMut(&CharGenEndStep),
) -> Result<Vec<String>, String> {
    let after_event = |world: &mut World| {
        // The hero's join to the empty active party, its leader and selection. The exe makes it as the hero is made
        // (`RestoreState` 0x006A8AC0's SetFollowerState(hero, 1) after `CreateHero` 0x0069D910's template load), not at
        // creation's end: `CreateHeroFromChargen` 0x0069DF10, whose 0x0069E015 this was taken from, is an import's
        // alone (its one caller `ImportHeroFromSave`, 0x006D19E4). Where creation's figure was dressed (stage.rs) the
        // join is made already.
        paragon_core::game::party::membership::join_new_game(world);
        // The party's hero set (`CCParty::SetHero` 0x00630240): its first name, and the dog's by the hero's background.
        let data = super::install_data::InstallData::new(install, talks);
        let hero = world.hero();
        paragon_core::game::party::names::set_hero(world, &data, hero);
    };
    let log = char_gen_end(world, install, cache, talks, message, paperdoll, after_event, host)?;
    let hero = world.hero();
    let total = |id| world.property(hero, id, paragon_core::world::properties::PropertyValue::Total);
    let name = world.get(hero).and_then(|o| o.name.text.as_deref());
    let race = world.creature(hero).map(|c| c.identity.race);
    let destination = world.area_transition_asked().map(|a| a.area.as_str());
    bevy::log::info!(
        name,
        race,
        class = total(27),
        background = total(37),
        destination,
        exit = message.exit,
        "chargen finished"
    );
    Ok(log)
}

/// Part of `GUICharGenBase::HandleMessage_CharGenEndMessage` (0x007FCA90): the script world's steps of
/// [`paragon_core::game_modes::chargen::gui_char_gen_base::handle_message_char_gen_end_message`], each run at its turn,
/// `after_event` right after the CHARGEN_END event. `paperdoll` is whether the creation screen is up with its
/// paperdoll. The event and the drain are run here; every other step is given to `host` at its turn, which has the
/// screen's: the loading mode's screens (the front end left for the game), the `CharGenCreature` token (the tree's) and
/// the paperdoll's pictures of the hero (`UpdateCharacterPortrait` 0x007B2AF0, which the creation screen's host has the
/// portraits' studio write, ui/portrait.rs) and the hero's stats file after them (`WriteHeroStatsXml` 0x007B8ED0,
/// ui/portrait.rs's `write_hero_stats_xml`). The story so far is recorded here, on the world
/// (`RecordStorySoFarLevelUp` 0x00646740, [`paragon_core::world::World::record_story_so_far_level_up`]). Not ported, so
/// nothing a host does: the online telemetry (the online service's). An event whose script fails is the error
/// answered, after the steps that follow it (the exe has no such stop; `after_event` alone is skipped).
pub fn char_gen_end(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    message: &CharGenEnd,
    paperdoll: bool,
    after_event: impl FnOnce(&mut World),
    mut host: impl FnMut(&CharGenEndStep),
) -> Result<Vec<String>, String> {
    // The exe tests its save-game object (app +0x14C, 0x007FCC29) only before the story's record, the portrait and the
    // stats (0x007FCC99 to 0x007FCD0D), and its drain at 0x007FCD12 is reached either way. The client is made with the
    // object, so it is passed as present.
    let save_game = true;
    let mut after_event = Some(after_event);
    let mut log = Vec::new();
    let mut failed = None;
    let data = super::install_data::InstallData::new(install, talks);
    let run = |world: &mut World, step| match step {
        CharGenEndStep::DeliverNow(event) => {
            let (kind, module) = (event.kind, event.creator);
            match event_now(world, install, cache, talks, module, *event) {
                Ok(ran) => {
                    log.extend(ran);
                    if let Some(after) = after_event.take() {
                        after(world);
                    }
                }
                Err(e) => failed = Some(format!("event {kind}: {e}")),
            }
        }
        CharGenEndStep::RecordStorySoFarLevelUp => world.record_story_so_far_level_up(&data),
        CharGenEndStep::AiMasterUpdate => {
            let mut scripts = super::InstallScripts {
                install,
                cache: &cache.0,
            };
            log.extend(paragon_core::scripting::events::dispatch(world, &mut scripts, &data).log);
        }
        other => host(&other),
    };
    paragon_core::game_modes::chargen::gui_char_gen_base::handle_message_char_gen_end_message(
        world, message, save_game, paperdoll, run,
    );
    if let Some(e) = failed {
        return Err(e);
    }
    Ok(log)
}

/// Test the one-shot creation request after the first second of the frame clock.
pub(super) fn new_game_due(
    time: Option<Res<Time>>,
    mut checked: Local<bool>,
    settings: Option<Res<crate::settings::Settings>>,
) -> bool {
    if *checked || time.is_none_or(|time| time.elapsed_secs() < 1.0) {
        return false;
    }
    *checked = true;
    settings.is_some_and(|s| s.startup.new_game.is_some())
}

/// The creation screen's voice list's first set for the race and gender, which the list gives the paper creature as it
/// is made with none chosen (chargen.gfx, AppearanceSoundSetScene.as's `SoundSetList_mc` init: the rows of
/// `playersoundsets`, m2da 212, from index 1 whose `Gender` and `Race` are the page's, the first usable `SoundSet`): the
/// remote control's creation's set where it names none, and `PARAGON_NEW_GAME`'s. Empty where the table has none.
pub(crate) fn first_sound_set(install: &paragon_assets::Index, race: i32, gender: i32) -> String {
    sound_sets(install, race, gender).into_iter().next().unwrap_or_default()
}

/// Voices in the same order as the creation movie.
pub(crate) fn sound_sets(install: &paragon_assets::Index, race: i32, gender: i32) -> Vec<String> {
    use paragon_data::tables::Tables;
    const PLAYER_SOUNDSETS: i32 = 212;
    let Ok(rows) = install.worksheet_rows(PLAYER_SOUNDSETS) else {
        return Vec::new();
    };
    let number = |row, column| {
        install
            .worksheet_cell(PLAYER_SOUNDSETS, row, column)
            .ok()?
            .number()
            .map(|n| n as i32)
    };
    rows.into_iter()
        .skip(1)
        .filter(|&row| number(row, "Gender") == Some(gender) && number(row, "Race") == Some(race))
        .filter_map(|row| install.worksheet_cell(PLAYER_SOUNDSETS, row, "SoundSet").ok())
        .filter_map(sound_set_name)
        .collect()
}

// A null GDA string reads as empty. The creation message takes one resource name.
fn sound_set_name(cell: paragon_assets::Cell) -> Option<String> {
    cell.into_text()
        .filter(|name| !name.is_empty() && !name.contains(char::is_whitespace))
}

/// Make the hero from PARAGON_NEW_GAME and run the origin's scripts.
pub(super) fn new_game(world: &mut bevy::ecs::world::World) {
    let settings = crate::settings::Settings::in_world(world);
    let Some(spec) = crate::settings::unicode(settings.startup.new_game.as_deref()) else {
        return;
    };
    let mut parts = spec.split(',').map(str::trim);
    let mut int = |default: i32| parts.next().and_then(|v| v.parse().ok()).unwrap_or(default);
    let race = int(3);
    let gender = int(1);
    let class = int(2);
    let background = int(4);
    let name = parts.next().map_or_else(String::new, str::to_owned);
    let explicit_sound_set = parts.next().map_or_else(String::new, str::to_owned);
    match rules::with_scripts(world, |rules, install, cache, talks| {
        let sound_set = if explicit_sound_set.is_empty() {
            first_sound_set(install, race, gender)
        } else {
            explicit_sound_set
        };
        let c = Chargen {
            race,
            gender,
            class,
            background,
            sound_set,
            attributes: Vec::new(),
            abilities: Vec::new(),
            name,
            exit: None,
        };
        make_character(rules, install, cache, talks, &c)
    }) {
        Some(Ok(_)) => info!(
            "new game: race {}, class {}, background {} made",
            race, class, background
        ),
        Some(Err(e)) => warn!("new game: {e}"),
        None => {}
    }
    // Creation is over, and the intro cutscene sp_module_start loaded plays before it (the game's own ends as the
    // screen opens, gui_stage::end_intro): ended here, or it plays on through the origin's first conversation (#141).
    if let Some(mut playing) = world
        .get_resource_mut::<crate::conversation::cutscene::Cutscenes>()
        .and_then(|cutscenes| cutscenes.filter_map_unchanged(|cuts| cuts.playing.as_mut()))
        && !playing.is_line_cut()
        && !playing.player.is_over()
    {
        playing.player.skip();
        info!("new game: the intro cutscene {} ended", playing.name);
    }
}

pub(super) fn auto_level_requested(interface: Option<Res<paragon_core::gui::Interface>>) -> bool {
    interface.is_some_and(|interface| interface.auto_level_count.is_some())
}

/// The party's auto level-up on entering explore (`GameModeExplore::AutoLevelUpParty` 0x0070D760), where the enter
/// found a member to send it to: the active party is walked in its order, each member tested when its turn comes
/// (core's `auto_level_up_next`) and sent `AutoLevelUpMessage`, whose handler (core's
/// `handle_message_auto_level_up_message`, 0x007FCF60) delivers CHARGEN_AUTOLEVEL on the module for the creature at
/// once, before the next member is tested. Exclusive: each member's event runs on the whole world before the next is
/// tested.
pub fn auto_level_party(world: &mut bevy::ecs::world::World) {
    let Some(count) = world
        .get_resource_mut::<paragon_core::gui::Interface>()
        .and_then(|mut interface| interface.auto_level_count.take())
    else {
        return;
    };
    rules::with_scripts(world, |world, install, cache, talks| {
        let mut at = 0;
        while let Some((next, creature)) = paragon_core::gui::explore_targeting::auto_level_up_next(world, at, count) {
            at = next;
            let module = world.module();
            let event = paragon_core::game_modes::chargen::gui_char_gen_base::handle_message_auto_level_up_message(
                module, creature,
            );
            match event_now(world, install, cache, talks, module, event) {
                Ok(_) => info!("auto level-up on entering explore: {creature}"),
                Err(e) => warn!("auto level-up of {creature}: {e}"),
            }
        }
    });
}

#[cfg(test)]
pub(crate) mod chargen_tests {
    use super::*;
    use crate::scripting::install_data::InstallData;
    use crate::scripting::{InstallScripts, world_of_campaign};

    use crate::test_support::game;

    /// The hero a creation makes, its world kept.
    pub(crate) fn made(c: &Chargen) -> Option<(World, std::sync::Arc<paragon_assets::Index>)> {
        let game = game()?;
        let install = crate::test_support::install()?;
        let mut world = world_of_campaign(&game, &install);
        let cache = ScriptCache::default();
        // The script world's machine, as the frame installs it before any system calls into core (ensure_script_host):
        // the party's pack gives an item's ability through it, its type abi_base's.
        world.set_script_host(std::sync::Arc::new(crate::scripting::InstallHost {
            install: install.clone(),
            talks: None,
            cache: cache.clone(),
        }));
        make_character(&mut world, &install, &cache, None, c).expect("made");
        deliver_queued(&mut world, &install, &cache);
        Some((world, install))
    }

    /// What the end of creation queued for the module (MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
    /// origin's area), delivered as the frame's dispatcher does.
    pub(crate) fn deliver_queued(world: &mut World, install: &paragon_assets::Index, cache: &ScriptCache) {
        let mut scripts = InstallScripts {
            install,
            cache: &cache.0,
        };
        let data = InstallData::new(install, None);
        paragon_core::scripting::events::dispatch(world, &mut scripts, &data);
    }

    fn base(world: &World, property: i32) -> f32 {
        world.property(
            world.hero(),
            property,
            paragon_core::world::properties::PropertyValue::Base,
        )
    }

    /// What a made hero is, to compare.
    #[derive(Debug, PartialEq)]
    pub(crate) struct Hero {
        attributes: [f32; 6],
        health: f32,
        mana: f32,
        points: [f32; 4],
        level: f32,
        experience: f32,
        background: f32,
        class: f32,
        abilities: Vec<i32>,
        equipped: Vec<(i32, String)>,
        other_set: Vec<((i32, i32), String)>,
        backpack: Vec<(String, i32)>,
        flags: Vec<i32>,
        tactics: (i32, u8, u8, bool),
        start: Option<(String, String)>,
        name: String,
        tag: String,
        party: Vec<u32>,
        appearance: i32,
        sound_set: String,
        default_sound_set: String,
    }

    pub(crate) fn hero_of(world: &World) -> Hero {
        let w = world;
        let hero = w.hero();
        let o = w.get(hero).unwrap();
        // Made ammunition (+0x5D0) is not the template's: listed with no resref, so the comparisons leave it out (it
        // carries its DefaultResource template's own, MakeAmmunition 0x006A0750).
        let resref = |i: u32| {
            w.get(i)
                .filter(|_| !w.item(i).is_some_and(|d| d.made))
                .map_or_default(|o| o.resref.clone())
        };
        let mut abilities: Vec<i32> = w.abilities(hero).unwrap().iter().copied().collect();
        abilities.sort_unstable();
        let held = w.holdings(hero).unwrap();
        let mut equipped: Vec<(i32, String)> = held.equipped.iter().map(|(s, i)| (*s, resref(*i))).collect();
        equipped.sort();
        let other_set = held.weapon_sets.iter().map(|(k, i)| (*k, resref(*i))).collect();
        let backpack = w
            .backpack(hero)
            .iter()
            .filter(|i| !resref(**i).starts_with("gen_im_cft"))
            .map(|i| (resref(*i), w.item(*i).map_or(0, |i| i.stack)))
            .collect();
        // PLT_GEN00PT_BACKGROUNDS, by its GUID.
        let flags = (0..300)
            .filter(|f| w.plots().manager.stored_flag("C9736A91F42440758E570D9ECD796597", *f))
            .collect();
        Hero {
            attributes: [1, 2, 3, 4, 5, 6].map(|p| base(world, p)),
            health: base(world, 7),
            mana: base(world, 8),
            points: [34, 35, 36, 38].map(|p| base(world, p)),
            level: base(world, 12),
            experience: base(world, 13),
            background: base(world, 37),
            class: base(world, 27),
            abilities,
            equipped,
            other_set,
            backpack,
            flags,
            tactics: w
                .creature(hero)
                .unwrap()
                .tactics
                .as_ref()
                .map_or((0, 0, 0, false), |t| {
                    (
                        t.rows().len() as i32,
                        t.preset().number() as u8,
                        t.preset_index() as u8,
                        t.edited(),
                    )
                }),
            start: w.area_transition_asked().map(|a| (a.area.clone(), a.waypoint.clone())),
            name: o.name.text.clone().unwrap_or_default(),
            tag: o.tag.clone(),
            party: paragon_core::game::party::membership::members(w),
            appearance: w.model_state(hero).unwrap().appearance,
            sound_set: w.creature(hero).unwrap().voice.sound_set.clone(),
            default_sound_set: w.creature(hero).unwrap().voice.default_sound_set.clone(),
        }
    }

    /// The hero's level-up confirmed with every point spent is recorded in the story so far: CHARGEN_END's sys_chargen
    /// clears the level-up flag, which the handler reads after the delivery (CharGenEnd 0x007FCA90: 0x007FCC16,
    /// 0x007FCC6D, 0x007FCCA5).
    #[test]
    fn a_level_up_confirmed_with_its_points_spent_records_the_story_so_far() {
        let c = chargen(3, 1, 2, 4, &[(4, 3), (3, 2)], &[100011, 10001, 10104]);
        let Some((mut world, install)) = made(&c) else { return };
        let hero = world.hero();
        world.interface_mut().story_so_far.level_ups.clear();
        world.interface_mut().can_level_up.insert(hero);
        let end = CharGenEnd {
            creature: hero,
            mode: 1,
            exit: 1,
        };
        char_gen_end(
            &mut world,
            &install,
            &ScriptCache::default(),
            None,
            &end,
            false,
            |_| {},
            |_| {},
        )
        .unwrap();
        assert!(!world.interface().can_level_up.contains(&hero));
        assert_eq!(world.interface().story_so_far.level_ups.len(), 1);
    }

    /// What the game makes of each origin's hero (Eluvian's `chargen`, the choices below, read once the area has
    /// begun): the attributes, health and mana the class and race give and the player's points added, no point left,
    /// the abilities with the background's and the race's, the items the origin's row gives (the poultices one stack),
    /// the one plot flag of the background, the creature's tactics and where the origin begins. The abilities are all
    /// four of the hero's lists, the item abilities included, as Eluvian's `abilities` lists them: a carried item's
    /// ability is in the type-4 list (`Backpack::AddItem` 0x00761940 -> `CCParty::OnItemAdded` 0x006313A0 ->
    /// `AddItemAbilityToMembers` 0x0062FA70 -> `AddAbility` 0x0071EAC0), seen in vanilla on a loaded game's hero
    /// (2026-11-10), whose `items` list holds the poultices' 200010 beside its other carried consumables. So each
    /// origin's expected abilities are its talents, spells and skills below and the ability of each item its backpack
    /// holds (the template's AbilityID; 200000 and -1 are none).
    #[test]
    fn each_origin_makes_the_games_hero() {
        struct Origin {
            name: &'static str,
            c: Chargen,
            attributes: [f32; 6],
            health: f32,
            mana: f32,
            abilities: Vec<i32>,
            equipped: Vec<(i32, String)>,
            sets: Vec<((i32, i32), &'static str)>,
            backpack: Vec<(String, i32)>,
            flag: i32,
            tactics: i32,
            area: &'static str,
            appearance: i32,
        }

        let poultices = || vec![("gen_im_qck_health_101".to_owned(), 3)];
        let worn = |list: &[(i32, &str)]| list.iter().map(|(s, r)| (*s, (*r).to_owned())).collect::<Vec<_>>();
        let origins = [
            Origin {
                name: "human mage",
                c: chargen(3, 1, 2, 4, &[(4, 3), (3, 2)], &[100011, 10001, 10104]),
                attributes: [11.0, 11.0, 16.0, 19.0, 12.0, 10.0],
                health: 85.0,
                mana: 115.0,
                abilities: vec![4001, 4002, 4023, 10001, 10104, 100011, 100061, 100110, 200254],
                equipped: worn(&[(4, "gen_im_cth_mag_app"), (6, "gen_im_arm_bot_lgt_ltr")]),
                sets: vec![],
                backpack: vec![],
                flag: 0,
                tactics: 3,
                area: "bhm500ar_tower_harrowing",
                appearance: 15,
            },
            Origin {
                name: "human noble warrior",
                c: chargen(3, 1, 1, 5, &[(1, 3), (6, 2)], &[100011, 14, 3028]),
                attributes: [18.0, 14.0, 10.0, 11.0, 11.0, 15.0],
                health: 100.0,
                mana: 100.0,
                abilities: vec![14, 617, 3028, 4001, 4002, 4022, 100011, 100100, 100101],
                equipped: worn(&[
                    (0, "gen_im_wep_mel_lsw_lsw"),
                    (1, "gen_im_arm_shd_sml_wdn"),
                    (4, "gen_im_arm_cht_lgt_rlr"),
                    (6, "gen_im_arm_bot_lgt_rlr"),
                    (7, "gen_im_arm_glv_lgt_rlr"),
                ]),
                sets: vec![((1, 0), "gen_im_wep_rng_sbw_sbw")],
                backpack: poultices(),
                flag: 7,
                tactics: 2,
                area: "bhn100ar_castle_cousland",
                appearance: 15,
            },
            Origin {
                name: "dalish elf rogue",
                c: chargen(2, 2, 3, 1, &[(2, 3), (5, 2)], &[100011, 3026, 100075]),
                attributes: [10.0, 17.0, 14.0, 12.0, 16.0, 10.0],
                health: 90.0,
                mana: 90.0,
                abilities: vec![603, 3026, 4001, 4002, 4020, 100011, 100051, 100071, 100075],
                equipped: worn(&[
                    (0, "gen_im_wep_rng_sbw_sbw"),
                    (4, "gen_im_arm_cht_lgt_dal"),
                    (6, "gen_im_arm_bot_lgt_dal"),
                    (7, "gen_im_arm_glv_lgt_dal"),
                ]),
                sets: vec![((1, 0), "gen_im_wep_mel_dag_dar"), ((1, 1), "gen_im_wep_mel_dag_dar")],
                backpack: poultices(),
                flag: 4,
                tactics: 2,
                area: "bed100ar_forest_clearing",
                appearance: 2,
            },
            Origin {
                name: "dwarf noble rogue",
                c: chargen(1, 1, 3, 5, &[(2, 3), (5, 2)], &[100011, 3026, 100075]),
                attributes: [11.0, 18.0, 12.0, 10.0, 16.0, 12.0],
                health: 90.0,
                mana: 90.0,
                abilities: vec![603, 3026, 3080, 4001, 4002, 4020, 100011, 100071, 100075, 100100],
                equipped: worn(&[
                    (4, "gen_im_arm_cht_med_dwi"),
                    (6, "gen_im_arm_bot_med_dwi"),
                    (7, "gen_im_arm_glv_med_dwi"),
                ]),
                sets: vec![],
                backpack: poultices(),
                flag: 2,
                tactics: 2,
                area: "bdn120ar_royal_palace",
                appearance: 3,
            },
            Origin {
                name: "dwarf commoner warrior",
                c: chargen(1, 1, 1, 2, &[(1, 3), (6, 2)], &[100011, 14, 3028]),
                attributes: [18.0, 14.0, 10.0, 10.0, 10.0, 17.0],
                health: 100.0,
                mana: 100.0,
                abilities: vec![14, 3028, 3044, 3080, 4001, 4002, 4022, 100011, 100021, 100100],
                equipped: worn(&[
                    (0, "gen_im_wep_mel_dag_dag"),
                    (1, "gen_im_wep_mel_dag_dag"),
                    (4, "gen_im_arm_cht_lgt_dus"),
                    (6, "gen_im_arm_bot_lgt_dus"),
                    (7, "gen_im_arm_glv_lgt_dus"),
                ]),
                sets: vec![],
                backpack: poultices(),
                flag: 1,
                tactics: 2,
                area: "bdc200ar_slums",
                appearance: 3,
            },
            // The game's hero, read once the origin's area has begun, wears the clothing its script puts on him; here
            // the template's own items, which that script then changes.
            Origin {
                name: "city elf warrior",
                c: chargen(2, 1, 1, 3, &[(1, 3), (6, 2)], &[100061, 14, 3028]),
                attributes: [17.0, 13.0, 12.0, 12.0, 10.0, 15.0],
                health: 100.0,
                mana: 100.0,
                abilities: vec![14, 3028, 3044, 4001, 4002, 4022, 100011, 100061, 100100],
                equipped: worn(&[
                    (0, "gen_im_wep_mel_dag_dag"),
                    (1, "gen_im_wep_mel_dag_dag"),
                    (4, "gen_im_arm_cht_lgt_ltr"),
                    (6, "gen_im_arm_bot_lgt_ltr"),
                    (7, "gen_im_arm_glv_lgt_ltr"),
                ]),
                backpack: vec![
                    ("gen_im_cth_com_f02".to_owned(), 1),
                    ("gen_im_qck_health_101".to_owned(), 3),
                ],
                sets: vec![],
                flag: 3,
                tactics: 2,
                area: "bec110ar_players_house",
                appearance: 2,
            },
        ];
        for o in origins {
            let Some((world, install)) = made(&o.c) else { return };
            let h = hero_of(&world);
            let at = |what: &str| format!("{}: {what}", o.name);
            assert_eq!(h.attributes, o.attributes, "{}", at("attributes"));
            assert_eq!((h.health, h.mana), (o.health, o.mana), "{}", at("health and mana"));
            assert_eq!(h.points, [0.0; 4], "{}", at("points left"));
            assert_eq!((h.level, h.experience), (1.0, 0.0), "{}", at("level"));
            // The backpack's items' abilities, from their templates, are the hero's type-4 list.
            let mut abilities = o.abilities.clone();
            {
                use paragon_core::world::game::Data;
                let data = InstallData::new(&install, None);
                abilities.extend(
                    o.backpack
                        .iter()
                        .filter_map(|(resref, _)| data.item_template(resref))
                        .map(|t| t.ability)
                        .filter(|&a| paragon_core::game::items::can_use::has_item_ability(a)),
                );
            }
            abilities.sort_unstable();
            abilities.dedup();
            assert_eq!(h.abilities, abilities, "{}", at("abilities"));
            // Made ammunition is no item of the template's: the game's own listing leaves it out.
            let worn: Vec<_> = h.equipped.iter().filter(|(_, r)| !r.is_empty()).cloned().collect();
            assert_eq!(worn, o.equipped, "{}", at("worn"));
            let sets: Vec<_> = h
                .other_set
                .iter()
                .filter(|(_, r)| !r.is_empty())
                .map(|(k, r)| (*k, r.as_str()))
                .collect();
            assert_eq!(sets, o.sets, "{}", at("the other weapon set"));
            assert_eq!(h.backpack, o.backpack, "{}", at("backpack"));
            assert_eq!(h.flags, [o.flag], "{}", at("background flags"));
            assert_eq!(h.tactics.0, o.tactics, "{}", at("tactics slots"));
            assert_eq!(h.tactics.1, 2, "{}", at("a predefined tactics preset"));
            assert_eq!(
                h.start.as_ref().map(|s| s.0.as_str()),
                Some(o.area),
                "{}",
                at("the origin's area")
            );
            assert_eq!(
                (h.name.as_str(), h.tag.as_str()),
                ("Tester", "player"),
                "{}",
                at("name")
            );
            assert_eq!(h.party, [world.hero()], "{}", at("party"));
            assert_eq!(h.appearance, o.appearance, "{}", at("appearance"));
        }
    }

    #[test]
    fn voice_choices_skip_unusable_cells_in_table_order() {
        use paragon_assets::Cell::{Number, Text};
        let rows = [
            Text(String::new()),
            Number(0.0),
            Text("bad name".into()),
            Text("mod_z".into()),
            Text("mod_a".into()),
        ];
        let voices: Vec<_> = rows.into_iter().filter_map(sound_set_name).collect();
        assert_eq!(voices, ["mod_z", "mod_a"]);
    }

    #[test]
    fn first_sound_set_resolves_for_every_playable_race_and_gender() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        for race in 1..=3 {
            for gender in 1..=2 {
                let set = first_sound_set(&install, race, gender);
                assert!(
                    set.to_ascii_lowercase().starts_with("ss_pc_"),
                    "race {race} gender {gender}: {set:?}"
                );
            }
        }
    }

    #[test]
    fn chargen_end_queues_campaign_entry_area_when_scripts_request_none() {
        let dir = std::env::temp_dir().join(format!("paragon_chargen_entry_area_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let cache = ScriptCache::default();

        let mut world = World::default();
        let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).expect("hero");
        world.module_lists_mut().entry_area = "pcg100ar_tapsters".to_owned();

        let end = CharGenEnd {
            creature: hero,
            mode: 0,
            exit: 1,
        };
        let mut host_saw_loading = false;
        // `World::default()` has no script on module object 1, so `DeliverNow(CHARGEN_END)`
        // returns an error after `SetGameModeLoading` has already run.
        let _ = char_gen_end(
            &mut world,
            &install,
            &cache,
            None,
            &end,
            false,
            |_| {},
            |step| {
                if matches!(step, CharGenEndStep::SetGameModeLoading) {
                    host_saw_loading = true;
                }
            },
        );

        assert!(host_saw_loading, "host callback must still observe SetGameModeLoading");
        let arrival = world
            .area_transition_asked()
            .expect("char_gen_end must queue campaign entry_area transition");
        assert_eq!(arrival.area, "pcg100ar_tapsters");
        assert_eq!(arrival.waypoint, "");
        assert_eq!(arrival.caller, world.module());

        // A subsequent DoAreaTransition (e.g. sp_module's Campaign_ChargenDone) replaces it in-place.
        world.ask_area_transition("bhn100ar_castle_cousland", "start_wp", world.module());
        let replaced = world.area_transition_asked().expect("replaced transition");
        assert_eq!(replaced.area, "bhn100ar_castle_cousland");
        assert_eq!(replaced.waypoint, "start_wp");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tale_of_orzammar_chargen_transitions_to_tapsters_entry_area() {
        let Some(game) = game() else {
            return;
        };
        if !game.join("Addins/PC_GAMER_TALE/module/PC_GAMER_TALE.cif").is_file() {
            return;
        }
        let install = std::sync::Arc::new(
            paragon_assets::Index::build_for_campaign_with_copies(&game, None, None, None, "PC_GAMER_TALE")
                .expect("PC_GAMER_TALE index"),
        );
        let profile = std::env::temp_dir().join(format!("paragon_pcg_profile_{}.dap", std::process::id()));
        let mut world = crate::scripting::world_of_module_with_profile(&game, &install, &profile, "PC_GAMER_TALE");
        let cache = ScriptCache::default();
        world.set_script_host(std::sync::Arc::new(crate::scripting::InstallHost {
            install: install.clone(),
            talks: None,
            cache: cache.clone(),
        }));
        let c = chargen(2, 1, 2, 4, &[(1, 3), (2, 2)], &[10001, 12005, 100001]);
        make_character(&mut world, &install, &cache, None, &c).expect("PC_GAMER_TALE chargen");
        let arrival = world
            .area_transition_asked()
            .expect("PC_GAMER_TALE must transition to its cif entry_area after chargen");
        assert_eq!(arrival.area, "pcg100ar_tapsters");
        assert_eq!(arrival.waypoint, "");
    }

    pub(crate) fn chargen(
        race: i32,
        gender: i32,
        class: i32,
        background: i32,
        attributes: &[(i32, i32)],
        abilities: &[i32],
    ) -> Chargen {
        Chargen {
            gender,
            race,
            class,
            background,
            sound_set: String::new(),
            attributes: attributes.to_vec(),
            abilities: abilities.to_vec(),
            name: "Tester".into(),
            exit: None,
        }
    }
}
