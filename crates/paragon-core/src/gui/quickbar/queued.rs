use super::has_party_data;
use crate::game::commands::{CommandData, USE_ABILITY};
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `CCCreatureStats::RefreshQueuedAbilities` (0x0071E1D0, the last call of `CCParty::UpdateMemberGuiStats` for each
/// member, 0x0062FF80) with `CreatureAbilities::RefreshReadyFlags` (0x0062E7D0): nothing for stats without their party
/// data (+0x1B4 null). The uses are gathered: each use-ability command (type 0x19) in the creature's queue, then the
/// command under way where it is one, by its ability (the command's int 0) and its item (its object 1). For each, the
/// ability instance `FindInstance` gives for the ability and the item's tag (no tag where the id names no item,
/// `QueuedItemTag`) has its `PendingActivation` (+0x168) set to whether its cooldown's time left is exactly 0 (no timer
/// counts as 0), its Status is 0 and its IsError (+0x78) is 0; IsWarning (+0x98), the fourth term, is written by
/// nothing in the exe and stays the constructor's 0. Then each use of the last pass's list that is not in this one
/// (`AbilityChains::CollectEntriesNotIn` 0x0062E2C0, compared by ability and item id) has its instance's flag cleared,
/// and this pass's list is kept for the next. So a use still queued whose ability is cooling, switched on or refused
/// shows no pending mark, and an ability whose use ended or was removed loses its mark at the next pass.
///
/// The instance is keyed as [`Quickbar::errors`](super::Quickbar::errors) keys it: the ability and the tag of the item
/// instance found (empty for one of the creature's own abilities).
pub fn refresh_queued_abilities(f: &mut Functions<'_>, o: u32) {
    if !has_party_data(f.game.world, o) {
        return;
    }
    let data = f.game.tables();
    let world = &mut *f.game.world;
    if world.abilities(o).is_none() || world.orders(o).is_none() {
        return;
    }
    let bar = world.interface_mut().quickbars.get_mut(&o).unwrap();
    let mut pending = std::mem::take(&mut bar.pending);
    let mut last_queued = std::mem::take(&mut bar.last_queued);

    let world: &World = world;
    let abilities = world.abilities(o).unwrap();
    let orders = world.orders(o).unwrap();
    let use_of = |c: &CommandData| {
        (c.kind == USE_ABILITY).then(|| {
            (
                c.ints.first().copied().unwrap_or(0),
                c.objects.get(1).copied().unwrap_or(OBJECT_INVALID),
            )
        })
    };
    let queued = orders
        .commands
        .iter()
        .filter_map(use_of)
        .chain(orders.current.as_ref().and_then(use_of));
    // `FindInstance(ability, QueuedItemTag(item))`: use the instance's exact spelling for the pending key.
    let instance_tag = |ability: i32, item: u32| -> Option<&str> {
        let asked = world
            .get(item)
            .filter(|i| i.kind == ObjectType::Item)
            .map_or("", |i| i.tag.as_str());
        crate::game::combat::ability::find_instance_for(world, data, o, ability, asked)?;
        Some(crate::game::party::item_abilities::instance_of(world, o, ability, asked).map_or("", |i| i.tag.as_str()))
    };
    let bar = &world.interface().quickbars[&o];
    for (ability, item) in queued.clone() {
        if let Some(tag) = instance_tag(ability, item) {
            let ready = abilities.cooldowns().remaining(ability, tag) == 0.0
                && world.creature(o).map_or(0, |c| c.ability_status(ability)) == 0
                && bar.error(ability, tag) == -1;
            set_pending(&mut pending, ability, tag, ready);
        }
    }
    // Clear ended uses after marking current ones. Different item IDs can resolve to the same instance.
    for &(ability, item) in &last_queued {
        if !queued.clone().any(|use_key| use_key == (ability, item))
            && let Some(tag) = instance_tag(ability, item)
        {
            set_pending(&mut pending, ability, tag, false);
        }
    }
    last_queued.clear();
    last_queued.extend(queued);
    let bar = f.game.world.interface_mut().quickbars.get_mut(&o).unwrap();
    bar.pending = pending;
    bar.last_queued = last_queued;
}

fn set_pending(pending: &mut Vec<(i32, String)>, ability: i32, tag: &str, ready: bool) {
    let mut existing_tag = None;
    pending.retain_mut(|(a, t)| {
        if *a != ability || t != tag {
            return true;
        }
        if ready && existing_tag.is_none() {
            existing_tag = Some(std::mem::take(t));
        }
        false
    });
    if ready {
        pending.push((ability, existing_tag.unwrap_or_else(|| tag.to_owned())));
    }
}
