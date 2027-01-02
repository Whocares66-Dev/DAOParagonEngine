//! The army bar as the movie reads it (`ArmyControl.*`): its buttons and the paths below it, and what the movie writes
//! back. Moved from the app's ui/army.rs (#392).

use crate::world::objects::plot_actions::PlotActions;

/// One button as the movie reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmySlot {
    pub id: i32,
    pub state: i32,
    pub health: i32,
    pub updated: bool,
    /// `CooldownTime` (ArmyInfo +0xA0, the seconds left) and `CooldownPercent` (+0xB0, the part left): 0 with no
    /// cooldown.
    pub cooldown_time: f32,
    pub cooldown_percent: f32,
}

/// The bar as the movie reads it (`ArmyControl.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmyView {
    pub action_set: i32,
    pub new_action_set: bool,
    pub enabled: bool,
    pub slots: Vec<ArmySlot>,
}

impl ArmyView {
    /// The control as the movie reads it: its set, its new-set flag and `Enabled`, and for each slot of the shown list
    /// the slot's ArmyInfo: the action's state (0 where no script set one), its count (`Health`, ArmyInfo +0x7C,
    /// [`ARMY_INFO_DEFAULT_COUNT`](crate::world::objects::plot_actions::ARMY_INFO_DEFAULT_COUNT) where none set one), its Updated flag and what its cooldown has left (0 with none);
    /// an empty slot is the engine's [`empty`] one.
    pub fn of(actions: &PlotActions) -> Self {
        let slots = (0..actions.shown.len())
            .map(|slot| {
                let Some(a) = actions.shown_info(slot) else {
                    return empty();
                };
                let cooldown = a.cooldown.as_ref();
                ArmySlot {
                    id: a.id,
                    state: a.state,
                    health: a.count,
                    updated: a.updated,
                    cooldown_time: cooldown.map_or(0.0, |c| c.remaining),
                    cooldown_percent: cooldown.map_or(0.0, |c| c.percent),
                }
            })
            .collect();
        Self {
            action_set: actions.set,
            new_action_set: actions.new_set,
            enabled: actions.enabled,
            slots,
        }
    }
}

/// The engine's empty ArmyInfo: id 0, state 0, health -1, not updated.
pub fn empty() -> ArmySlot {
    ArmySlot {
        health: -1,
        ..Default::default()
    }
}

/// A path the bar answers: `Some(answer)`, `None` for one it does not know.
pub fn get(army: Option<&ArmyView>, path: &str) -> Option<Option<String>> {
    use super::openers::{flag, index, with_parts};
    let rest = path.strip_prefix("ArmyControl.")?;
    let view = army?;
    Some(with_parts(rest, |parts| match parts {
        ["ActionSet"] => Some(view.action_set.to_string()),
        ["NewActionSet"] => Some(flag(view.new_action_set)),
        ["Enabled"] => Some(flag(view.enabled)),
        ["Armies", n, f] => {
            let blank = empty();
            let s = view.slots.get(index(n)?).unwrap_or(&blank);
            match *f {
                "ArmyId" => Some(s.id.to_string()),
                "State" => Some(s.state.to_string()),
                "Health" => Some(s.health.to_string()),
                "Updated" => Some(flag(s.updated)),
                "CooldownTime" => Some(s.cooldown_time.to_string()),
                "CooldownPercent" => Some(s.cooldown_percent.to_string()),
                _ => None,
            }
        }
        _ => None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tree::Tree;

    /// Each slot of the shown list is its action's ArmyInfo (0x006FCBD0, count -1 where none was set, and its
    /// Updated flag), and an empty slot the engine's empty one; the set and its flags are the control's.
    #[test]
    fn each_shown_slot_is_its_actions_info() {
        let mut actions = PlotActions {
            set: 2,
            new_set: true,
            ..Default::default()
        };
        actions.load_table([(9, 2)]);
        actions.shown = vec![Some(0), None];
        actions.table[0].state = 1;
        actions.table[0].updated = true;
        let view = ArmyView::of(&actions);
        assert_eq!((view.action_set, view.new_action_set, view.enabled), (2, true, true));
        let shown = ArmySlot {
            id: 9,
            state: 1,
            health: -1,
            updated: true,
            ..Default::default()
        };
        let blank = ArmySlot {
            health: -1,
            ..Default::default()
        };
        assert_eq!(view.slots, [shown, blank]);
    }

    /// The movie's `NewActionSet` clears the new set's flag and a slot's `Updated` clears its action's flag, each write
    /// taken out of the tree; a write of a slot past the shown list is left.
    #[test]
    fn the_movies_writes_clear_the_new_set_and_a_rolled_over_actions_updated_flag() {
        let mut w = crate::world::World::default();
        {
            let actions = &mut w.plots_mut().actions;
            actions.new_set = true;
            actions.load_table([(9, 1), (10, 1)]);
            actions.shown = vec![Some(0), Some(1), None];
            for a in &mut actions.table {
                a.updated = true;
            }
        }
        let mut tree = Tree::default();
        assert!(tree.set_attribute_in_world(Some(&mut w), "ArmyControl.NewActionSet", "0"));
        assert!(tree.set_attribute_in_world(Some(&mut w), "ArmyControl.Armies.1.Updated", "0"));
        assert!(!tree.set_attribute_in_world(Some(&mut w), "ArmyControl.Armies.3.Updated", "0"));
        let actions = &w.plots().actions;
        assert!(!actions.new_set);
        assert!(actions.table[0].updated && !actions.table[1].updated);
    }

    #[test]
    fn the_slots_are_read_by_path() {
        let tree = Tree {
            army: Some(ArmyView {
                action_set: 2,
                new_action_set: true,
                enabled: true,
                slots: vec![ArmySlot {
                    id: 12,
                    state: 1,
                    health: -1,
                    updated: true,
                    cooldown_time: f32::MAX,
                    cooldown_percent: f32::MIN_POSITIVE,
                }],
            }),
            ..Default::default()
        };
        assert_eq!(tree.get("ArmyControl.ActionSet").as_deref(), Some("2"));
        assert_eq!(tree.get("ArmyControl.NewActionSet").as_deref(), Some("1"));
        assert_eq!(tree.get("ArmyControl.Armies.0.ArmyId").as_deref(), Some("12"));
        assert_eq!(tree.get("ArmyControl.Armies.0.Updated").as_deref(), Some("1"));
        assert_eq!(tree.get("ArmyControl.Armies.3.ArmyId").as_deref(), Some("0"));
        assert_eq!(tree.get("ArmyControl.Armies.3.Health").as_deref(), Some("-1"));
        // The cooldown the action has left (ArmyInfo +0xA0, +0xB0), 0 for a slot with none.
        assert_eq!(
            tree.get("ArmyControl.Armies.0.CooldownTime"),
            Some(f32::MAX.to_string())
        );
        assert_eq!(
            tree.get("ArmyControl.Armies.0.CooldownPercent"),
            Some(f32::MIN_POSITIVE.to_string())
        );
        assert_eq!(tree.get("ArmyControl.Armies.3.CooldownPercent").as_deref(), Some("0"));
    }
}
