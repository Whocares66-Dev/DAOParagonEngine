//! The army bar as the movie reads it (`ArmyControl.*`): its buttons and the paths below it. Moved from the app's ui/army.rs (#392).

/// One button as the movie reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmySlot {
    pub id: i32,
    pub state: i32,
    pub health: i32,
    pub updated: bool,
    /// `CooldownTime` (ArmyInfo +0xA0, the seconds left) and `CooldownPercent` (+0xB0, the part left): 0 with no cooldown.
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

/// The engine's empty ArmyInfo: id 0, state 0, health -1, not updated.
pub fn empty() -> ArmySlot {
    ArmySlot {
        health: -1,
        ..Default::default()
    }
}

/// A path the bar answers: `Some(answer)`, `None` for one it does not know.
pub fn get(army: Option<&ArmyView>, path: &str) -> Option<Option<String>> {
    let rest = path.strip_prefix("ArmyControl.")?;
    let view = army?;
    let flag = |b: bool| Some(u8::from(b).to_string());
    let parts: Vec<&str> = rest.split('.').collect();
    Some(match parts.as_slice() {
        ["ActionSet"] => Some(view.action_set.to_string()),
        ["NewActionSet"] => flag(view.new_action_set),
        ["Enabled"] => flag(view.enabled),
        ["Armies", n, f] => {
            let blank = empty();
            let s = view.slots.get(n.parse::<usize>().ok()?).unwrap_or(&blank);
            match *f {
                "ArmyId" => Some(s.id.to_string()),
                "State" => Some(s.state.to_string()),
                "Health" => Some(s.health.to_string()),
                "Updated" => flag(s.updated),
                "CooldownTime" => Some(s.cooldown_time.to_string()),
                "CooldownPercent" => Some(s.cooldown_percent.to_string()),
                _ => None,
            }
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interface::tree::Tree;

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
