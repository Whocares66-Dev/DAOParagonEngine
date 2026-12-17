//! Keep a stationary pointer's tooltip with its quickbar icon.

use crate::ui::gui::SharedTree;
use paragon_gui::player::{ExternalValue, Gui};

/// Ability and source item last shown in each slot. Changes to cooldown, status and the pending overlay leave the
/// tooltip alone.
#[derive(Default)]
pub(super) struct Hover {
    slots: Vec<(i32, Option<u32>)>,
}

impl Hover {
    /// Improvement over the shipped movie. After CreatureAbilities::RebuildMovieQuickSlots (0x0062E680) changes the
    /// slot instances, QuickBarIconSlot.SetupQuickSlotObserver calls ShowIcon or ClearIcon. ShowIcon reuses the same
    /// clip and UpdateIcon changes its picture, but only AbilityIcon.onRollOverHitArea calls UpdateTooltip. A form
    /// change under a stationary pointer therefore leaves the old TooltipSource on screen.
    ///
    /// Run after token delivery so the movie has rebound its icons. UpdateTooltip calls SetTooltipSource, which
    /// redraws a displayed tooltip and preserves the delay for a pending one. If the slot emptied, its icon is now
    /// m_DisabledAbilityIcon. The movie's rollout cancels its delay and hides the old tooltip.
    pub(super) fn refresh(&mut self, tree: &SharedTree, gui: &mut Gui, front: bool) {
        if let Some((icon, method)) = self.callback(tree, front, |path| gui.get_variable(path)) {
            gui.invoke(&icon, method, &[]);
        }
    }

    fn callback(
        &mut self,
        tree: &SharedTree,
        front: bool,
        mut read: impl FnMut(&str) -> ExternalValue,
    ) -> Option<(String, &'static str)> {
        if !front {
            self.slots.clear();
            return None;
        }
        let mut changed = Vec::new();
        {
            let t = tree.lock();
            self.slots.resize(t.slots.len(), (0, None));
            for (i, (prev, slot)) in self.slots.iter_mut().zip(&t.slots).enumerate() {
                let now = (slot.ability, slot.source.as_ref().map(|item| item.id));
                if prev.0 != 0 && *prev != now {
                    changed.push((i + 1, slot.ability == 0));
                }
                *prev = now;
            }
        }
        // No tree lock across calls into the movie. Quickbar.MakeSlotInitFunction maps zero-based token indices
        // to one-based clips. DisplayTooltip keeps m_ShowIntervalID from rollover through display until rollout.
        for (n, empty) in changed {
            let (clip, method) = if empty {
                ("m_DisabledAbilityIcon", "onRollOutHitArea")
            } else {
                ("m_CurrentAbility", "UpdateTooltip")
            };
            let icon = format!("Quickbar.cm_mcQuickbar.QuickbarSlots_mc.Slot{n}_mc.{clip}");
            if matches!(read(&format!("{icon}.m_ShowIntervalID")), ExternalValue::Number(id) if id != 0.0) {
                return Some((icon, method));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::tree::Slot;

    #[test]
    fn only_the_hovered_replaced_slot_refreshes_and_emptying_it_cancels_the_tooltip() {
        let tree = SharedTree::default();
        let mut hover = Hover::default();
        let slot = |ability| Slot {
            ability,
            ..Slot::default()
        };
        tree.lock().slots = vec![slot(1), slot(2)];
        let idle = |_: &str| -> ExternalValue { panic!("unexpected movie read for an unchanged or unhovered bar") };
        assert_eq!(hover.callback(&tree, true, idle), None);
        tree.lock().slots[1].cooling = 0.3;
        assert_eq!(hover.callback(&tree, true, idle), None);

        let second = "Quickbar.cm_mcQuickbar.QuickbarSlots_mc.Slot2_mc";
        let active = |path: &str| ExternalValue::Number(if path.starts_with(second) { 7.0 } else { 0.0 });
        tree.lock().slots = vec![slot(3), slot(4)];
        assert_eq!(
            hover.callback(&tree, true, active),
            Some((format!("{second}.m_CurrentAbility"), "UpdateTooltip"))
        );
        assert_eq!(hover.callback(&tree, true, idle), None);
        tree.lock().slots[1] = slot(0);
        assert_eq!(
            hover.callback(&tree, true, active),
            Some((format!("{second}.m_DisabledAbilityIcon"), "onRollOutHitArea"))
        );
        tree.lock().slots[0] = slot(5);
        assert_eq!(hover.callback(&tree, true, active), None);
        tree.lock().slots[0] = slot(6);
        assert_eq!(hover.callback(&tree, false, idle), None);
        assert_eq!(hover.callback(&tree, true, idle), None);
    }
}
