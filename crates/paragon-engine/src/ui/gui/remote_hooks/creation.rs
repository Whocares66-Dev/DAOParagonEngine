//! The remote control's character creation (`paragon/chargen_create`): the open creation screen driven as a player drives it.
//! The creation movie's own messages and tree writes (chargen.gfx's scripts) are posted in its order with its words,
//! and each is delivered by the frame's drain (`dispatch`) before the next is posted, so the screen's own handlers make
//! the hero: the choices' events, the appearance page's head, the voice, the points, the name and the end. Nothing
//! makes the hero beside the screen.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::ui::gui::dispatch::deliver_posted;
use crate::ui::gui::movies::Movies;
use crate::ui::gui::{Messages, SharedTree};
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::Chargen;
use paragon_core::gui::full_screen::Screen;
use paragon_core::world::properties::PropertyValue;
use paragon_gui::player::ExternalValue;

/// The movie's exit point for Quick Play (CharGen.as `CHARGEN_EXIT_BASIC`): the appearance page's button, after which
/// sys_chargen levels the hero itself. Any other exit here is the spells page's Play (`CHARGEN_EXIT_ADVANCED`).
const EXIT_BASIC: i32 = 1;

/// The appearance page's head preset slider (`GUIPaperdoll`'s slider 0x28, DAOLib dev/CHARGEN.md "The appearance
/// scene"), whose value is the preset's place in the race and gender's `heads` list.
const PRESET_SLIDER: u8 = 0x28;

/// The creature's properties the movie reads for the background defaults' row (CreatureUtils.as
/// `BackgroundDefaultsIndex`: `Attributes.27.Total` the class, `Attributes.37.Total` the background).
const CLASS: i32 = 27;
const BACKGROUND: i32 = 37;

/// `background_defaults` (m2da 1001, CreatureUtils.as `DefaultFirstName`'s `TABLE_BACKGROUND_DEFAULTS`), its row race
/// × 1000 + class × 100 + background.
const BACKGROUND_DEFAULTS: i32 = 1001;

/// The popup layer's box up (PopupLayer.as `ShowDialogBox` keeps it, `ms_mcPopup`), read by its `_visible` (a clip is
/// no value the host can be given), and its first button, which takes it down and sends its callback (`ButtonInit`'s
/// `OnButtonAction`).
const POPUP_SHOWN: &str = "PopupLayer.ms_mcPopup._visible";
const POPUP_FIRST_BUTTON: &str = "PopupLayer.ms_mcPopup.Buttons_mc.Button1_mc";

/// One thing the player has the movies do to the engine: a message sent (`ExternalCommands.SendMessage`), a tree
/// attribute written (`SetValue`, `SetValueUnicode`), or the popup layer's box closed by its first button.
enum Step {
    Send(String),
    SetValue(String),
    SetValueUnicode(String),
    CloseBox,
}

/// The movie's final two messages must wait for both pictures of the selected figure.
/// Leaving the stage earlier would export the opening human male for every hero.
#[derive(Debug)]
pub(crate) struct Creation {
    pub(crate) hero: u32,
    head: String,
    exit: i32,
    messages: Vec<String>,
}

// Reopening the editor clears the saved morph, even when it reuses the same preview.
// Each newly composed preview has a unique name for the lifetime of this game.
fn committed_head(world: &World) -> Option<String> {
    let morphs = world.get_resource::<crate::creature::character::HeroMorphs>()?;
    if morphs.hero_morph_bytes().is_empty() {
        return None;
    }
    morphs.made_head()
}

impl Creation {
    pub(crate) fn finish(mut self, world: &mut World) -> Result<Vec<String>, String> {
        if committed_head(world).as_ref() != Some(&self.head) {
            return Err("character appearance changed during export".into());
        }
        for message in [
            "GUI.HideFullScreenGUI".to_owned(),
            format!("GUICharGen.CharGenEnd {} 0 {}", self.hero, self.exit),
        ] {
            super::send(world, &message);
            deliver_posted(world)?;
            self.messages.push(message);
        }
        Ok(self.messages)
    }
}

/// Drive RaceGenderScene, AppearanceSoundSetScene, then Quick Play or the advanced pages.
/// The dispatcher's GUICharGen handlers also record the paperdoll picks. There is no separate
/// Paperdoll assignment handler. The existing difficulty setting is left unchanged.
pub(crate) fn create_hero(world: &mut World, c: &Chargen, preset: u32) -> Result<Creation, String> {
    let tree = world.get_resource::<SharedTree>().ok_or("no interface")?.clone();
    if !world.contains_resource::<CharGenState>() || !world.contains_resource::<Messages>() {
        return Err("creation screen is unavailable".into());
    }
    deliver_posted(world)?;
    if tree.lock().front_end != 1 {
        return Err("character creation is not open (paragon/campaign starts it)".into());
    }
    if !world.get_resource::<CharGenState>().is_some_and(|s| s.movie_started) {
        return Err("the creation movie has not begun creation yet".into());
    }
    // Validate before dismissing the popup or changing any character choices.
    let install = world.get_resource::<Install>().ok_or("no game install")?.0.clone();
    let count = world
        .resource_mut::<CharGenState>()
        .preset_count(&install, c.race, c.gender);
    if preset as usize >= count {
        return Err(format!("head preset {preset} out of range ({count} available)"));
    }
    let voices = crate::scripting::chargen::sound_sets(&install, c.race, c.gender);
    let first = voices.first().ok_or("no player voices available")?;
    let sound_set = if c.sound_set.is_empty() {
        first
    } else {
        voices
            .iter()
            .find(|voice| voice.eq_ignore_ascii_case(&c.sound_set))
            .ok_or("soundSet is unavailable for this race and gender")?
    };
    let hero = rules::rules(world).hero();
    let mut made = Vec::new();
    let mut run = |world: &mut World, step: Step| {
        let posted = match step {
            Step::Send(message) => Some(message),
            Step::SetValue(args) => {
                made.push(format!("SetValue {args}"));
                tree.lock().set_value_in_world(rules::rules_mut(world), &args);
                None
            }
            Step::SetValueUnicode(args) => {
                made.push(format!("SetValueUnicode {args}"));
                tree.lock().set_value_unicode_in_world(rules::rules_mut(world), &args);
                None
            }
            Step::CloseBox => {
                if popup_up(world) {
                    let movie = Screen::PopupLayer.movie();
                    made.push(format!("{movie} {POPUP_FIRST_BUTTON}.SimulateButtonPush"));
                    super::invoke(world, movie, POPUP_FIRST_BUTTON, "SimulateButtonPush", &[]);
                }
                None
            }
        };
        if let Some(message) = posted {
            made.push(message.clone());
            world.resource::<Messages>().0.lock().unwrap().push(message);
        }
        deliver_posted(world)
    };

    // 0. The race page's box.
    run(world, Step::CloseBox)?;

    // 1. The race page.
    for (kind, choice) in [
        ("Gender", c.gender),
        ("Race", c.race),
        ("Class", c.class),
        ("Background", c.background),
    ] {
        run(
            world,
            Step::Send(format!("GUICharGen.CharGenSelect{kind} {hero} 0 {choice} 1")),
        )?;
    }

    // 2. The appearance page.
    for message in [
        "GUICharGen.CharGenStartAppearanceScene 1",
        "Paperdoll.SetCameraPreset 1",
        "Paperdoll.UpdatePortrait",
    ] {
        run(world, Step::Send(message.to_owned()))?;
    }
    run(world, Step::Send(format!("GUI.SetSoundSet {first}")))?;
    if sound_set != first {
        run(world, Step::Send(format!("GUI.SetSoundSet {sound_set}")))?;
    }
    if preset != 0 {
        let path = {
            let t = tree.lock();
            let at = t
                .appearance
                .sliders
                .iter()
                .position(|s| s.id == PRESET_SLIDER)
                .ok_or("the appearance page has no head preset slider")?;
            paragon_core::gui::panels::appearance::slider_value_path(at)
        };
        run(world, Step::SetValue(format!("{path} {preset}")))?;
    }

    // 3. Quick Play, or every page.
    let exit = c.exit_point();
    run(
        world,
        Step::Send(format!(
            "GUICharGen.CharGenSelectAppearanceAndSoundSet {hero} 0 {sound_set}"
        )),
    )?;
    let head = committed_head(world).ok_or("no head was saved for the selected appearance")?;
    if exit != EXIT_BASIC {
        run(world, Step::Send("Paperdoll.SetCameraPreset 0".to_owned()))?;
        for &(attribute, points) in &c.attributes {
            run(
                world,
                Step::Send(format!("GUICharGen.CharGenAssignAttribute {hero} {attribute} {points}")),
            )?;
        }
        for &ability in &c.abilities {
            run(
                world,
                Step::Send(format!("GUICharGen.CharGenAssignAbility {hero} {ability} 0")),
            )?;
        }
    }

    // 4. The name and the end.
    let name = if c.name.is_empty() {
        default_first_name(world, c.gender)
    } else {
        c.name.clone()
    };
    run(world, Step::SetValueUnicode(format!("GUICharGen.TempCharName {name}")))?;
    run(world, Step::Send(format!("GUICharGen.CharGenSelectName {hero}")))?;
    Ok(Creation {
        hero,
        head,
        exit,
        messages: made,
    })
}

/// Whether the popup layer's movie has a box up ([`POPUP_SHOWN`]).
fn popup_up(world: &mut World) -> bool {
    world.get_non_send::<Movies>().is_some()
        && super::with_movie(world, Screen::PopupLayer.movie(), |gui| {
            matches!(gui.get_variable(POPUP_SHOWN), ExternalValue::Bool(true))
        })
        .unwrap_or(false)
}

/// The name field's first text (AppearanceSoundSetScene.as `name_name_mc_init`, CreatureUtils.as `DefaultFirstName`):
/// the background defaults' row for the hero's race, class and background, its male or female default name's string.
fn default_first_name(world: &World, gender: i32) -> String {
    use paragon_data::tables::Tables;
    let rules = rules::rules(world);
    let hero = rules.hero();
    let race = rules.creature(hero).map_or(0, |c| c.identity.race);
    let total = |id| rules.property(hero, id, PropertyValue::Total) as i32;
    let row = race * 1000 + total(CLASS) * 100 + total(BACKGROUND);
    let column = if gender == 1 {
        "DefaultNameMale"
    } else {
        "DefaultNameFemale"
    };
    world
        .resource::<Install>()
        .0
        .worksheet_cell(BACKGROUND_DEFAULTS, row, column)
        .ok()
        .and_then(|cell| cell.number())
        .and_then(|id| world.get_resource::<Talks>()?.string(id as u32))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::character::HeroMorphs;
    use crate::scripting::chargen::chargen_tests::{chargen, deliver_queued, hero_of, made};
    use crate::scripting::{ScriptCache, refresh_script_host_now, world_of_campaign};

    fn open_screen(
        c: &Chargen,
        preset: u32,
        install: &std::sync::Arc<paragon_assets::Index>,
    ) -> (paragon_core::world::World, SharedTree) {
        let game = crate::test_support::game().unwrap();
        let mut rules_world = world_of_campaign(&game, install);
        let world = rules_world.ecs_mut();
        world.insert_resource(Install(install.clone()));
        world.insert_resource(ScriptCache::default());
        world.insert_resource(Talks::default());
        world.init_resource::<CharGenState>();
        world.init_resource::<crate::ui::saves::SaveJob>();
        world.init_resource::<Messages>();
        world.init_resource::<HeroMorphs>();
        world.init_resource::<crate::ui::stage::Stage>();
        world.init_resource::<Time<Real>>();
        let tree = SharedTree::default();
        world.insert_resource(tree.clone());
        refresh_script_host_now(world);

        // Refused with no screen, then with the screen up and its movie not begun.
        assert!(create_hero(world, c, preset).unwrap_err().contains("not open"));
        tree.lock().front_end = 1;
        assert!(create_hero(world, c, preset).unwrap_err().contains("not begun"));
        let hero = rules::rules(world).hero();
        super::super::send(world, &format!("GUICharGen.CharGenStart {hero} 0"));
        (rules_world, tree)
    }

    #[test]
    fn restarting_appearance_during_export_cancels_the_previous_request() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let c = chargen(2, 2, 3, 3, &[], &[]);
        let (mut rules, tree) = open_screen(&c, 1, &install);
        let world = rules.ecs_mut();
        let creation = create_hero(world, &c, 1).unwrap();
        super::super::send(world, "GUICharGen.CharGenStartAppearanceScene 1");
        deliver_posted(world).unwrap();
        assert!(world.resource::<HeroMorphs>().hero_morph_bytes().is_empty());
        assert!(creation.finish(world).is_err());
        assert_eq!(tree.lock().front_end, 1);
    }

    /// A campaign's world with the interface's resources, its creation screen opened as a new campaign opens it (the
    /// stage's opening, then the movie's `CharGenStart`), and the hero made there by [`create_hero`], what the end
    /// queued delivered.
    fn made_at_the_screen(
        c: &Chargen,
        preset: u32,
        install: &std::sync::Arc<paragon_assets::Index>,
    ) -> (paragon_core::world::World, SharedTree, Vec<String>) {
        let (mut rules_world, tree) = open_screen(c, preset, install);
        let world = rules_world.ecs_mut();
        assert!(create_hero(world, c, u32::MAX).unwrap_err().contains("out of range"));
        let creation = create_hero(world, c, preset).expect("made at the screen");
        assert_eq!(tree.lock().front_end, 1, "the stage stays open for the two renders");
        assert!(world.resource::<crate::ui::stage::Stage>().reportrait);
        let sent = creation.finish(world).unwrap();
        let cache = world.resource::<ScriptCache>().clone();
        deliver_queued(&mut rules_world, install, &cache);
        (rules_world, tree, sent)
    }

    #[test]
    fn a_handler_error_is_returned_to_the_remote_drain_once() {
        let mut world = World::new();
        world.init_resource::<Messages>();
        world.init_resource::<CharGenState>();
        world.resource_mut::<CharGenState>().dispatch_error = Some("failed script".into());
        assert_eq!(deliver_posted(&mut world).unwrap_err(), "failed script");
        deliver_posted(&mut world).unwrap();
    }

    /// The head the appearance page made last, its parts.
    fn head_parts(world: &paragon_core::world::World) -> Vec<String> {
        let morphs = world.ecs().resource::<HeroMorphs>();
        let name = morphs.made_head().expect("a head made at the appearance page");
        morphs.made_head_morph(&name).unwrap().parts
    }

    /// `paragon/chargen_create` makes the hero at the open creation screen by its movie's messages: a city elf woman rogue
    /// gets an elf woman's head and hair from the appearance page (made, and committed to the save's morph field), not
    /// the default player's human man's, and the scripts make of her what they make of the same choices: the same
    /// hero, the same origin start (CHARGEN_END's MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for her house).
    /// The head preset asked for is the one the head is made from, and the screen is closed at the end.
    #[test]
    fn the_remote_creation_makes_the_hero_through_the_screen() {
        let mut c = chargen(2, 2, 3, 3, &[], &[]);
        c.sound_set = "ss_pc_felf_exp".into();
        let Some((direct, install)) = made(&c) else { return };
        let (world, tree, sent) = made_at_the_screen(&c, 0, &install);
        let hero = world.hero();
        assert_eq!(
            sent,
            [
                format!("GUICharGen.CharGenSelectGender {hero} 0 2 1"),
                format!("GUICharGen.CharGenSelectRace {hero} 0 2 1"),
                format!("GUICharGen.CharGenSelectClass {hero} 0 3 1"),
                format!("GUICharGen.CharGenSelectBackground {hero} 0 3 1"),
                "GUICharGen.CharGenStartAppearanceScene 1".to_owned(),
                "Paperdoll.SetCameraPreset 1".to_owned(),
                "Paperdoll.UpdatePortrait".to_owned(),
                "GUI.SetSoundSet ss_pc_felf_wise".to_owned(),
                "GUI.SetSoundSet ss_pc_felf_exp".to_owned(),
                format!("GUICharGen.CharGenSelectAppearanceAndSoundSet {hero} 0 ss_pc_felf_exp"),
                "SetValueUnicode GUICharGen.TempCharName Tester".to_owned(),
                format!("GUICharGen.CharGenSelectName {hero}"),
                "GUI.HideFullScreenGUI".to_owned(),
                format!("GUICharGen.CharGenEnd {hero} 0 1"),
            ]
        );
        let parts = head_parts(&world);
        let named: Vec<_> = parts.iter().filter(|p| !p.is_empty()).collect();
        assert!(
            named.len() >= 3 && named.iter().all(|p| p.to_ascii_lowercase().starts_with("ef_")),
            "an elf woman's head, eyes and hair: {parts:?}"
        );
        assert!(
            !world.ecs().resource::<HeroMorphs>().hero_morph_bytes().is_empty(),
            "the head committed"
        );
        assert_eq!(hero_of(&world), hero_of(&direct));
        assert_eq!(
            world.area_transition_asked().map(|a| a.area.as_str()),
            Some("bec110ar_players_house")
        );
        let tree = tree.lock();
        assert!(
            tree.front_end != 1 && tree.chargen_creature.is_none(),
            "the screen closed"
        );
        drop(tree);

        let (other, _, _) = made_at_the_screen(&c, 1, &install);
        assert_ne!(head_parts(&other), parts, "the second preset's head");
    }

    #[test]
    fn advanced_creation_records_each_choice_once_and_uses_the_default_voice() {
        let mut c = chargen(3, 1, 2, 4, &[(4, 3), (3, 2)], &[100011, 10001, 10104]);
        let Some(install) = crate::test_support::install() else {
            return;
        };
        c.sound_set = crate::scripting::chargen::first_sound_set(&install, c.race, c.gender);
        let Some((direct, install)) = made(&c) else { return };
        c.sound_set.clear();
        let (world, _, sent) = made_at_the_screen(&c, 0, &install);
        assert_eq!(sent.iter().filter(|s| s.contains("CharGenAssign")).count(), 5);
        assert_eq!(hero_of(&world), hero_of(&direct));
        assert_eq!(
            world.area_transition_asked().map(|a| a.area.as_str()),
            Some("bhm500ar_tower_harrowing")
        );
    }
}
