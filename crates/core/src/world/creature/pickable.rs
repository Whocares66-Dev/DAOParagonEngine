//! `CCCreature::IsPickable`.

use crate::game::party::membership::in_party;
use crate::world::World;

/// `CCCreature::IsPickable` (0x006BA810, the creature's slot 0x190): its interactive byte (+0x42C) with no stealth (+0x7F0), or
/// else the cached in-party byte (+0x4F8, [`in_party`]): a stealthed or non-interactive party member is still pickable
/// (the second test, 0x006BA822 to 0x006BA82F). The rule is [`crate::gui::floaty_stats::is_pickable`]'s; this reads its inputs.
pub fn is_pickable(world: &World, o: u32) -> bool {
    let Some(obj) = world.get(o) else { return false };
    let interactive = obj.state.get("interactive").copied().unwrap_or(1) != 0;
    let stealth = obj.state.get("stealth").copied().unwrap_or(0) != 0;
    crate::gui::floaty_stats::is_pickable(interactive, stealth, in_party(world, o))
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::math::Vec3;
    use crate::test_support::creature;
    use crate::test_support::world;

    /// `CCCreature::IsPickable` 0x006BA810: `(+0x42C && !stealth +0x7F0) || in-party +0x4F8` (0x006BA822 to 0x006BA82F).
    #[test]
    fn is_pickable_lets_a_party_member_through_stealth_and_non_interactive() {
        let (mut w, area) = world();
        let foe = creature(&mut w, area, 1, Vec3::ZERO);
        let member = creature(&mut w, area, 0, Vec3::new(1.0, 1.0, 1.0));
        crate::game::party::membership::set_follower_state(&mut w, member, 1);
        assert!(crate::world::creature::pickable::is_pickable(&w, foe));
        for o in [foe, member] {
            w.get_mut(o).unwrap().state.insert("stealth", 1);
        }
        assert!(!crate::world::creature::pickable::is_pickable(&w, foe));
        assert!(crate::world::creature::pickable::is_pickable(&w, member));
        w.get_mut(member).unwrap().state.insert("interactive", 0);
        assert!(crate::world::creature::pickable::is_pickable(&w, member));
        // Out of stealth, the interactive byte alone decides an outsider (0x006BA817).
        w.get_mut(foe).unwrap().state.insert("stealth", 0);
        assert!(crate::world::creature::pickable::is_pickable(&w, foe));
        w.get_mut(foe).unwrap().state.insert("interactive", 0);
        assert!(!crate::world::creature::pickable::is_pickable(&w, foe));
    }
}
