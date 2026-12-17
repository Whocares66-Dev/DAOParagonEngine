use super::{BENEATH, location_then, over};
use crate::game::commands::LOCATION as LOCATION_KIND;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION, GET_POSITION_FROM_LOCATION, GET_SAFE_LOCATION, IS_LOCATION_SAFE,
};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::script_commands::{GET_SAFE_LOCATION_RADIUS, LOCATION_SAFE_RADIUS};
use crate::world::placement::{SafeProbe, SafeSearch};
use crate::world::state::object::ObjectType;

// The contracts of the script command GETSAFELOCATION (`ScriptCommand::GETSAFELOCATION` 0x0065B0D0) over
// `CCArea::GetSafeLocation` 0x0073E370, through core's public API alone (#440, confirmed in the running game).
//
// The handler copies the search's `out` into the script's location only when the search answered 0 (`test eax, eax;
// jnz` at 0x0065B1FD), so a script sees the opposite of what it asks. The grid itself is the host's: the rule that
// `ISLOCATIONSAFE`'s first test, `Grid::CircleClear` 0x00A46FC0, reads a far off-grid point as clear is pinned over
// a real grid in the host (`walkgrid.rs`,
// `a_location_far_off_the_grid_is_safe_and_its_cells_are_read_at_the_base`).

/// A host whose search answers `search`, and asserts the call is the handler's: reach 20.0 (0x00AE72FC), the
/// throw-away mover's radius 0.5 (`SetRadius(0.5, -1)`) as the probe's half, creatureCheck 0 (no discs), no mover
/// to except.
struct Search(SafeSearch);

impl Data for Search {
    fn safe_search(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        _: Vec3,
        reach: f32,
        probe: &SafeProbe,
    ) -> Option<SafeSearch> {
        assert_eq!(reach, GET_SAFE_LOCATION_RADIUS);
        assert_eq!(probe.half, LOCATION_SAFE_RADIUS);
        assert!(probe.discs.is_empty());
        assert!(probe.mover.is_none());
        Some(self.0)
    }
}

/// GetPositionFromLocation(GetSafeLocation(Location(area, at, 0))) as a script runs it, the search answering
/// `answer`.
fn safe_position(w: &mut World, area: u32, at: Vec3, answer: SafeSearch) -> Vec3 {
    let commands = [(GET_SAFE_LOCATION, 1), (GET_POSITION_FROM_LOCATION, 1)];
    match &location_then(w, &[], (area, at, 0.0), &commands, Some(&Search(answer)))[..] {
        [I(BENEATH), F(x), F(y), F(z)] => Vec3::new(*x, *y, *z),
        s => panic!("{s:?}"),
    }
}

/// 0x0065B1F8: reach 20.0 (0x00AE72FC), the path's radius 0.5 (0x00AE7104), creatureCheck 0 and no mover: a
/// creature standing on the point gives the search no disc (`Search` asserts each), and the found spot is not
/// taken.
#[test]
fn get_safe_location_0x0065b0d0_searches_at_20_with_radius_0_5_and_no_creature_check() {
    let (mut w, area) = world();
    let at = Vec3::new(3.0, 3.0, 0.0);
    creature(&mut w, area, 0, at);
    let found = SafeSearch::Found(Vec3::new(4.0, 3.0, 0.0));
    assert_eq!(safe_position(&mut w, area, at, found), at);
}

/// Only the position is written (0x0065B20A, the first 16 bytes): the location's area and facing come back as they
/// went in whatever the search answers.
#[test]
fn get_safe_location_0x0065b0d0_keeps_the_area_and_the_facing() {
    let (mut w, area) = world();
    let l = (area, Vec3::new(1.0, 2.0, 3.0), 30.0);
    for answer in [
        SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        SafeSearch::Stopped(Vec3::new(1.0, 2.0, 0.5)),
        SafeSearch::Nothing,
    ] {
        let host = Search(answer);
        for getter in [GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION] {
            assert_eq!(
                location_then(&mut w, &[], l, &[(GET_SAFE_LOCATION, 1), (getter, 1)], Some(&host)),
                location_then(&mut w, &[], l, &[(getter, 1)], Some(&host)),
                "{answer:?} {getter}"
            );
        }
    }
    let host = Search(SafeSearch::Nothing);
    let commands = [(GET_SAFE_LOCATION, 1), (GET_AREA_FROM_LOCATION, 1)];
    assert_eq!(
        location_then(&mut w, &[], l, &commands, Some(&host)),
        [I(BENEATH), O(area)]
    );
}

/// 0x0065B123 and 0x0065B242: one location popped and one location pushed, the stack below left alone; a
/// non-location on top fails the pop and the call with it (0x0065B12C).
#[test]
fn get_safe_location_0x0065b0d0_pops_one_location_and_pushes_one() {
    let (mut w, area) = world();
    let host = Search(SafeSearch::Nothing);
    let l = (area, Vec3::new(1.0, 1.0, 0.0), 0.0);
    let stack = location_then(&mut w, &[], l, &[(GET_SAFE_LOCATION, 1)], Some(&host));
    assert!(
        matches!(&stack[..], [I(BENEATH), Value::Engine(e)] if e.kind == LOCATION_KIND),
        "{stack:?}"
    );
    assert!(over(&mut w, GET_SAFE_LOCATION, 1, &[O(area)]).is_none());
}

/// 0x0065B1FD: what the script gets back by the search's answer.
#[test]
fn get_safe_location_0x0065b0d0_gives_back_the_searchs_out_on_an_answer_of_zero_alone() {
    let (mut w, area) = world();
    let at = Vec3::new(54.59, 152.49, -14.43);
    let stopped = Vec3::new(54.59, 152.49, 7.01);
    for (case, area, answer, want) in [
        // Answer 1, the found spot discarded: a point that is safe and a blocked one with a safe spot nearby come
        // back as they went in, not moved and not snapped.
        ("safe", area, SafeSearch::Found(at), at),
        (
            "blocked, found nearby",
            area,
            SafeSearch::Found(Vec3::new(45.59, 149.49, 7.01)),
            at,
        ),
        // Answer 0 (0x0065B1FD taken): the search's `out` is the script's result. The search that stopped at the
        // point (blocked by geometry, 0x0073E496) wrote the point with its z on the ground; the one that found
        // nothing wrote nothing (0x0073E750), so the handler's zeroed vector comes back, whatever the point was.
        ("stopped", area, SafeSearch::Stopped(stopped), stopped),
        ("nothing found", area, SafeSearch::Nothing, Vec3::ZERO),
        // `GetAreaById` of the location's area answering 0 skips the search (0x0065B0D0): no area, as it was.
        ("in no area", OBJECT_INVALID, SafeSearch::Nothing, at),
    ] {
        assert_eq!(safe_position(&mut w, area, at, answer), want, "{case}");
    }
}

/// `MovementPath::IsFree` 0x00A62A90 answers clear when the path has no grid (`test edx, edx; mov al, 1; jz` at
/// 0x00A62A9C-0x00A62AA0), before `CircleClear` is reached; ISLOCATIONSAFE (0x0065AF40 over `IsLocationSafe`
/// 0x0073DE70) then goes on to its ray, so with no grid and nothing on the ray a location, however far off, is
/// safe.
#[test]
fn is_location_safe_0x0065af40_takes_no_grid_as_clear_through_is_free() {
    let (mut w, area) = world();
    for at in [Vec3::new(1000.0, 1000.0, 0.0), Vec3::new(-500.0, 143.0, -14.0)] {
        let got = location_then(&mut w, &[], (area, at, 0.0), &[(IS_LOCATION_SAFE, 1)], None);
        assert_eq!(got, [I(BENEATH), I(1)], "{at:?}");
    }
}

/// What a host's `location_safe` was asked: the point, the probe's half, whether a mover was excepted, how many
/// discs (creatureCheck) and how many controllers.
type Asked = (Vec3, f32, bool, usize, usize);

/// A host whose `IsLocationSafe` answers `safe` and keeps what it was asked.
struct Safe {
    safe: bool,
    asked: std::sync::Mutex<Vec<Asked>>,
}

impl Safe {
    fn new(safe: bool) -> Self {
        Self {
            safe,
            asked: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

impl Data for Safe {
    fn location_safe(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        at: Vec3,
        probe: &SafeProbe,
    ) -> Option<bool> {
        self.asked.lock().unwrap().push((
            at,
            probe.half,
            probe.mover.is_some(),
            probe.discs.len(),
            probe.others.len(),
        ));
        Some(self.safe)
    }
}

/// The script's `5; IsLocationSafe(Location(area, at, facing))`, the host `host` where given: the stack it leaves.
fn is_location_safe(w: &mut World, area: u32, at: Vec3, facing: f32, host: Option<&dyn Data>) -> Vec<Value> {
    location_then(w, &[], (area, at, facing), &[(IS_LOCATION_SAFE, 1)], host)
}

/// 0x0065AFC4: `GetAreaById` null for an invalid id, a creature's, a placeable's or the module's: 0, no test asked.
#[test]
fn is_location_safe_0x0065af40_is_0_for_a_location_in_no_area() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let module = w.module();
    let host = Safe::new(true);
    for o in [OBJECT_INVALID, c, p, module] {
        let got = is_location_safe(&mut w, o, Vec3::new(1.0, 2.0, 0.0), 0.0, Some(&host));
        assert_eq!(got, [I(BENEATH), I(0)], "{o}");
    }
    assert!(host.asked().is_empty());
}

/// `CCArea::IsLocationSafe` (0x0073DE70, called at 0x0065B03C) for the location's position, its answer pushed
/// (0x0065B06F); `SetRadius(0.5, -1)` at 0x0065B011 (the float at 0x00AE7104): the probe's half 0.5, and no mover
/// excepted.
#[test]
fn is_location_safe_0x0065af40_answers_the_areas_test_at_the_position_with_the_radius_0_5_and_no_mover() {
    let (mut w, area) = world();
    let at = Vec3::new(3.0, 4.0, 1.5);
    for safe in [true, false] {
        let host = Safe::new(safe);
        let got = is_location_safe(&mut w, area, at, 0.0, Some(&host));
        assert_eq!(got, [I(BENEATH), I(safe.into())]);
        let asked = host.asked();
        let [(point, half, mover, _, _)] = &asked[..] else {
            panic!("one test asked: {asked:?}")
        };
        assert_eq!((*point, *half, *mover), (at, LOCATION_SAFE_RADIUS, false));
    }
}

/// Only x, y and z are copied (0x0065B01A..0x0065B038): the location's facing changes neither the point asked nor
/// the answer.
#[test]
fn is_location_safe_0x0065af40_ignores_the_facing() {
    let (mut w, area) = world();
    let at = Vec3::new(2.0, 7.0, 0.0);
    let host = Safe::new(false);
    for facing in [0.0, 90.0, -135.0] {
        let got = is_location_safe(&mut w, area, at, facing, Some(&host));
        assert_eq!(got, [I(BENEATH), I(0)], "{facing}");
    }
    assert!(host.asked().iter().all(|a| a.0 == at));
}

/// creatureCheck 0 (`PUSH 0x0` at 0x0065B01C): no creature discs, only the controllers for the ray. With no grid, a
/// creature standing near but off the ray leaves the point safe, and one whose controller the ray crosses makes it
/// unsafe.
#[test]
fn is_location_safe_0x0065af40_tests_controllers_on_the_ray_not_creatures_near() {
    let (mut w, area) = world();
    creature(&mut w, area, 0, Vec3::new(5.0, 5.0, 0.0));
    let host = Safe::new(true);
    is_location_safe(&mut w, area, Vec3::new(5.4, 4.6, 0.0), 0.0, Some(&host));
    let (_, _, _, discs, others) = host.asked()[0];
    assert_eq!(discs, 0);
    assert!(others > 0);
    let on_ray = is_location_safe(&mut w, area, Vec3::new(5.4, 5.4, 0.0), 0.0, None);
    let near = is_location_safe(&mut w, area, Vec3::new(5.4, 4.6, 0.0), 0.0, None);
    assert_eq!(on_ray, [I(BENEATH), I(0)]);
    assert_eq!(near, [I(BENEATH), I(1)]);
}

/// 0x0065AF88 and 0x0065B06F: one location popped and one int pushed, the stack below left alone (every test
/// above); a non-location on top fails the pop and the call with it (0x0065AF91).
#[test]
fn is_location_safe_0x0065af40_fails_on_a_non_location() {
    let (mut w, area) = world();
    assert!(over(&mut w, IS_LOCATION_SAFE, 1, &[O(area)]).is_none());
}

/// ISLOCATIONSAFE 0x0065AF40 calls IsFree 0x00A62A90 with a pathfinding world. CircleClear 0x00A46FC0
/// refuses an area absent from that world's grid map even when the controller ray is empty.
#[test]
fn geometry_proof_script_refuses_an_area_missing_from_the_grid_map() {
    let (mut w, area) = world();
    assert!(w.walk_grid(area).is_none());
    let got = is_location_safe(&mut w, area, Vec3::new(5.0, 5.0, 0.0), 0.0, None);
    assert_eq!(got, [I(BENEATH), I(0)]);
}

/// GETSAFELOCATION 0x0065B0D0 copies its zeroed out vector after GetSafeLocation 0x0073E370 exhausts
/// the rings. Without a grid, GetCellSize 0x00A46980 gives 0.5 and CircleClear 0x00A46FC0 always fails.
#[test]
fn geometry_proof_script_copies_zero_when_no_grid_cell_can_pass() {
    let (mut w, area) = world();
    assert!(w.walk_grid(area).is_none());
    let commands = [(GET_SAFE_LOCATION, 1), (GET_POSITION_FROM_LOCATION, 1)];
    let got = location_then(&mut w, &[], (area, Vec3::new(5.0, 5.0, 2.0), 0.0), &commands, None);
    assert_eq!(got, [I(BENEATH), F(0.0), F(0.0), F(0.0)]);
}

/// ISLOCATIONSAFE 0x0065AF40 must run the grid test in 0x0073DE70 before the controller ray.
#[test]
fn geometry_proof_script_without_a_host_still_refuses_a_wall() {
    let (mut w, area) = world();
    let walker = creature(&mut w, area, 0, Vec3::ZERO);
    let grid = crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![8; 100], 10);
    let at = grid.centre(5, 5);
    assert!(!grid.is_free(at.xy(), LOCATION_SAFE_RADIUS));
    crate::test_support::give_walk_grid(&mut w, walker, grid);
    assert_eq!(is_location_safe(&mut w, area, at, 0.0, None), [I(BENEATH), I(0)]);
}
