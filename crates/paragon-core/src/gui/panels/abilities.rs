//! The skills and the spells or talents (#19): the game's scenes Skills (0xD) and SpellsTalents (0xA), two scenes on
//! one movie, `abilities.gfx`, opened by the navbar's buttons and the keys K and P (`ToggleSkills`,
//! `ToggleSpellsTalents`).
//!
//! Read in the exe (GOG 1.05):
//! - The scenes are made with no movie of their own (GUI::GUISkills::GUISkills 0x0072FD10 names a file `skills` the
//!   install has not; GUISpellsTalents' 0x00730080 none), layer 3, `b` 10 (the book and its sound), record flag 4 (the
//!   movie made anew at each show). Their show (the scene's OnShow, vtable index 5: GUISkills 0x0072FBB0,
//!   GUISpellsTalents 0x0072FF10) sets the scene's file to `abilities`, writes the GUI system's attribute +0x248
//!   through its setter (slot +0x54), and shows the scene.
//! - That attribute is the data tree's `GUI.AbilityScene`: DragonAgeGUISystem's constructor registers +0x248 under the
//!   name `AbilityScene` (0x00614A31 to 0x00614A76, the wide string at 0x00B0392C).
//! - Skills writes 3. SpellsTalents writes 2 or 1 by a test of the creature the party controls (CClientExoApp's party
//!   +0xD0, its +0x5C; `GetControlledCreatureId` 0x005D5CA0), not the screens' selected one (`GUI.SelectedChar`, which
//!   the arrows and `SetFollowerForGui` move apart from it): `CCCreatureStats::ClassHasMana` (0x0071A060) over the
//!   creature's stats (+0x7C4), 2 when its class uses mana, 1 when not, and nothing at all (the old value stays) when
//!   there is no such creature. The movie's `GetAbilityType` makes the same choice again, for the creature selected,
//!   from `Attributes.27` and the class table's `bUsesMana`.
//!
//! Read in the movie (`AbilityScene.as`): it reads `GUI.AbilityScene` for its list (1 talents, 2 spells, 3 skills),
//! asks for it with `GameModeController.FindAbilityChains <creature> <type> 4` (DISPLAYMODE_SPELLBOOK), and reads it at
//! once under `GUI.SelectedChar.Stats.TalentChains`, `SpellChains` or `SkillChains`; a new `GUI.SelectedChar.ID` (the
//! arrows' `SelectNextCharacterMessage`) makes it again. Its abilities drag to the quickbar of the page
//! (`SetQuickslot`), and a click on one it has uses it (`PerformAbility`); its Close sends `HideFullScreenGUI`.
//!
//! The lists are made as the level-up's are (paragon-core's `ability_chains`, the one rule), in spellbook mode, for the
//! creature selected, ahead of the movie's read (`gui::levelup_chains`).

use crate::game::abilities::held::{SKILL, SPELL, TALENT};
use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;
use crate::gui::views::Member;

/// FindAbilityChains' mode for the book (`SharedLibrary.Ability.DISPLAYMODE_SPELLBOOK`).
pub const SPELLBOOK: i32 = 4;

/// `GUI.AbilityScene`, the list the screen's show writes: 3 skills (`GUISkills::OnShow` 0x0072FBB0); for the spells'
/// scene (`GUISpellsTalents::OnShow` 0x0072FF10) the controlled creature's (`GetControlledCreatureId` 0x005D5CA0 at
/// 0x0072FF58, not the screens' selected one) by [`spells_or_talents`]. The exe writes it once, as the scene shows;
/// control does not move while the book is up, so reading it from the controlled creature now is the same value.
///
/// Left: the show with no controlled creature (the `JZ` at 0x0072FF6D), which writes neither the file nor the
/// attribute. The book opens only in game (the navbar, the keys K and P), where the party controls a creature; this
/// answers none.
pub fn kind(tree: &Tree) -> Option<i32> {
    match tree.full_screens.base() {
        Screen::Skills => Some(SKILL),
        Screen::SpellsTalents => {
            let m = tree.creature(tree.last_controlled)?;
            Some(spells_or_talents(m))
        }
        _ => None,
    }
}

/// The spells' scene's choice for a creature (0x0072FFA6 to 0x0072FFC8): 2 spells when its class uses mana
/// (`CCCreatureStats::ClassHasMana` 0x0071A060 over its stats, +0x7C4), else 1 talents.
pub fn spells_or_talents(creature: &Member) -> i32 {
    if creature.class_has_mana { SPELL } else { TALENT }
}

/// The list the movie asks for the creature its arrows select: Skills' 3, else the movie's `GetAbilityType`, the same
/// choice as [`spells_or_talents`] for the selected creature (`Attributes.27`, the class table's `bUsesMana`).
pub fn kind_of_selected(tree: &Tree) -> Option<(u32, i32)> {
    let m = tree.screens_member()?;
    match tree.full_screens.base() {
        Screen::Skills => Some((m.id, SKILL)),
        Screen::SpellsTalents => Some((m.id, spells_or_talents(m))),
        _ => None,
    }
}

/// Read `Stats.<list>.<n>.<field>` chain attributes (`SkillChains`, `SpellChains`, `TalentChains`).
pub(super) fn chain_field(tree: &Tree, kind: i32, parts: &[&str]) -> Option<String> {
    let (n, rest) = parts.split_first()?;
    tree.chains.get(&kind)?.get(super::openers::index(n)?)?.field(rest)
}

/// What the screen reads that the rest of the tree does not answer.
pub fn get(tree: &Tree, path: &str) -> Option<String> {
    if !tree.abilities_up() {
        return None;
    }
    if path == "GUI.AbilityScene" {
        return kind(tree).map(|k| k.to_string());
    }
    let (list, tail) = path.strip_prefix("GUI.SelectedChar.Stats.")?.split_once('.')?;
    let kind = crate::gui::tree::lists::chain_kind(list)?;
    super::openers::with_parts(tail, |parts| chain_field(tree, kind, parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(class_has_mana: bool) -> Member {
        Member {
            id: 7,
            class_has_mana,
            ..Member::default()
        }
    }

    /// GUISkills::OnShow (0x0072FBB0) writes 3 even without a controlled creature.
    #[test]
    fn skills_show_always_selects_skills() {
        assert_eq!(get(&Tree::default(), "GUI.AbilityScene"), None);
        for members in [vec![], vec![member(true)], vec![member(false)]] {
            let mut tree = Tree {
                members,
                last_controlled: 7,
                ..Tree::default()
            };
            tree.full_screens.show_only(Screen::Skills);
            assert!(tree.abilities_up());
            assert_eq!(kind(&tree), Some(3));
            assert_eq!(tree.get("GUI.AbilityScene").as_deref(), Some("3"));
        }
    }

    /// Each show gives the scene the file `abilities` (0xB1A0B0; Skills' pushed at 0x0072FBD6 and set at 0x0072FBFA,
    /// SpellsTalents' pushed at 0x0072FF6F and set at 0x0072FF93) before the common show: the two scenes play the one
    /// movie, and no `skills` or `spellstalents` movie.
    #[test]
    fn gui_skills_and_spells_talents_on_show_give_the_scene_the_abilities_file() {
        assert_eq!(Screen::Skills.movie(), "abilities");
        assert_eq!(Screen::SpellsTalents.movie(), "abilities");
        assert_eq!(Screen::of_movie("skills"), Screen::None);
        assert_eq!(Screen::of_movie("spellstalents"), Screen::None);
    }

    /// GUISpellsTalents::OnShow (0x0072FF10) uses the controlled creature's ClassHasMana
    /// (0x0071A060). AbilityScene.as asks for chains for the selected party member instead.
    #[test]
    fn ability_scene_follows_control_while_chains_follow_selection() {
        for (mana, controlled, follower) in [(true, 2, 1), (false, 1, 2)] {
            let mut tree = Tree {
                members: vec![member(mana), Member { id: 8, ..member(!mana) }],
                last_controlled: 7,
                selected: 0,
                ..Tree::default()
            };
            assert_eq!(get(&tree, "GUI.AbilityScene"), None);
            tree.full_screens.show_only(Screen::SpellsTalents);
            assert!(tree.abilities_up());
            assert_eq!(kind(&tree), Some(controlled));
            assert_eq!(tree.get("GUI.AbilityScene"), Some(controlled.to_string()));
            assert_eq!(kind_of_selected(&tree), Some((7, controlled)));
            tree.set_selected_char(Some(8));
            assert_eq!(kind_of_selected(&tree), Some((8, follower)));
            assert_eq!(kind(&tree), Some(controlled));
            assert_eq!(tree.get("GUI.AbilityScene"), Some(controlled.to_string()));
        }
    }

    /// `GUISpellsTalents::OnShow` (0x0072FF10) and `AbilityScene.as` resolve creatures via `GetCreatureById`, working
    /// for controlled summons (`tree.summons`) and camp companions (`tree.outsider`), not only active `tree.members`.
    #[test]
    fn abilities_panel_supports_controlled_summons_and_camp_outsiders() {
        let mut tree = Tree {
            members: vec![member(false)],
            last_controlled: 55,
            selected: usize::MAX,
            ..Tree::default()
        };
        tree.summons[0] = Some(Member {
            id: 55,
            class_has_mana: true,
            ..Member::default()
        });
        tree.full_screens.show_only(Screen::SpellsTalents);
        assert_eq!(kind(&tree), Some(SPELL));
        assert_eq!(kind_of_selected(&tree), Some((55, SPELL)));

        // Selecting a camp companion (`outsider`) while hero (7, non-mana) is controlled.
        tree.last_controlled = 7;
        tree.selected_char = Some(88);
        tree.selected = usize::MAX;
        tree.outsider = Some(Member {
            id: 88,
            class_has_mana: true,
            ..Member::default()
        });
        assert_eq!(kind(&tree), Some(TALENT));
        assert_eq!(kind_of_selected(&tree), Some((88, SPELL)));
        tree.full_screens.show_only(Screen::Skills);
        assert_eq!(kind_of_selected(&tree), Some((88, SKILL)));
    }
}
