//! The game mode: the mode controller's current mode (`GameModeController`, `app+0x114`), numbered as script.ldf's
//! `GM_*` constants number it (DAOLib dev/script_commands/game_modes.md, dev/TURN_BASED.md "The game mode's change").
//!
//! A script sees and asks for the mode as an int (GetGameMode 529, SetGameMode 530, `EVENT_TYPE_GAMEMODE_CHANGE`'s ints);
//! those edges convert with `as i32` and [`GameMode::try_from`]. Everything else holds the variant.

/// A game mode, `#[repr(i32)]` with script.ldf's numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GameMode {
    /// `GM_INVALID`: no mode; GetGameMode's answer with no current mode object, and the mode left before any switch.
    Invalid = -1,
    /// `GM_EXPLORE`: the mode a new world starts in.
    #[default]
    Explore = 0,
    /// `GM_COMBAT`.
    Combat = 1,
    /// `GM_DEAD`: the party is dead (`GameModeDead`, the death screen).
    Dead = 2,
    /// `GM_GUI`: a full-screen screen (`GameModeGUI`).
    Gui = 3,
    /// `GM_DIALOG`: a conversation (`GameModeDialog`), a stack mode that takes no request until it is over.
    Dialog = 4,
    /// `GM_CUTSCENE`: a script's cutscene (`GameModeCutscene`), the one mode that holds the world.
    Cutscene = 5,
    /// `GM_FLYCAM`.
    FlyCam = 6,
    /// `GM_FIXED`.
    Fixed = 7,
    /// `GM_PREGAME`: the start menu (`GameModePregame`).
    Pregame = 8,
    /// `GM_LOADING`: a load, a save or an area transition (`GameModeLoading`).
    Loading = 9,
    /// `GM_MOVIE`: a movie playing (`GameModeMovie`).
    Movie = 10,
    /// `GM_CHARGEN`: character creation and the level-up screen (`GameModeCharGen`).
    CharGen = 11,
    /// `GM_PARTYPICKER`: the party picker (`GameModePartyPicker`).
    PartyPicker = 12,
}

impl GameMode {
    /// Every mode, in script.ldf's order.
    const ALL: [GameMode; 14] = [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ];

    /// A base mode: Explore, Combat, Dead, FlyCam or Fixed (slot 10 of the mode's vftable answers true), whose request the
    /// controller files in its base slot (+0x8C) rather than on its stack (DAOLib dev/TURN_BASED.md); the others are stacked.
    pub fn is_base(self) -> bool {
        matches!(
            self,
            Self::Explore | Self::Combat | Self::Dead | Self::FlyCam | Self::Fixed
        )
    }

    /// Explore or combat: the modes the game itself runs in (perception, the party's follow, the aim, the cursor, the
    /// game's own keys); not a conversation, a cutscene, a movie, a screen or the start menu.
    pub fn is_explore_or_combat(self) -> bool {
        matches!(self, Self::Explore | Self::Combat)
    }

    /// A conversation or a script's cutscene: the modes the conversation's scene is up in, which most screens wait out.
    pub fn is_dialog_or_cutscene(self) -> bool {
        matches!(self, Self::Dialog | Self::Cutscene)
    }
}

impl TryFrom<i32> for GameMode {
    type Error = i32;

    /// A script's mode number as its variant; a number script.ldf does not name is given back.
    fn try_from(mode: i32) -> Result<Self, i32> {
        Self::ALL.into_iter().find(|m| *m as i32 == mode).ok_or(mode)
    }
}

impl From<GameMode> for i32 {
    fn from(mode: GameMode) -> i32 {
        mode as i32
    }
}

#[cfg(test)]
mod tests {
    use super::GameMode;

    #[test]
    fn a_mode_goes_to_its_number_and_back() {
        for (n, mode) in (-1..=12).zip(GameMode::ALL) {
            assert_eq!(mode as i32, n);
            assert_eq!(i32::from(mode), n);
            assert_eq!(GameMode::try_from(n), Ok(mode));
        }
        assert_eq!(GameMode::try_from(13), Err(13));
        assert_eq!(GameMode::try_from(-2), Err(-2));
        assert_eq!(GameMode::default(), GameMode::Explore);
    }
}
