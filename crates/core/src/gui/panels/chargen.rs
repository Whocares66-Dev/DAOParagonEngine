//! Character creation and the level-up as their movies read them: the creature worked on (`CharGenCreature`, filed by
//! `STARTCHARGEN` for creation and for the level-up's creature), the creation scene's own attributes (`GUICharGen`: the
//! appearance page, the import switch, `CharCreatorRunning`) and the paperdoll's (`Paperdoll`, `RegisterTokens`
//! 0x007BD030). The ability lists of both (`Stats.SkillChains`, `SpellChains`, `TalentChains`) are the ones
//! `FindAbilityChains` made last; making them tells every observer of a member (lists.rs).

use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;

/// The front end's value while character creation is up (`Tree::front_end`).
const IN_CREATION: u8 = 1;

impl Tree {
    /// A path below the creature the level-up works on, while the level-up is up; none otherwise.
    pub(crate) fn level_up_creature_path(&self, path: &str) -> Option<Option<String>> {
        if !self.up(Screen::LevelUp) {
            return None;
        }
        let tail = path.strip_prefix("CharGenCreature.")?;
        let parts: Vec<&str> = tail.split('.').collect();
        let Some(at) = self.members.iter().position(|m| m.id == self.levelup) else {
            return Some(None);
        };
        Some(match parts.as_slice() {
            [
                "Stats",
                list @ ("SkillChains" | "SpellChains" | "TalentChains"),
                n,
                rest @ ..,
            ] => n
                .parse()
                .ok()
                .and_then(|n| self.chain(list, n))
                .and_then(|c| c.field(rest)),
            ["ID"] => Some(self.levelup.to_string()),
            rest => self.member(at, rest),
        })
    }

    /// A path below the creature being made, under either of its names (`CharGenCreature`, or the screen's
    /// `GUI.SelectedChar` while creation is up); none outside creation, or before its creature is read for a path
    /// beyond its ID, race, class and background.
    pub(crate) fn creation_creature_path(&self, path: &str) -> Option<Option<String>> {
        if self.front_end != IN_CREATION {
            return None;
        }
        let tail = path
            .strip_prefix("CharGenCreature.")
            .or_else(|| path.strip_prefix("GUI.SelectedChar."))?;
        // Its race, and its class (property 27) and background (property 37) as the creation movie asks them for the
        // background defaults' row (CreatureUtils.BackgroundDefaultsIndex).
        match tail {
            "Stats.Race" => return Some(Some(self.chargen_race.to_string())),
            "Attributes.27.Total" => return Some(Some(self.chargen_class.to_string())),
            "Attributes.37.Total" => return Some(Some(self.chargen_background.to_string())),
            // The ID every page's message carries (CharGen.as observes `CharGenCreature.ID` for CharGen.CreatureID; the
            // game answers the hero's, 130 in a new game, read through Eluvian), so FindAbilityChains and the assignments
            // name the hero. It is there before the hero's first reading (the movie's CharGen.StartScene observes it on
            // its first frame).
            "ID" => return Some(Some(self.hero.to_string())),
            _ => {}
        }
        let m = self.chargen_creature.as_ref()?;
        let parts: Vec<&str> = tail.split('.').collect();
        Some(match parts.as_slice() {
            // The lists FindAbilityChains made for it, as the level-up's.
            [
                "Stats",
                list @ ("SkillChains" | "SpellChains" | "TalentChains"),
                n,
                rest @ ..,
            ] => n
                .parse()
                .ok()
                .and_then(|n| self.chain(list, n))
                .and_then(|c| c.field(rest)),
            rest => self.member_fields(m, false, rest),
        })
    }

    /// A path below `CharGenCreature` outside creation and the level-up: its ID and race.
    pub(crate) fn chargen_creature_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["ID"] => Some("1".into()),
            ["Stats", "Race"] => Some(self.chargen_race.to_string()),
            _ => None,
        }
    }

    /// A path below `GUICharGen`.
    pub(crate) fn chargen_scene_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["ImportEnabled"] => Some(u8::from(self.chargen_import).to_string()),
            // GUICharGen's CharCreatorRunning (the bool attribute at +0xD8, registered at 0x0073B67F): made false by the
            // constructor (0x0073B50B) and written by nothing else: GUICharGen's own code reaches +0xD8 only in its
            // constructors and destructor, and no function but that constructor and DebugOptions' (0x006F8A80, its
            // `CharCreatorCharGen` option, 0x006F9304) names the token, so false in the game, as the running game
            // answers in a new game. The movie then offers Quick Play and Play, which ask the difficulty and end
            // creation (CharGen.PromptDifficulty), where true gave Done and Exit.
            ["CharCreatorRunning"] => Some("0".into()),
            _ => crate::gui::panels::appearance::get(&self.appearance, rest),
        }
    }

    /// A path below `Paperdoll`.
    pub(crate) fn paperdoll_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["CameraMode"] => Some(self.paperdoll.camera_mode.to_string()),
            ["PaperCreature", "Portrait"] => self.paperdoll.portrait.clone(),
            ["PaperCreature", "PortraitProperties", "PortraitTint"] => Some(self.paperdoll.tint.to_string()),
            // Whether the head has a tattoo (the dwarf commoner's prompt, AppearanceSoundSetScene.as:540): the token
            // SetTattoo (0x008039B0) writes, `value != 0` (RegisterTokens 0x007BD030 gives it the paperdoll's +0x154);
            // here the Tattoo slider's value as the movie left it, which is what the setter was given. The engine's
            // value is the last call's, and the editor's reset (0x00808040) does not clear it. The origin's first tattoo
            // (the Dalish elf's, the dwarf commoner's: `SetTattoo(1.0)` at 0x0080AAF7, entry 1 of the list at +0x2C4,
            // 0x008039B0) is the slider's first value, the place 0x00805F20 reads back for the entry the head wears.
            ["HasTattoo"] => {
                let at = self.appearance.sliders.iter().position(|s| s.id == TATTOO_SLIDER)?;
                let path = format!("GUICharGen.AppearanceSliders.{at}.Value");
                let value = self.written.get(&path).and_then(|v| v.parse::<f32>().ok());
                Some(u8::from(value.unwrap_or(self.appearance.sliders[at].value) != 0.0).to_string())
            }
            _ => None,
        }
    }

    /// How many members a chain list holds, under the creature of creation or the level-up, or the screens' creature
    /// while the skills' or the spells' screen is up; none for another path.
    pub(crate) fn chains_count(&self, path: &str) -> Option<usize> {
        let kind = match path {
            "CharGenCreature.Stats.TalentChains" => 1,
            "CharGenCreature.Stats.SpellChains" => 2,
            "CharGenCreature.Stats.SkillChains" => 3,
            "GUI.SelectedChar.Stats.TalentChains" if self.abilities_up() => 1,
            "GUI.SelectedChar.Stats.SpellChains" if self.abilities_up() => 2,
            "GUI.SelectedChar.Stats.SkillChains" if self.abilities_up() => 3,
            _ => return None,
        };
        Some(self.chains.get(&kind).map_or(0, Vec::len))
    }
}

/// The tattoo's slider id (DAOLib dev/CHARGEN.md's tables).
const TATTOO_SLIDER: u8 = 0x22;
