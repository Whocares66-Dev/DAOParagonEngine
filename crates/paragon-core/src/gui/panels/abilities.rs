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

/// Splits `<owner>.MinimizedSkillHeaders[.<rest>]` or `<owner>.MinimizedTalentHeaders[.<rest>]` into
/// `(owner_path, is_skills, rest_after_list)`.
fn split_minimized_headers(path: &str) -> Option<(&str, bool, Option<&str>)> {
    for (marker, is_skills) in [(".MinimizedSkillHeaders", true), (".MinimizedTalentHeaders", false)] {
        let Some(pos) = path.find(marker) else {
            continue;
        };
        let owner = &path[..pos];
        let after = &path[pos + marker.len()..];
        if after.is_empty() {
            return Some((owner, is_skills, None));
        }
        if let Some(rest) = after.strip_prefix('.') {
            return Some((owner, is_skills, Some(rest)));
        }
    }
    None
}

/// Resolves a creature token owner path (`GUI.SelectedChar`, `SelectedChar`, `CharGenCreature`,
/// `Party.(Members|Summons|PoolMembers).<n>`, `Objects.<id>`) to its [`Member`] view in `tree`.
fn creature_for_owner<'a>(tree: &'a Tree, owner: &str) -> Option<&'a Member> {
    match owner {
        "GUI.SelectedChar" if tree.front_end == 1 => tree.chargen_creature.as_ref().or_else(|| tree.screens_member()),
        "GUI.SelectedChar" | "SelectedChar" => tree.screens_member(),
        "CharGenCreature" => {
            if tree.up(Screen::LevelUp) {
                tree.creature(tree.levelup)
            } else if tree.front_end == 1 {
                tree.chargen_creature.as_ref()
            } else {
                None
            }
        }
        _ => {
            if let Some(rest) = owner.strip_prefix("Party.") {
                let (list, n) = rest.split_once('.')?;
                let idx = super::openers::index(n)?;
                return tree.party_list_member(list, idx);
            }
            if let Some(id_str) = owner.strip_prefix("Objects.") {
                let id = id_str.parse::<u32>().ok()?;
                return tree.creature(id);
            }
            None
        }
    }
}

/// Resolves a creature token owner path to the creature's object id in `tree`.
pub fn creature_id_for_owner(tree: &Tree, owner: &str) -> Option<u32> {
    creature_for_owner(tree, owner).map(|m| m.id)
}

/// Resolves `<creature>.MinimizedSkillHeaders` / `<creature>.MinimizedTalentHeaders` (`CCCreature::InitMembers`
/// 0x006B4070: `Attribute<ECDynArray<Attribute<short>>, IndexedMemberLookup>`): empty text for the array itself,
/// decimal header id for an in-bounds index, and `None` out of bounds or with trailing segments.
fn minimized_headers(tree: &Tree, path: &str) -> Option<String> {
    let (owner, is_skills, rest) = split_minimized_headers(path)?;
    let member = creature_for_owner(tree, owner)?;
    let list = if is_skills {
        &member.minimized_headers.skills
    } else {
        &member.minimized_headers.talents
    };
    match rest {
        None => Some(String::new()),
        Some(index_text) => list.get(super::openers::index(index_text)?).map(i16::to_string),
    }
}

/// Member count of `<creature>.MinimizedSkillHeaders` or `<creature>.MinimizedTalentHeaders`
/// (`IndexedMemberLookup::GetMemberCountPolicy`), or `None` for any other path.
pub(crate) fn minimized_headers_count(tree: &Tree, path: &str) -> Option<usize> {
    let (owner, is_skills, rest) = split_minimized_headers(path)?;
    if rest.is_some() {
        return None;
    }
    Some(creature_for_owner(tree, owner).map_or(0, |m| {
        if is_skills {
            m.minimized_headers.skills.len()
        } else {
            m.minimized_headers.talents.len()
        }
    }))
}

/// What the screen reads that the rest of the tree does not answer.
pub fn get(tree: &Tree, path: &str) -> Option<String> {
    if let Some(value) = minimized_headers(tree, path) {
        return Some(value);
    }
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

    /// `CCCreature::InitMembers` (0x006B4070) registers `MinimizedSkillHeaders` (+0x70C) and
    /// `MinimizedTalentHeaders` (+0x728) as `Attribute<ECDynArray<Attribute<short>>, IndexedMemberLookup>`:
    /// the array reads as `""`, `GetNumMembers` returns its length, each valid index reads its `i16` decimal text,
    /// and out-of-range indices or child paths return `None`.
    #[test]
    fn minimized_ability_headers_count_and_indexed_reads_across_creature_paths() {
        use crate::world::creature::minimized_headers::MinimizedHeaders;

        let mut hero = member(false);
        hero.minimized_headers = MinimizedHeaders {
            skills: vec![6, -1],
            talents: vec![9, 24, 30],
        };
        let follower = Member {
            id: 8,
            minimized_headers: MinimizedHeaders {
                skills: vec![4],
                talents: vec![],
            },
            ..Member::default()
        };

        let mut tree = Tree {
            members: vec![hero.clone(), follower],
            last_controlled: 7,
            selected: 0,
            ..Tree::default()
        };
        tree.chargen_creature = Some(hero);

        // Available even when Skills/SpellsTalents screen is closed (`CCCreature::InitMembers`).
        assert_eq!(tree.member_count("GUI.SelectedChar.MinimizedSkillHeaders"), Some(2));
        assert_eq!(tree.member_count("GUI.SelectedChar.MinimizedTalentHeaders"), Some(3));
        assert_eq!(tree.get("GUI.SelectedChar.MinimizedSkillHeaders").as_deref(), Some(""));
        assert_eq!(
            tree.get("GUI.SelectedChar.MinimizedSkillHeaders.0").as_deref(),
            Some("6")
        );
        assert_eq!(
            tree.get("GUI.SelectedChar.MinimizedSkillHeaders.1").as_deref(),
            Some("-1")
        );
        assert_eq!(tree.get("GUI.SelectedChar.MinimizedSkillHeaders.2"), None);
        assert_eq!(tree.get("GUI.SelectedChar.MinimizedSkillHeaders.-1"), None);
        assert_eq!(tree.get("GUI.SelectedChar.MinimizedSkillHeaders.0.Child"), None);
        assert_eq!(tree.member_count("GUI.SelectedChar.MinimizedSkillHeaders.0"), Some(0));

        assert_eq!(tree.get("SelectedChar.MinimizedTalentHeaders.0").as_deref(), Some("9"));
        assert_eq!(tree.get("SelectedChar.MinimizedTalentHeaders.2").as_deref(), Some("30"));
        assert_eq!(tree.get("SelectedChar.MinimizedTalentHeaders.3"), None);

        // Party.Members.<n> and Objects.<id> resolve the respective creature's lists.
        assert_eq!(tree.member_count("Party.Members.1.MinimizedSkillHeaders"), Some(1));
        assert_eq!(tree.member_count("Party.Members.1.MinimizedTalentHeaders"), Some(0));
        assert_eq!(
            tree.get("Party.Members.1.MinimizedSkillHeaders.0").as_deref(),
            Some("4")
        );
        assert_eq!(tree.get("Party.Members.1.MinimizedTalentHeaders.0"), None);
        assert_eq!(tree.member_count("Objects.8.MinimizedSkillHeaders"), Some(1));
        assert_eq!(tree.get("Objects.8.MinimizedSkillHeaders.0").as_deref(), Some("4"));

        // CharGenCreature while LevelUp is open.
        tree.levelup = 8;
        tree.full_screens.show_only(Screen::LevelUp);
        assert_eq!(tree.member_count("CharGenCreature.MinimizedSkillHeaders"), Some(1));
        assert_eq!(
            tree.get("CharGenCreature.MinimizedSkillHeaders.0").as_deref(),
            Some("4")
        );
    }
}
