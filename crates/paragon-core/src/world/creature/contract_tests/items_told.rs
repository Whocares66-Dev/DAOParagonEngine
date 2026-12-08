//! The creature's requirements: whether a holder is told INVENTORY_ADDED and INVENTORY_REMOVED of its items
//! (`CCCreature::OnItemAdded` 0x006A2EE0 and `OnItemRemoved` 0x006A2FA0, the holder's overrides of `ItemPossessor`'s).

use super::*;
use crate::game::items::{EVENT_INVENTORY_ADDED, EVENT_INVENTORY_REMOVED};

/// The holder a case's item is added to or taken from.
#[derive(Clone, Copy)]
enum Holder {
    /// The hero: the controlled creature, a member of the active party.
    Member,
    /// A creature outside the party pool.
    Stranger,
    /// A creature in the pool at camp (AVAILABLE, not in the active party).
    AtCamp,
    Placeable,
}

/// Who was queued `kind` of `item`, in the order queued.
fn told_of(w: &World, kind: i32, item: u32) -> Vec<u32> {
    w.pending_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == kind && q.event.data.objects() == [item])
        .map(|(to, _)| to)
        .collect()
}

/// The holder of `who`, made in `w`'s area.
fn holder(w: &mut World, area: u32, who: Holder) -> u32 {
    match who {
        Holder::Member => w.hero(),
        Holder::Stranger => creature(w, area, 0, Vec3::ZERO),
        Holder::AtCamp => {
            let c = creature(w, area, 0, Vec3::ZERO);
            crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::AVAILABLE);
            c
        }
        Holder::Placeable => placeable(w, area, Vec3::ZERO),
    }
}

/// One case of an add or a removal: the holder, whether the world has a party, and whether the holder itself is told
/// (`to_controlled`: the controlled creature is told in its place).
struct Case {
    name: &'static str,
    who: Holder,
    party: bool,
    told: bool,
    to_controlled: bool,
}

fn case(name: &'static str, who: Holder, party: bool, told: bool, to_controlled: bool) -> Case {
    Case {
        name,
        who,
        party,
        told,
        to_controlled,
    }
}

/// When an item leaves a creature, the creature shall immediately queue INVENTORY_REMOVED to itself only with no party
/// or as a member of the active party, the flags put back after. [CCCreature::OnItemRemoved 0x006A2FA0: GetParty
/// 0x006A2CC0, the JZ at 0x006A2FD4, IsInParty 0x00631830, the JNZ at 0x006A2FF2, the flag 0x2 at 0x006A2FFB, put back
/// at 0x006A301B; RaiseInventoryRemovedEvent 0x00763240 at 0x00763263; CCPlaceable::OnItemRemoved 0x0074FC60]
#[test]
fn a_removal_is_told_to_a_member_or_with_no_party() {
    let cases = [
        case("the active party's member", Holder::Member, true, true, false),
        case("a stranger, with a party", Holder::Stranger, true, false, false),
        case("a stranger, with no party", Holder::Stranger, false, true, false),
        case("a placeable, with a party", Holder::Placeable, true, true, false),
        case("a placeable, with no party", Holder::Placeable, false, true, false),
    ];
    for c in cases {
        let (mut w, area) = world();
        if !c.party {
            no_party(&mut w);
        }
        let h = holder(&mut w, area, c.who);
        let item = carried(&mut w, h, false);
        let flags = w.inventory_flags().0;
        crate::game::items::inventory::take_item(&mut crate::scripting::delivery::functions(&mut w).game, item);
        assert_eq!(
            !told_of(&w, EVENT_INVENTORY_REMOVED, item).is_empty(),
            c.told,
            "{}",
            c.name
        );
        assert_eq!(w.inventory_flags().0, flags, "{}: the flags put back", c.name);
    }
}

/// When an item is added to a creature, the creature shall immediately place it and queue INVENTORY_ADDED to itself
/// only as a member of the active party (to the controlled creature for a member at camp). [CCCreature::OnItemAdded
/// 0x006A2EE0: GetParty 0x006A2CC0, the JZ at 0x006A2F14, IsInParty 0x00631830, the JZ at 0x006A2F32, the flag 0x2 at
/// 0x006A2F5B put back at 0x006A2F7B; RaiseInventoryAddedEvent 0x00763100 at 0x00763123; CCParty::OnItemAdded
/// 0x006313A0 telling the controlled creature at 0x00631415]
#[test]
fn an_add_is_told_to_an_active_member_alone() {
    let cases = [
        case("the active party's member", Holder::Member, true, true, false),
        case("a stranger, with a party", Holder::Stranger, true, false, false),
        case("a stranger, with no party", Holder::Stranger, false, false, false),
        case(
            "a pool member at camp: the controlled creature",
            Holder::AtCamp,
            true,
            true,
            true,
        ),
    ];
    for c in cases {
        let (mut w, area) = world();
        if !c.party {
            no_party(&mut w);
        }
        let h = holder(&mut w, area, c.who);
        let controlled = crate::game::party::selection::controlled(w.party_state());
        let item = loose_item(&mut w);
        let flags = w.inventory_flags().0;
        crate::game::items::inventory::add_item(&mut crate::scripting::delivery::functions(&mut w).game, item, h);
        let told = told_of(&w, EVENT_INVENTORY_ADDED, item);
        let expected: Vec<u32> = match (c.told, c.to_controlled) {
            (false, _) => Vec::new(),
            (true, false) => vec![h],
            (true, true) => vec![controlled],
        };
        assert_eq!(told, expected, "{}", c.name);
        assert!(w.backpack(h).contains(&item), "{}: placed all the same", c.name);
        assert_eq!(w.inventory_flags().0, flags, "{}: the flags put back", c.name);
    }
}
