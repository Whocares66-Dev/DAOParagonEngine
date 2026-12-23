//! The party as the HUD reads it, below the root `Party` (`CCParty`, filed by its constructor 0x0063A3C0): its members
//! (`Members`, the party bar's creatures, each read as a creature, creature.rs), the bar's summons (`Summons`) and the
//! party's pool (`PoolMembers`), the selection, the money and the backpack's size, the quickbar's settings, the hold
//! switch, the picker's status, and the approval and alert lists (approval.rs).
//!
//! `Members`, `Summons` and `PoolMembers` are object id arrays (`Attribute<ECDynArray<unsigned>,
//! ObjectIDArrayMemberLookup>`, filed at CCParty.cpp:3381-3385): member n is the object of the n-th id, read as that
//! object's own token, and nothing where the index is past the end or no object has the id (`FindMember` 0x00631AB0),
//! as a -1 slot.

use crate::gui::tree::Tree;
use crate::gui::views::Member;

impl Tree {
    /// The world's party object as the tree reads it. `made` says the party is a new one, made by `CCParty::CCParty`
    /// (0x0063A3C0) since the tree last read it ([`crate::gui::PartyMade`]), whose alert container is built empty
    /// (`Notifications::Notifications` 0x00629520, the CALL at 0x0063A81E on +0x330): no alert, no uber alert, no
    /// level-up mark and nothing notified. The id does not say so: a save's load makes its party under the id the save
    /// holds (`CCPlayer::CreateParty` 0x0069D200 from `GameModeLoading::UpdateGameLoad` 0x006C76F0), the old party's
    /// own where the save is of the game being played.
    pub fn set_party(&mut self, party: u32, made: bool) {
        self.party = party;
        if made {
            self.alerts = Default::default();
        }
    }

    /// A path below `Party`.
    pub(crate) fn party_path(&self, rest: &[&str]) -> Option<String> {
        use super::openers::{flag, index};
        let money = || crate::game::items::money::update_denominations(self.money);
        match rest {
            // A list's own text is empty (lists.rs): the bar is told when its members change.
            ["Members"] => Some(String::new()),
            ["Members", n, tail @ ..] => self.member(index(n)?, tail),
            ["Summons" | "PoolMembers"] => Some(String::new()),
            [list @ ("Summons" | "PoolMembers"), n, tail @ ..] => {
                let m = self.party_list_member(list, index(n)?)?;
                self.member_fields(m, self.screens_creature() == Some(m.id), tail)
            }
            ["Hero", "ID"] => Some(self.hero.to_string()),
            ["Hero", tail @ ..] if !tail.is_empty() => {
                let m = self.creature(self.hero)?;
                self.member_fields(m, self.screens_creature() == Some(m.id), tail)
            }
            ["CapturedOnDeath"] => Some(flag(self.captured)),
            ["BackpackSort"] => Some(self.sort.to_string()),
            ["InCamp"] => Some(flag(self.in_camp)),
            ["MemberSelected", n] => {
                let m = self.members.get(index(n)?)?;
                Some(flag(self.selection.contains(&m.id)))
            }
            ["Money", "Total"] => Some(self.money.to_string()),
            // The coins `Money::UpdateDenominations` (0x007C9F50) keeps of the total.
            ["Money", "Gold"] => Some(money().gold.to_string()),
            ["Money", "Silver"] => Some(money().silver.to_string()),
            ["Money", "Copper"] => Some(money().copper.to_string()),
            ["BackpackSize"] => Some(self.backpack.0.to_string()),
            ["BackpackMaxSize"] => Some(self.backpack.1.to_string()),
            ["SelectableMemberCount"] => Some(self.selectable_members.to_string()),
            ["SelectedCount"] => Some(self.selected_count.to_string()),
            ["QuickbarLocked"] => Some(flag(self.quickbar_locked)),
            ["QuickbarExpandValue"] => Some(self.quickbar_expand.to_string()),
            ["HoldPositions"] => Some(flag(self.hold)),
            ["SurvivalSkill"] => Some(self.survival_skill.to_string()),
            ["PartyPickerGUIStatus"] => Some(self.picker_status.to_string()),
            ["Approval" | "Alerts" | "UberAlerts", ..] => {
                crate::gui::panels::approval::get(&self.approvals, &self.alerts, rest)
            }
            _ => None,
        }
    }

    /// The creature at place `n` of a creature list below `Party` (`Members`, `Summons` or `PoolMembers`): none past
    /// the end or for a slot with no creature.
    pub(crate) fn party_list_member(&self, list: &str, n: usize) -> Option<&Member> {
        match list {
            "Members" => self.members.get(n),
            "Summons" => self.summons.get(n)?.as_ref(),
            "PoolMembers" => self.pool_members.get(n),
            _ => None,
        }
    }

    /// The view of the creature of id `id` wherever the tree has one: the bar's members and summons, the pool, the
    /// screens' creature outside the party, the one creation works on.
    pub fn creature(&self, id: u32) -> Option<&Member> {
        self.members
            .iter()
            .chain(self.summons.iter().flatten())
            .chain(&self.pool_members)
            .chain(self.outsider.as_ref())
            .chain(self.chargen_creature.as_ref())
            .find(|m| m.id == id)
    }

    /// A companion can appear on the bar, in the pool and under GUI.SelectedChar at once.
    /// Keep every copy current for movie reads before the next party refresh.
    pub fn creature_views_mut(&mut self) -> impl Iterator<Item = &mut Member> {
        self.members
            .iter_mut()
            .chain(self.summons.iter_mut().flatten())
            .chain(&mut self.pool_members)
            .chain(&mut self.outsider)
            .chain(&mut self.chargen_creature)
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::tree::Tree;

    /// `CCParty::CCParty` 0x0063A3C0 builds a new party's alert container empty (`Notifications::Notifications`
    /// 0x00629520 at 0x0063A81E): the old party's alerts, uber alerts and level-up marks are not the new one's, under
    /// a new object id or under the old party's (a save's load: `CCPlayer::CreateParty` 0x0069D200 given the save's
    /// ObjectID by `GameModeLoading::UpdateGameLoad` 0x006C76F0). The same party keeps them.
    #[test]
    fn a_new_partys_alerts_are_empty() {
        use crate::gui::panels::approval::AlertView;
        let alerted = || {
            let mut tree = Tree::default();
            tree.set_party(5, true);
            tree.alerts.list.push(AlertView::default());
            tree.alerts.uber.push_back(AlertView::default());
            tree.alerts.level_up.push(9);
            tree
        };
        let mut tree = alerted();
        tree.set_party(5, false);
        assert_eq!(tree.alerts.list.len(), 1, "the same party keeps its alerts");
        for (party, what) in [
            (6, "a new party under a new id"),
            (5, "a new party under the old one's id"),
        ] {
            let mut tree = alerted();
            tree.set_party(party, true);
            assert!(tree.alerts.list.is_empty(), "{what}");
            assert!(tree.alerts.uber.is_empty(), "{what}");
            assert!(tree.alerts.level_up.is_empty(), "{what}");
            assert_eq!(tree.party, party, "{what}");
        }
    }

    /// A creature view of id `id` and name `name`.
    fn creature(id: u32, name: &str) -> crate::gui::views::Member {
        crate::gui::views::Member {
            id,
            name: name.into(),
            ..Default::default()
        }
    }

    /// `CCParty`'s constructor files the pool as `Party.PoolMembers` (CCParty.cpp:3385, 0x0063A3C0): its count is the
    /// pool's, and member n reads as the n-th creature of the pool, whom the item upgrade lists in camp and the store's
    /// picker lists (`NumPartyPoolMembers`, `.Name`, `.ID`); past the end nothing.
    #[test]
    fn party_pool_members_0x0063a3c0_are_the_pools_creatures() {
        let mut tree = Tree::default();
        assert_eq!(tree.count("Party.PoolMembers"), 0);
        tree.pool_members = vec![creature(4, "Hero"), creature(9, "Alistair")];
        assert_eq!(tree.count("Party.PoolMembers"), 2);
        assert_eq!(tree.get("Party.PoolMembers.1.ID").as_deref(), Some("9"));
        assert_eq!(tree.get("Party.PoolMembers.1.Name").as_deref(), Some("Alistair"));
        assert_eq!(tree.get("Party.PoolMembers.2.ID"), None);
    }

    /// `Party.Summons` is the bar's four slots however many are filled (CCParty.cpp:3396; `RebuildBar` 0x00635B60 sets
    /// four, -1 where a member has no summon): a slot's creature reads as its own token, an empty slot nothing
    /// (`FindMember` 0x00631AB0 finds no object for -1), as portraits.gfx reads `Party.Summons.<n>.ID` for each
    /// summon's portrait.
    #[test]
    fn party_summons_0x00635b60_are_four_slots_and_an_empty_one_reads_nothing() {
        let mut tree = Tree::default();
        assert_eq!(tree.count("Party.Summons"), 4);
        assert_eq!(tree.get("Party.Summons.0.ID"), None);
        tree.summons[1] = Some(creature(30, "Wolf"));
        assert_eq!(tree.count("Party.Summons"), 4);
        assert_eq!(tree.get("Party.Summons.0.ID"), None);
        assert_eq!(tree.get("Party.Summons.1.ID").as_deref(), Some("30"));
        assert_eq!(tree.get("Party.Summons.1.Name").as_deref(), Some("Wolf"));
        assert_eq!(tree.get("Party.Summons.4.ID"), None);
    }

    /// `GuiExternal::CanLevelUpFromCharacterSheet` 0x00713FE0 answers for any creature by its id (`GetCreatureById`):
    /// the tree finds a creature's view among the bar's members, the summons, the pool (in camp the record of a
    /// follower off the bar), the screens' creature outside the party and creation's; an id it has no view of finds
    /// none.
    #[test]
    fn can_level_up_from_character_sheet_0x00713fe0_finds_any_creature_the_tree_shows() {
        let mut tree = Tree::default();
        tree.members.push(creature(4, "Hero"));
        tree.summons[0] = Some(creature(30, "Wolf"));
        tree.pool_members = vec![creature(4, "Hero"), creature(9, "Alistair")];
        tree.outsider = Some(creature(12, "Dog"));
        for id in [4, 30, 9, 12] {
            assert_eq!(tree.creature(id).map(|m| m.id), Some(id));
        }
        assert!(tree.creature(77).is_none());
    }

    /// `RebuildBar` sets the summons' array (`summons.Set` at 0x00635F2E), which tells its observers only when the
    /// slots differ: portraits.gfx observes `Party.Summons.<n>` (`Player1Summon_mc_init`) to show or hide a summon's
    /// portrait, and is told when a summon comes, not again while it stays. The pool's list is told the same way.
    #[test]
    fn the_summons_and_the_pool_tell_their_observers_when_they_change() {
        let mut tree = Tree::default();
        tree.file_lists();
        let before = (tree.trail("Party.Summons.0"), tree.trail("Party.PoolMembers.0"));
        tree.file_lists();
        assert_eq!(
            (tree.trail("Party.Summons.0"), tree.trail("Party.PoolMembers.0")),
            before,
            "nothing changed"
        );
        tree.summons[0] = Some(creature(30, "Wolf"));
        tree.pool_members.push(creature(4, "Hero"));
        tree.file_lists();
        assert_ne!(tree.trail("Party.Summons.0"), before.0);
        assert_ne!(tree.trail("Party.PoolMembers.0"), before.1);
    }

    #[test]
    fn party_hero_exposes_heroic_party_stats_for_console_journal() {
        let mut hero = creature(4, "Warden");
        hero.attributes
            .insert(crate::world::properties::set::PARTY_FIRST + 1, (42.0, 42.0));
        let tree = Tree {
            hero: 4,
            members: vec![hero],
            ..Default::default()
        };
        assert_eq!(tree.get("Party.Hero.ID").as_deref(), Some("4"));
        assert_eq!(tree.get("Party.Hero.Name").as_deref(), Some("Warden"));
        assert_eq!(tree.get("Party.Hero.HeroicPartyStats.1.Total").as_deref(), Some("42"));
    }
}
