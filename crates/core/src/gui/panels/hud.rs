//! The party as the HUD reads it, below the root `Party` (`CCParty`, filed by its constructor 0x0063A3C0): its members
//! (`Members`, the party bar's creatures, each read as a creature, creature.rs), the selection, the money and the
//! backpack's size, the quickbar's settings, the hold switch, the picker's status, and the approval and alert lists
//! (approval.rs).

use crate::gui::tree::Tree;

impl Tree {
    /// The world's party object as the tree reads it. A party other than the one the alerts belong to is a new one, made
    /// by `CCParty::CCParty` (0x0063A3C0), whose alert container is built empty (`Notifications::Notifications`
    /// 0x00629520, the CALL at 0x0063A81E on +0x330): no alert, no uber alert, no level-up mark and nothing notified.
    pub fn set_party(&mut self, party: u32) {
        if self.party != party {
            self.party = party;
            self.alerts = Default::default();
        }
    }

    /// A path below `Party`.
    pub(crate) fn party_path(&self, rest: &[&str]) -> Option<String> {
        let money = || crate::game::items::money::update_denominations(self.money);
        match rest {
            // A list's own text is empty (lists.rs): the bar is told when its members change.
            ["Members"] => Some(String::new()),
            ["Members", n, tail @ ..] => self.member(n.parse().ok()?, tail),
            ["Hero", "ID"] => Some(self.hero.to_string()),
            ["CapturedOnDeath"] => Some(u8::from(self.captured).to_string()),
            ["BackpackSort"] => Some(self.sort.to_string()),
            ["InCamp"] => Some(u8::from(self.in_camp).to_string()),
            ["MemberSelected", n] => {
                let m = self.members.get(n.parse::<usize>().ok()?)?;
                Some(u8::from(self.selection.contains(&m.id)).to_string())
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
            ["QuickbarLocked"] => Some(u8::from(self.quickbar_locked).to_string()),
            ["QuickbarExpandValue"] => Some(self.quickbar_expand.to_string()),
            ["HoldPositions"] => Some(u8::from(self.hold).to_string()),
            ["PartyPickerGUIStatus"] => Some(self.picker_status.to_string()),
            ["Approval", ..] | ["Alerts", ..] | ["UberAlerts", ..] => {
                crate::gui::panels::approval::get(&self.approvals, &self.alerts, rest)
            }
            _ => None,
        }
    }

    /// How many members a list below `Party` holds, none for another path.
    pub(crate) fn party_count(&self, path: &str) -> Option<usize> {
        match path {
            "Party.Members" => Some(self.members.len()),
            "Party.Approval" => Some(self.approvals.len()),
            "Party.Alerts" => Some(self.alerts.list.len()),
            "Party.UberAlerts" => Some(self.alerts.uber.len()),
            "Party.Summons" | "Party.PoolMembers" => Some(0),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::tree::Tree;

    /// `CCParty::CCParty` 0x0063A3C0 builds a new party's alert container empty (`Notifications::Notifications` 0x00629520 at
    /// 0x0063A81E): the old party's alerts, uber alerts and level-up marks are not the new one's. The same party keeps them.
    #[test]
    fn a_new_partys_alerts_are_empty() {
        use crate::gui::panels::approval::AlertView;
        let mut tree = Tree::default();
        tree.set_party(5);
        tree.alerts.list.push(AlertView::default());
        tree.alerts.uber.push_back(AlertView::default());
        tree.alerts.level_up.push(9);
        tree.set_party(5);
        assert_eq!(tree.alerts.list.len(), 1, "the same party keeps its alerts");
        tree.set_party(6);
        assert!(tree.alerts.list.is_empty());
        assert!(tree.alerts.uber.is_empty());
        assert!(tree.alerts.level_up.is_empty());
    }
}
