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
            let m = tree.members.iter().find(|m| m.id == tree.last_controlled)?;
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
    let m = tree.members.get(tree.selected)?;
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

    /// `GUISkills::OnShow` (0x0072FBB0) writes 3, the skills, to the GUI system's +0x248 (`GUI.AbilityScene`; the PUSH
    /// 0x3 at 0x0072FC2C to its setter, slot +0x54): the Skills screen reads it as the skills' list. The show ends in
    /// the common `GUIScene::OnShow` (0x00A55820 at 0x0072FC32): the Skills screen is the one up, an abilities screen,
    /// and the list it reads is there from the show on; no other screen reads `GUI.AbilityScene`. Skills' show writes
    /// its 3 with no test of the creature the party controls, unlike SpellsTalents' (0x0072FF10, `ClassHasMana`): a
    /// mage, a warrior or no creature at all all read the skills. The skills and the spells share the movie, and the
    /// movie tells them apart only by `GUI.AbilityScene`: Skills' 3 is never what the spells' scene writes for the same
    /// creature (2 or 1).
    #[test]
    fn gui_skills_on_show_0x0072fbb0_sets_ability_scene_to_skills() {
        assert_eq!(get(&Tree::default(), "GUI.AbilityScene"), None);
        for members in [vec![], vec![member(true)], vec![member(false)]] {
            let mut tree = Tree {
                members: members.clone(),
                last_controlled: 7,
                selected: 0,
                ..Tree::default()
            };
            tree.full_screens.show_only(Screen::Skills);
            assert_eq!(tree.full_screens.base(), Screen::Skills);
            assert!(tree.abilities_up());
            assert_eq!(kind(&tree), Some(SKILL), "{} members", members.len());
            assert_eq!(tree.get("GUI.AbilityScene"), Some(SKILL.to_string()));
            if !members.is_empty() {
                tree.full_screens.show_only(Screen::SpellsTalents);
                assert!(kind(&tree).is_some());
                assert_ne!(kind(&tree), Some(SKILL));
            }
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

    fn party(controlled_has_mana: bool, other_has_mana: bool) -> Tree {
        Tree {
            members: vec![
                Member {
                    id: 7,
                    class_has_mana: controlled_has_mana,
                    ..Member::default()
                },
                Member {
                    id: 8,
                    class_has_mana: other_has_mana,
                    ..Member::default()
                },
            ],
            last_controlled: 7,
            selected: 0,
            ..Tree::default()
        }
    }

    /// `GUISpellsTalents::OnShow` (0x0072FF10), the choice for one creature (0x0072FFA6 to 0x0072FFC8): the controlled
    /// creature's class uses mana (`ClassHasMana` 0x0071A060 true, the `JZ` at 0x0072FFBA not taken), so it writes 2,
    /// the spells (PUSH 0x2 at 0x0072FFC0); a class without mana: 1, the talents (PUSH 0x1 at 0x0072FFC8). The show
    /// ends in the common `GUIScene::OnShow` (0x00A55820 at 0x0072FFDD): the SpellsTalents screen is the one up, an
    /// abilities screen, and the list it reads is there from the show on, not before.
    #[test]
    fn gui_spells_talents_on_show_0x0072ff10_reads_spells_or_talents_by_class_has_mana() {
        for (mana, want) in [(true, SPELL), (false, TALENT)] {
            assert_eq!(spells_or_talents(&member(mana)), want);
            let mut tree = party(mana, !mana);
            assert_eq!(get(&tree, "GUI.AbilityScene"), None);
            tree.full_screens.show_only(Screen::SpellsTalents);
            assert_eq!(tree.full_screens.base(), Screen::SpellsTalents);
            assert!(tree.abilities_up());
            assert_eq!(kind(&tree), Some(want), "class has mana: {mana}");
            assert_eq!(tree.get("GUI.AbilityScene"), Some(want.to_string()));
        }
    }

    /// The creature tested is the controlled one (`GetControlledCreatureId` 0x005D5CA0 at 0x0072FF58), not the screens'
    /// selected character: with a follower of the other kind selected, the list is still the controlled creature's.
    #[test]
    fn gui_spells_talents_on_show_0x0072ff10_follows_the_controlled_creature_not_the_selected() {
        for (controlled, follower, want) in [(true, false, SPELL), (false, true, TALENT)] {
            let mut tree = party(controlled, follower);
            tree.full_screens.show_only(Screen::SpellsTalents);
            tree.set_selected_char(Some(8));
            assert_eq!(tree.selected, 1);
            assert_eq!(kind(&tree), Some(want), "controlled has mana: {controlled}");
            assert_eq!(get(&tree, "GUI.AbilityScene"), Some(want.to_string()));
        }
    }

    /// The chains made ahead of the movie's read follow the creature its arrows select, by the same choice (the movie's
    /// `GetAbilityType`), while `GUI.AbilityScene` keeps the controlled creature's.
    #[test]
    fn gui_spells_talents_on_show_0x0072ff10_chains_follow_the_selected_creature() {
        let mut tree = party(true, false);
        tree.full_screens.show_only(Screen::SpellsTalents);
        assert_eq!(kind_of_selected(&tree), Some((7, SPELL)));
        tree.set_selected_char(Some(8));
        assert_eq!(kind_of_selected(&tree), Some((8, TALENT)));
        assert_eq!(kind(&tree), Some(SPELL));
    }
}
