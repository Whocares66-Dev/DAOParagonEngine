use super::*;
use crate::scripting::value::OBJECT_INVALID;
use crate::{math::Vec3, world::state::object::ObjectType};

fn auto_level_up_party(world: &World) -> Vec<u32> {
    let mut at = 0;
    let count = world.party_state().membership.active().len();
    std::iter::from_fn(|| {
        let (next, member) = auto_level_up_next(world, at, count)?;
        at = next;
        Some(member)
    })
    .collect()
}

/// A world with `n` creatures made active members of the party, in that order.
fn with_members(n: usize) -> (World, Vec<u32>) {
    let mut w = World::default();
    let area = w.module();
    let members = (0..n)
        .map(|i| {
            let tag = format!("m{i}");
            let c = w.add(ObjectType::Creature, &tag, &tag, area, Vec3::ZERO);
            crate::game::party::membership::set_follower_state(&mut w, c, 1);
            c
        })
        .collect::<Vec<_>>();
    (w, members)
}

/// 0x0070D7FA-0x0070D82C: a member is sent only with its can-level-up flag (+0xB84) set and its auto level-up
/// not 0. 0x0070D82A and 0x0071A1F8: any setting not 0 sends (2 as 1 does); a member with no setting reads 0 and is
/// not sent.
#[test]
fn auto_level_up_party_0x0070d760_needs_both_the_flag_and_the_setting() {
    let (mut w, m) = with_members(6);
    let (both, flag_only, setting_only, neither) = (m[0], m[1], m[2], m[3]);
    let (setting_2, no_setting) = (m[4], m[5]);
    w.interface_mut()
        .can_level_up
        .extend([both, flag_only, setting_2, no_setting]);
    w.interface_mut().auto_level_up.insert(both, 1);
    w.interface_mut().auto_level_up.insert(flag_only, 0);
    w.interface_mut().auto_level_up.insert(setting_only, 1);
    w.interface_mut().auto_level_up.insert(setting_2, 2);
    assert!(!w.interface().can_level_up.contains(&neither));
    assert!(!w.interface().auto_level_up.contains_key(&no_setting));
    assert_eq!(auto_level_up_party(&w), vec![both, setting_2]);
}

/// 0x0070D7A4: only the party's active list is walked: a creature outside it is not sent with both flags set.
#[test]
fn auto_level_up_party_0x0070d760_walks_the_active_party_alone() {
    let (mut w, m) = with_members(1);
    let area = w.module();
    let outsider = w.add(ObjectType::Creature, "out", "out", area, Vec3::ZERO);
    for c in [m[0], outsider] {
        w.interface_mut().can_level_up.insert(c);
        w.interface_mut().auto_level_up.insert(c, 1);
    }
    assert!(!crate::game::party::membership::members(&w).contains(&outsider));
    assert_eq!(auto_level_up_party(&w), vec![m[0]]);
}

/// 0x0070D7B7-0x0070D8B1: the members are sent in the list's order, each once, the leader moved to its head too.
#[test]
fn auto_level_up_party_0x0070d760_sends_in_the_partys_order_each_once() {
    let (mut w, m) = with_members(3);
    for &c in &m {
        w.interface_mut().can_level_up.insert(c);
        w.interface_mut().auto_level_up.insert(c, 1);
    }
    assert_eq!(auto_level_up_party(&w), m);
    crate::game::party::membership::set_leader(&mut w, m[2]);
    let order: Vec<u32> = crate::game::party::membership::members(&w)
        .into_iter()
        .filter(|c| m.contains(c))
        .collect();
    assert_eq!(order[0], m[2]);
    assert_eq!(order.len(), 3);
    assert_eq!(auto_level_up_party(&w), order);
}

/// 0x0070D83F with 0x007FCF60: each member sent is the creature of a CHARGEN_AUTOLEVEL event on the module.
#[test]
fn auto_level_up_party_0x0070d760_each_member_is_an_autolevel_event_on_the_module() {
    let (mut w, m) = with_members(2);
    for &c in &m {
        w.interface_mut().can_level_up.insert(c);
        w.interface_mut().auto_level_up.insert(c, 1);
    }
    let module = w.module();
    for (sent, &c) in auto_level_up_party(&w).into_iter().zip(&m) {
        let e = crate::game_modes::chargen::gui_char_gen_base::handle_message_auto_level_up_message(module, sent);
        assert_eq!(
            (e.kind, e.creator, e.target),
            (crate::gui::levelup::CHARGEN_AUTOLEVEL, module, OBJECT_INVALID)
        );
        assert_eq!(e.data.objects(), vec![c]);
    }
}

/// `CCCreatureStats::GetAutoLevelUp` (0x0071A1F0) returns 0 when `creatureAbilities` (party quickbar data) is absent:
/// a member without party quickbar data does not auto-level even when its `auto_level_up` map entry is non-zero.
#[test]
fn auto_level_up_party_skips_member_without_party_quickbar_data() {
    let (mut w, m) = with_members(2);
    for &c in &m {
        w.interface_mut().can_level_up.insert(c);
        w.interface_mut().auto_level_up.insert(c, 1);
    }
    w.interface_mut().quickbars.remove(&m[0]);
    assert_eq!(auto_level_up_party(&w), vec![m[1]]);
}
