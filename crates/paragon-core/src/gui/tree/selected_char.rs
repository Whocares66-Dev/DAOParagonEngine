//! `GUI::DragonAgeGUISystem::SetSelectedChar`: the screens' creature.

use crate::gui::tree::Tree;

impl Tree {
    /// `GUI::DragonAgeGUISystem::SetSelectedChar` (0x0060C830): the screens' creature (+0x15C); `None` is the
    /// controlled one. The index (and `outsider` for a pool member outside the active party) follows at once, for a
    /// movie that reads it before the tree is next made. The world's half, the creature's quickbar
    /// (`crate::gui::quickbar::set_selected_char`), is asked of the frame's pass, in the order called
    /// ([`Self::selected_asks`]).
    pub fn set_selected_char(&mut self, creature: Option<u32>) {
        self.selected_char = creature;
        let id = creature.unwrap_or(self.last_controlled);
        self.selected = self.members.iter().position(|m| m.id == id).unwrap_or(usize::MAX);
        if self.selected != usize::MAX {
            self.outsider = None;
        } else if self.outsider.as_ref().is_none_or(|m| m.id != id) {
            self.outsider = self.pool_members.iter().find(|m| m.id == id).cloned();
        }
        self.lists.set_selected_char(self.screens_creature());
        self.selected_asks.push(id);
    }

    /// `GUI::DragonAgeGUISystem::SelectDefaultCharacter` (0x0060C890), from the GUI mode's enter (0x007188A3) and the
    /// explore mode's (0x0070E959, the combat mode's too): the follower asked for ([`Self::gui_follower`], +0x1F4)
    /// selected and taken (0x0060C8A4), else the controlled creature or, where it is a summon in the GUI mode,
    /// `redirect` ([`crate::game::effects::holder::summon_redirect`], 0x0060C906).
    pub fn select_default_character(&mut self, redirect: Option<u32>) {
        let follower = self.gui_follower.take();
        self.set_selected_char(follower.or(redirect));
    }

    /// Part of `CCParty::OnSelectionChanged` (0x00637220): the screens' share, every change of the selection, whether
    /// or not it moves control, ends with `SetSelectedChar(GetControlledCreatureId())` (0x00637432-0x0063743A), so the
    /// screens' creature is the controlled one again and a follower the arrows or an alert picked is dropped. Told by
    /// the observer (`crate::game::party::selection::SelectionChanged`), each taken in its order
    /// ([`Self::take_selection_changes`]). The `SelectedChar` token it also sets (0x00637420) is the controlled
    /// creature, read live.
    pub fn on_selection_changed(&mut self, controlled: u32) {
        self.last_controlled = controlled;
        self.set_selected_char(None); // CALL 0x0060C830 at 0x0063743A
    }

    /// [`Self::on_selection_changed`] of each change the selection's observer told and the host has not yet carried
    /// out, in the order told, each taken once: what the host runs before the screens next read or set their creature.
    pub fn take_selection_changes(&mut self, world: &mut crate::world::World) {
        for change in world.take_told::<crate::game::party::selection::SelectionChanged>() {
            self.on_selection_changed(change.controlled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CCParty::OnSelectionChanged` 0x00637220 ends with `SetSelectedChar(GetControlledCreatureId())`
    /// (0x00637432-0x0063743A) on every change: a follower the arrows picked is dropped for the controlled creature,
    /// even where control did not move.
    #[test]
    fn on_selection_changed_0x00637220_makes_the_controlled_creature_the_screens_again() {
        let mut tree = Tree::default();
        tree.on_selection_changed(1);
        tree.set_selected_char(Some(2));
        assert_eq!(tree.selected_char, Some(2));
        tree.on_selection_changed(1);
        assert_eq!(tree.selected_char, None, "the same controlled creature: still reset");
        assert_eq!(tree.last_controlled, 1);
        tree.set_selected_char(Some(2));
        tree.on_selection_changed(3);
        assert_eq!(tree.selected_char, None);
        assert_eq!(tree.last_controlled, 3);
    }

    /// `SelectDefaultCharacter` (0x0060C890), from the explore mode's enter (0x0070E959): with no follower asked for
    /// (+0x1F4 -1) the screens' creature goes back to the controlled one (`None`), a follower the arrows left selected
    /// dropped.
    #[test]
    fn select_default_character_0x0060c890_with_none_asked_for_selects_the_controlled_creature() {
        let mut tree = Tree::default();
        tree.on_selection_changed(1);
        tree.set_selected_char(Some(2));
        tree.select_default_character(None);
        assert_eq!(tree.selected_char, None);
    }

    /// 0x0060C89F-0x0060C8A4: a follower asked for is selected and the request taken (+0x1F4 := -1), so the next call
    /// selects the controlled creature; the follower wins over a summon's redirect (the return at 0x0060C8AF comes
    /// first).
    #[test]
    fn select_default_character_0x0060c890_selects_and_takes_the_follower_asked_for() {
        let mut tree = Tree {
            gui_follower: Some(4),
            ..Default::default()
        };
        tree.select_default_character(Some(9));
        assert_eq!(tree.selected_char, Some(4));
        assert_eq!(tree.gui_follower, None);
        tree.select_default_character(None);
        assert_eq!(tree.selected_char, None);
    }

    /// Every `SetSelectedChar` (0x0060C830) is asked of the frame's quickbar pass with the creature it was called with,
    /// in order, a repeat too: the selected one, the controlled one for `None` (`GetControlledCreatureId`, as
    /// `SelectDefaultCharacter` 0x0060C890 passes it), and the controlled one `OnSelectionChanged` passes (0x0063743A).
    #[test]
    fn set_selected_char_0x0060c830_asks_each_call_of_the_quickbar_pass() {
        let mut tree = Tree::default();
        tree.on_selection_changed(1);
        tree.set_selected_char(Some(2));
        tree.set_selected_char(Some(2));
        tree.select_default_character(None);
        tree.on_selection_changed(3);
        assert_eq!(tree.selected_asks, [1, 2, 2, 1, 3]);
    }

    /// With no follower asked for, the summon's redirect (0x0060C910) is the screens' creature.
    #[test]
    fn select_default_character_0x0060c890_selects_the_redirect_with_no_follower() {
        let mut tree = Tree::default();
        tree.select_default_character(Some(9));
        assert_eq!(tree.selected_char, Some(9));
    }

    /// 0x00613BEA: `SelectedChar` (+0x15C) is made from -1, no creature picked: the screens read the controlled one.
    #[test]
    fn dragon_age_gui_system_0x00613b40_selected_char_starts_as_the_controlled_creature() {
        let mut t = Tree::default();
        assert_eq!(t.selected_char, None);
        t.on_selection_changed(5);
        assert_eq!(t.selected_char, None);
    }

    /// 0x00613CD0: no follower is asked for (+0x1F4 = -1), so the first default selection is the controlled creature.
    #[test]
    fn dragon_age_gui_system_0x00613b40_no_follower_is_asked_for() {
        let mut t = Tree::default();
        assert_eq!(t.gui_follower, None);
        t.select_default_character(None);
        assert_eq!(t.selected_char, None);
    }

    /// Selecting a pool member outside the active party updates `outsider` from `pool_members` in the same call
    /// (and clears stale outsiders when switching to an active member, summon, or unknown id), so immediate movie
    /// reads (`ComparePicker` -> `RefreshTooltips`) see the new creature before the next refresh.
    #[test]
    fn set_selected_char_syncs_outsider_from_pool_members_immediately() {
        use crate::gui::views::Member;

        let member = |id, name: &str| Member {
            id,
            name: name.into(),
            ..Member::default()
        };
        let mut t = Tree {
            members: vec![member(4, "Hero"), member(5, "Alistair")],
            pool_members: vec![
                member(4, "Hero"),
                member(5, "Alistair"),
                member(8, "Sten"),
                member(9, "Wynne"),
            ],
            last_controlled: 4,
            ..Tree::default()
        };
        t.summons[0] = Some(member(30, "Wolf"));

        t.set_selected_char(Some(8));
        assert_eq!(t.selected, usize::MAX);
        assert_eq!(t.screens_creature(), Some(8));
        assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Sten"));

        // Switching from one pool outsider to another replaces `outsider` immediately.
        t.set_selected_char(Some(9));
        assert_eq!(t.screens_creature(), Some(9));
        assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Wynne"));

        // Switching to a summon clears the stale outsider and resolves the summon.
        t.set_selected_char(Some(30));
        assert!(t.outsider.is_none());
        assert_eq!(t.screens_creature(), Some(30));
        assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Wolf"));

        // Switching to an active member clears `outsider`.
        t.set_selected_char(Some(8));
        assert!(t.outsider.is_some());
        t.set_selected_char(Some(5));
        assert!(t.outsider.is_none());
        assert_eq!(t.selected, 1);
        assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Alistair"));

        // Switching to an unknown id clears any stale outsider rather than returning it.
        t.set_selected_char(Some(8));
        assert_eq!(t.screens_creature(), Some(8));
        t.set_selected_char(Some(u32::MAX));
        assert!(t.outsider.is_none());
        assert_eq!(t.screens_creature(), None);
        assert_eq!(t.get("GUI.SelectedChar.Name"), None);
    }
}
