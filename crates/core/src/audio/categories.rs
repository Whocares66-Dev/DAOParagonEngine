//! The categories' pauses and gains: `CContentRenderer_FMOD::SetCategory`, the game's pause, the party picker's.

use crate::gui::GameMode;

// --- The game's own category pauses -------------------------------------------------------------------------------------

/// The categories `CClientExoApp::SetPaused` (0x005D6740) holds in the GUI mode (mode 3): the speech, so a full-screen screen
/// is quiet of it (0x005D687B, 0x005D68B1, 0x005D68E3), and gives back at every unpause (0x005D6956, 0x005D698C, 0x005D69C2).
pub const PAUSE_SPEECH_CATEGORIES: [&str; 3] = ["VOambient", "VOconversation", "VOnarration"];

/// The categories `GameModePartyPicker::Enter` (0x0076CF40) holds, and `Leave` (0x0076BEC0) gives back: the ambience under the
/// picker's stage (0x0076C0B8, 0x0076C0F0, 0x0076CFD5, 0x0076D00B).
pub const PARTY_PICKER_CATEGORIES: [&str; 2] = ["ambient", "vfxamb_combat"];

/// The category a category sits under, below `master`'s own (`audio_categories.fev`: of `master`'s 20 children three have one
/// each, nothing is deeper), by lower-case name. `EventCategoryI::setPaused` (`fmod_event.dll` 0x10008D10) pauses the category's
/// own channel group, which was added under its parent's (0x10008555), so a pause reaches the children (that FMOD Ex's
/// `ChannelGroup::setPaused` holds the groups beneath is inferred, DAOLib dev/AUDIO.md).
pub fn parent_category(category: &str) -> Option<&'static str> {
    match category.to_ascii_lowercase().as_str() {
        "vfxamb_combat" => Some("vfxambient"),
        "rat_ambient" => Some("crambient_ss"),
        "dog_ambient" => Some("dog_main"),
        _ => None,
    }
}

/// The gain a category's voices take from the ducks standing, by lower-case category name (`CContentRenderer_FMOD::SetCategory`
/// 0x005C3A80): a duck on a named category is stored on it and, the same update, on each of its direct children and no
/// deeper (the child set at +0x2C, 0x005C3BF7; [`parent_category`] has the tree), the lesser gain standing (0x005C3BB3); a duck
/// with no category name is stored on every category (the empty-name walk, 0x005C3A90, under [`ALL_CATEGORIES`]).
/// `ducks` is what [`set_category`] stored, where no named gain is above the empty name's.
pub fn duck_gain(category: &str, ducks: &std::collections::HashMap<String, f32>) -> f32 {
    let held = |name: &str| ducks.get(name).copied().unwrap_or(1.0);
    held(category)
        .min(parent_category(category).map_or(1.0, held))
        .min(held(ALL_CATEGORIES))
}

/// The name a duck gives for every category at once: the empty name `SetCategory` takes (the name's length at +0x14 zero,
/// 0x005C3A8C).
pub const ALL_CATEGORIES: &str = "";

/// `CContentRenderer_FMOD::SetCategory` (0x005C3A80), its gain (the category node's +0x20), into the frame's gains by
/// lower-case category name that [`duck_gain`] reads:
/// - a named category takes the gain only where it is below the one it holds (`TEST AH,0x5; JP` at 0x005C3BB3 keeps the
///   held one, an equal one too). Its direct children take it by the same test (0x005C3C75); here they read it through
///   their parent in [`duck_gain`], which gives the same gain as they are written at no other time;
/// - the empty name ([`ALL_CATEGORIES`]) writes every category, whatever each holds (0x005C3AF1, no compare): what the
///   named ducks before it stored is gone, and the gain stands for every category until a named duck lowers one.
///
/// A category that holds nothing here holds what the last empty-name write gave, 1 before any.
///
/// Left: the options' volume (+0x24, written with no compare to the category and its children, 0x005C3BC3 and 0x005C3C85),
/// which `ApplyVolumeOptions` (0x005BC2F0) alone passes and [`voice_category_gain`](crate::audio::mixer::voice_category_gain) gives; the pitch (+0x28, the largest
/// magnitude kept, 0x005C3BF0), which no duck the game plays has ([`parse_duck_order`](crate::audio::ducking::parse_duck_order)); and the answer, false for a
/// name the category table lacks (0x005C3B7C), which no caller reads (0x005BD571): such a name is held here and no
/// voice reads it.
pub fn set_category(ducks: &mut std::collections::HashMap<String, f32>, name: &str, gain: f32) {
    if name == ALL_CATEGORIES {
        ducks.clear();
        ducks.insert(ALL_CATEGORIES.to_owned(), gain);
        return;
    }
    let every = ducks.get(ALL_CATEGORIES).copied().unwrap_or(1.0);
    let held = ducks.entry(name.to_owned()).or_insert(every);
    if gain < *held {
        *held = gain;
    }
}

/// Whether a category is paused given the categories paused by name (lower case): by its own pause or its parent's.
pub fn category_is_paused(category: &str, paused: impl Fn(&str) -> bool) -> bool {
    let lower = category.to_ascii_lowercase();
    paused(&lower) || parent_category(&lower).is_some_and(&paused)
}

/// What `SetPaused(paused)` does to the sound manager's categories when the game's pause flag really changes (a call that
/// changes nothing returns first, 0x005D6757): pausing in the GUI mode holds the speech categories, and unpausing, in any
/// mode, lets them go (the other modes play or stop the `OnGamePause` duck, which is the ducking's). The answer is the
/// categories and the flag given to `SoundManager::SetCategoryPaused` (0x005B7540), or none.
pub fn set_paused_categories(paused: bool, mode: GameMode) -> Option<(&'static [&'static str], bool)> {
    match (paused, mode) {
        (true, GameMode::Gui) => Some((&PAUSE_SPEECH_CATEGORIES, true)),
        (true, _) => None,
        (false, _) => Some((&PAUSE_SPEECH_CATEGORIES, false)),
    }
}

/// What a switch of the game mode does to the categories: `GameModePartyPicker::Enter` holds the ambience, `Leave` lets it go.
pub fn party_picker_categories(from: GameMode, to: GameMode) -> Option<(&'static [&'static str], bool)> {
    match (from == GameMode::PartyPicker, to == GameMode::PartyPicker) {
        (false, true) => Some((&PARTY_PICKER_CATEGORIES, true)),
        (true, false) => Some((&PARTY_PICKER_CATEGORIES, false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::ducking::Ducking;
    use crate::audio::ducking::parse_duck_order;

    /// Fixture: the gains a test's ducks hold.
    const NEAR_SILENT: f32 = 0.1;
    /// Fixture: a gain between the two.
    const MIDDLE_GAIN: f32 = 0.5;

    // CContentRenderer_FMOD::SetCategory 0x005C3A80: a named duck reaches the category and its direct children (0x005C3BF7),
    // not its parent or other categories; an empty name reaches every category (0x005C3A90).
    #[test]
    fn set_category_ducks_the_category_and_its_children_and_an_empty_name_all() {
        let ducks = |entries: &[(&str, f32)]| -> std::collections::HashMap<String, f32> {
            entries.iter().map(|&(n, g)| (n.to_owned(), g)).collect()
        };
        let parent = ducks(&[("vfxambient", NEAR_SILENT)]);
        assert_eq!(duck_gain("vfxambient", &parent), NEAR_SILENT);
        assert_eq!(duck_gain("vfxamb_combat", &parent), NEAR_SILENT);
        assert_eq!(duck_gain("music", &parent), 1.0);
        // A child's own duck does not reach its parent.
        let child = ducks(&[("vfxamb_combat", NEAR_SILENT)]);
        assert_eq!(duck_gain("vfxambient", &child), 1.0);
        // The lesser gain stands.
        let both = ducks(&[("vfxambient", MIDDLE_GAIN), ("vfxamb_combat", NEAR_SILENT)]);
        assert_eq!(duck_gain("vfxamb_combat", &both), NEAR_SILENT);
        assert_eq!(
            duck_gain("music", &ducks(&[(ALL_CATEGORIES, MIDDLE_GAIN)])),
            MIDDLE_GAIN
        );
    }

    // 0x005C3BA6..0x005C3BB8 (`TEST AH,0x5; JP`): a named category takes a gain only where it is below the one it holds,
    // so the smallest of several stands in either order.
    #[test]
    fn set_category_keeps_the_smaller_gain_of_a_named_category() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "music", 0.5);
        set_category(&mut ducks, "music", 0.75);
        assert_eq!(duck_gain("music", &ducks), 0.5);
        set_category(&mut ducks, "music", 0.5);
        assert_eq!(duck_gain("music", &ducks), 0.5);
        set_category(&mut ducks, "music", 0.25);
        assert_eq!(duck_gain("music", &ducks), 0.25);
        let mut other_way = std::collections::HashMap::new();
        set_category(&mut other_way, "music", 0.75);
        set_category(&mut other_way, "music", 0.5);
        assert_eq!(duck_gain("music", &other_way), 0.5);
    }

    // 0x005C3BF7..0x005C3C7A: the gain goes by the same test to each direct child (the set at +0x2C); a child's own duck
    // stays on the child.
    #[test]
    fn set_category_gives_a_named_gain_to_the_direct_children_by_the_same_test() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "vfxamb_combat", 0.5);
        set_category(&mut ducks, "vfxambient", 0.75);
        assert_eq!(
            duck_gain("vfxamb_combat", &ducks),
            0.5,
            "the child keeps its lower gain"
        );
        assert_eq!(
            duck_gain("vfxambient", &ducks),
            0.75,
            "the child's duck is not the parent's"
        );
        set_category(&mut ducks, "vfxambient", 0.25);
        assert_eq!(duck_gain("vfxamb_combat", &ducks), 0.25);
        assert_eq!(duck_gain("vfxambient", &ducks), 0.25);
    }

    // 0x005C3AF1..0x005C3AF3: the empty name writes every category with no compare: what was ducked lower comes up to it,
    // and the later of two such writes stands.
    #[test]
    fn set_category_of_the_empty_name_writes_every_category_whatever_it_holds() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "music", 0.25);
        set_category(&mut ducks, "vfxambient", 0.125);
        set_category(&mut ducks, ALL_CATEGORIES, 0.5);
        for category in ["music", "vfxambient", "vfxamb_combat", "ambient"] {
            assert_eq!(duck_gain(category, &ducks), 0.5, "{category}");
        }
        set_category(&mut ducks, ALL_CATEGORIES, 0.75);
        assert_eq!(duck_gain("music", &ducks), 0.75, "the later write, not the smaller");
        set_category(&mut ducks, ALL_CATEGORIES, 1.0);
        assert_eq!(duck_gain("vfxamb_combat", &ducks), 1.0);
    }

    // 0x005C3AF1 then 0x005C3BB3: after an empty-name write a named duck is compared with the gain that write gave.
    #[test]
    fn set_category_lowers_a_named_category_from_what_the_empty_name_gave() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, ALL_CATEGORIES, 0.5);
        set_category(&mut ducks, "music", 0.75);
        assert_eq!(duck_gain("music", &ducks), 0.5, "a gain above it changes nothing");
        set_category(&mut ducks, "music", 0.25);
        assert_eq!(duck_gain("music", &ducks), 0.25);
        assert_eq!(duck_gain("ambient", &ducks), 0.5, "the others keep the empty name's");
    }

    // 0x005C3B54..0x005C3CF1: only the named node and its child set are written.
    #[test]
    fn set_category_of_a_name_leaves_the_other_categories() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "ambient", 0.5);
        set_category(&mut ducks, "vfxamb_combat", 0.25);
        assert_eq!(duck_gain("ambient", &ducks), 0.5);
        assert_eq!(
            duck_gain("vfxambient", &ducks),
            1.0,
            "a child's duck does not reach its parent"
        );
        assert_eq!(duck_gain("rat_ambient", &ducks), 1.0);
        assert_eq!(duck_gain("music", &ducks), 1.0);
    }

    // SoundManager::UpdateDucking 0x005BD56C: the frame starts with the empty name at gain 1, then the ducks are stored
    // through SetCategory: a category ducked last frame and not this one is back at 1, and a parent's duck is its child's.
    #[test]
    fn a_frames_ducks_are_stored_from_every_category_at_1() {
        let mut d: Ducking<u32> = Ducking::default();
        d.start(7, || {
            vec![parse_duck_order("#duck:vfxambient,1000,0,1000,-60").unwrap()]
        });
        let gains = d.step(&[7], 0.5);
        assert_eq!(gains.get(ALL_CATEGORIES), Some(&1.0));
        assert_eq!(duck_gain("vfxambient", &gains), 0.5);
        assert_eq!(duck_gain("vfxamb_combat", &gains), 0.5);
        assert_eq!(duck_gain("music", &gains), 1.0);
        // Stopped: through the attack and the hold, then past the release.
        d.step(&[], 1.0);
        d.step(&[], 0.0);
        let gains = d.step(&[], 2.0);
        assert_eq!(duck_gain("vfxambient", &gains), 1.0);
    }
}

/// The sound manager's contracts, through core's public API only (DAOLib dev/AUDIO.md; the exe's addresses in each name).
/// A refactor that breaks one of these changes what is heard, so the test names the exe function it holds.
#[cfg(test)]
mod audio_tests {
    use crate::gui::GameMode;

    /// CClientExoApp::SetPaused 0x005D6740: pausing in the GUI mode holds the three speech categories, unpausing releases them in
    /// every mode, and pausing in any other mode holds none (it plays the OnGamePause duck instead).
    #[test]
    fn client_exo_app_set_paused_categories() {
        use crate::audio::categories::set_paused_categories;
        let speech = ["VOambient", "VOconversation", "VOnarration"];
        let (names, held) = set_paused_categories(true, GameMode::Gui).unwrap();
        assert_eq!((names, held), (&speech[..], true));
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
        ] {
            assert_eq!(set_paused_categories(true, mode), None);
            assert_eq!(set_paused_categories(false, mode), Some((&speech[..], false)));
        }
        assert_eq!(set_paused_categories(false, GameMode::Gui), Some((&speech[..], false)));
    }

    /// GameModePartyPicker::Enter 0x0076CF40 and Leave 0x0076BEC0: entering holds `ambient` and `vfxamb_combat`, leaving releases them.
    #[test]
    fn game_mode_party_picker_enter_and_leave_hold_the_ambience() {
        use crate::audio::categories::party_picker_categories;
        let held = ["ambient", "vfxamb_combat"];
        assert_eq!(
            party_picker_categories(GameMode::Explore, GameMode::PartyPicker),
            Some((&held[..], true))
        );
        assert_eq!(
            party_picker_categories(GameMode::PartyPicker, GameMode::Explore),
            Some((&held[..], false))
        );
        assert_eq!(party_picker_categories(GameMode::Explore, GameMode::Combat), None);
        assert_eq!(
            party_picker_categories(GameMode::PartyPicker, GameMode::PartyPicker),
            None
        );
    }

    /// GameModePartyPicker::Leave 0x0076BEC0: `SetCategoryPaused(.., false)` on `ambient` (0x0076C0B8) and `vfxamb_combat`
    /// (0x0076C0F0), whatever mode the picker gives way to; leaving any other mode does not touch them.
    #[test]
    fn game_mode_party_picker_leave_0x0076bec0_unpauses_the_ambience_for_any_next_mode() {
        use crate::audio::categories::PARTY_PICKER_CATEGORIES;
        use crate::audio::categories::party_picker_categories;
        assert_eq!(PARTY_PICKER_CATEGORIES, ["ambient", "vfxamb_combat"]);
        for next in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
        ] {
            assert_eq!(
                party_picker_categories(GameMode::PartyPicker, next),
                Some((&PARTY_PICKER_CATEGORIES[..], false))
            );
            assert_eq!(party_picker_categories(next, GameMode::Explore), None);
        }
    }

    /// EventCategoryI::setPaused (fmod_event.dll 0x10008D10) on a channel group under its parent's (0x10008555): a pause reaches
    /// the three categories that have a parent, and no others; the child's own pause is its own.
    #[test]
    fn event_category_set_paused_reaches_the_children() {
        use crate::audio::categories::category_is_paused;
        use crate::audio::categories::parent_category;
        for (child, parent) in [
            ("vfxamb_combat", "vfxambient"),
            ("rat_ambient", "CRambient_ss"),
            ("dog_ambient", "dog_main"),
        ] {
            assert_eq!(parent_category(child), Some(&parent.to_ascii_lowercase()[..]));
            let parent_lower = parent.to_ascii_lowercase();
            assert!(
                category_is_paused(child, |c| c == parent_lower),
                "{child} under {parent}"
            );
            assert!(
                !category_is_paused(parent, |c| c == child),
                "a child's pause does not reach its parent"
            );
            assert!(category_is_paused(child, |c| c == child));
        }
        assert_eq!(parent_category("ambient"), None);
        assert!(!category_is_paused("ambient", |c| c == "vfxambient"));
    }
}
