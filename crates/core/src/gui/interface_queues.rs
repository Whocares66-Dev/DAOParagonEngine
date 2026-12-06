//! The interface's queues the host drains: the save requests; and, for the tests, the notices and alerts told to it
//! ([`crate::world::World::tell`]) in the shapes the tests read.

use crate::world::WorldState;

/// DoAutoSave's request (513), taken: whether a script asked for an autosave since the host last looked.
pub fn take_autosave(world: &mut WorldState) -> bool {
    std::mem::take(&mut world.interface_mut().autosave_asked)
}

/// SaveGamePostCampaign's request (kind 3, 0x00660BE0), taken: whether the script asked since the host last looked.
pub fn take_post_campaign_save(world: &mut WorldState) -> bool {
    std::mem::take(&mut world.interface_mut().post_campaign_save_asked)
}

/// The approval notices told the interface (the floating "approval changed" text) and not yet taken, taken: follower and
/// amount.
#[cfg(test)]
pub(crate) fn take_approval_notices(world: &mut crate::world::World) -> Vec<(u32, i32)> {
    world
        .take_told::<crate::gui::ApprovalNotice>()
        .into_iter()
        .map(|n| (n.follower, n.amount))
        .collect()
}

/// The level-up marks told the interface (`Notifications::SetLevelUp`'s calls) and not yet taken, taken: creature and flag.
#[cfg(test)]
pub(crate) fn take_level_up_notices(world: &mut crate::world::World) -> Vec<(u32, bool)> {
    world
        .take_told::<crate::gui::LevelUpNotice>()
        .into_iter()
        .map(|n| (n.creature, n.set))
        .collect()
}

/// The alerts the gold, tactics and ability commands told the interface and not yet taken, taken in order (see
/// [`crate::gui::AlertRequest`]).
#[cfg(test)]
pub(crate) fn take_alert_requests(world: &mut crate::world::World) -> Vec<crate::gui::AlertRequest> {
    world.take_told::<crate::gui::AlertRequest>()
}

/// Whether the party's "Items received" alert was told since the last take: the host's notifications movie shows it as
/// `Party.Alerts`' type 3.
#[cfg(test)]
pub(crate) fn take_items_alert(world: &mut crate::world::World) -> bool {
    !world.take_told::<crate::gui::ItemsReceived>().is_empty()
}

/// Whether the party's "Items received" alert was told and is kept, not taken.
#[cfg(test)]
pub(crate) fn items_alert_told(world: &crate::world::World) -> bool {
    !world.told::<crate::gui::ItemsReceived>().is_empty()
}

/// The level-up marks told and kept, not taken: creature and flag.
#[cfg(test)]
pub(crate) fn level_up_notices_told(world: &crate::world::World) -> Vec<(u32, bool)> {
    world
        .told::<crate::gui::LevelUpNotice>()
        .into_iter()
        .map(|n| (n.creature, n.set))
        .collect()
}

/// The approval notices told and kept, not taken: follower and amount.
#[cfg(test)]
pub(crate) fn approval_notices_told(world: &crate::world::World) -> Vec<(u32, i32)> {
    world
        .told::<crate::gui::ApprovalNotice>()
        .into_iter()
        .map(|n| (n.follower, n.amount))
        .collect()
}

/// The creatures whose portraits were told to render again, kept, not taken, in order.
#[cfg(test)]
pub(crate) fn portraits_told(world: &crate::world::World) -> Vec<u32> {
    world
        .told::<crate::gui::PortraitRender>()
        .into_iter()
        .map(|p| p.creature)
        .collect()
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
