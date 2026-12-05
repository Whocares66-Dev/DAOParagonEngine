//! The interface's queues the host drains: save requests, notices and alerts.

use crate::world::WorldState;

/// DoAutoSave's request (513), taken: whether a script asked for an autosave since the host last looked.
pub fn take_autosave(world: &mut WorldState) -> bool {
    std::mem::take(&mut world.interface.autosave_asked)
}

/// SaveGamePostCampaign's request (kind 3, 0x00660BE0), taken: whether the script asked since the host last looked.
pub fn take_post_campaign_save(world: &mut WorldState) -> bool {
    std::mem::take(&mut world.interface.post_campaign_save_asked)
}

/// The approval notices waiting for the interface (the floating "approval changed" text), taken: follower and amount.
pub fn take_approval_notices(world: &mut WorldState) -> Vec<(u32, i32)> {
    std::mem::take(&mut world.interface.approval_notices)
}

/// The level-up marks waiting for the interface (`Notifications::SetLevelUp`'s calls), taken: creature and flag.
pub fn take_level_up_notices(world: &mut WorldState) -> Vec<(u32, bool)> {
    std::mem::take(&mut world.interface.level_up_notices)
}

/// The alerts the gold, tactics and ability commands raised, taken in order (see [`crate::gui::AlertRequest`]).
pub fn take_alert_requests(world: &mut WorldState) -> Vec<crate::gui::AlertRequest> {
    std::mem::take(&mut world.interface.alert_requests)
}

/// The party's "Items received" alert, if one was raised since the last take (`Interface::items_alert`): the host's
/// notifications movie shows it as `Party.Alerts`' type 3.
pub fn take_items_alert(world: &mut WorldState) -> bool {
    std::mem::take(&mut world.interface.items_alert)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::ADD_CREATURE_MONEY;
    use crate::scripting::commands::names::SET_CREATURE_MONEY;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The money notice (`Notifications::AddMoney`) is raised for a member of the active party, with bNotify and a
    /// change: AddGold's amount (0x0066AC04), SetGold's difference (0x0066AB16); never for a creature outside the party.
    #[test]
    fn money_changes_raise_the_notice_for_the_active_party_only() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(150), O(hero), I(1)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(0), O(hero), I(1)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(1)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(1)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(130), O(hero), I(0)]);
        assert_eq!(take_alert_requests(&mut w), [Money(150), Money(-50)]);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }
}
