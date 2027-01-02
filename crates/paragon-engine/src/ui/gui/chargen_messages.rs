//! The front end's and character creation's messages: what creation has been given, the appearance's sliders
//! and head, the hero's import.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::ui::gui::screen_messages::screen_message_parts;

use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::{Select, SelectKind};
use paragon_core::game_modes::chargen::sound_set_messages;
use paragon_core::gui::tree::Invoke;

mod appearance;
mod events;
mod hero_import;

pub(super) use appearance::appearance_head;

/// A campaign chosen explicitly, after any New Game selection screen.
pub(crate) fn request_module(
    tree: &mut paragon_core::gui::tree::Tree,
    game: Option<&crate::world::level::GameDir>,
    module: &str,
) -> bool {
    let opens = match game {
        Some(game) => paragon_data::save::campaign::module_file_opens(&game.0, module),
        None => module.eq_ignore_ascii_case(paragon_core::gui::panels::messages::SINGLE_PLAYER_MODULE),
    };
    if opens {
        tree.requested_module = Some(module.to_owned());
        tree.front_end = 3;
        tree.module_asked = true;
        tree.full_screens.pop_all();
        info!(module, "campaign requested");
    }
    opens
}

/// What character creation has been given so far, by the movie's messages, until its end makes the hero (the engine's
/// GUICharGen sends each to the module as the CHARGEN_* events).
#[derive(Resource, Default)]
pub(crate) struct CharGenState {
    /// What character creation is working on (from `StartCharGen(creature, 0)`), falling back to the party hero.
    pub(crate) creature: Option<u32>,
    /// What the player has spent, as the paperdoll keeps it for the character file (0x007B70C0, 0x007B8900).
    picks: paragon_core::game_modes::chargen::Picks,
    /// The paper figure's own preview. Event 48 alone commits a voice to the hero.
    paper_voice: paragon_core::world::creature::records::Voice,
    /// chargenmorphcfg.xml's lists (the appearance sliders' ranges), read once.
    morph_config: Option<paragon_assets::MorphConfig>,
    /// The head preset the sliders stand on: the Preset slider's value as the paperdoll keeps it (+0x298, 0x0080ACA8),
    /// whose whole part is its place in the race and gender's `heads` (0x0080AC50), and its file.
    preset_at: f32,
    preset: Vec<u8>,
    /// The editor is working on a character's own embedded recipe, even at preset index zero.
    seeded_head: bool,
    /// What the editor's reset and the preset's load add to it (`appearance::load_preset`), made as the preset is
    /// loaded.
    loaded: Vec<paragon_core::gui::panels::appearance::Edit>,
    /// The `(looks, preset_at)` that `tree.appearance.sliders` was built for, so no-op reloads can skip rebuilding.
    sliders_for: Option<(appearance::Looks, f32)>,
    /// What the head was last made from (the looks, preset, and moved sliders), so it is made again only on a change.
    head_made: Option<(appearance::Looks, f32, Vec<(u8, f32)>)>,
    /// Last failed head composition key and error message, used only to avoid repeating identical warnings every frame
    /// while still allowing retries without recording the failed state in `head_made`.
    last_head_error: Option<((appearance::Looks, f32, Vec<(u8, f32)>), String)>,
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
    /// which has the game's hero folder and the paperdoll's pictures, answers it (portrait.rs's `creation_files`).
    pub(crate) save_info_due: bool,
    /// The creation movie has begun creation (its `CharGenStart <creature> 0`, CharGen.as `StartScene`, handled) since
    /// the screen opened: its pages take choices from here on. The remote control's creation waits for it
    /// (`remote_hooks::create_hero`), so a choice is not undone by the start's `Chargen_InitializeCharacter`.
    pub(crate) movie_started: bool,
    /// Preserve the first handler failure for the remote caller draining these messages.
    pub(super) dispatch_error: Option<String>,
}

impl CharGenState {
    fn report_error(&mut self, message: String) {
        warn!("character creation: {message}");
        self.dispatch_error.get_or_insert(message);
    }

    fn ensure_morph_config(&mut self, install: &paragon_assets::Index) {
        self.morph_config.get_or_insert_with(|| {
            // Load (0x00802290) makes the lists even if the file is missing.
            let bytes = install.read("chargenmorphcfg.xml").unwrap_or_else(|e| {
                warn!("character creation: chargenmorphcfg.xml: {e}");
                Vec::new()
            });
            paragon_assets::MorphConfig::load(&bytes)
        });
    }

    pub(crate) const fn picks(&self) -> &paragon_core::game_modes::chargen::Picks {
        &self.picks
    }

    /// Builds the editable head preset recipe and preset filename for `WriteCharFile` (`.chr`), falling back to the
    /// race and gender's default preset when the appearance page has not loaded one yet.
    pub(crate) fn for_creature(creature: u32) -> Self {
        Self {
            creature: Some(creature),
            ..Self::default()
        }
    }

    pub(crate) fn head_recipe_and_preset(
        &self,
        install: &paragon_assets::Index,
        tree: &paragon_core::gui::tree::Tree,
        race: i32,
        gender: i32,
        background: i32,
    ) -> Option<(paragon_formats::head_preset::Preset, String)> {
        use paragon_core::game_modes::chargen::gui_char_gen::preset_name;
        use paragon_core::gui::panels::appearance as core_appearance;

        let loaded_config;
        let config = if let Some(config) = self.morph_config.as_ref() {
            config
        } else {
            let bytes = install.read("chargenmorphcfg.xml").unwrap_or_default();
            loaded_config = paragon_assets::MorphConfig::load(&bytes);
            &loaded_config
        };
        let rg = core_appearance::race_gender(race, gender);
        let head_name = preset_name(config.list("heads", rg), self.preset_at).to_owned();
        let fallback_bytes;
        let preset_bytes: &[u8] = if self.preset.is_empty() {
            if head_name.is_empty() {
                return None;
            }
            fallback_bytes = install.read(&head_name.to_ascii_lowercase()).ok()?;
            &fallback_bytes
        } else {
            &self.preset
        };
        let moved = core_appearance::moved(&tree.appearance.sliders);
        let head = crate::ui::appearance::HeadOf {
            config,
            race,
            gender,
            background,
            preset: preset_bytes,
            loaded: &self.loaded,
            sliders: &tree.appearance.sliders,
            moved: &moved,
        };
        let recipe = crate::ui::appearance::build_preset(&head).ok()?;
        Some((recipe, head_name))
    }

    #[cfg(any(feature = "remote", test))]
    pub(crate) fn preset_count(&mut self, install: &paragon_assets::Index, race: i32, gender: i32) -> usize {
        self.ensure_morph_config(install);
        let rg = paragon_core::gui::panels::appearance::race_gender(race, gender);
        self.morph_config
            .as_ref()
            .map_or(0, |config| config.list("heads", rg).len())
    }
}

/// The front end's and character creation's messages. True where it was one.
pub(super) fn chargen_message(
    message: &str,
    state: &mut CharGenState,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let mut words = args.split_whitespace();
    let tokens: [_; 4] = std::array::from_fn(|_| words.next().unwrap_or_default());
    let select = name
        .strip_prefix("GUICharGen.")
        .and_then(SelectKind::from_name)
        .map(|kind| Select::parse(kind, &tokens));
    let shared = tree;
    if let Some(select) = select {
        events::select(select, state, shared, world, install, cache, talks);
        return true;
    }
    if name.starts_with("Paperdoll.") {
        let folder = paragon_assets::profile_folder().map(|dir| dir.join("Pre-release Characters"));
        return match name {
            "Paperdoll.LoadSeededCharacters" => {
                paragon_data::seeded_characters::load(&mut shared.lock(), folder.as_deref());
                true
            }
            "Paperdoll.UpdatePaperDollFromSeededCharacter" => {
                let Some(index) = tokens[0].parse().ok() else {
                    return false;
                };
                events::update_seeded(index, folder.as_deref(), state, shared, world, install, cache, talks)
            }
            _ => false,
        };
    }
    let mut tree = shared.lock();

    match name {
        // New Game (`LoadModule <movie> <module>`, `GuiFSCommand::LoadModule` 0x0051B8D0, `load_module`):
        // - From `startmenu2` requesting `"single player"` while `DAO_PRC_EP_1` (Awakening) is enabled and wholly
        //   readable, pushes `Screen::NewGame` (0x3F) so the player can choose between Origins and Awakening.
        // - Otherwise validates the requested module via `module_file_opens` and schedules the campaign load.
        "LoadModule" => {
            if tree.front_end == 0 {
                use paragon_core::gui::panels::messages::{LoadModuleStep, load_module};
                let (movie, module) = args.split_once(' ').unwrap_or((args, ""));
                let addin_enabled = |uid: &str| {
                    tree.content
                        .installed
                        .iter()
                        .find(|e| e.uid.eq_ignore_ascii_case(uid))
                        .map_or_else(
                            || install.whole(uid),
                            |e| e.status && (!e.requires_authorization || e.authorized),
                        )
                };
                let module = match load_module(movie, module.trim(), addin_enabled) {
                    LoadModuleStep::PushGuiScreen(screen) => {
                        drop(tree);
                        // The message sent, 0x004D20C0 at 0x0051BA27.
                        return screen_message_parts(
                            "PushGUIScreenMessage",
                            screen,
                            shared,
                            world,
                            install,
                            cache,
                            talks,
                        );
                    }
                    LoadModuleStep::Load(module) => module,
                };
                if !request_module(&mut tree, world.ecs().get_resource(), &module) {
                    warn!(module, "campaign cannot be opened");
                }
            }
        }
        // The voice page targets the paper creature (0x0060B9C0, 0x0060BA20), a distinct copy
        // (0x007BC110). Previewing on the hero would make the script's SetSoundSet see the same
        // name and skip committing the default (0x006BD12D). A morph rebuild then loses the voice.
        "GUI.SetSoundSet" => {
            let paper = world.creature(world.hero()).map(|_| &mut state.paper_voice);
            return sound_set_messages::handle_message_set_sound_set(world, tree.front_end == 1, paper, args.trim());
        }
        "GUI.TestSoundSet" => {
            let paper = world.creature(world.hero()).map(|_| &state.paper_voice);
            let entry = tokens.first().and_then(|t| t.parse::<i32>().ok()).unwrap_or_default();
            return sound_set_messages::handle_message_test_sound_set(world, tree.front_end == 1, paper, entry);
        }

        // Creation's screen hidden (Quick Play's or Play's difficulty asked, CharGen.PromptDifficulty, or the review's
        // Play): the engine closes the movie, which is told so (`FinishSceneFromGame`, SceneManager.EndMovie), and the
        // movie's FinishScene sends CharGenEnd with its exit point when the player ended it (CharGen.bUserExit; DAOLib
        // dev/CHARGEN.md, "CharGenEnd's int 1"). The hide's handler (`HideFullScreenGUIMessage` 0x0060B2E0, core's
        // `handle_message_hide_full_screen_gui_message`) first finishes character creation's mode
        // (`FinishFullScreenGUIForMode` 0x0060B200, the CALL at 0x0060B2E3): the hero's folder is the save writer's,
        // made as it first saves (savewrite.rs), so it stands made here. Then every full-screen screen is popped:
        // creation's own, which is the front end here and not on the tree's stack, is told below.
        "GUI.HideFullScreenGUI" | "GUI.HideFullScreenGUIMessage" | "HideFullScreenGUI" | "HideFullScreenGUIMessage"
            if tree.front_end == 1 =>
        {
            sound_set_messages::release_paper_voice(world, &mut state.paper_voice);
            tree.handle_message_hide_full_screen_gui_message(world, true);
            tree.invokes
                .push(Invoke::new("chargen", "_root", "FinishSceneFromGame"));
        }

        // `CharGenSaveInfo` (0x007371C0, core's `handle_message_char_gen_save_info_message`), the review page's Save:
        // the hero's folder and pictures are the studio's to make (portrait.rs's `creation_files`, which has the
        // game's hero folder), so the message is kept for it. Handled whatever comes of it (`MOV AL,1` at 0x0073742A).
        "GUICharGen.CharGenSaveInfo" => state.save_info_due = true,
        // Console `gp_chargen.gfx` (`CharGen.UseDefaultCharacter` / Quick Play) sends `CharGenScreenshotsAndComplete`
        // to save character info/portraits and complete character creation in one step.
        "GUICharGen.CharGenScreenshotsAndComplete" => {
            state.save_info_due = true;
            if tree.front_end == 1 {
                sound_set_messages::release_paper_voice(world, &mut state.paper_voice);
                tree.handle_message_hide_full_screen_gui_message(world, true);
                tree.invokes
                    .push(Invoke::new("chargen", "_root", "FinishSceneFromGame"));
            }
        }
        // `CharGenGoBack` (GameModeCharGen, 0x007192A0, core's `handle_message_char_gen_go_back_message`):
        // `CharGen.GoBack` on the creation movie, if it is up; handled either way.
        "GameModeCharGen.CharGenGoBack" | "CharGenGoBackMessage" => {
            use paragon_core::gui::views::{CHARGEN_MOVIE, handle_message_char_gen_go_back_message};
            let (invoke, handled) = handle_message_char_gen_go_back_message(tree.screen_open(CHARGEN_MOVIE));
            tree.invokes.extend(invoke);
            return handled;
        }
        // Creation's exit to the start menu: the game made again from the start (gui_saves::run_jobs).
        "GameModeController.ExitToStartMenu"
        | "GameModeController.ExitToStartMenuMessage"
        | "GameModeController.ShutDownToStartMenuMessage" => {
            sound_set_messages::release_paper_voice(world, &mut state.paper_voice);
            tree.to_start_menu = true;
        }

        // `GUICharGen::HandleMessage_CharGenUpdateBeardMessage` (0x00737050): hides/enables Mouth and Jaw/Cheeks
        // slider groups (indices 5 and 6) whenever the Beard slider exceeds `1e-6`.
        "GUICharGen.CharGenUpdateBeard" | "GUICharGen.CharGenUpdateBeardMessage" => {
            let moved = paragon_core::gui::panels::appearance::moved(&tree.appearance.sliders);
            tree.appearance.beard = paragon_core::gui::panels::appearance::bearded(&tree.appearance.sliders, &moved);
        }

        "GUICharGen.ImportHero"
        | "GUICharGen.UpdateHeroAppearance"
        | "SaveLoad.HeroHighlighted"
        | "SaveLoad.SaveHighlighted" => {
            return hero_import::import_message(name, &tokens, state, &mut tree, world, install, talks);
        }
        "GUICharGen.CharGenStartAppearanceScene" | "GUICharGen.CharGenResetCreature" => {
            return appearance::appearance_message(name, &tokens, state, &mut tree, world, install, talks);
        }
        _ => return events::event_message(name, &tokens, state, shared, tree, world, install, cache, talks),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::gui::screen_messages::screen_message;
    use paragon_core::gui::full_screen::Screen;
    use paragon_formats::addins::AddInRecord;

    fn make_temp_install(tag: &str, ep1_enabled_in_xml: bool) -> (std::path::PathBuf, paragon_assets::Index) {
        let root = std::env::temp_dir().join(format!("paragon-chargen-loadmod-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let sp_cif = game.join("modules/single player/singleplayer.cif");
        std::fs::create_dir_all(sp_cif.parent().unwrap()).unwrap();
        std::fs::write(&sp_cif, b"GFF ").unwrap();

        let ep1_cif = game.join("Addins/dao_prc_ep_1/module/dao_prc_ep_1.cif");
        std::fs::create_dir_all(ep1_cif.parent().unwrap()).unwrap();
        std::fs::write(&ep1_cif, b"GFF ").unwrap();

        let lel_cif = game.join("Addins/dao_prc_lel/module/dao_prc_lel.cif");
        std::fs::create_dir_all(lel_cif.parent().unwrap()).unwrap();
        std::fs::write(&lel_cif, b"GFF ").unwrap();

        let userdocs = game.join("__support/userdocs");
        std::fs::create_dir_all(&userdocs).unwrap();
        std::fs::write(
            userdocs.join("AddIns.xml"),
            format!(
                r#"<AddInsList>
  <AddInItem UID="DAO_PRC_EP_1" Name="PRC_EP1" ExtendedModuleUID="" Priority="110" Enabled="{}" Format="1">
    <Title DefaultText="Dragon Age: Awakening"/><Type>2</Type>
  </AddInItem>
  <AddInItem UID="DAO_PRC_LEL" Name="PRC_LEL" ExtendedModuleUID="" Priority="120" Enabled="1" Format="1">
    <Title DefaultText="Leliana's Song"/><Type>2</Type>
  </AddInItem>
</AddInsList>"#,
                u8::from(ep1_enabled_in_xml),
            ),
        )
        .unwrap();

        let install = paragon_assets::Index::build(&game, None, None).unwrap();
        (root, install)
    }

    #[test]
    fn new_game_pushes_new_game_screen_when_awakening_enabled_and_launches_directly_when_disabled() {
        let (root, install) = make_temp_install("ep1-on", true);
        let game = root.join("game");
        assert!(install.whole("DAO_PRC_EP_1"));

        let mut world = paragon_core::world::World::default();
        world.ecs_mut().insert_resource(crate::world::level::GameDir(game));
        let tree = SharedTree::default();
        tree.lock().content.refresh_offline(
            &[AddInRecord {
                uid: "DAO_PRC_EP_1".into(),
                title: "Dragon Age: Awakening".into(),
                kind: 2,
                enabled: true,
                authorized: true,
                ..AddInRecord::default()
            }],
            &[],
        );
        let mut state = CharGenState::default();
        let cache = crate::scripting::ScriptCache::default();
        let talks = Talks::default();

        // Start menu New Game while DAO_PRC_EP_1 is enabled -> pushes Screen::NewGame (0x3F), does not load yet.
        assert!(chargen_message(
            "LoadModule startmenu2 single player",
            &mut state,
            &tree,
            &mut world,
            &install,
            &cache,
            &talks,
        ));
        {
            let t = tree.lock();
            assert_eq!(t.front_end, 0);
            assert!(!t.module_asked);
            assert!(t.up(Screen::NewGame));
            assert!(t.screen_open("newgame"));
        }

        // Closing NewGame via GUI.HideGUIScreen NewGame returns cleanly to startmenu2.
        assert!(screen_message(
            "GUI.HideGUIScreen NewGame",
            &tree,
            &mut world,
            &install,
            &cache,
            &talks,
        ));
        {
            let t = tree.lock();
            assert!(!t.up(Screen::NewGame));
            assert!(!t.screen_open("newgame"));
            assert!(t.screen_open("startmenu2"));
        }

        // Disabling DAO_PRC_EP_1 in content state makes startmenu2 New Game launch single player directly.
        tree.lock().content.set_add_in_enabled(0, false);
        assert!(chargen_message(
            "LoadModule startmenu2 single player",
            &mut state,
            &tree,
            &mut world,
            &install,
            &cache,
            &talks,
        ));
        {
            let t = tree.lock();
            assert_eq!(t.front_end, 3);
            assert!(t.module_asked);
            assert_eq!(t.requested_module.as_deref(), Some("single player"));
            assert!(!t.up(Screen::NewGame));
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_module_accepts_valid_campaigns_and_rejects_nonexistent_modules() {
        let (root, install) = make_temp_install("campaigns", true);
        let game = root.join("game");
        let mut world = paragon_core::world::World::default();
        world.ecs_mut().insert_resource(crate::world::level::GameDir(game));
        let mut state = CharGenState::default();
        let cache = crate::scripting::ScriptCache::default();
        let talks = Talks::default();

        for (movie, module) in [
            ("newgame", "single player"),
            ("newgame", "DAO_PRC_EP_1"),
            ("startmenu2", "DAO_PRC_LEL"),
            ("startmenu2", "Single Player"),
        ] {
            let tree = SharedTree::default();
            // For "startmenu2 Single Player", keep DAO_PRC_EP_1 disabled in content so it tests direct load.
            if movie == "startmenu2" && module.eq_ignore_ascii_case("single player") {
                tree.lock().content.refresh_offline(
                    &[AddInRecord {
                        uid: "DAO_PRC_EP_1".into(),
                        enabled: false,
                        ..AddInRecord::default()
                    }],
                    &[],
                );
            }
            assert!(chargen_message(
                &format!("LoadModule {movie} {module}"),
                &mut state,
                &tree,
                &mut world,
                &install,
                &cache,
                &talks,
            ));
            let t = tree.lock();
            assert_eq!(t.front_end, 3, "{movie} {module}");
            assert!(t.module_asked, "{movie} {module}");
            assert_eq!(t.requested_module.as_deref(), Some(module));
        }

        // Nonexistent module is rejected without leaving the start menu.
        let tree = SharedTree::default();
        assert!(chargen_message(
            "LoadModule startmenu2 DAO_NO_SUCH_CAMPAIGN",
            &mut state,
            &tree,
            &mut world,
            &install,
            &cache,
            &talks,
        ));
        let t = tree.lock();
        assert_eq!(t.front_end, 0);
        assert!(!t.module_asked);
        assert_eq!(t.requested_module, None);

        let _ = std::fs::remove_dir_all(&root);
    }
}
