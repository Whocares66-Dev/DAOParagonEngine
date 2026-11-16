//! The skills and the spells or talents (#19): the game's scenes Skills (0xD) and SpellsTalents (0xA), two scenes on one
//! movie, `abilities.gfx`, opened by the navbar's buttons and the keys K and P (`ToggleSkills`, `ToggleSpellsTalents`).
//!
//! Read in the exe (GOG 1.05):
//! - The scenes are made with no movie of their own (GUI::GUISkills::GUISkills 0x0072FD10 names a file `skills` the install
//!   has not; GUISpellsTalents' 0x00730080 none), layer 3, `b` 10 (the book and its sound), record flag 4 (the movie made
//!   anew at each show). Their show (the scene's OnShow, vtable index 5: GUISkills 0x0072FBB0, GUISpellsTalents 0x0072FF10) sets the scene's
//!   file to `abilities`, writes the GUI system's attribute +0x248 through its setter (slot +0x54), and shows the scene.
//! - That attribute is the data tree's `GUI.AbilityScene`: DragonAgeGUISystem's constructor registers +0x248 under the
//!   name `AbilityScene` (0x00614A31 to 0x00614A76, the wide string at 0x00B0392C).
//! - Skills writes 3. SpellsTalents writes 2 or 1 by a test of the creature the party has selected (CClientExoApp's party
//!   +0xD0, its +0x5C; 0x005D5CA0), `CCCreatureStats::ClassHasMana` (0x0071A060) over the creature's stats (+0x7C4): 2
//!   when its class uses mana, 1 when not, and nothing at all (the old value stays) when there is no such creature. The
//!   movie's `GetAbilityType` makes the same choice again from `Attributes.27` and the class table's `bUsesMana`.
//!
//! Read in the movie (`AbilityScene.as`): it reads `GUI.AbilityScene` for its list (1 talents, 2 spells, 3 skills), asks for it
//! with `GameModeController.FindAbilityChains <creature> <type> 4` (DISPLAYMODE_SPELLBOOK), and reads it at once under
//! `GUI.SelectedChar.Stats.TalentChains`, `SpellChains` or `SkillChains`; a new `GUI.SelectedChar.ID` (the arrows'
//! `SelectNextCharacterMessage`) makes it again. Its abilities drag to the quickbar of the page (`SetQuickslot`), and a
//! click on one it has uses it (`PerformAbility`); its Close sends `HideFullScreenGUI`.
//!
//! The lists are made as the level-up's are (paragon-core's `ability_chains`, the one rule), in spellbook mode, for the
//! creature selected, ahead of the movie's read (`gui::levelup_chains`).

use crate::interface::tree::{Screen, Tree};

/// FindAbilityChains' mode for the book (`SharedLibrary.Ability.DISPLAYMODE_SPELLBOOK`).
pub const SPELLBOOK: i32 = 4;

/// The list the screen shows: 3 skills; for the spells' scene 2 spells for a creature whose class uses mana, else 1
/// talents (GUISpellsTalents' show, 0x0072FF10).
pub fn kind(tree: &Tree) -> Option<i32> {
    match tree.screen {
        Screen::Skills => Some(3),
        Screen::SpellsTalents => {
            let m = tree.members.get(tree.selected)?;
            Some(if m.class_has_mana { 2 } else { 1 })
        }
        _ => None,
    }
}

/// What the screen reads that the rest of the tree does not answer.
pub fn get(tree: &Tree, path: &str) -> Option<String> {
    if !tree.abilities_up() {
        return None;
    }
    if path == "GUI.AbilityScene" {
        return kind(tree).map(|k| k.to_string());
    }
    let tail = path.strip_prefix("GUI.SelectedChar.Stats.")?;
    let mut parts = tail.split('.');
    let list = parts.next()?;
    if !matches!(list, "SkillChains" | "SpellChains" | "TalentChains") {
        return None;
    }
    let n: usize = parts.next()?.parse().ok()?;
    let rest: Vec<&str> = parts.collect();
    tree.chain(list, n)?.field(&rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::abilities::SKILL;
    use crate::views::Member;

    fn member(class_has_mana: bool) -> Member {
        Member {
            id: 7,
            class_has_mana,
            ..Member::default()
        }
    }

    /// `GUISkills::OnShow` (0x0072FBB0) writes 3, the skills, to the GUI system's +0x248 (`GUI.AbilityScene`; the PUSH 0x3
    /// at 0x0072FC2C to its setter, slot +0x54): the Skills screen reads it as the skills' list.
    #[test]
    fn gui_skills_on_show_0x0072fbb0_sets_ability_scene_to_skills() {
        let mut tree = Tree::default();
        tree.show_screen(Screen::Skills);
        assert_eq!(kind(&tree), Some(SKILL));
        assert_eq!(tree.get("GUI.AbilityScene"), Some(SKILL.to_string()));
    }

    /// Skills' show writes its 3 with no test of the creature the party has selected, unlike SpellsTalents' (0x0072FF10,
    /// `ClassHasMana`): a mage, a warrior or no creature at all all read the skills.
    #[test]
    fn gui_skills_on_show_0x0072fbb0_skills_whatever_the_creature() {
        for members in [vec![], vec![member(true)], vec![member(false)]] {
            let mut tree = Tree::default();
            tree.members = members.clone();
            tree.selected = 0;
            tree.show_screen(Screen::Skills);
            assert_eq!(kind(&tree), Some(SKILL), "{} members", members.len());
            assert_eq!(get(&tree, "GUI.AbilityScene"), Some(SKILL.to_string()));
        }
    }

    /// The skills and the spells share the movie, and the movie tells them apart only by `GUI.AbilityScene`: Skills' 3
    /// is never what the spells' scene writes for the same creature (2 or 1).
    #[test]
    fn gui_skills_on_show_0x0072fbb0_differs_from_the_spells_scene() {
        for mana in [true, false] {
            let mut tree = Tree::default();
            tree.members = vec![member(mana)];
            tree.show_screen(Screen::Skills);
            let skills = kind(&tree);
            tree.show_screen(Screen::SpellsTalents);
            assert_ne!(kind(&tree), skills, "class has mana: {mana}");
        }
    }
}
