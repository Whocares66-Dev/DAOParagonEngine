use super::world_from_save_running;
use paragon_core::gui::ClientOptionsState;
use paragon_formats::save::{Save, SavedCreature};

/// The game load's steps in order (`GameModeLoading::UpdateGameLoad` 0x006C76F0): the hero is read at step 0xB, its
/// equipment's EQUIP delivered at once to its script there (`OnItemEquipped` 0x006C16E0), and the party's plots
/// only at step 0x10 (`CCParty::Load` 0x00637D50, the plot manager's load at 0x006C817E). A hero whose script reads
/// a plot flag at its EQUIP finds it unset, though the save sets it and the loaded game has it set.
#[test]
fn the_heros_equip_runs_before_the_partys_plots_are_read() {
    use paragon_core::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_PARTY_PLOT_FLAG, SET_LOCAL_INT,
    };
    use paragon_core::scripting::machine::{Op, Pair, Script};
    use paragon_core::scripting::value::Value;
    /// Fixture: the hero's event script, which the test gives it.
    const SCRIPT: &str = "test_reads_a_plot_at_equip";
    /// Fixture: a plot only the save names (the plot manager enters it as save-only, its flags as saved).
    const PLOT: &str = "00000000-0000-0000-0000-00000000f1a9";
    /// Fixture: the plot's flag the save sets, the first of its first word.
    const FLAG: i32 = 0;
    /// script.ldf's EVENT_TYPE_EQUIP.
    const EVENT_TYPE_EQUIP: i32 = 11;
    /// The hero's local the script writes, one its template declares (default_player's; SetLocalInt writes only a
    /// declared variable): the flag as the script read it, plus one, so 0 means the script never ran.
    const SEEN: &str = "CREATURE_COUNTER_1";
    /// Fixture: ids the save gives the hero, the party and the module, above what the campaign's world numbers.
    const HERO: u32 = 0x0100_0001;
    const PARTY: u32 = 0x0100_0002;
    const MODULE: u32 = 0x0100_0003;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let game = paragon_assets::game_install();
    // On EQUIP: SetLocalInt(OBJECT_SELF, SEEN, GetPartyPlotFlag(OBJECT_SELF, PLOT, FLAG) + 1).
    let body = vec![
        Op::Const(Value::Int(FLAG)),
        Op::Const(Value::String(PLOT.into())),
        Op::SelfObject,
        Op::Action {
            command: GET_PARTY_PLOT_FLAG,
            args: 3,
        },
        Op::Const(Value::Int(1)),
        Op::Add(Pair::IntInt),
        Op::Const(Value::String(SEEN.into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ];
    let skipped: u32 = body.iter().map(Op::encoded_size).sum();
    let mut ops = vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(Value::Int(EVENT_TYPE_EQUIP)),
        Op::Equal(Pair::IntInt),
        Op::Jz((Op::Jz(0).encoded_size() + skipped) as i32),
    ];
    ops.extend(body);
    ops.push(Op::Retn);
    let cache = crate::scripting::ScriptCache::holding(Script::assemble(SCRIPT, ops));
    // The smallest save that shows the order: a hero wearing a chest piece (inventory slot 4) of a template the
    // install has (an item whose template cannot be read is not made, `ItemLocation::LoadItemList` 0x007626C0), its
    // script the test's, and a party whose plot manager holds the plot with the flag set.
    let chest = paragon_formats::save::SavedItem {
        template: Some("gen_im_arm_cht_lgt_rlr".into()),
        position: Some([4.0, 0.0, 0.0]),
        stack: Some(1),
        ..Default::default()
    };
    // Its record names its template, as every save's does (`CCPlayer::CreateHero` 0x0069D910 reads the hero from it).
    let hero = SavedCreature {
        id: Some(HERO),
        template: Some("default_player".into()),
        event_script: Some(SCRIPT.into()),
        equipment: Some(vec![chest]),
        ..Default::default()
    };
    let party = paragon_formats::save::SavedParty {
        id: PARTY,
        plots: vec![paragon_formats::save::SavedPlot {
            guid: PLOT.into(),
            words: [1 << FLAG, 0, 0, 0],
        }],
        ..Default::default()
    };
    let campaign = paragon_formats::save::SavedCampaign {
        id: MODULE,
        ..Default::default()
    };
    let save = Save::from_parts(campaign, hero, party, Vec::new(), 0, 0);
    let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
    let world = world_from_save_running(
        &game,
        &install,
        &talks,
        &save,
        (0.0, None),
        &cache,
        &crate::save::profile::profile_file(),
        ClientOptionsState::default(),
    );
    assert_eq!(
        world.script_state(HERO).and_then(|h| h.locals.ints.get(SEEN)).copied(),
        Some(1),
        "the hero's EQUIP ran with the plot not yet read"
    );
    assert!(
        world
            .plots()
            .manager
            .write_to_save()
            .contains(&(PLOT.to_owned(), [1 << FLAG, 0, 0, 0])),
        "the load reads the plot after"
    );
}

/// When a saved game is loaded, the hero and each member of the party's pool shall have their melee rings, so a foe
/// can claim a place about them (#589: a hero loaded from a save had none, and every melee attack on it failed with
/// no space in the ring). [`CCCreature::Load` 0x006ABDC0 calls `OnCreated` 0x006C2010 through slot 0x1D8 at
/// 0x006AC060, from `LoadCreatureFromTemplate` at 0x0069D834 for the hero and from `CCParty::Load` at 0x00637E8E
/// for the pool; `OnModelLoaded` 0x006C04C0 builds the rings at 0x006C058E]
#[test]
fn a_loaded_hero_and_its_party_have_melee_rings() {
    /// Fixture: ids the save gives the hero, a pool member, the party and the module, above what the campaign's
    /// world numbers.
    const HERO: u32 = 0x0100_0001;
    const MEMBER: u32 = 0x0100_0002;
    const PARTY: u32 = 0x0100_0003;
    const MODULE: u32 = 0x0100_0004;
    /// Fixture: a companion's template the install has.
    const MEMBER_TEMPLATE: &str = "gen00fl_alistair";
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let game = paragon_assets::game_install();
    let hero = SavedCreature {
        id: Some(HERO),
        template: Some("default_player".into()),
        ..Default::default()
    };
    let member = SavedCreature {
        id: Some(MEMBER),
        template: Some(MEMBER_TEMPLATE.into()),
        tag: Some(MEMBER_TEMPLATE.into()),
        ..Default::default()
    };
    let party = paragon_formats::save::SavedParty {
        id: PARTY,
        pool: vec![member],
        ..Default::default()
    };
    let campaign = paragon_formats::save::SavedCampaign {
        id: MODULE,
        ..Default::default()
    };
    let save = Save::from_parts(campaign, hero, party, Vec::new(), 0, 0);
    let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
    let cache = crate::scripting::ScriptCache::default();
    let world = world_from_save_running(
        &game,
        &install,
        &talks,
        &save,
        (0.0, None),
        &cache,
        &crate::save::profile::profile_file(),
        ClientOptionsState::default(),
    );
    for (who, id) in [("the hero", HERO), ("the pool's member", MEMBER)] {
        assert!(
            paragon_core::game::combat::melee_ring::ring_centre(&world, id, 0).is_some(),
            "{who} has its melee rings"
        );
    }
}

/// Exercise both world handoffs and the actual GFF save overlay with a non-default elf face.
#[test]
fn hero_morph_survives_startup_capture_and_reload() {
    use crate::creature::character::{HeroMorphs, assemble_look, hero_look};
    use crate::scripting::rules::{rules, rules_into, unload_module};
    use paragon_formats::save::{SavedAppearance, SavedCampaign, SavedParty};

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let game = paragon_assets::game_install();
    let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
    let cache = crate::scripting::ScriptCache::default();
    let base = install.read("hm_pcc_b01.mor").unwrap();
    let preset = paragon_assets::HeadPreset::parse(&install.read("ef_cps_p02.mop").unwrap()).unwrap();
    let (expected, file) = preset.compose_file(&install, &base, "Head_Morph").unwrap();
    let hero = SavedCreature {
        id: Some(0x0100_0001),
        template: Some("default_player".into()),
        race: Some(2),
        appearance: SavedAppearance {
            kind: Some(2),
            original: Some(2),
            gender: Some(2),
            ..Default::default()
        },
        morph: file.clone(),
        ..Default::default()
    };
    let campaign = SavedCampaign {
        id: 0x0100_0003,
        ..Default::default()
    };
    let party = SavedParty {
        id: 0x0100_0002,
        ..Default::default()
    };
    let save = Save::from_parts(campaign, hero, party, Vec::new(), 0, 0);
    let mut bytes = paragon_formats::save::write::write_save(&save);
    let mut app = bevy::ecs::world::World::new();
    for iteration in 0..2 {
        let save = Save::parse(&bytes).unwrap();
        assert!(save.hero.as_ref().unwrap().morph == file);
        let made = world_from_save_running(
            &game,
            &install,
            &talks,
            &save,
            (0.0, None),
            &cache,
            &crate::save::profile::profile_file(),
            ClientOptionsState::default(),
        );
        if iteration == 0 {
            rules_into(&mut app, made);
        } else {
            unload_module(&mut app, made);
        }
        let mut look = hero_look(rules(&app)).unwrap();
        // An editor-only name cannot be loaded from the install. Only the player in
        // their own appearance may use the embedded face in its place.
        if iteration == 1 {
            look.head_morph = "missing_editor_head".into();
            assert!(look.player_form);
            look.player_form = false;
            let parts = assemble_look(&install, &look, app.resource::<HeroMorphs>()).unwrap();
            assert!(parts.head.is_none());
            look.player_form = true;
        }
        let head = assemble_look(&install, &look, app.resource::<HeroMorphs>())
            .unwrap()
            .head
            .unwrap();
        for part in &expected.parts[..3] {
            assert!(
                !part.is_empty() && head.parts.contains(part),
                "{part} missing in {:?}",
                head.parts
            );
        }
        let (capture, _) = crate::save::capture::save_slots::capture_game(&app).unwrap();
        assert!(capture.hero.as_ref().unwrap().morph == file);
        bytes = capture.write_original(&bytes).unwrap().bytes;
    }
    assert!(Save::parse(&bytes).unwrap().hero.unwrap().morph == file);
}

/// Process-wide `g_ClientOptions` (`0x00C32938`, e.g. `ShowTutorials=0` and `DifficultyLevel`) and
/// `GameMode::Loading` (9) must already be active before step `0xB` (`CCPlayer::LoadFromSavegame`)
/// runs synchronous `EQUIP` scripts; otherwise load-time equipment triggers tutorials (such as Fatigue)
/// or mod equip handlers (e.g. Dain's Fixes conditional modal checks) mid-load.
#[test]
fn save_restore_runs_equip_scripts_in_loading_mode_with_client_options() {
    use paragon_core::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_GAME_DIFFICULTY, GET_GAME_MODE, SET_LOCAL_INT,
    };
    use paragon_core::scripting::machine::{Op, Pair, Script};
    use paragon_core::scripting::value::Value;

    const SCRIPT: &str = "test_reads_difficulty_and_mode_at_equip";
    const EVENT_TYPE_EQUIP: i32 = 11;
    const SEEN_DIFFICULTY: &str = "CREATURE_COUNTER_1";
    const SEEN_MODE: &str = "CREATURE_COUNTER_2";
    const HERO: u32 = 0x0100_0001;
    const PARTY: u32 = 0x0100_0002;
    const MODULE: u32 = 0x0100_0003;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let game = paragon_assets::game_install();
    let body = vec![
        Op::Action {
            command: GET_GAME_DIFFICULTY,
            args: 0,
        },
        Op::Const(Value::Int(1)),
        Op::Add(Pair::IntInt),
        Op::Const(Value::String(SEEN_DIFFICULTY.into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
        Op::Action {
            command: GET_GAME_MODE,
            args: 0,
        },
        Op::Const(Value::Int(1)),
        Op::Add(Pair::IntInt),
        Op::Const(Value::String(SEEN_MODE.into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ];
    let skipped: u32 = body.iter().map(Op::encoded_size).sum();
    let mut ops = vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(Value::Int(EVENT_TYPE_EQUIP)),
        Op::Equal(Pair::IntInt),
        Op::Jz((Op::Jz(0).encoded_size() + skipped) as i32),
    ];
    ops.extend(body);
    ops.push(Op::Retn);
    let cache = crate::scripting::ScriptCache::holding(Script::assemble(SCRIPT, ops));
    let chest = paragon_formats::save::SavedItem {
        template: Some("gen_im_arm_cht_lgt_rlr".into()),
        position: Some([4.0, 0.0, 0.0]),
        stack: Some(1),
        ..Default::default()
    };
    let hero = SavedCreature {
        id: Some(HERO),
        template: Some("default_player".into()),
        event_script: Some(SCRIPT.into()),
        equipment: Some(vec![chest]),
        ..Default::default()
    };
    let party = paragon_formats::save::SavedParty {
        id: PARTY,
        ..Default::default()
    };
    let campaign = paragon_formats::save::SavedCampaign {
        id: MODULE,
        ..Default::default()
    };
    let save = Save::from_parts(campaign, hero, party, Vec::new(), 0, 0);
    let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
    let opts = ClientOptionsState {
        game_difficulty: 3,
        show_tutorials: false,
        ..ClientOptionsState::default()
    };
    let world = world_from_save_running(
        &game,
        &install,
        &talks,
        &save,
        (0.0, None),
        &cache,
        &crate::save::profile::profile_file(),
        opts,
    );
    assert_eq!(
        world
            .script_state(HERO)
            .and_then(|h| h.locals.ints.get(SEEN_DIFFICULTY))
            .copied(),
        Some(4),
        "step 0xB EQUIP script must observe seeded g_ClientOptions difficulty (3 + 1)"
    );
    assert_eq!(
        world
            .script_state(HERO)
            .and_then(|h| h.locals.ints.get(SEEN_MODE))
            .copied(),
        Some(paragon_core::gui::GameMode::Loading as i32 + 1),
        "step 0xB EQUIP script must observe GameMode::Loading (9 + 1)"
    );
    assert_eq!(
        world.game_mode_controller().mode(),
        paragon_core::gui::GameMode::Loading,
        "direct startup save load must stay in GameMode::Loading until area load steps finish"
    );
    assert!(
        !world.interface().tutorials.show,
        "ShowTutorials=0 must remain applied on the restored world"
    );
    assert!(
        world.interface().tutorials.entries.is_empty(),
        "no tutorial may be queued during save restore when ShowTutorials=0"
    );
}
