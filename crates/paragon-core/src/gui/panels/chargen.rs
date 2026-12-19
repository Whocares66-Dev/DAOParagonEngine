//! Character creation and the level-up as their movies read them: the creature worked on (`CharGenCreature`, filed by
//! `STARTCHARGEN` for creation and for the level-up's creature), the creation scene's own attributes (`GUICharGen`: the
//! appearance page, the import switch, `CharCreatorRunning`) and the paperdoll's (`Paperdoll`, `RegisterTokens`
//! 0x007BD030). The ability lists of both (`Stats.SkillChains`, `SpellChains`, `TalentChains`) are the ones
//! `FindAbilityChains` made last; making them tells every observer of a member (lists.rs).

use super::abilities::chain_field;
use super::appearance::{self, slider_value_path};
use super::openers::{flag, with_parts};
use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;
use crate::gui::tree::lists::chain_kind;

/// The front end's value while character creation is up (`Tree::front_end`).
const IN_CREATION: u8 = 1;

impl Tree {
    /// Level-up owns `CharGenCreature` while up. Creation also answers `GUI.SelectedChar`, falling through to the
    /// ordinary screen selection until its creature is available. Race, class and background come from the creature
    /// itself (0x00736760 to 0x00736C80 only raise the selection events).
    pub(crate) fn chargen_creature_path(&self, path: &str) -> Option<Option<String>> {
        let chargen = path.strip_prefix("CharGenCreature.");
        let (tail, member, selected) = if let Some(tail) = chargen
            && self.up(Screen::LevelUp)
        {
            let Some(member) = self.creature(self.levelup) else {
                return Some(None);
            };
            (tail, member, self.screens_creature() == Some(member.id))
        } else if self.front_end == IN_CREATION {
            let tail = chargen.or_else(|| path.strip_prefix("GUI.SelectedChar."))?;
            // CharGen.StartScene observes the hero's ID even before the first creature reading.
            if tail == "ID" {
                return Some(Some(self.hero.to_string()));
            }
            (tail, self.chargen_creature.as_ref()?, false)
        } else {
            return None;
        };
        Some(with_parts(tail, |parts| {
            if let ["Stats", list, rest @ ..] = parts
                && let Some(kind) = chain_kind(list)
            {
                return chain_field(self, kind, rest);
            }
            self.member_fields(member, selected, parts)
        }))
    }

    /// A path below `GUICharGen`.
    pub(crate) fn chargen_scene_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["ImportEnabled"] => Some(flag(self.chargen_import)),
            // GUICharGen's CharCreatorRunning (the bool attribute at +0xD8, registered at 0x0073B67F): made false by
            // the constructor (0x0073B50B) and written by nothing else: GUICharGen's own code reaches +0xD8 only in its
            // constructors and destructor, and no function but that constructor and DebugOptions' (0x006F8A80, its
            // `CharCreatorCharGen` option, 0x006F9304) names the token, so false in the game, as the running game
            // answers in a new game. The movie then offers Quick Play and Play, which ask the difficulty and end
            // creation (CharGen.PromptDifficulty), where true gave Done and Exit.
            ["CharCreatorRunning"] => Some("0".into()),
            _ => appearance::get(&self.appearance, rest),
        }
    }

    /// Set the paper creature's seven portrait sliders together (0x007BB3A0). The renderer and
    /// the appearance page read the same values as they do after moving each slider.
    pub fn set_seeded_portrait(&mut self, portrait: crate::game_modes::chargen::gui_paperdoll::PortraitRecord) {
        self.paperdoll.tint = portrait.background.round() as i32;
        let pose = crate::gui::portrait::Pose {
            pitch: portrait.pitch,
            rotation: portrait.yaw,
            distance: portrait.distance,
            x: -portrait.move_h,
            z: portrait.move_v,
            expression: portrait.expression,
            ..crate::gui::portrait::Pose::DEFAULT
        };
        for (at, slider) in self.appearance.sliders.iter().enumerate() {
            if let Some(value) = pose.slider_value(slider.id) {
                let value = if slider.id == crate::gui::portrait::BACKGROUND_SLIDER {
                    portrait.background
                } else {
                    value
                };
                self.written.insert(slider_value_path(at), value.to_string());
            }
        }
    }

    /// A path below `Paperdoll`.
    pub(crate) fn paperdoll_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["SeededCharacters"] => Some(String::new()),
            ["SeededCharacters", n, path @ ..] => {
                let character = self.paperdoll.seeded.get(n.parse::<usize>().ok()?)?;
                match path {
                    [list] if character.count(list).is_some() => Some(String::new()),
                    _ => character.get(path),
                }
            }
            ["CameraMode"] => Some(self.paperdoll.camera_mode.to_string()),
            ["PaperCreature", "Portrait"] => self.paperdoll.portrait.clone(),
            ["PaperCreature", "PortraitProperties", "PortraitTint"] => Some(self.paperdoll.tint.to_string()),
            // Whether the head has a tattoo (the dwarf commoner's prompt, AppearanceSoundSetScene.as:540): the token
            // SetTattoo (0x008039B0) writes, `value != 0` (RegisterTokens 0x007BD030 gives it the paperdoll's +0x154);
            // here the Tattoo slider's value as the movie left it, which is what the setter was given. The engine's
            // value is the last call's, and the editor's reset (0x00808040) does not clear it. The origin's first
            // tattoo (the Dalish elf's, the dwarf commoner's: `SetTattoo(1.0)` at 0x0080AAF7, entry 1 of the list at
            // +0x2C4, 0x008039B0) is the slider's first value, the place 0x00805F20 reads back for the entry the head
            // wears.
            ["HasTattoo"] => {
                let at = self
                    .appearance
                    .sliders
                    .iter()
                    .position(|s| s.id == appearance::TATTOO_SLIDER)?;
                let value = self
                    .written
                    .get(&slider_value_path(at))
                    .and_then(|v| v.parse::<f32>().ok());
                Some(flag(value.unwrap_or(self.appearance.sliders[at].value) != 0.0))
            }
            _ => None,
        }
    }

    /// How many members a chain list holds, under the creature of creation or the level-up, or the screens' creature
    /// while the skills' or the spells' screen is up; none for another path.
    pub(crate) fn chains_count(&self, path: &str) -> Option<usize> {
        let (creature, list) = path.split_once(".Stats.")?;
        let kind = chain_kind(list)?;
        if !(creature == "CharGenCreature" || (creature == "GUI.SelectedChar" && self.abilities_up())) {
            return None;
        }
        Some(self.chains.get(&kind).map_or(0, Vec::len))
    }
}
