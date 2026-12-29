//! The categories' pauses and gains: `CContentRenderer_FMOD::SetCategory`, the game's pause, the party picker's.

use paragon_types::GameMode;
use std::borrow::Cow;

// --- The game's own category pauses
// -------------------------------------------------------------------------------------

/// The categories `CClientExoApp::SetPaused` (0x005D6740) holds in the GUI mode (mode 3): the speech, so a full-screen
/// screen is quiet of it (0x005D687B, 0x005D68B1, 0x005D68E3), and gives back at every unpause (0x005D6956, 0x005D698C,
/// 0x005D69C2).
pub const PAUSE_SPEECH_CATEGORIES: [&str; 3] = ["VOambient", "VOconversation", "VOnarration"];

/// The categories `GameModePartyPicker::Enter` (0x0076CF40) holds, and `Leave` (0x0076BEC0) gives back: the ambience
/// under the picker's stage (0x0076C0B8, 0x0076C0F0, 0x0076CFD5, 0x0076D00B).
pub const PARTY_PICKER_CATEGORIES: [&str; 2] = ["ambient", "vfxamb_combat"];

/// The project's categories as `CContentRenderer_FMOD::AddCategory` (0x005C4980) keeps them for the renderer (the
/// category table, each node with its direct children at +0x2C), by lower-case name: each category's parent. Built from
/// the loaded `audio_categories` project, whatever its tree holds. `EventCategoryI::setPaused` (`fmod_event.dll`
/// 0x10008D10) pauses the category's own channel group, which was added under its parent's (0x10008555); `fmodex.dll`
/// `ChannelGroup::setPaused` (`0x10041e97` -> `ChannelGroupI::setPaused` `0x1000a88f..0x1000a8fd`) recurses over every
/// child channel group (`[edi + 0x28]`), so a pause reaches all descendant categories.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CategoryTree {
    parents: std::collections::HashMap<String, String>,
}

impl CategoryTree {
    /// `AddCategory` (0x005C4980) of `child` under `parent`.
    pub fn add(&mut self, parent: &str, child: &str) {
        self.parents
            .insert(child.to_ascii_lowercase(), parent.to_ascii_lowercase());
    }

    /// The category a category (lower case) sits under, none for the root and for a name the project lacks.
    pub fn parent(&self, category: &str) -> Option<&str> {
        self.parents.get(category).map(String::as_str)
    }
}

/// The gain a category's voices take from the ducks standing, by lower-case category name
/// (`CContentRenderer_FMOD::SetCategory` 0x005C3A80): a duck on a named category is stored on it and, the same update,
/// on each of its direct children and no deeper (the child set at +0x2C, 0x005C3BF7; `tree` has it), the lesser gain
/// standing (0x005C3BB3); a duck with no category name is stored on every category (the empty-name walk, 0x005C3A90,
/// under [`ALL_CATEGORIES`]). `ducks` is what [`set_category`] stored, where no named gain is above the empty name's.
pub fn duck_gain(category: &str, ducks: &std::collections::HashMap<String, f32>, tree: &CategoryTree) -> f32 {
    let held = |name: &str| ducks.get(name).copied().unwrap_or(1.0);
    held(category)
        .min(tree.parent(category).map_or(1.0, held))
        .min(held(ALL_CATEGORIES))
}

/// The pitch a category's voices take from the ducks standing (`SetCategory` 0x005C3A80's pitch, the category node's
/// +0x28, which `ApplyVolumeAndPitch` 0x005C3D10 adds to the event's own): the one of largest magnitude stored on the
/// category or written to it through its parent (`ApplyCategoryVolumeAndPitch`, `fabs` compare), else the empty name's.
pub fn duck_pitch(category: &str, pitches: &std::collections::HashMap<String, f32>, tree: &CategoryTree) -> f32 {
    let held = |name: &str| pitches.get(name).copied();
    let all = held(ALL_CATEGORIES).unwrap_or(0.0);
    [held(category), tree.parent(category).and_then(held)]
        .into_iter()
        .flatten()
        .fold(all, |kept, p| if kept.abs() < p.abs() { p } else { kept })
}

/// The name a duck gives for every category at once: the empty name `SetCategory` takes (the name's length at +0x14
/// zero, 0x005C3A8C).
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
/// Left: the options' volume (+0x24, written with no compare to the category and its children, 0x005C3BC3 and
/// 0x005C3C85), which `ApplyVolumeOptions` (0x005BC2F0) alone passes and
/// [`voice_category_gain`](crate::mixer::voice_category_gain) gives; the pitch (+0x28, the largest magnitude
/// kept, 0x005C3BF0), which no duck the game plays has ([`parse_duck_order`](crate::ducking::parse_duck_order));
/// and the answer, false for a name the category table lacks (0x005C3B7C), which no caller reads (0x005BD571): such a
/// name is held here and no voice reads it.
pub fn set_category(ducks: &mut std::collections::HashMap<String, f32>, name: &str, gain: f32) {
    if name == ALL_CATEGORIES {
        ducks.clear();
        ducks.insert(ALL_CATEGORIES.to_owned(), gain);
        return;
    }
    if let Some(held) = ducks.get_mut(name) {
        if gain < *held {
            *held = gain;
        }
    } else {
        let every = ducks.get(ALL_CATEGORIES).copied().unwrap_or(1.0);
        ducks.insert(name.to_owned(), if gain < every { gain } else { every });
    }
}

/// Voice keys are already normalized. Only mixed-case project or script names need a copy.
pub(crate) fn category_key(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|c| c.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

/// Whether a category is paused given the categories paused by name (lower case): by its own pause or its parent's.
pub fn category_is_paused(category: &str, tree: &CategoryTree, paused: impl Fn(&str) -> bool) -> bool {
    let lower = category_key(category);
    paused(&lower) || tree.parent(&lower).is_some_and(&paused)
}

/// What `SetPaused(paused)` does to the sound manager's categories when the game's pause flag really changes (a call
/// that changes nothing returns first, 0x005D6757): pausing in the GUI mode holds the speech categories, and unpausing,
/// in any mode, lets them go (the other modes play or stop the `OnGamePause` duck, which is the ducking's). The answer
/// is the categories and the flag given to `SoundManager::SetCategoryPaused` (0x005B7540), or none.
pub fn set_paused_categories(paused: bool, mode: GameMode) -> Option<(&'static [&'static str], bool)> {
    match (paused, mode) {
        (true, GameMode::Gui) => Some((&PAUSE_SPEECH_CATEGORIES, true)),
        (true, _) => None,
        (false, _) => Some((&PAUSE_SPEECH_CATEGORIES, false)),
    }
}

/// What a switch of the game mode does to the categories: `GameModePartyPicker::Enter` holds the ambience, `Leave` lets
/// it go.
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
    use crate::ducking::Ducking;
    use crate::ducking::parse_duck_order;
    use crate::tests_support::categories;

    // SetCategory 0x005C3A80 keeps the lowest named gain. The empty name resets
    // every category. Mixer::category_gain reads these entries by name.
    #[test]
    fn named_ducks_take_the_lowest_gain_until_a_global_reset() {
        for (writes, expected) in [
            (&[0.5, 0.75][..], 0.5),
            (&[0.5, 0.75, 0.5], 0.5),
            (&[0.5, 0.75, 0.25], 0.25),
            (&[0.75, 0.5], 0.5),
        ] {
            let mut gains = std::collections::HashMap::new();
            for &gain in writes {
                set_category(&mut gains, "music", gain);
            }
            assert_eq!(gains["music"], expected, "{writes:?}");
        }

        let mut gains = std::collections::HashMap::new();
        set_category(&mut gains, "music", 0.25);
        set_category(&mut gains, "vfxambient", 0.125);
        set_category(&mut gains, "", 0.5);
        assert_eq!(gains[""], 0.5);
        assert!(!gains.contains_key("music"));
        assert!(!gains.contains_key("vfxambient"));
        set_category(&mut gains, "music", 0.75);
        assert_eq!(gains["music"], 0.5);
        set_category(&mut gains, "music", 0.25);
        assert_eq!(gains["music"], 0.25);
        assert_eq!(gains[""], 0.5);
        set_category(&mut gains, "", 0.75);
        assert_eq!(gains[""], 0.75);
        assert!(!gains.contains_key("music"));
        set_category(&mut gains, "", 1.0);
        assert_eq!(gains[""], 1.0);
    }

    // UpdateDucking 0x005BD56C clears named gains before stepping the active ducks.
    #[test]
    fn a_frames_ducks_are_stored_from_every_category_at_1() {
        let mut d: Ducking<u32> = Ducking::default();
        d.start(7, || {
            vec![parse_duck_order("#duck:vfxambient,1000,0,1000,-60").unwrap()]
        });
        let gains = d.step(&[7], 0.5);
        assert_eq!(gains[""], 1.0);
        assert_eq!(gains["vfxambient"], 0.5);
        assert!(!gains.contains_key("music"));
        d.step(&[], 1.0);
        d.step(&[], 0.0);
        let gains = d.step(&[], 2.0);
        assert_eq!(gains[""], 1.0);
        assert!(!gains.contains_key("vfxambient"));
    }

    /// GameModePartyPicker::Enter 0x0076CF40 and Leave 0x0076BEC0: entering holds `ambient` and `vfxamb_combat`,
    /// leaving releases them.
    #[test]
    fn game_mode_party_picker_enter_and_leave_hold_the_ambience() {
        let held = ["ambient", "vfxamb_combat"];
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
        ] {
            assert_eq!(
                party_picker_categories(mode, GameMode::PartyPicker),
                Some((&held[..], true))
            );
            assert_eq!(
                party_picker_categories(GameMode::PartyPicker, mode),
                Some((&held[..], false))
            );
            assert_eq!(party_picker_categories(mode, GameMode::Explore), None);
        }
        assert_eq!(party_picker_categories(GameMode::Explore, GameMode::Combat), None);
        assert_eq!(
            party_picker_categories(GameMode::PartyPicker, GameMode::PartyPicker),
            None
        );
    }

    /// EventCategoryI::setPaused (fmod_event.dll 0x10008D10) on a channel group under its parent's (0x10008555): a
    /// pause reaches the three categories that have a parent, and no others; the child's own pause is its own.
    #[test]
    fn event_category_set_paused_reaches_the_children() {
        for (child, parent) in [
            ("vfxamb_combat", "vfxambient"),
            ("rat_ambient", "CRambient_ss"),
            ("dog_ambient", "dog_main"),
        ] {
            assert_eq!(categories().parent(child), Some(&parent.to_ascii_lowercase()[..]));
            let parent_lower = parent.to_ascii_lowercase();
            assert!(
                category_is_paused(child, &categories(), |c| c == parent_lower),
                "{child} under {parent}"
            );
            assert!(
                !category_is_paused(parent, &categories(), |c| c == child),
                "a child's pause does not reach its parent"
            );
            assert!(category_is_paused(child, &categories(), |c| c == child));
        }
        assert_eq!(categories().parent("ambient"), None);
        assert!(!category_is_paused("ambient", &categories(), |c| c == "vfxambient"));
    }

    // CContentRenderer_FMOD::SetCategory 0x005C3A80: a named duck reaches the category and its direct children
    // (0x005C3BF7), not its parent or other categories; an empty name reaches every category (0x005C3A90): the gains as
    // `duck_gain` reads them from the ducks held.
    #[test]
    fn duck_gain_takes_the_category_its_parent_or_all_the_lesser_standing() {
        let ducks = |entries: &[(&str, f32)]| -> std::collections::HashMap<String, f32> {
            entries.iter().map(|&(n, g)| (n.to_owned(), g)).collect()
        };
        let parent = ducks(&[("vfxambient", 0.1)]);
        assert_eq!(duck_gain("vfxambient", &parent, &categories()), 0.1);
        assert_eq!(duck_gain("vfxamb_combat", &parent, &categories()), 0.1);
        assert_eq!(duck_gain("music", &parent, &categories()), 1.0);
        // A child's own duck does not reach its parent.
        let child = ducks(&[("vfxamb_combat", 0.1)]);
        assert_eq!(duck_gain("vfxambient", &child, &categories()), 1.0);
        // The lesser gain stands.
        let both = ducks(&[("vfxambient", 0.5), ("vfxamb_combat", 0.1)]);
        assert_eq!(duck_gain("vfxamb_combat", &both, &categories()), 0.1);
        assert_eq!(duck_gain("music", &ducks(&[(ALL_CATEGORIES, 0.5)]), &categories()), 0.5);
    }
    /// `CContentRenderer_FMOD::SetCategory` 0x005C3A80, a row each (the writes in order, then the categories' gains):
    /// - 0x005C3BA6..0x005C3BB8 (`TEST AH,0x5; JP`): a named category takes a gain only where it is below the one it
    ///   holds, so the smallest of several stands in either order;
    /// - 0x005C3BF7..0x005C3C7A: the gain goes by the same test to each direct child (the set at +0x2C); a child's own
    ///   duck stays on the child, and is not the parent's;
    /// - 0x005C3AF1..0x005C3AF3: the empty name writes every category with no compare: what was ducked lower comes up
    ///   to it, and the later of two such writes stands, not the smaller;
    /// - 0x005C3AF1 then 0x005C3BB3: after an empty-name write a named duck is compared with the gain that write gave;
    ///   the others keep the empty name's;
    /// - 0x005C3B54..0x005C3CF1: only the named node and its child set are written.
    #[test]
    fn set_category_ducks_the_category_and_its_children_and_an_empty_name_all() {
        type Row<'a> = (&'a [(&'a str, f32)], &'a [(&'a str, f32)]);

        let all = ALL_CATEGORIES;
        let rows: [Row; 10] = [
            (&[("music", 0.5), ("music", 0.75)], &[("music", 0.5)]),
            (&[("music", 0.5), ("music", 0.75), ("music", 0.5)], &[("music", 0.5)]),
            (&[("music", 0.5), ("music", 0.75), ("music", 0.25)], &[("music", 0.25)]),
            (&[("music", 0.75), ("music", 0.5)], &[("music", 0.5)]),
            (
                &[("vfxamb_combat", 0.5), ("vfxambient", 0.75)],
                &[("vfxamb_combat", 0.5), ("vfxambient", 0.75)],
            ),
            (
                &[("vfxamb_combat", 0.5), ("vfxambient", 0.75), ("vfxambient", 0.25)],
                &[("vfxamb_combat", 0.25), ("vfxambient", 0.25)],
            ),
            (
                &[("music", 0.25), ("vfxambient", 0.125), (all, 0.5)],
                &[
                    ("music", 0.5),
                    ("vfxambient", 0.5),
                    ("vfxamb_combat", 0.5),
                    ("ambient", 0.5),
                ],
            ),
            (
                &[(all, 0.5), (all, 0.75), (all, 1.0)],
                &[("music", 1.0), ("vfxamb_combat", 1.0)],
            ),
            (
                &[(all, 0.5), ("music", 0.75), ("music", 0.25)],
                &[("music", 0.25), ("ambient", 0.5)],
            ),
            (
                &[("ambient", 0.5), ("vfxamb_combat", 0.25)],
                &[
                    ("ambient", 0.5),
                    ("vfxambient", 1.0),
                    ("rat_ambient", 1.0),
                    ("music", 1.0),
                ],
            ),
        ];
        for (writes, gains) in rows {
            let mut ducks = std::collections::HashMap::new();
            for &(name, gain) in writes {
                set_category(&mut ducks, name, gain);
            }
            for &(category, gain) in gains {
                assert_eq!(
                    duck_gain(category, &ducks, &categories()),
                    gain,
                    "{writes:?}: {category}"
                );
            }
        }
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, all, 0.5);
        set_category(&mut ducks, "music", 0.75);
        assert_eq!(
            duck_gain("music", &ducks, &categories()),
            0.5,
            "a gain above it changes nothing"
        );
        set_category(&mut ducks, all, 0.75);
        assert_eq!(
            duck_gain("music", &ducks, &categories()),
            0.75,
            "the later write, not the smaller"
        );
    }
}
