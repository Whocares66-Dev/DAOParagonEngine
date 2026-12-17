//! The creature's requirements: whether a holder is told INVENTORY_ADDED and INVENTORY_REMOVED of its items
//! (`CCCreature::OnItemAdded` 0x006A2EE0 and `OnItemRemoved` 0x006A2FA0, the holder's overrides of `ItemPossessor`'s).

use super::*;
use crate::game::items::inventory::{add_item, take_item};
use crate::scripting::delivery::functions;

/// The holder a case's item is added to or taken from.
#[derive(Clone, Copy, Debug)]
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

/// OnItemAdded and OnItemRemoved use different gates without a party (0x006A2EE0, 0x006A2FA0).
/// Shared inventory tells the controlled creature (0x006313A0, 0x00631470), even at camp.
/// Placeables receive both events (0x0074BE00, 0x0074FC60). Script event numbers are 6 and 7.
#[test]
fn backpack_transfers_notify_the_correct_recipient_and_restore_inventory_flags() {
    use Holder::{AtCamp, Member, Placeable, Stranger};
    enum Recipient {
        Owner,
        Controlled,
        Silent,
    }
    use Recipient::{Controlled, Owner, Silent};

    for (who, party, added, removed) in [
        (Member, true, Controlled, Controlled),
        (Stranger, true, Silent, Silent),
        (Stranger, false, Silent, Owner),
        (AtCamp, true, Controlled, Controlled),
        (Placeable, true, Owner, Owner),
        (Placeable, false, Owner, Owner),
    ] {
        let (mut w, area) = world();
        if !party {
            no_party(&mut w);
        }
        let h = holder(&mut w, area, who);
        let controlled = crate::game::party::selection::controlled(w.party_state());
        let recipients = |to| match to {
            Silent => vec![],
            Owner => vec![h],
            Controlled => vec![controlled],
        };
        let item = loose_item(&mut w);
        let flags = w.inventory_flags().0;
        add_item(&mut functions(&mut w).game, item, h);
        assert_eq!(told_of(&w, 6, item), recipients(added), "{who:?}, party {party}");
        assert!(w.backpack(h).contains(&item), "{who:?}, party {party}");
        assert_eq!(w.inventory_flags().0, flags);
        take_item(&mut functions(&mut w).game, item);
        assert_eq!(told_of(&w, 7, item), recipients(removed), "{who:?}, party {party}");
        assert!(!w.backpack(h).contains(&item), "{who:?}, party {party}");
        assert_eq!(w.inventory_flags().0, flags);
    }
}

/// Equipment belongs to the creature. Its own OnItemRemoved (0x006A2FA0) raises
/// INVENTORY_REMOVED (0x00763240) when it is in the active party.
#[test]
fn a_removal_is_told_to_the_active_member_who_wore_the_item() {
    let (mut w, _) = world();
    let hero = w.hero();
    let item = droppable(&mut w, hero, true);
    let flags = w.inventory_flags().0;
    take_item(&mut functions(&mut w).game, item);
    assert_eq!(told_of(&w, 7, item), [hero]);
    assert!(!w.holdings(hero).unwrap().equipped.values().any(|&id| id == item));
    assert_eq!(w.item(item).unwrap().owner, OBJECT_INVALID);
    assert_eq!(w.inventory_flags().0, flags);
}
