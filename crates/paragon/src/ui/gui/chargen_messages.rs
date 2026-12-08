//! The front end's and character creation's messages: what creation has been given, the appearance's sliders
//! and head, the hero's import.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::ui::gui::screen_messages::screen_message;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::AssignAbility;
use paragon_core::game_modes::chargen::gui_char_gen_base::AssignAttribute;
use paragon_core::game_modes::chargen::gui_char_gen_base::Select;
use paragon_core::game_modes::chargen::gui_char_gen_base::SelectKind;
use paragon_core::game_modes::chargen::gui_char_gen_base::SelectStep;
use paragon_core::gui::tree::{Invoke, Member, Tree};

/// What character creation has been given so far, by the movie's messages, until its end makes the hero (the engine's
/// GUICharGen sends each to the module as the CHARGEN_* events; make_character is what those events come to).
#[derive(Resource, Default)]
pub(crate) struct CharGenState {
    /// What the player has spent, as the paperdoll keeps it for the character file (0x007B70C0, 0x007B8900).
    picks: paragon_core::game_modes::chargen::Picks,
    /// chargenmorphcfg.xml's lists (the appearance sliders' ranges), read once.
    morph_config: Option<paragon_assets::MorphConfig>,
    /// The head preset the sliders stand on: the Preset slider's value as the paperdoll keeps it (+0x298, 0x0080ACA8),
    /// whose whole part is its place in the race and gender's `heads` (0x0080AC50), and its file.
    preset_at: f32,
    preset: Vec<u8>,
    /// What the editor's reset and the preset's load add to it (appearance::loaded_edits), made as the preset is
    /// loaded.
    loaded: Vec<paragon_core::gui::panels::appearance::Edit>,
    /// What the head was last made from (the preset and the sliders moved), so that it is made again only on a change.
    head_made: Option<(f32, Vec<(u8, f32)>)>,
    /// Creation's end has asked for the hero's pictures (`GUIPaperdoll::UpdateCharacterPortrait` 0x007B2AF0 at
    /// 0x007FCD02), or the review page's Save has (through `RefreshPaperdoll` 0x00719490 at 0x00737249), and they are
    /// not written yet: the portraits' studio, which has the paper creature's picture, writes them (portrait.rs's
    /// `update_character_portrait`).
    pub(crate) character_portrait_due: bool,
    /// Creation's end has asked for the hero's stats file (`GUI::WriteHeroStatsXml` 0x007B8ED0 at 0x007FCD0D), which
    /// goes in the hero's folder beside the pictures: written once those have named the folder (portrait.rs's
    /// `write_hero_stats_xml`).
    pub(crate) hero_stats_due: bool,
    /// The review page's Save has come (`CharGenSaveInfo`, 0x007371C0) and is not answered yet: the portraits' studio,
    /// which has the game's hero folder and the paperdoll's pictures, answers it (portrait.rs's `char_gen_save_info`).
    pub(crate) save_info_due: bool,
}

/// What the appearance page is made for: the creature's own race, gender and background (property 37), as the scripts
/// left them. The select handlers keep none of the choices (0x00736760 to 0x00736C80 only raise the events, whose
/// scripts set them on the creature), so they are read off the creature: the world's hero where a handler has just run
/// its events, the tree's `CharGenCreature` (read from the hero each frame) in the frame's own pass.
#[derive(Clone, Copy)]
struct Looks {
    race: i32,
    /// The appearance's gender, 2 female and any other 1 (the race and gender's row, `race_gender`).
    gender: i32,
    background: i32,
}

/// The creature's property that is its background (`Attributes.37`, as the creation movie reads it for the background
/// defaults' row, CreatureUtils.BackgroundDefaultsIndex).
const BACKGROUND: i32 = 37;
/// The appearance's female gender; any other is made male.
const FEMALE: i32 = 2;
const MALE: i32 = 1;

impl Looks {
    fn new(race: i32, gender: i32, background: f32) -> Self {
        Self {
            race,
            gender: if gender == FEMALE { FEMALE } else { MALE },
            background: background as i32,
        }
    }

    /// The world's hero, the creature creation works on.
    fn of_hero(world: &paragon_core::world::World) -> Self {
        let hero = world.hero();
        let c = world.creature(hero);
        Self::new(
            c.map_or(0, |c| c.identity.race),
            paragon_core::world::creature::appearance::gender(c),
            world.property(hero, BACKGROUND, paragon_core::world::properties::PropertyValue::Total),
        )
    }

    /// The creature as the tree last read it.
    fn of_member(m: &Member) -> Self {
        Self::new(m.race, m.gender, m.attributes.get(&BACKGROUND).map_or(0.0, |a| a.1))
    }
}

/// The appearance page's groups and sliders made again for the race and gender chosen (GUIPaperdoll builds them for the
/// hero's, 0x0080ADA0), their first values read back from the head preset at `state.preset_at` (0x0080AC50,
/// gui_appearance.rs). The movie's values written for the old ones are let go.
fn appearance_sliders(
    state: &mut CharGenState,
    looks: Looks,
    tree: &mut Tree,
    install: &paragon_assets::Index,
    talks: &Talks,
) {
    if looks.race == 0 {
        return;
    }
    if state.morph_config.is_none() {
        // `Load` (0x00802290) makes the lists whether or not the file is found: with none, each only its empty entry.
        let bytes = install.read("chargenmorphcfg.xml").unwrap_or_else(|e| {
            warn!("character creation: chargenmorphcfg.xml: {e}");
            Vec::new()
        });
        state.morph_config = Some(paragon_assets::MorphConfig::load(&bytes));
    }
    let Some(config) = &state.morph_config else { return };
    let Looks {
        race,
        gender,
        background,
    } = looks;
    let rg = paragon_core::gui::panels::appearance::race_gender(race, gender);
    let lists = crate::ui::appearance::lists(config, rg);
    state.preset = paragon_core::gui::panels::appearance::preset(&lists, state.preset_at)
        .and_then(|name| install.read(&name.to_ascii_lowercase()).ok())
        .filter(|file| paragon_core::gui::panels::appearance::load_head_preset_by_name(Some(file)).is_some())
        .unwrap_or_default();
    state.loaded = crate::ui::appearance::loaded_edits(install, &state.preset, race, gender, background, config);
    let mut loaded = paragon_assets::HeadPreset::parse(&state.preset).ok();
    if let Some(p) = loaded.as_mut() {
        for edit in &state.loaded {
            crate::ui::appearance::apply_edit(edit, p);
        }
    }
    let preset = loaded.as_ref().and_then(|p| p.compose(install).ok());
    let models = loaded.as_mut().map_or_default(paragon_assets::HeadPreset::models);
    let name = |id: u32| talks.string(id).unwrap_or_default();
    tree.appearance = paragon_core::gui::panels::appearance::AppearanceView {
        groups: paragon_core::gui::panels::appearance::groups(&name),
        sliders: paragon_core::gui::panels::appearance::sliders(
            &lists,
            race,
            gender,
            background,
            preset.as_ref().map(crate::ui::appearance::preset_head).as_ref(),
            &models,
            state.preset_at,
            &name,
        ),
        beard: false,
    };
    // The portrait sliders read the paper creature's portrait record, which the appearance scene's start filled from
    // the Default row (0x00739D20, getters 0x007FE900 to 0x007FE9C0).
    let pose = crate::ui::portrait::paper_default(install);
    for s in &mut tree.appearance.sliders {
        if let Some(v) = pose.slider_value(s.id) {
            s.value = v;
            s.stored = v;
        }
    }
    tree.written
        .retain(|path, _| !path.starts_with("GUICharGen.AppearanceSliders."));
    state.head_made = None;
}

/// The head the appearance sliders make, made again when the movie moves one (GUIPaperdoll's setters queue
/// CommandCreateMorph, 0x00802BF0) and given to the paperdoll's figure (character::make_head). A new place of the
/// Preset slider loads that preset and reads the sliders back from it (0x0080AC50).
pub(super) fn appearance_head(
    tree: Res<SharedTree>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut state: ResMut<CharGenState>,
) {
    let mut t = tree.lock();
    let Some(looks) = t.chargen_creature.as_ref().map(Looks::of_member) else {
        return;
    };
    make_appearance_head(&mut state, looks, &mut t, &install.0, &talks);
}

/// [`appearance_head`]'s work, which `CommitHeadMorph` (0x00803000) also has done before it takes the head: the
/// paperdoll's queued commands run (0x00803060 to 0x00803116), so the head is the one the sliders stand on.
fn make_appearance_head(
    state: &mut CharGenState,
    looks: Looks,
    t: &mut Tree,
    install: &paragon_assets::Index,
    talks: &Talks,
) {
    if t.front_end != 1 || looks.race == 0 || t.appearance.sliders.is_empty() {
        return;
    }
    // The sliders the movie has moved, with their values.
    let moved = |t: &Tree| paragon_core::gui::panels::appearance::moved(&t.appearance.sliders, &t.written);
    let mut now = moved(t);
    if let Some(&(_, at)) = now.iter().find(|(id, _)| *id == 0x28) {
        // `SetHeadPreset` (0x0080AD80) gives the value as the movie sets it to `LoadHeadPreset`, which keeps it
        // (+0x298).
        state.preset_at = at;
        appearance_sliders(state, looks, t, install, talks);
        now = moved(t);
    }
    let key = (state.preset_at, now);
    if state.head_made.as_ref() == Some(&key) {
        return;
    }
    let Some(config) = &state.morph_config else { return };
    let Looks {
        race,
        gender,
        background,
    } = looks;
    let head = crate::ui::appearance::HeadOf {
        config,
        race,
        background,
        gender,
        preset: &state.preset,
        loaded: &state.loaded,
        sliders: &t.appearance.sliders,
        moved: &key.1,
    };
    let beard = crate::ui::appearance::head_bearded(&head);
    match crate::ui::appearance::compose(install, &head) {
        Ok(morph) => crate::creature::character::make_head(Some(morph)),
        Err(e) => warn!("character creation: the head: {e}"),
    }
    t.appearance.beard = beard;
    // A beard sets the mouth's, the cheeks', the chin's and the jaw's sliders to 0 in the editor (0x00809980's
    // setters), which the movie is shown (seen in the game: they stay 0 when the beard is taken off again). The build's
    // own setters ask for no other head (`CommandCreateMorph::Execute` 0x007C11D0's building byte): the head stands
    // made from the sliders as they are left.
    let rg = paragon_core::gui::panels::appearance::race_gender(race, gender);
    let Tree {
        appearance, written, ..
    } = t;
    let left = paragon_core::gui::panels::appearance::command_create_morph_execute(
        &mut appearance.sliders,
        written,
        rg,
        beard,
    );
    state.head_made = Some((key.0, left));
}

/// The creation screen's name (`TempCharName`, +0xE8, filed by `GUICharGen`'s constructor 0x0073B460), which the movie
/// writes before it sends `CharGenSelectName`.
const TEMP_CHAR_NAME: &str = "GUICharGen.TempCharName";

/// The tree's `front_end` once creation is over and the game is under way (tree.rs): what the loading mode creation's
/// end asks for (`SetGameMode(9, ..)` at 0x007FCB35, in `HandleMessage_CharGenEndMessage` 0x007FCA90) leaves the front
/// end in.
const FRONT_END_GAME: u8 = 2;

/// The import page's first two words, the hero's and the save's places in their lists (+4, +8).
fn hero_and_save(tokens: &[&str]) -> (usize, usize) {
    let mut n = tokens.iter().map(|t| t.parse::<usize>().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// What `SaveLoadProxy::ImportHeroFromSave` (0x006D1850) is asked: the hero's and the save's places in their lists,
/// whether the saves are listed again first, and whether the looks alone are taken.
#[derive(Clone, Copy)]
struct HeroImport {
    hero: usize,
    save: usize,
    refresh: bool,
    appearance_only: bool,
}

/// `SaveLoadProxy::ImportHeroFromSave` (0x006D1850, core's `SaveView::import_hero_from_save`) with the host's save
/// reading: the saves listed again with the hero's class where `refresh`, then the save opened and its hero put on
/// creation's hero, the looks alone where `appearance_only`. True where the hero was imported.
fn import_hero_from_save(
    saves: &mut paragon_core::gui::views::SaveView,
    members: &[Member],
    party_hero: u32,
    world: &mut paragon_core::world::World,
    asked: HeroImport,
    install: &paragon_assets::Index,
    talks: &Talks,
) -> bool {
    let HeroImport {
        hero,
        save,
        refresh,
        appearance_only,
    } = asked;
    let class_id = members
        .iter()
        .find(|m| m.id == party_hero)
        .and_then(|m| m.attributes.get(&paragon_core::game::abilities::gate::CURRENT_CLASS))
        .map_or(0, |a| a.1 as i32);
    let play_time = world.play_time();
    saves.import_hero_from_save(
        hero,
        save,
        refresh,
        |saves| crate::ui::saves::list_saves(saves, class_id, play_time, install, talks),
        |entry| {
            let save = crate::save::savegame::open(&entry.load)
                .map_err(|e| warn!("character creation: import: {e}"))
                .ok()?
                .save;
            crate::save::savegame::world_restore::import_hero(world, install, talks, &save, appearance_only).then(
                || {
                    let name = world
                        .get(world.hero())
                        .and_then(|h| h.name.text.clone())
                        .unwrap_or_default();
                    // The save's folder name emptied (0x006D1A00), `CreateCharacterFolder` (0x00645FC0, the call at
                    // 0x006D1A11) names an unused one (`MakeNewHeroFolderName` 0x00645A60, 0x00645FFC): the one the
                    // save writer gives the hero's first save, which makes the folder itself (savewrite.rs).
                    crate::save::savewrite::make_new_hero_folder_name(
                        &paragon_assets::save::own_characters_dir(),
                        &name,
                    )
                },
            )
        },
    )
}

/// The front end's and character creation's messages. True where it was one.
pub(super) fn chargen_message(
    message: &str,
    state: &mut CharGenState,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let tokens: Vec<&str> = args.split_whitespace().collect();
    let select = name
        .strip_prefix("GUICharGen.")
        .and_then(SelectKind::from_name)
        .map(|kind| Select::parse(kind, &tokens));
    let shared = tree;
    let mut tree = shared.lock();
    // CharGenSelectGender/Race/Class/Specialization/Background `<creature> <old> <new> <update appearance>`
    // (0x00736760, 0x00736860, 0x007369F0, 0x00736B80, 0x00736C80): the steps of `Select::handle_message`. The events
    // run at once on the module with the message's creature as object 0. Then, only where the message's update flag is
    // set, the paper creature is rebuilt (the figure follows the hero, stage.rs) and the head's first preset loaded
    // (the sliders go back to it). Creation's screen always has its paperdoll.
    if let Some(select) = select {
        drop(tree);
        let module = world.module();
        for step in select.handle_message(module, true) {
            match step {
                SelectStep::DeliverNow(event) => {
                    let kind = event.kind;
                    if let Err(e) =
                        crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None)
                    {
                        warn!("character creation: event {kind}: {e}");
                    }
                }
                // `RebuildPaperCreature` (0x007356F0, core's `rebuild_paper_creature`): the screen's creature is the
                // tree's `chargen_creature`, and the save's head for the hero is the morph field a save keeps
                // (`HasSavedPlayerMorph` 0x007FEF20 over `hero_morph_bytes`).
                //
                // Left: the figure is made from the hero's look whenever that look changes (stage.rs, `keep_figure`),
                // not at the calls of `GUIPaperdoll::SetCreature` (0x007BC110). So where the exe keeps the paper
                // creature because the save holds a head, the figure here still takes the choice's look.
                SelectStep::RebuildPaperCreature(_) => {
                    use crate::creature::character::hero_morph_bytes;
                    use paragon_core::game_modes::chargen::gui_char_gen::has_saved_player_morph;
                    use paragon_core::game_modes::chargen::gui_char_gen::rebuild_paper_creature;
                    let creature = shared.lock().chargen_creature.is_some();
                    let saved = || has_saved_player_morph(Some(hero_morph_bytes().as_slice()));
                    let rebuilt = rebuild_paper_creature(true, creature, saved);
                    if !rebuilt {
                        debug!("character creation: the paper creature is kept (RebuildPaperCreature 0x007356F0)");
                    }
                }
                SelectStep::LoadHeadPreset => {
                    state.preset_at = 0.0;
                    let looks = Looks::of_hero(world);
                    appearance_sliders(state, looks, &mut shared.lock(), install, talks);
                }
            }
        }
        return true;
    }
    match name {
        // New Game (`LoadModule <movie> single player`, `GuiFSCommand::LoadModule` 0x0051B8D0, `load_module`): the
        // module is loaded and its start events sent (front_end below); its start script plays the intro, whose end
        // opens creation (StartCharGen). The load itself (`CClientExoApp::LoadModule` 0x005D95C0) is the single player
        // campaign's alone: no other module is made (scripting::world_of_campaign).
        //
        // Left: the add-in asked of is never enabled here. `AddInsManager::IsEnabled` (0x005EF260) reads the add-in
        // record's enabled byte (+0x15D), which the install's index does not give (its add-in records are a name and a
        // title), and the screen the branch pushes, NewGame (scene 0x3F, the add-in campaigns' choice), is one Paragon
        // has not: taking the branch would only leave the start menu with no way into a game. Should it be taken, the
        // message goes to its handler.
        "LoadModule" => {
            if tree.front_end == 0 {
                use paragon_core::gui::panels::messages::{LoadModuleStep, SINGLE_PLAYER_MODULE, load_module};
                let (movie, module) = args.split_once(' ').unwrap_or((args, ""));
                let module = match load_module(movie, module.trim(), |_| false) {
                    LoadModuleStep::PushGuiScreen(screen) => {
                        drop(tree);
                        // The message sent, 0x004D20C0 at 0x0051BA27.
                        let push = format!("PushGUIScreenMessage {screen}");
                        return screen_message(&push, shared, world, install, cache, talks);
                    }
                    LoadModuleStep::Load(module) => module,
                };
                if module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE) {
                    tree.front_end = 3;
                    tree.module_asked = true;
                    tree.full_screens.pop_all();
                    info!("front end: new game, the module loaded");
                } else {
                    warn!("front end: no campaign {module} but the single player one");
                }
            }
        }
        // The voice page's pick and audition. With the creation screen up and its paper creature made, `SetSoundSet
        // <name>` gives the paper creature that set without making it the default (`HandleMessage_SetSoundSetMessage`
        // 0x0060B9C0 → `ForScript_SetSoundSet(name, 0)` 0x006BD0E0), and `TestSoundSet <entry>` plays that entry of its
        // set, forced, at probability 1.0 (0x0060BA20 → `ForScript_PlaySoundSet` 0x006B5740); anywhere else both are
        // unhandled. The hero's own set is the script's, from CharGenSelectAppearanceAndSoundSet's event below. The
        // paper creature (the paperdoll's +0x5C attribute, +0x110 of the screen) is the hero, which the screen gives it
        // with `GUIPaperdoll::Refresh(hero, ...)` at 0x007384C4 and 0x00738785 (below; CHARGEN.md lists the callers).
        // The message's string (+4) is the set's name whole; with no paper creature the message is unhandled.
        "GUI.SetSoundSet" => {
            let hero = world.hero();
            let paper = world.get(hero).is_some().then_some(hero);
            let screen = tree.front_end == 1;
            return paragon_core::game_modes::chargen::sound_set_messages::handle_message_set_sound_set(
                world,
                screen,
                paper,
                args.trim(),
            );
        }
        "GUI.TestSoundSet" => {
            let hero = world.hero();
            let paper = world.get(hero).is_some().then_some(hero);
            let screen = tree.front_end == 1;
            let entry = tokens.first().and_then(|t| t.parse::<i32>().ok()).unwrap_or_default();
            return paragon_core::game_modes::chargen::sound_set_messages::handle_message_test_sound_set(
                world, screen, paper, entry,
            );
        }
        // `CharGenStartAppearanceScene <forward> <seeded>` (0x00739D20): whichever page it begins, the head is reset
        // (`CAppearance::ResetHead` 0x0074BA60, called at 0x00739E44, and the head saved before is forgotten,
        // `ClearPlayerCharMorph` 0x007FEED0 at 0x00739E4F) before the message's words are read (0x00739E54). Going
        // forward (the first word 1) with the second 0 the paperdoll loads its first head preset (`LoadHeadPreset(0)`,
        // 0x00739E7A), so the sliders go back to its values, and the portrait sliders to the Default row's camera;
        // otherwise the preset, the moved values and the portrait record stay (core's
        // `handle_message_char_gen_start_appearance_scene_message`). The sliders are made again either way (0x0073A0C6
        // on), from the editor as it then is.
        "GUICharGen.CharGenStartAppearanceScene" => {
            use paragon_core::game_modes::chargen::gui_char_gen::AppearanceSceneStep;
            let word = |at: usize| tokens.get(at).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            let mut begun_over = false;
            for step in
                paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_start_appearance_scene_message(
                    word(0),
                    word(1),
                )
            {
                match step {
                    AppearanceSceneStep::ResetHead => {
                        crate::creature::character::reset_head();
                        // `ResetHead`'s `SetMorphName("")` (0x0074BAC5) on the paperdoll's hero's appearance (+0x58,
                        // +0x7B0).
                        let hero = world.hero();
                        if let Some(h) = world.creature_mut(hero) {
                            h.morph_name = paragon_core::animation::character::set_morph_name("").to_owned();
                        }
                    }
                    AppearanceSceneStep::ClearPlayerCharMorph => crate::creature::character::clear_player_char_morph(),
                    // The portrait record's Default row camera is `paper_default`'s, which the sliders read as they are
                    // made.
                    AppearanceSceneStep::BeginOver => {
                        state.preset_at = 0.0;
                        begun_over = true;
                    }
                    AppearanceSceneStep::MakeSliders => {
                        // Not begun over, the editor and the portrait record stay as the page left them: the values the
                        // movie moved the sliders to are kept, read back as the sliders are made again, and the head is
                        // made from them again.
                        let kept: Vec<(String, String)> = if begun_over {
                            Vec::new()
                        } else {
                            tree.written
                                .iter()
                                .filter(|(path, _)| path.starts_with("GUICharGen.AppearanceSliders."))
                                .map(|(p, v)| (p.clone(), v.clone()))
                                .collect()
                        };
                        appearance_sliders(state, Looks::of_hero(world), &mut tree, install, talks);
                        tree.written.extend(kept);
                    }
                }
            }
        }
        // `CharGenResetCreature` (0x00738410, core's `handle_message_char_gen_reset_creature_message`), which the movie
        // sends as its first scene, the choice between a new hero and an imported one, starts (CharGen.as
        // StartScene_CharacterGeneration). The template is laid over the new hero here, with the install's script. The
        // screen's creature (+0xC0) is the world's hero; the paperdoll's refresh is the slider put back at 0 and the
        // sliders made again from that preset (the figure follows the hero's looks, stage.rs); `CharGenCreature` is
        // republished from the world's hero each frame (`chargen_creature` above), so its publication has nothing to
        // do.
        "GUICharGen.CharGenResetCreature" => {
            use paragon_core::game_modes::chargen::gui_char_gen::ResetCreatureStep;
            let steps = paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_reset_creature_message(
                world,
                |w, hero| {
                    let template = paragon_core::game::party::player::hero_template(None);
                    if !crate::scripting::hero_template_script(w, install, hero, &template) {
                        return false;
                    }
                    crate::ui::stage::dress_as_default_player(w, install, hero);
                    true
                },
            );
            for step in steps {
                match step {
                    ResetCreatureStep::ClearCharGenCreature => tree.chargen_creature = None,
                    ResetCreatureStep::RefreshPaperdoll(hero) => {
                        state.preset_at = 0.0;
                        appearance_sliders(state, Looks::of_hero(world), &mut tree, install, talks);
                        info!("character creation: the hero made again ({hero})");
                    }
                    ResetCreatureStep::SetCharGenCreature(_) => {}
                }
            }
        }
        // `ImportHero <hero> <save>` (HeroImportScene.as), as the import page is left with Import (0x007386B0, core's
        // `handle_message_import_hero_message`): the whole hero, the saves listed again. Creation's screen always has
        // its paperdoll, whose refresh keeps the preset (the figure follows the hero's looks, stage.rs);
        // `CharGenCreature` is republished from the world's hero each frame (`chargen_creature` above). A failed import
        // is unhandled.
        "GUICharGen.ImportHero" => {
            use paragon_core::game_modes::chargen::gui_char_gen::ImportHeroStep;
            let (hero, save) = hero_and_save(&tokens);
            let tree = &mut *tree;
            let import =
                paragon_core::game_modes::chargen::gui_char_gen::handle_message_import_hero_message(world, true, |w| {
                    let (saves, members, party_hero) = (&mut tree.saves, &tree.members, tree.hero);
                    let asked = HeroImport {
                        hero,
                        save,
                        refresh: true,
                        appearance_only: false,
                    };
                    import_hero_from_save(saves, members, party_hero, w, asked, install, talks)
                });
            for step in import.steps {
                match step {
                    ImportHeroStep::ClearCharGenCreature => tree.chargen_creature = None,
                    ImportHeroStep::RefreshPaperdoll(_) => {}
                    ImportHeroStep::SetCharGenCreature(imported) => {
                        info!("character creation: the hero imported from save {save} of hero {hero} ({imported})");
                    }
                }
            }
            return import.handled;
        }
        // `UpdateHeroAppearance <hero> <save> <refresh>` (HeroImportScene.as), as a hero or a save is picked
        // (0x00738550, core's `handle_message_update_hero_appearance_message`): the looks alone. The paperdoll's
        // refresh keeps the preset (the figure follows the hero's looks, stage.rs), and `CharGenCreature` is
        // republished from the world's hero each frame (`chargen_creature` above), so those two steps have nothing to
        // do here. A failed import is unhandled.
        "GUICharGen.UpdateHeroAppearance" => {
            use paragon_core::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
            let (hero, save) = hero_and_save(&tokens);
            let refresh_word = tokens.get(2).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            let tree = &mut *tree;
            let update = paragon_core::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message(
                world,
                refresh_word,
                |w, refresh| {
                    let (saves, members, party_hero) = (&mut tree.saves, &tree.members, tree.hero);
                    let asked = HeroImport {
                        hero,
                        save,
                        refresh,
                        appearance_only: true,
                    };
                    import_hero_from_save(saves, members, party_hero, w, asked, install, talks)
                },
            );
            for step in update.steps {
                match step {
                    UpdateHeroAppearanceStep::ClearCharGenCreature => tree.chargen_creature = None,
                    UpdateHeroAppearanceStep::RefreshPaperdoll(_) | UpdateHeroAppearanceStep::SetCharGenCreature(_) => {
                    }
                }
            }
            return update.handled;
        }
        // The screen's other events, each raised at once on the module with the hero as object 0, as the engine raises
        // them (AIMaster::DeliverNow; DAOLib dev/CHARGEN.md, "The events"): sys_chargen applies each to the hero, whose
        // tokens the pages read back (the attribute page shows `Attributes.<n>.Total` as the assignment changed it, the
        // skills' and the talents' lists come from FindAbilityChains over what the hero has learned). `CharGenStart
        // <creature> <mode>` (0x00736680, core's `handle_message_char_gen_start_message`): CHARGEN_START for the
        // message's creature, int 0 the mode. Creation's screen always has its paperdoll; its refresh of the source
        // creature is the figure's own following of the hero here (stage.rs), so that step has nothing to do.
        "GUICharGen.CharGenStart" => {
            use paragon_core::game_modes::chargen::gui_char_gen::CharGenStartStep;

            let creature = tokens.first().and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
            let mode = tokens.get(1).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            drop(tree);
            for step in paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_start_message(
                world, creature, mode, true,
            ) {
                if let CharGenStartStep::DeliverNow(event) = step {
                    let module = event.creator;
                    if let Err(e) =
                        crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None)
                    {
                        warn!("character creation: event 44: {e}");
                    }
                }
            }
        }
        // `CharGenAssignAttribute <creature> <attribute> <points>` (0x007FCD90, `AssignAttribute::handle_message`):
        // ASSIGN_ATTRIBUTES at once on the module, one per change, with the message's creature as object 0; the
        // paperdoll keeps the points for the character file (0x007B70C0).
        "GUICharGen.CharGenAssignAttribute" => {
            drop(tree);
            let assign = AssignAttribute::parse(&tokens);
            state.picks.assign_attribute(assign.attribute as u32, assign.points);
            let module = world.module();
            let event = assign.handle_message(module);
            let kind = event.kind;
            if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), module, event, None) {
                warn!("character creation: event {kind}: {e}");
            }
        }
        // `CharGenAssignAbility <creature> <ability> <specialization>` (0x007FCE60, `AssignAbility::handle_message`):
        // ASSIGN_ABILITIES at once on the module with the message's creature as object 0, the ability negative where it
        // is taken back; with no module nothing is raised and the message is not handled. The paperdoll keeps the
        // abilities for the character file (0x007B8900).
        "GUICharGen.CharGenAssignAbility" => {
            drop(tree);
            let assign = AssignAbility::parse(&tokens);
            state.picks.assign_ability(assign.ability);
            let module = world.module();
            let Some(event) = assign.handle_message(world) else {
                return false;
            };
            let kind = event.kind;
            if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), module, event, None) {
                warn!("character creation: event {kind}: {e}");
            }
        }
        // `CharGenSelectAppearanceAndSoundSet <creature> 0 <sound set>` (0x00736E10,
        // `handle_message_char_gen_select_appearance_and_sound_set`): SELECT_SOUNDSET at once on the module, object 0
        // the message's creature, string 0 the set; then the screen's paperdoll (always there) saves the portrait and
        // commits the head (`CommitHeadMorph` 0x00803000 at 0x00736EDA): the paper creature is the hero's figure
        // (stage.rs) and the paperdoll's hero the world's. The portrait's save (0x007FECF0) writes the save's hero
        // record, which a game made at creation has none of (a new game lets the `LoadedGame` go, savegame.rs), so it
        // writes nothing.
        "GUICharGen.CharGenSelectAppearanceAndSoundSet" => {
            drop(tree);
            let message = paragon_core::game_modes::chargen::gui_char_gen::SelectAppearanceAndSoundSet::parse(&tokens);
            let steps = paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_appearance_and_sound_set(
                world, &message, true,
            );
            for step in steps {
                match step {
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::DeliverNow(event) => {
                        let (kind, target) = (event.kind, event.target);
                        if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), target, *event, None) {
                            warn!("character creation: event {kind}: {e}");
                        }
                    }
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::SavePortraitSettingsToPlayerChar => {}
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::CommitHeadMorph => {
                        let hero = world.hero();
                        let hero = world.get(hero).map(|_| hero);
                        let looks = Looks::of_hero(world);
                        crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                            crate::creature::character::commit_head_morph(
                                f,
                                hero.is_some(),
                                || make_appearance_head(state, looks, &mut shared.lock(), install, talks),
                                hero,
                            );
                        });
                    }
                }
            }
        }
        // `CharGenSelectName <creature>` (0x00736F00, core's `handle_message_char_gen_select_name_message`): the name
        // the screen keeps (`GUICharGen.TempCharName`, which the movie writes first), "Hero" written back where it is
        // empty; SELECT_NAME for the message's creature; that creature made the party's hero.
        "GUICharGen.CharGenSelectName" => {
            use paragon_core::game_modes::chargen::gui_char_gen::SelectNameStep;

            let creature = tokens.first().and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
            let temp = tree.written.get(TEMP_CHAR_NAME).cloned().unwrap_or_default();
            drop(tree);
            for step in paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_name_message(
                world, creature, &temp,
            ) {
                match step {
                    SelectNameStep::WriteTempCharName(name) => {
                        shared.lock().written.insert(TEMP_CHAR_NAME.to_owned(), name);
                    }
                    SelectNameStep::DeliverNow(event) => {
                        let module = event.creator;
                        if let Err(e) =
                            crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None)
                        {
                            warn!("character creation: event 49: {e}");
                        }
                    }
                    SelectNameStep::SetHero(hero) => {
                        let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
                        paragon_core::game::party::names::set_hero(world, &data, hero);
                    }
                }
            }
        }
        // Creation's screen hidden (Quick Play's or Play's difficulty asked, CharGen.PromptDifficulty, or the review's
        // Play): the engine closes the movie, which is told so (`FinishSceneFromGame`, SceneManager.EndMovie), and the
        // movie's FinishScene sends CharGenEnd with its exit point when the player ended it (CharGen.bUserExit; DAOLib
        // dev/CHARGEN.md, "CharGenEnd's int 1"). The hide's handler (`HideFullScreenGUIMessage` 0x0060B2E0, core's
        // `handle_message_hide_full_screen_gui_message`) first finishes character creation's mode
        // (`FinishFullScreenGUIForMode` 0x0060B200, the CALL at 0x0060B2E3): the hero's folder is the save writer's,
        // made as it first saves (savewrite.rs), so it stands made here. Then every full-screen screen is popped:
        // creation's own, which is the front end here and not on the tree's stack, is told below.
        "GUI.HideFullScreenGUI" if tree.front_end == 1 => {
            tree.handle_message_hide_full_screen_gui_message(world, true);
            tree.invokes
                .push(Invoke::new("chargen", "_root", "FinishSceneFromGame"));
        }
        // `CharGenEnd <creature> 0 <exit point>` (CharGenEndMessage, 0x007FCA90): the end of creation, CHARGEN_END in
        // create mode with the movie's exit point (1 Quick Play, 2 every page), the events due drained, and
        // `CharGenCreature` cleared. Creation's screen is up, with its paperdoll.
        "GUICharGen.CharGenEnd" if tree.front_end == 1 => {
            // The message's three words as they are (+4, +8, +0xC), the movie's exit point among them.
            let end = paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEnd::parse(&tokens);
            drop(tree);
            // The screen's steps at their turn: the loading mode asked for (`SetGameMode(9, ..)` at 0x007FCB35, only
            // with a module and in mode 0) is the front end left for the game, and the token cleared last (0x007FCD5B).
            // The paperdoll's pictures of the hero (0x007FCD02) are the studio's to write, which has the portrait; the
            // hero's stats file (0x007FCD0D) follows them into the folder they name.
            let mut portrait_due = false;
            let mut stats_due = false;
            let host = |step: &paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep| {
                let mut tree = shared.lock();
                match step {
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::SetGameModeLoading => {
                        tree.front_end = FRONT_END_GAME;
                    }
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::UpdateCharacterPortrait => {
                        portrait_due = true;
                    }
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::WriteHeroStatsXml => {
                        stats_due = true;
                    }
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::ClearCharGenCreature => {
                        tree.chargen_creature = None;
                    }
                    _ => {}
                }
            };
            // Every choice was run as it was made: only the end is left.
            match crate::scripting::chargen::end_character(world, install, cache, Some(talks), &end, true, host) {
                Ok(_) => {
                    let looks = Looks::of_hero(world);
                    let class = world.property(
                        world.hero(),
                        paragon_core::game::abilities::gate::CURRENT_CLASS,
                        paragon_core::world::properties::PropertyValue::Total,
                    );
                    info!(
                        "front end: the hero made (race {}, class {class}, background {}, exit {})",
                        looks.race, looks.background, end.exit
                    );
                }
                Err(e) => warn!("front end: {e}"),
            }
            state.character_portrait_due |= portrait_due;
            state.hero_stats_due |= stats_due;
        }
        // `CharGenSaveInfo` (0x007371C0, core's `handle_message_char_gen_save_info_message`), the review page's Save:
        // the hero's folder and pictures are the studio's to make (portrait.rs's `char_gen_save_info`, which has the
        // game's hero folder), so the message is kept for it. Handled whatever comes of it (`MOV AL,1` at 0x0073742A).
        "GUICharGen.CharGenSaveInfo" => state.save_info_due = true,
        // `CharGenGoBack` (GameModeCharGen, 0x007192A0, core's `handle_message_char_gen_go_back_message`):
        // `CharGen.GoBack` on the creation movie, if it is up; handled either way.
        "GameModeCharGen.CharGenGoBack" | "CharGenGoBackMessage" => {
            use paragon_core::gui::views::{CHARGEN_MOVIE, handle_message_char_gen_go_back_message};
            let (invoke, handled) = handle_message_char_gen_go_back_message(tree.screen_open(CHARGEN_MOVIE));
            tree.invokes.extend(invoke);
            return handled;
        }
        // Creation's exit to the start menu: the game made again from the start (gui_saves::run_jobs).
        "GameModeController.ExitToStartMenu" | "GameModeController.ExitToStartMenuMessage" => {
            tree.to_start_menu = true;
        }
        _ => return false,
    }
    true
}
