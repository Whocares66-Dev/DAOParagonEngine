//! `CCCreature::SetActive` (0x006B5D90), the creature's slot 0x140, through [`super::set_active`].

use crate::game::commands::CommandData;
use crate::game::commands::WAIT;
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::cell::Cell;

/// Fixture: the host's ground height.
const GROUND: f32 = 2.0;
/// Fixture: the safe spot the host's search answers.
const FOUND: Vec3 = Vec3::new(4.0, 5.0, GROUND);

/// A host with ground everywhere at [`GROUND`] and a safe-place search that answers [`FOUND`], counting its
/// searches.
#[derive(Default)]
struct Ground {
    searches: Cell<usize>,
}

impl crate::world::game::Data for Ground {
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(GROUND)
    }
    fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(false)
    }
    fn controllers_overlap(
        &self,
        _: crate::world::placement::Placed,
        _: crate::world::placement::Placed,
    ) -> Option<bool> {
        Some(false)
    }
    fn snap_location(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        _: Vec3,
        _: f32,
        _: Option<Vec2>,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<Option<Vec3>> {
        self.searches.set(self.searches.get() + 1);
        Some(Some(FOUND))
    }
}

/// The creature's slot 0x140 with the host's tables, as a script's SetObjectActive calls it.
fn set(w: &mut World, host: &Ground, c: u32, active: bool) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = host;
    crate::world::objects::script_commands::set_active(&mut f.game, c, active);
}

fn wait() -> CommandData {
    CommandData {
        kind: WAIT,
        floats: vec![1.0],
        ..CommandData::default()
    }
}

fn position(w: &World, c: u32) -> Vec3 {
    w.place(c).unwrap().position
}

/// A living, active creature at the origin of `area`: one `CreatePhysicsController` builds for.
fn alive(w: &mut World, area: u32) -> u32 {
    let c = creature(w, area, 0, Vec3::ZERO);
    w.set_dead_for_test(c, false);
    c
}

/// 0x006B5DCB-0x006B5DE6: an activation of a creature active with a deactivation pending clears the mark and
/// returns: its commands are kept and no controller is made, so it is not snapped.
#[test]
fn creature_set_active_0x006b5d90_an_activation_while_pending_only_clears_the_mark() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.activity_mut(c).unwrap().deactivating = true;
    w.orders_mut(c).unwrap().commands.push_back(wait());
    let host = Ground::default();
    set(&mut w, &host, c, true);
    let a = w.activity(c).unwrap();
    assert!(a.active && !a.deactivating);
    assert_eq!(w.orders(c).unwrap().commands.len(), 1);
    assert_eq!(position(&w, c), Vec3::ZERO);
    assert_eq!(host.searches.get(), 0);
}

/// 0x006B5D9C-0x006B5DC6: a party member is not deactivated: its mark is cleared and it stays active with its
/// commands; its pool reference is not made available.
#[test]
fn creature_set_active_0x006b5d90_a_party_member_only_has_its_mark_cleared() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    w.activity_mut(c).unwrap().deactivating = true;
    w.creature_data_mut(c).pool = Some(crate::world::pool::PoolRef {
        name: "p".into(),
        available: false,
    });
    w.orders_mut(c).unwrap().commands.push_back(wait());
    w.set_active(c, false);
    let a = w.activity(c).unwrap();
    assert!(a.active && !a.deactivating);
    assert_eq!(w.orders(c).unwrap().commands.len(), 1);
    assert!(!w.get_pool_available(c));
}

/// 0x006B5DF8: otherwise `CCObject::SetActive` runs: the byte written, the mark cleared, and a deactivation's clear
/// of the commands.
#[test]
fn creature_set_active_0x006b5d90_otherwise_runs_the_objects_set_active() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.activity_mut(c).unwrap().deactivating = true;
    w.orders_mut(c).unwrap().commands.push_back(wait());
    w.set_active(c, false);
    let a = w.activity(c).unwrap();
    assert!(!a.active && !a.deactivating);
    assert!(w.orders(c).unwrap().commands.is_empty());
}

/// `SetRate(0)` (0x006B5E0B) and `StopPartnerRate` (0x006B5E12) after the base call: a deactivated creature's pair
/// is let go, the partner's record no longer bound to a running rate; a party member, which returns before, keeps
/// its pair.
#[test]
fn creature_set_active_0x006b5d90_lets_go_of_the_pair_but_for_a_party_member() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    w.sync_bind(a, b);
    w.sync_align_mut(a).unwrap().record_mut().rate = 1.0;
    crate::game::party::membership::set_follower_state(&mut w, a, crate::game::party::membership::ACTIVE);
    w.set_active(a, false);
    assert!(w.sync_rate_runs(a), "a party member returns before the pair");
    crate::game::party::membership::set_follower_state(&mut w, a, 0);
    w.set_active(a, false);
    assert!(!w.sync_rate_runs(a));
}

/// `RefreshTriggerMembership` (0x006B5E86) inside the call for a creature in an area: deactivated it is in no
/// trigger, activated again it is in the one it stands in, the set read at once.
#[test]
fn creature_set_active_0x006b5d90_refreshes_the_triggers_inside_the_call() {
    let (mut w, area) = world();
    let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.set_trigger_outlines(vec![(
        t,
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ],
    )]);
    let c = alive(&mut w, area);
    w.set_active(c, false);
    assert!(!w.creature_data(c).regions.contains(&t));
    w.set_active(c, true);
    assert!(w.creature_data(c).regions.contains(&t));
}

/// 0x006B5E8B-0x006B5EAB: a deactivation makes a pool reference available, whether the byte changed or not, unless
/// the creature's head is gone.
#[test]
fn creature_set_active_0x006b5d90_a_deactivation_makes_the_pool_reference_available_unless_headless() {
    let (mut w, area) = world();
    let pooled = |w: &mut World| {
        let c = creature(w, area, 0, Vec3::ZERO);
        w.creature_data_mut(c).pool = Some(crate::world::pool::PoolRef {
            name: "p".into(),
            available: false,
        });
        c
    };
    let c = pooled(&mut w);
    w.set_active(c, false);
    assert!(w.get_pool_available(c));
    w.set_pool_available(c, false);
    w.set_active(c, false);
    assert!(w.get_pool_available(c), "the byte unchanged: available all the same");
    let headless = pooled(&mut w);
    w.creature_data_mut(headless).decapitated = true;
    w.set_active(headless, false);
    assert!(!w.get_pool_available(headless));
    let active = pooled(&mut w);
    w.set_active(active, true);
    assert!(!w.get_pool_available(active), "an activation leaves it");
}

/// 0x006B5ECD -> `CreatePhysicsController` (0x006B1ED0): a change to active outside the loading mode snaps the
/// creature with `SnapToGround(1)` (0x006B21C2), the search run whatever the overlap, to the spot found; in the
/// loading mode (0x006B21B8) it stays where it stands.
#[test]
fn creature_set_active_0x006b5d90_an_activation_snaps_outside_the_loading_mode() {
    let (mut w, area) = world();
    let c = alive(&mut w, area);
    w.set_active(c, false);
    let host = Ground::default();
    set(&mut w, &host, c, true);
    assert_eq!(position(&w, c), FOUND);
    assert_eq!(host.searches.get(), 1);
    let d = alive(&mut w, area);
    w.set_active(d, false);
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
    let host = Ground::default();
    set(&mut w, &host, d, true);
    assert!(w.activity(d).unwrap().active);
    assert_eq!(position(&w, d), Vec3::ZERO);
    assert_eq!(host.searches.get(), 0);
}

/// SETNZ at 0x006B5DF3: an activation that leaves the byte as it was makes no controller and snaps nothing.
#[test]
fn creature_set_active_0x006b5d90_an_activation_of_an_active_creature_snaps_nothing() {
    let (mut w, area) = world();
    let c = alive(&mut w, area);
    assert!(w.activity(c).unwrap().active);
    let host = Ground::default();
    set(&mut w, &host, c, true);
    assert_eq!(position(&w, c), Vec3::ZERO);
    assert_eq!(host.searches.get(), 0);
}

/// The snap moves the creature through its own `CCObject::SetPosition(spot, 0)` (CALL 0x00695540 at 0x006B18FD),
/// whose `OnPositionChanged` refreshes the triggers where it lands: after the call the creature is in the trigger
/// about the spot found, not only those where it stood.
#[test]
fn creature_set_active_0x006b5d90_the_activations_snap_refreshes_the_triggers_where_it_lands() {
    let (mut w, area) = world();
    let t = w.add(ObjectType::Trigger, "t", "t", area, FOUND);
    w.set_trigger_outlines(vec![(
        t,
        vec![
            Vec2::new(3.0, 4.0),
            Vec2::new(5.5, 4.0),
            Vec2::new(5.5, 6.0),
            Vec2::new(3.0, 6.0),
        ],
    )]);
    let c = alive(&mut w, area);
    w.set_active(c, false);
    let host = Ground::default();
    set(&mut w, &host, c, true);
    assert_eq!(position(&w, c), FOUND);
    assert!(w.creature_data(c).regions.contains(&t));
}

/// The script's SetObjectActive(TRUE) (0x006618B0, slot 0x140(1)) on an inactive creature reaches the controller's
/// build with the host's ground: the creature is snapped inside the command.
#[test]
fn creature_set_active_0x006b5d90_a_scripts_activation_snaps_the_creature() {
    use crate::scripting::{
        machine::{Machine, Op, Script},
        value::Value,
    };
    let (mut w, area) = world();
    let c = alive(&mut w, area);
    w.set_active(c, false);
    let host = Ground::default();
    let cells = [Value::Object(c), Value::Int(1), Value::Int(0), Value::Int(0)];
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: crate::scripting::commands::names::SET_OBJECT_ACTIVE,
        args: 4,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &host;
    machine.run(&script, &mut f).unwrap();
    drop(f);
    assert!(w.activity(c).unwrap().active);
    assert_eq!(position(&w, c), FOUND);
    assert_eq!(host.searches.get(), 1);
}

/// 0x006B5ED7, `DestroyPhysicsController`: a change to inactive leaves the creature with no controller, which a
/// later activation makes again.
#[test]
fn creature_set_active_0x006b5d90_a_deactivation_destroys_the_controller() {
    let (mut w, area) = world();
    let c = alive(&mut w, area);
    assert!(crate::world::placement::has_controller(&w, &crate::game::NoTables, c));
    w.set_active(c, false);
    assert!(!crate::world::placement::has_controller(&w, &crate::game::NoTables, c));
    w.set_active(c, true);
    assert!(crate::world::placement::has_controller(&w, &crate::game::NoTables, c));
}
