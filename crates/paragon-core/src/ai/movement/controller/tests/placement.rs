use super::Vec3;
use crate::ai::movement::controller::{disable_controller_collision, no_capsule_move, plain_placed};
use crate::test_support::{creature, world};

/// apr_base rows for the decay behaviour of an appearance: 2 for appearance 2, else 0.
struct Decay;

impl crate::world::game::Data for Decay {
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        Some(if appearance == 2 { 2 } else { 0 })
    }
}

/// A dead creature is placed plainly where `CreatePhysicsController` builds no capsule (0x006B1ED0: dead with a
/// decay behaviour other than 2, `CMP EAX, 2` at 0x006B1F36) or once its event set the manual placement flag
/// (0x006A0E02); one of decay behaviour 2 keeps its capsule until then, and one alive is never placed plainly.
#[test]
fn plain_placed_follows_the_capsule_condition_0x006b1f36() {
    let (mut w, area) = world();
    let corpse = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
    let kept = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
    let alive = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    for c in [corpse, kept, alive] {
        crate::test_support::set_health(&mut w, c, if c == alive { 10.0 } else { 0.0 });
    }
    w.model_state_mut(kept).unwrap().appearance = 2;
    let d = Decay;
    assert!(plain_placed(&w, &d, corpse));
    assert!(!plain_placed(&w, &d, kept), "decay 2: the capsule stays");
    assert!(!plain_placed(&w, &d, alive));
    disable_controller_collision(&mut w, kept);
    assert!(plain_placed(&w, &d, kept), "+0x420 set");
}

/// A dying creature (`HP == 0`, in `Deaths::dying`) still has its standing physics controller until event 0x23 sets
/// manual placement (`+0x420`) or `finish_death` removes it from `Deaths::dying`, so `plain_placed` must stay false
/// while it is dying.
#[test]
fn dying_creature_is_not_plain_placed_while_controller_stands() {
    let (mut w, area) = world();
    let dying = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
    crate::test_support::set_health(&mut w, dying, 0.0);
    w.deaths_mut().dying.push(crate::world::state::death_effect::Dying {
        creature: dying,
        killer: 0,
        due: Some(5.0),
    });
    assert!(
        !plain_placed(&w, &Decay, dying),
        "dying creature with standing controller must not bypass capsule collision"
    );
    disable_controller_collision(&mut w, dying);
    assert!(
        plain_placed(&w, &Decay, dying),
        "event 0x23 sets +0x420 manual placement"
    );
    w.place_mut(dying).unwrap().placement.manual = false;
    w.deaths_mut().dying.clear();
    assert!(
        plain_placed(&w, &Decay, dying),
        "after finish_death destroys the controller, corpse is plain-placed"
    );
}

/// A scene whose walk line answers `clear`, writing down each line's ends, width, lift and climb, and whose ground
/// is [`Self::BELOW`] under the point it is asked at.
struct Line {
    clear: bool,
    lines: std::cell::RefCell<Vec<(Vec3, Vec3, f32, f32, f32)>>,
    asked: std::cell::RefCell<Vec<Vec3>>,
}

impl Line {
    /// Fixture: how far under the point asked the ground is met.
    const BELOW: f32 = 0.25;

    fn new(clear: bool) -> Self {
        Self {
            clear,
            lines: Default::default(),
            asked: Default::default(),
        }
    }
}

impl crate::ai::pathfinding::placement::Scene<crate::world::placement::SafeProbe> for Line {
    fn ground_height(&self, at: Vec3) -> f32 {
        self.asked.borrow_mut().push(at);
        at.z - Self::BELOW
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
        self.lines.borrow_mut().push((from, to, radius, lift, clearance));
        self.clear
    }
    fn location_ray_clear(&self, _: &crate::world::placement::SafeProbe, _: Vec3) -> bool {
        true
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// When a creature with no physics controller (here a ghost) is moved, the controller update shall cast the walk
/// line from the creature's place to the target with its personal space as the width, its height as the segments'
/// lift and the area grid's clearance as the climb (1.0 with no grid), and only where the line is clear shall it
/// stand at the target on the ground asked from its own z; a refused line leaves it where it is, and a creature
/// with its controller is not moved by this branch. [UpdateController 0x006B6880: 0x006B6B55-0x006B6B8E,
/// GetHeight(0) pushed as WalkLine 0x00685920's fourth argument; GetGridClearance 0x0067C950 -> World::GetClearance
/// 0x00A46830's 1.0f; SnapToGround 0x006A5DE0]
#[test]
fn a_creature_with_no_controller_walks_the_line_lifted_by_its_height() {
    /// Fixture: where the creature stands and where it is sent.
    const FROM: Vec3 = Vec3::new(1.0, 2.0, 3.0);
    const TARGET: Vec3 = Vec3::new(4.0, 2.0, 7.0);

    use crate::ai::pathfinding::placement::WALK_SEGMENT_LIFT;
    use crate::game::NoTables;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, FROM);
    let mover = creature(&mut w, area, 0, FROM);
    for alive in [c, mover] {
        crate::test_support::set_health(&mut w, alive, 10.0);
    }
    let move_ = |w: &mut crate::world::World, c: u32, scene: &Line| no_capsule_move(w, &NoTables, scene, c, TARGET);
    let scene = Line::new(true);
    assert_eq!(move_(&mut w, mover, &scene), None, "a creature with its controller");
    assert!(scene.lines.borrow().is_empty());
    w.creature_data_mut(c).controller.ghost = 1;
    let refused = Line::new(false);
    assert_eq!(move_(&mut w, c, &refused), Some(FROM), "a refused line");
    assert_eq!(w.place(c).unwrap().position, FROM);
    let height = crate::world::objects::get_height(&w, &NoTables, c, true);
    assert_ne!(
        height, WALK_SEGMENT_LIFT,
        "the fixture tells the height from RequestPath's lift"
    );
    let radius = crate::game::combat::attack::reach::per_space_of(&NoTables, w.model_state(c).unwrap().appearance);
    let expected_line = (
        FROM,
        TARGET,
        radius,
        height,
        crate::ai::pathfinding::area_grids::NO_GRID_CLEARANCE,
    );
    assert_eq!(*refused.lines.borrow(), [expected_line]);
    let placed = Vec3::new(TARGET.x, TARGET.y, FROM.z - Line::BELOW);
    assert_eq!(move_(&mut w, c, &scene), Some(placed), "a clear line");
    assert_eq!(*scene.lines.borrow(), [expected_line]);
    assert_eq!(
        *scene.asked.borrow(),
        [Vec3::new(TARGET.x, TARGET.y, FROM.z)],
        "the ground asked from its own z"
    );
    assert_eq!(w.place(c).unwrap().position, placed, "set where it went");
}
