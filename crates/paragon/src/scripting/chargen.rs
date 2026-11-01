//! A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md): each of the screen's choices an
//! event run at once on the module, the hero object 0; and `PARAGON_NEW_GAME`'s new game, the hero made so and its intro
//! played.

use super::{ScriptCache, ScriptWorld, event_now};
use bevy::prelude::*;

/// A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's
/// reading of GUICharGen): each choice an event run at once on the module, the module its creator
/// and the hero object 0, in the screen's order: start, gender, race, class, background, voice,
/// attributes, abilities, name, end. sys_chargen (through sp_module and module_core) applies each
/// to the hero; its end sends the module MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
/// origin's area (World.area_transition) once the dispatcher delivers it.
pub struct Chargen {
    pub gender: i32,
    /// RACE_*: 1 dwarf, 2 elf, 3 human.
    pub race: i32,
    /// CLASS_*: 1 warrior, 2 wizard, 3 rogue.
    pub class: i32,
    /// BACKGROUND_*: 1 Dalish, 2 commoner, 3 city, 4 magi, 5 noble.
    pub background: i32,
    /// A playersoundsets resource; empty for none chosen.
    pub sound_set: String,
    /// Points spent per attribute (PROPERTY_*: 1 Str, 2 Dex, 3 Will, 4 Mag, 5 Int, 6 Con).
    pub attributes: Vec<(i32, i32)>,
    /// Abilities taken (talents, spells, skills).
    pub abilities: Vec<i32>,
    pub name: String,
    /// The movie's exit point, as its CharGenEnd gives it; none where no movie ended creation.
    pub exit: Option<i32>,
}

impl Chargen {
    /// `CharGenEnd`'s int 1, the movie's exit point (DAOLib dev/CHARGEN.md, "CharGenEnd's int 1"): 1 BASIC, the Quick Play,
    /// where sys_chargen levels the character automatically (`AL_DoAutoLevelUp` spends the points left by its tables); 2
    /// ADVANCED, every page, where the player has spent them and nothing is levelled for him. A character with nothing
    /// spent by its maker is a Quick Play's.
    pub fn exit_point(&self) -> i32 {
        if let Some(exit) = self.exit {
            exit
        } else if self.attributes.is_empty() && self.abilities.is_empty() {
            1
        } else {
            2
        }
    }
}

pub fn make_character(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    c: &Chargen,
) -> Result<Vec<String>, String> {
    let mut log = Vec::new();
    for kind in [
        CHARGEN_START,
        CHARGEN_GENDER,
        CHARGEN_RACE,
        CHARGEN_CLASS,
        CHARGEN_BACKGROUND,
    ] {
        let (ints, strings) = chargen_choice(c, kind);
        log.extend(chargen_event(world, install, cache, talks, kind, ints, strings)?);
    }
    log.extend(finish_character(world, install, cache, talks, c)?);
    Ok(log)
}

/// The creation screen's events, by the script event's number (EVENT_TYPE_CHARGEN_*).
pub const CHARGEN_START: i32 = 44;
pub const CHARGEN_RACE: i32 = 46;
pub const CHARGEN_CLASS: i32 = 47;
pub const CHARGEN_GENDER: i32 = 54;
pub const CHARGEN_BACKGROUND: i32 = 55;

/// What a choice's event carries (its ints and strings) for a character's choices.
pub fn chargen_choice(c: &Chargen, kind: i32) -> (Vec<i32>, Vec<String>) {
    let ints = match kind {
        CHARGEN_START => vec![0],
        CHARGEN_GENDER => vec![c.gender],
        CHARGEN_RACE => vec![c.race, 1],
        CHARGEN_CLASS => vec![c.class, 1],
        CHARGEN_BACKGROUND => vec![c.background, 1],
        _ => vec![],
    };
    (ints, vec![])
}

/// One of the creation screen's events run at once on the module: the engine raises each as the screen's message arrives,
/// and sys_chargen applies it to the hero, from which the paperdoll is made again (DAOLib dev/CHARGEN.md).
pub fn chargen_event(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    kind: i32,
    ints: Vec<i32>,
    strings: Vec<String>,
) -> Result<Vec<String>, String> {
    let hero = world.0.hero();
    chargen_event_on(world, install, cache, talks, hero, kind, ints, strings)
}

/// The same for the creature the screen works on: the hero in creation, the creature levelling up in the level-up screen
/// (the engine's events carry the message's creature as object 0).
#[allow(clippy::too_many_arguments)]
pub fn chargen_event_on(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    creature: u32,
    kind: i32,
    ints: Vec<i32>,
    strings: Vec<String>,
) -> Result<Vec<String>, String> {
    let module = world.0.module();
    let mut e = paragon_script::EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.objects = vec![creature];
    e.ints = ints;
    e.strings = strings;
    event_now(world, install, cache, talks, module, e).map_err(|e| format!("event {kind}: {e}"))
}

/// The rest of a character's making, after its choices of gender, race, class and background (which the screen has run as
/// they were made, or `make_character` does first): the voice, the attributes, the abilities, the name and the end.
pub fn finish_character(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    c: &Chargen,
) -> Result<Vec<String>, String> {
    let module = world.0.module();
    let hero = world.0.hero();
    let event = |kind: i32, ints: Vec<i32>, strings: Vec<String>| {
        let mut e = paragon_script::EventData::new(kind);
        e.creator = module;
        e.target = module;
        e.objects = vec![hero];
        e.ints = ints;
        e.strings = strings;
        e
    };
    let mut steps = Vec::new();
    if !c.sound_set.is_empty() {
        steps.push(event(48, vec![], vec![c.sound_set.clone()]));
    }
    steps.extend(c.attributes.iter().map(|(a, p)| event(50, vec![*a, *p], vec![])));
    // int 1 is 0 for a skill, talent or spell (sys_chargen spends properties 35 / 36), 1 only for a specialization.
    steps.extend(c.abilities.iter().map(|a| event(51, vec![*a, 0], vec![])));
    let name = if c.name.is_empty() {
        "Hero".to_owned()
    } else {
        c.name.clone()
    };
    steps.push(event(49, vec![], vec![name]));
    let mut log = Vec::new();
    for step in steps {
        let kind = step.kind;
        log.extend(event_now(world, install, cache, talks, module, step).map_err(|e| format!("event {kind}: {e}"))?);
    }
    log.extend(end_character(world, install, cache, talks, c.exit_point())?);
    Ok(log)
}

/// Creation's end (`CharGenEnd`, 0x007FCA90): CHARGEN_END in create mode with the movie's exit point, and the hero joined to
/// the party.
pub fn end_character(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    exit: i32,
) -> Result<Vec<String>, String> {
    let log = chargen_event(world, install, cache, talks, 59, vec![0, exit], Vec::new())?;
    // Chargen's end joins the hero to the empty active party (0x0069DF10 -> SetFollowerState(hero,
    // ACTIVE) 0x0069E015): leader and selection.
    paragon_script::join_new_game(&mut world.0);
    Ok(log)
}

/// PARAGON_NEW_GAME="race,gender,class,background[,name]": the hero made as character creation
/// makes one (make_character), a second in, its origin's area then asked for by the scripts.
pub(super) fn new_game(
    time: Res<Time>,
    mut done: Local<bool>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut cutscenes: ResMut<crate::conversation::cutscene::Cutscenes>,
) {
    if *done || time.elapsed_secs() < 1.0 {
        return;
    }
    *done = true;
    let Ok(spec) = std::env::var("PARAGON_NEW_GAME") else {
        return;
    };
    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
    let int = |i: usize, default: i32| parts.get(i).and_then(|v| v.parse().ok()).unwrap_or(default);
    let c = Chargen {
        race: int(0, 3),
        gender: int(1, 1),
        class: int(2, 2),
        background: int(3, 4),
        sound_set: String::new(),
        attributes: Vec::new(),
        abilities: Vec::new(),
        name: parts.get(4).map_or(String::new(), |n| (*n).to_owned()),
        exit: None,
    };
    match make_character(&mut world, &install.0, &mut cache, talks.as_deref(), &c) {
        Ok(_) => info!(
            "new game: race {}, class {}, background {} made",
            c.race, c.class, c.background
        ),
        Err(e) => warn!("new game: {e}"),
    }
    // Creation is over, and the intro cutscene sp_module_start loaded plays before it (the game's own ends as the
    // screen opens, gui_stage::end_intro): ended here, or it plays on through the origin's first conversation (#141).
    if let Some(playing) = cutscenes.playing.as_mut()
        && !playing.is_line_cut()
        && !playing.ended
    {
        playing.ended = true;
        info!("new game: the intro cutscene {} ended", playing.name);
    }
}

/// The hero character creation makes, against what the game itself makes (Eluvian's `chargen` over a new game, 2026-10-21,
/// the same choices each time: the scripts' own starting equipment and points, the player's spending of them as the screen
/// sends it). Skipped where there is no install.
#[cfg(test)]
mod chargen_tests {
    use super::*;
    use crate::scripting::install_data::InstallData;
    use crate::scripting::{InstallScripts, world_of_campaign};
    use std::path::PathBuf;

    fn game() -> Option<PathBuf> {
        let game = std::env::var("PARAGON_GAME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
        game.join("bin_ship").exists().then_some(game)
    }

    /// The hero a creation makes, its world kept.
    fn made(c: &Chargen) -> Option<(ScriptWorld, daolib_sys::Index)> {
        let game = game()?;
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let mut world = ScriptWorld(world_of_campaign(&game, &install));
        let mut cache = ScriptCache::default();
        make_character(&mut world, &install, &mut cache, None, c).expect("made");
        // What the end of creation queued for the module (MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
        // origin's area), delivered as the frame's dispatcher does.
        let mut scripts = InstallScripts {
            install: &install,
            cache: &mut cache.0,
        };
        let data = InstallData::new(&install, None);
        paragon_script::dispatch(&mut world.0, &mut scripts, Some(&data));
        Some((world, install))
    }

    fn base(world: &ScriptWorld, property: i32) -> f32 {
        paragon_script::property(&world.0, world.0.hero(), property, 2)
    }

    /// What a made hero is, to compare.
    #[derive(Debug, PartialEq)]
    struct Hero {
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
    }

    fn hero_of(world: &ScriptWorld) -> Hero {
        let w = &world.0;
        let hero = w.hero();
        let o = w.get(hero).unwrap();
        let resref = |i: u32| w.get(i).map(|o| o.resref.clone()).unwrap_or_default();
        let mut abilities: Vec<i32> = o.abilities.iter().copied().collect();
        abilities.sort_unstable();
        let mut equipped: Vec<(i32, String)> = o.equipped.iter().map(|(s, i)| (*s, resref(*i))).collect();
        equipped.sort();
        let other_set = o.weapon_sets.iter().map(|(k, i)| (*k, resref(*i))).collect();
        let backpack = w
            .backpack(hero)
            .iter()
            .filter(|i| !resref(**i).starts_with("gen_im_cft"))
            .map(|i| {
                (
                    resref(*i),
                    w.get(*i).and_then(|o| o.item.as_ref()).map_or(0, |i| i.stack),
                )
            })
            .collect();
        // PLT_GEN00PT_BACKGROUNDS, by its GUID.
        let flags = (0..300)
            .filter(|f| w.plot_flag("C9736A91F42440758E570D9ECD796597", *f))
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
            tactics: (
                o.creature.num_tactics,
                o.creature.tactic_preset_type,
                o.creature.tactic_preset_index,
                o.creature.tactic_dirty,
            ),
            start: w.area_transition.clone(),
            name: o.strings.get("name").cloned().unwrap_or_default(),
            tag: o.tag.clone(),
            party: paragon_script::party_members(w),
            appearance: o.appearance,
        }
    }

    /// What the game makes of each origin's hero (Eluvian's `chargen`, the choices below, read once the area has begun):
    /// the attributes, health and mana the class and race give and the player's points added, no point left, the abilities
    /// with the background's and the race's, the items the origin's row gives (the poultices one stack), the one plot flag
    /// of the background, the creature's tactics and where the origin begins.
    #[test]
    fn each_origin_makes_the_games_hero() {
        let poultices = || vec![("gen_im_qck_health_101".to_owned(), 3)];
        let worn = |list: &[(i32, &str)]| list.iter().map(|(s, r)| (*s, (*r).to_owned())).collect::<Vec<_>>();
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
            let Some((world, _)) = made(&o.c) else { return };
            let h = hero_of(&world);
            let at = |what: &str| format!("{}: {what}", o.name);
            assert_eq!(h.attributes, o.attributes, "{}", at("attributes"));
            assert_eq!((h.health, h.mana), (o.health, o.mana), "{}", at("health and mana"));
            assert_eq!(h.points, [0.0; 4], "{}", at("points left"));
            assert_eq!((h.level, h.experience), (1.0, 0.0), "{}", at("level"));
            assert_eq!(h.abilities, o.abilities, "{}", at("abilities"));
            // Made ammunition has no template: the game's own listing leaves it out.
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
            assert_eq!(h.party, [world.0.hero()], "{}", at("party"));
            assert_eq!(h.appearance, o.appearance, "{}", at("appearance"));
        }
    }

    /// The Quick Play (nothing spent by the maker) ends the screen with exit point 1, where sys_chargen spends the points
    /// left by its tables; the pages' (every point spent by the player) with 2, where it spends none: a character made with
    /// his points spent must not have them spent again.
    #[test]
    fn creation_ends_with_the_movies_exit_point() {
        assert_eq!(chargen(3, 1, 2, 4, &[], &[]).exit_point(), 1);
        assert_eq!(chargen(3, 1, 2, 4, &[(4, 5)], &[]).exit_point(), 2);
        assert_eq!(chargen(3, 1, 2, 4, &[], &[100011]).exit_point(), 2);
    }

    fn chargen(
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
