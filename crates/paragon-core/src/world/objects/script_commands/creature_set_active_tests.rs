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
    fn ground_height(&self, _: &World, _: Vec3) -> Option<f32> {
        Some(GROUND)
    }
    fn capsule_overlaps(&self, _: &World, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(false)
    }
    fn controllers_overlap(
        &self,
        _: crate::world::placement::Placed,
        _: crate::world::placement::Placed,
    ) -> Option<bool> {
        Some(false)
    }
    fn get_safe_location(
        &self,
        _: &World,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        _: Vec3,
        _: crate::ai::pathfinding::placement::SafeLocationAsk,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        self.searches.set(self.searches.get() + 1);
        Some(crate::world::placement::SafeSearch::Found(FOUND))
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
        ints: vec![1000],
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

/// CCCreature::SetActive (0x006B5D90) clears a pending deactivation on both early returns:
/// activation of an active creature, or deactivation of a party member. Ordinary deactivation
/// proceeds through CCObject::SetActive (0x00698CD0) and clears the wait.
#[test]
fn pending_deactivation_is_cancelled_or_completed() {
    for (case, in_party, activate, stays_active, waits, available) in [
        ("cancel", false, true, true, 1, false),
        ("party exception", true, false, true, 1, false),
        ("deactivate", false, false, false, 0, true),
    ] {
        let (mut w, area) = world();
        let c = alive(&mut w, area);
        if in_party {
            crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        }
        w.activity_mut(c).unwrap().deactivating = true;
        w.creature_data_mut(c).pool = Some(crate::world::pool::PoolRef {
            name: "p".into(),
            available: false,
        });
        w.orders_mut(c).unwrap().commands.push_back(wait());
        let host = Ground::default();
        set(&mut w, &host, c, activate);
        let a = w.activity(c).unwrap();
        assert_eq!((a.active, a.deactivating), (stays_active, false), "{case}");
        assert_eq!(w.orders(c).unwrap().commands.len(), waits, "{case}");
        assert_eq!(w.get_pool_available(c), available, "{case}");
        assert_eq!(position(&w, c), Vec3::ZERO, "{case}");
        assert_eq!(host.searches.get(), 0, "{case}");
    }
}

/// `SetRate(0)` (0x006B5E0B) and `StopPartnerRate` (0x006B5E12) after the base call: a deactivated creature's pair
/// is let go, the partner's record no longer bound to a running rate; a party member, which returns before, keeps
/// its pair.
#[test]
fn creature_set_active_0x006b5d90_lets_go_of_the_pair_but_for_a_party_member() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, a, crate::game::party::membership::ACTIVE);
    // StopPartnerRate (0x007C1EA0) follows the link from a only if b is bound back to a.
    for (owner, partner) in [(a, b), (b, a)] {
        w.sync_bind(owner, partner);
        crate::animation::sync_align::attach_record(&mut w, owner, owner == a);
        w.sync_align_mut(owner).unwrap().record_mut().rate = 1.0;
    }
    w.set_active(a, false);
    assert!(
        w.sync_rate_runs(a) && w.sync_rate_runs(b),
        "a party member keeps both rates"
    );
    crate::game::party::membership::set_follower_state(&mut w, a, 0);
    w.set_active(a, false);
    assert!(!w.sync_rate_runs(a) && !w.sync_rate_runs(b));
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
    // Exercise both transitions with the creature already inside when deactivated.
    w.set_active(c, true);
    assert!(w.creature_data(c).regions.contains(&t));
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

/// CCCreature::SetActive (0x006B5D90) creates a controller only on a change to active.
/// CreatePhysicsController (0x006B1ED0) forces a ground search outside loading mode.
#[test]
fn activation_snaps_only_when_becoming_active_outside_loading() {
    for (mode, already_active, landing, searches) in [
        (GameMode::Explore, false, FOUND, 1),
        (GameMode::Explore, true, Vec3::ZERO, 0),
        (GameMode::Loading, false, Vec3::ZERO, 0),
    ] {
        let (mut w, area) = world();
        let c = alive(&mut w, area);
        if !already_active {
            w.set_active(c, false);
        }
        w.game_mode_controller_mut().set_mode_for_test(mode);
        let host = Ground::default();
        set(&mut w, &host, c, true);
        assert!(w.activity(c).unwrap().active);
        assert_eq!(position(&w, c), landing, "{mode:?}, already active {already_active}");
        assert_eq!(
            host.searches.get(),
            searches,
            "{mode:?}, already active {already_active}"
        );
    }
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
    use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
    use crate::scripting::value::Value::{Int as I, Object as O};
    let (mut w, area) = world();
    let c = alive(&mut w, area);
    w.set_active(c, false);
    let host = Ground::default();
    let cells = [O(c), I(1), I(0), I(0)];
    let (ran, stack) = crate::test_support::call_with_data(&mut w, Some(&host), c, SET_OBJECT_ACTIVE, &cells, 4);
    ran.unwrap();
    assert!(stack.is_empty());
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
