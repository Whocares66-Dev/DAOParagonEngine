//! The location script commands' handlers (a location's position, facing, orientation and area, IsLocationSafe,
//! GetSafeLocation), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::script_commands;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::script_commands::{
    GET_SAFE_LOCATION_RADIUS, LOCATION_SAFE_RADIUS, set_location_facing, set_location_orientation,
};
use crate::world::placement;
use crate::world::placement::{SafeProbe, SafeSearch};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn get_orientation_from_location(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetOrientationFromLocation (0x0065B7B0, locations.md): the orientation vector, raw; a default location's
        // is (0, 0, 0), a normalized one's keeps its z. A null location handle is not ported: the exe reads +0x10 of
        // the null pointer the pop copies (0x0065B7F6) and faults; `pop_location` answers the default location's.
        let l = script_commands::pop_location(m)?;
        m.push_vector(l.vector());
        Ok(())
    }

    // SetLocationPosition 0x0065B580: handler (DAOLib dev/script_commands)
    pub(crate) fn set_location_position(&mut self, m: &mut Machine) -> Result<(), String> {
        let mut l = script_commands::pop_location(m)?;
        l.position = m.pop_vector()?;
        m.push(script_commands::location_value(l));
        Ok(())
    }

    // SetLocationFacing 0x0065B6F0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_location_facing(&mut self, m: &mut Machine) -> Result<(), String> {
        let l = script_commands::pop_location(m)?;
        let l = set_location_facing(l, m.pop_float()?);
        m.push(script_commands::location_value(l));
        Ok(())
    }

    // SetLocationArea 0x00651000: handler (DAOLib dev/script_commands)
    pub(crate) fn set_location_area(&mut self, m: &mut Machine) -> Result<(), String> {
        let mut l = script_commands::pop_location(m)?;
        l.area = m.pop_object()?;
        m.push(script_commands::location_value(l));
        Ok(())
    }

    pub(crate) fn set_location_orientation(&mut self, m: &mut Machine) -> Result<(), String> {
        let l = script_commands::pop_location(m)?;
        let l = set_location_orientation(l, m.pop_vector()?);
        m.push(script_commands::location_value(l));
        Ok(())
    }

    /// The throw-away mover ISLOCATIONSAFE (0x0065AF40) and GetSafeLocation (0x0065B0D0) build in the location's area
    /// (radius 0.5, id -1), every creature's controller with none excepted; none where the location's id is no area.
    fn location_probe(&self, area: u32) -> Option<SafeProbe> {
        let world = &*self.game.world;
        world
            .get(area)
            .is_some_and(|a| a.kind == ObjectType::Area)
            .then(|| placement::safe_probe_at(world, self.game.tables(), area, LOCATION_SAFE_RADIUS, None))
    }

    pub(crate) fn is_location_safe(&mut self, m: &mut Machine) -> Result<(), String> {
        // ISLOCATIONSAFE (0x0065AF40): takes no object. No area at the location's id: 0. Else CCArea::IsLocationSafe
        // (0x0073DE70) with creatureCheck 0: the walk grid's IsFree and one ray clear of the level and every creature's
        // controller (none excepted), the radius the literal 0.5. No test of creatures' positions.
        let l = script_commands::pop_location(m)?;
        let safe = self.location_probe(l.area).is_some_and(|probe| {
            self.game
                .tables()
                .location_safe(l.position, &probe)
                .unwrap_or_else(|| probe.controllers_clear_of_ray(l.position))
        });
        m.push(Value::Int(safe.into()));
        Ok(())
    }

    pub(crate) fn get_safe_location(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetSafeLocation (0x0065B0D0): CCArea::GetSafeLocation (0x0073E370) in the location's area with the throw-away
        // mover ISLOCATIONSAFE builds (radius 0.5, id -1), 20.0 (0x00AE72FC), reachable 1, snap 1, creatureCheck 0,
        // minimum radius 0.0. The handler copies the search's `out` into the location only when the search answered
        // 0 (`test eax, eax; jnz` at 0x0065B1FD), the opposite of what a script wants and vanilla's behaviour (#440,
        // confirmed in the running game): a safe point, and a blocked one with a safe spot found (answer 1), come
        // back as they went in; a point the search stopped at (answer 0, out the point on the ground) comes back
        // with its z snapped; nothing found (answer 0, out the handler's zeroed vector) comes back (0, 0, 0). No area
        // leaves the location as it came. Where the host has no walk grid to search, nothing is searched either.
        let mut l = script_commands::pop_location(m)?;
        if let Some(probe) = self.location_probe(l.area) {
            match self
                .game
                .tables()
                .safe_search(l.position, GET_SAFE_LOCATION_RADIUS, &probe)
            {
                Some(SafeSearch::Stopped(out)) => l.position = out,
                Some(SafeSearch::Nothing) => l.position = Vec3::ZERO,
                Some(SafeSearch::Found(_)) | None => {}
            }
        }
        m.push(script_commands::location_value(l));
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::game::commands::script_commands::location_value;
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_POSITION_FROM_LOCATION,
        GET_SAFE_LOCATION, IS_LOCATION_SAFE, LOCATION, SET_LOCATION_AREA, SET_LOCATION_FACING,
        SET_LOCATION_ORIENTATION, SET_LOCATION_POSITION,
    };
    use crate::scripting::contract_tests::{Given, Ran, calling, run_given};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::objects::script_commands::{
        GET_SAFE_LOCATION_RADIUS, LOCATION_SAFE_RADIUS, SET_LOCATION_FACING_Y_SCALE, set_location_facing,
        set_location_orientation,
    };
    use crate::world::placement::{SafeProbe, SafeSearch};
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;

    /// Fixture: the int a test pushes beneath a command's arguments, to see it kept.
    pub(crate) const BENEATH: i32 = 5;

    /// `command` run by the hero with the count `count` over `cells` (the first on top) above [`BENEATH`], the tables
    /// `tables` where given: what the run left.
    pub(crate) fn run_over(w: &mut World, command: u16, count: u8, cells: &[Value], tables: Option<&dyn Data>) -> Ran {
        let cells: Vec<Value> = cells.iter().cloned().chain([I(BENEATH)]).collect();
        let mut ops = calling(command, count, &cells);
        ops.push(Op::Retn);
        let hero = w.hero();
        run_given(
            w,
            hero,
            ops,
            Given {
                tables,
                ..Given::default()
            },
        )
    }

    /// [`run_over`] with no tables: the stack it left, none where the run failed.
    pub(crate) fn over(w: &mut World, command: u16, count: u8, cells: &[Value]) -> Option<Vec<Value>> {
        let ran = run_over(w, command, count, cells, None);
        ran.ok().then_some(ran.stack)
    }

    /// The location a cell holds, none for the null location.
    pub(crate) fn held_or_null(v: &Value) -> Option<Location> {
        match v {
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                data,
            }) => match data.as_deref() {
                None => None,
                Some(EngineData::Location(l)) => Some(*l),
                Some(other) => panic!("a location cell holding {other:?}"),
            },
            other => panic!("not a location: {other:?}"),
        }
    }

    /// The location a cell holds, the null one failing the test.
    pub(crate) fn held(v: &Value) -> Location {
        held_or_null(v).expect("a location, not the null one")
    }

    /// A location in `area` at (1, 2, 3), facing 30, its orientation tilted.
    pub(crate) fn given(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: Some(Vec3::new(0.0, 0.6, 0.8)),
        }
    }

    /// The SetLocationOrientation tests' location: [`given`]'s with no orientation set, so the stored vector can only
    /// be the command's.
    fn unoriented(area: u32) -> Location {
        Location {
            orientation: None,
            ..given(area)
        }
    }

    fn floats(v: Vec3) -> [Value; 3] {
        [F(v.x), F(v.y), F(v.z)]
    }

    /// [`BENEATH`], then `under`, then `Location(area, at, facing)`, then each of `commands` (a command and its count),
    /// as the hero's script runs them over `host`: the stack it leaves.
    fn location_then(
        w: &mut World,
        under: &[Value],
        (area, at, facing): (u32, Vec3, f32),
        commands: &[(u16, u8)],
        host: Option<&dyn Data>,
    ) -> Vec<Value> {
        let mut ops: Vec<Op> = [I(BENEATH)].iter().chain(under).cloned().map(Op::Const).collect();
        ops.extend([facing, at.x, at.y, at.z].map(|f| Op::Const(F(f))));
        ops.extend(calling(LOCATION, 3, &[O(area)]));
        ops.extend(commands.iter().map(|&(command, args)| Op::Action { command, args }));
        ops.push(Op::Retn);
        let hero = w.hero();
        let given = Given {
            tables: host,
            ..Given::default()
        };
        let ran = run_given(w, hero, ops, given);
        assert!(ran.ok(), "{:?}", ran.result);
        ran.stack
    }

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
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn safe_search(&self, _: Vec3, reach: f32, probe: &SafeProbe) -> Option<SafeSearch> {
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
            Safe {
                safe,
                asked: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn asked(&self) -> Vec<Asked> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl Data for Safe {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn location_safe(&self, at: Vec3, probe: &SafeProbe) -> Option<bool> {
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

    // `ScriptCommand::SETLOCATIONAREA` (0x00651000): the location popped, then the object; the object's id stored at
    // the location's +0x20 (0x00651046) and the location pushed back (0x00651055).

    /// `read(SetLocationArea(Location(area, at, facing), to))` as a script runs it, or `read(Location(area, at,
    /// facing))` with no `to`: the stack it leaves.
    fn area_read(w: &mut World, (area, at, facing): (u32, Vec3, f32), to: Option<u32>, read: u16) -> Vec<Value> {
        let under: Vec<Value> = to.into_iter().map(O).collect();
        let mut commands = Vec::new();
        if to.is_some() {
            commands.push((SET_LOCATION_AREA, 2));
        }
        commands.push((read, 1));
        location_then(w, &under, (area, at, facing), &commands, None)
    }

    /// 0x00651042-0x00651046: the location comes back in the area of the object popped after it, the id stored with no
    /// lookup, so one that is no area, or OBJECT_INVALID, is kept as given.
    #[test]
    fn set_location_area_0x00651000_puts_the_location_in_the_object_given_unchecked() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = (area, Vec3::new(1.0, 2.0, 3.0), 45.0);
        for to in [other, c, OBJECT_INVALID, 0x7777] {
            let got = area_read(&mut w, l, Some(to), GET_AREA_FROM_LOCATION);
            assert_eq!(got, [I(BENEATH), O(to)], "{to:#x}");
        }
    }

    /// 0x00651046 writes +0x20 alone: the position, the orientation and the facing are the location's as given.
    #[test]
    fn set_location_area_0x00651000_keeps_position_orientation_and_facing() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let l = (area, Vec3::new(4.0, -5.0, 6.5), 30.0);
        for read in [
            GET_POSITION_FROM_LOCATION,
            GET_ORIENTATION_FROM_LOCATION,
            GET_FACING_FROM_LOCATION,
        ] {
            let before = area_read(&mut w, l, None, read);
            let after = area_read(&mut w, l, Some(other), read);
            assert_eq!(after, before, "command {read}");
        }
    }

    /// 0x0065101E: a first argument that is not a location fails the call (0xFFFFFD81).
    #[test]
    fn set_location_area_0x00651000_fails_on_a_non_location() {
        let (mut w, area) = world();
        assert!(over(&mut w, SET_LOCATION_AREA, 2, &[I(1), O(area)]).is_none());
    }

    // `ScriptCommand::SETLOCATIONPOSITION` (0x0065B580): the location popped (0x0065B5AD), then the vector
    // (0x0065B5CD); the vector copied over the location's position (0x0065B5DA..0x0065B5DF) and the location pushed
    // back (0x0065B5EF).

    /// SetLocationPosition(l, v) run by the hero: the location it pushes.
    fn set_location_position(w: &mut World, l: Location, v: Vec3) -> Location {
        let hero = w.hero();
        // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
        let cells = [location_value(l), F(v.z), F(v.y), F(v.x)];
        match &crate::test_support::call_counted(w, hero, SET_LOCATION_POSITION, &cells, 2)[..] {
            [cell] => held(cell),
            s => panic!("{s:?}"),
        }
    }

    /// 0x0065B5DA..0x0065B5DF: the position is the vector as given, with no normalizing or snapping, whatever it was.
    /// The copy writes the position alone (offsets 0..0xC) before the push at 0x0065B5EF: the area, the facing and the
    /// orientation come back as given, an area that is none or no object's too.
    #[test]
    fn set_location_position_0x0065b580_takes_the_vector_as_given_and_keeps_the_rest() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        for l in [given(area), given(other), given(OBJECT_INVALID), Location::empty()] {
            for v in [Vec3::new(10.5, -20.25, 7.0), Vec3::ZERO, Vec3::new(-1e6, 1e-6, -3.5)] {
                let got = set_location_position(&mut w, l, v);
                assert_eq!(got, Location { position: v, ..l }, "{v:?}");
            }
        }
    }

    /// 0x0065B5AD then 0x0065B5CD: the location is popped first, then the vector, and one location is pushed with the
    /// stack below left alone (0x0065B5EF).
    #[test]
    fn set_location_position_0x0065b580_pops_the_location_then_the_vector() {
        let (mut w, area) = world();
        let l = location_value(given(area));
        let stack = over(&mut w, SET_LOCATION_POSITION, 2, &[l, F(3.0), F(2.0), F(9.0)]).unwrap();
        match &stack[..] {
            [I(BENEATH), got] => assert_eq!(held(got).position, Vec3::new(9.0, 2.0, 3.0)),
            s => panic!("{s:?}"),
        }
    }

    /// A pop that fails fails the call: a top of the stack that is no location fails the location's pop (0x0065B5B4),
    /// the vector where the location belongs too; and a vector's pop that fails (0x0065B5D4), whichever of its cells is
    /// no float.
    #[test]
    fn set_location_position_0x0065b580_fails_on_a_pop_that_fails() {
        let (mut w, area) = world();
        let l = location_value(given(area));
        for cells in [
            vec![F(3.0), F(2.0), F(9.0), l.clone()],
            vec![I(1), F(3.0), F(2.0), F(9.0)],
            vec![l.clone(), I(1), F(2.0), F(9.0)],
            vec![l.clone(), F(3.0), F(2.0), I(9)],
            vec![l],
        ] {
            assert!(over(&mut w, SET_LOCATION_POSITION, 2, &cells).is_none(), "{cells:?}");
        }
    }

    /// The location pushed is a copy (0x0065B5EF pushes the popped copy): the handle given still holds the old
    /// position.
    #[test]
    fn set_location_position_0x0065b580_leaves_the_location_given_unchanged() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = location_value(given(area));
        let cells = [l.clone(), F(70.0), F(60.0), F(50.0)];
        crate::test_support::call_counted(&mut w, hero, SET_LOCATION_POSITION, &cells, 2);
        assert_eq!(held(&l), given(area));
    }

    // `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0): the location popped (0x0065B70F), then the float (0x0065B72F);
    // the orientation (+0x10) made `Vector3::FromAngle(a)` with its y times -1 (0x0065B74E) and the location pushed
    // back (0x0065B775).

    /// 0x0065B745 then 0x0065B74E: the orientation is `FromAngle(a)` (its x as it is) with its y times
    /// [`SET_LOCATION_FACING_Y_SCALE`], (-sin a, -cos a, 0): script facing 0 is south, 90 west, 180 north, 270 east.
    #[test]
    fn set_location_facing_0x0065b6f0_is_from_angle_with_its_y_mirrored() {
        for a in [0.0f32, 37.5, 90.0, 180.0, 270.0, -45.0, 400.0] {
            let v = set_location_facing(given(7), a).vector();
            let e = Vec3::from_angle(a);
            assert_eq!(v.x, e.x, "{a}");
            assert_eq!(v.y, e.y * SET_LOCATION_FACING_Y_SCALE, "{a}");
        }
        // FromAngle's factor (the double at 0x00AF14C0) is a little under pi / 180: a quarter turn's cosine is 1.2e-6,
        // not 0.
        let near = |v: Vec3, x: f32, y: f32| (v.x - x).abs() < 1e-5 && (v.y - y).abs() < 1e-5;
        assert!(near(set_location_facing(given(7), 0.0).vector(), 0.0, -1.0));
        assert!(near(set_location_facing(given(7), 90.0).vector(), -1.0, 0.0));
        assert!(near(set_location_facing(given(7), 180.0).vector(), 0.0, 1.0));
        assert!(near(set_location_facing(given(7), 270.0).vector(), 1.0, 0.0));
    }

    /// FromAngle's z is 0 (0x004EAE76) and the 16 bytes at +0x10 are written whole (0x0065B764): a tilted orientation,
    /// and the empty one of the default location, come back flat and unit. Only +0x10 is written before the push: the
    /// position and the area are the location's as given.
    #[test]
    fn set_location_facing_0x0065b6f0_drops_the_orientations_z_and_keeps_position_and_area() {
        for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
            let got = set_location_facing(l, 37.5);
            let v = got.vector();
            assert_eq!(v.z, 0.0);
            assert!((v.x * v.x + v.y * v.y - 1.0).abs() < 1e-6, "{v:?}");
            assert_eq!((got.position, got.area), (l.position, l.area));
        }
    }

    /// Through the script: GetOrientationFromLocation (0x0065B7B0, the vector raw) reads the vector the handler stored.
    #[test]
    fn set_location_facing_0x0065b6f0_is_read_back_by_get_orientation_from_location() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = location_value(given(area));
        let out = call(&mut w, hero, SET_LOCATION_FACING, &[l, F(37.5)]);
        let v = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
        assert_eq!(v, floats(set_location_facing(given(area), 37.5).vector()));
        // GetFacingFromLocation (0x0065B630) mirrors the y back: the script facing given.
        let facing = crate::game::commands::get_facing_from_location(&held(&out[0]));
        assert!((facing - 37.5).abs() < 1e-4, "{facing}");
    }

    /// 0x0065B70F then 0x0065B72F: the location first, then the float, one location pushed and the stack below kept;
    /// the float on top fails the location's pop (0x0065B716), an int where the float is fails its pop (0x0065B736).
    #[test]
    fn set_location_facing_0x0065b6f0_pops_the_location_then_the_float() {
        let (mut w, area) = world();
        let l = location_value(given(area));
        let stack = over(&mut w, SET_LOCATION_FACING, 2, &[l.clone(), F(90.0)]).unwrap();
        match &stack[..] {
            [I(BENEATH), got] => assert_eq!(held(got), set_location_facing(given(area), 90.0)),
            s => panic!("{s:?}"),
        }
        assert!(over(&mut w, SET_LOCATION_FACING, 2, &[F(90.0), l.clone()]).is_none());
        assert!(over(&mut w, SET_LOCATION_FACING, 2, &[l, I(90)]).is_none());
    }

    // `ScriptCommand::GETORIENTATIONFROMLOCATION` (0x0065B7B0): the location popped (0x0065B7DD) and its orientation
    // vector (+0x10..+0x18) pushed as it is held (StackPushVector at 0x0065B820).

    /// 0x0065B7F6..0x0065B812: the vector as held, neither normalized nor flattened: a tilted one keeps its z, a long
    /// one its length, and SetLocationFacing's (-sin a, -cos a, 0) comes back bit for bit. No Normalize between the
    /// copy and the push: the default location's empty orientation is (0, 0, 0), not (1, 0, 0).
    #[test]
    fn get_orientation_from_location_0x0065b7b0_gives_the_vector_as_held() {
        let (mut w, area) = world();
        let hero = w.hero();
        let mut read = |l: Location| call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[location_value(l)]);
        for v in [
            Vec3::new(0.0, 0.6, 0.8),
            Vec3::new(3.0, -4.0, 12.0),
            Vec3::new(0.0, 0.0, 1.0),
        ] {
            let l = Location {
                area,
                position: Vec3::new(1.0, 2.0, 3.0),
                ..Location::default()
            }
            .with_vector(v);
            assert_eq!(read(l), floats(v), "{v:?}");
        }
        let faced = set_location_facing(Location::empty(), 37.5);
        let held = faced.orientation.expect("SetLocationFacing keeps its vector");
        assert_eq!(read(faced), floats(held));
        assert_eq!(read(Location::empty()), floats(Vec3::ZERO));
    }

    /// 0x0065B7DD then 0x0065B820: one location popped, three floats x, y, z pushed, the stack below kept; a value that
    /// is not a location fails the pop and the call (0x0065B7E4).
    #[test]
    fn get_orientation_from_location_0x0065b7b0_pops_a_location_and_pushes_a_vector() {
        let (mut w, area) = world();
        let v = Vec3::new(0.25, -0.5, 0.75);
        let l = location_value(
            Location {
                area,
                ..Location::default()
            }
            .with_vector(v),
        );
        let stack = over(&mut w, GET_ORIENTATION_FROM_LOCATION, 1, &[l]).unwrap();
        assert_eq!(stack, [I(BENEATH), F(v.x), F(v.y), F(v.z)]);
        assert!(over(&mut w, GET_ORIENTATION_FROM_LOCATION, 1, &[F(1.0)]).is_none());
        assert!(over(&mut w, GET_ORIENTATION_FROM_LOCATION, 1, &[O(area)]).is_none());
    }

    // `ScriptCommand::SETLOCATIONORIENTATION` (0x0065B860): the location popped (0x0065B88D), then the vector
    // (0x0065B8AD); the vector made unit (`Vector3::Normalized`, 0x0065B8C0) stored as the orientation (0x0065B8D1) and
    // the location pushed back.

    /// 0x0065B8C0..0x0065B8D1: the orientation is `Vector3::Normalized` of the vector, bit for bit: a z kept, the
    /// length not, a flat vector stored as its own unit vector. Only +0x10 is written (0x0065B8D1) before the push: the
    /// position and the area are the location's as given.
    #[test]
    fn set_location_orientation_0x0065b860_stores_the_vector_normalized() {
        for v in [
            Vec3::new(0.0, 3.0, 4.0),
            Vec3::new(2.0, -1.0, 0.0),
            Vec3::new(-7.0, 0.5, 2.0),
            Vec3::new(0.0, 0.0, 5.0),
        ] {
            let got = set_location_orientation(unoriented(7), v).vector();
            assert_eq!(got, v.normalized(), "{v:?}");
            assert!((got.length_squared() - 1.0).abs() < 1e-6, "{v:?}");
        }
        let tilted = set_location_orientation(unoriented(7), Vec3::new(0.0, 3.0, 4.0)).vector();
        assert_eq!(tilted, Vec3::new(0.0, 0.6, 0.8));
        for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
            let got = set_location_orientation(l, Vec3::new(1.0, 1.0, 1.0));
            assert_eq!((got.position, got.area), (l.position, l.area));
        }
    }

    /// Normalized's guard (0x00451A64): a squared length of 1e-6 or less, (0, 0, 0) too, is stored as (1, 0, 0); one
    /// just above is scaled.
    #[test]
    fn set_location_orientation_0x0065b860_stores_a_tiny_vector_as_east() {
        for v in [Vec3::ZERO, Vec3::new(0.0005, 0.0005, 0.0), Vec3::new(0.0, 0.0, -0.0009)] {
            assert_eq!(set_location_orientation(unoriented(7), v).vector(), Vec3::X, "{v:?}");
        }
        let above = Vec3::new(0.0, 0.002, 0.0);
        assert_eq!(
            set_location_orientation(unoriented(7), above).vector(),
            above.normalized()
        );
        assert_ne!(above.normalized(), Vec3::X);
    }

    /// Through the script: GetOrientationFromLocation (0x0065B7B0) reads back the unit vector stored.
    #[test]
    fn set_location_orientation_0x0065b860_is_read_back_by_get_orientation_from_location() {
        let (mut w, area) = world();
        let hero = w.hero();
        let v = Vec3::new(-7.0, 0.5, 2.0);
        // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
        let cells = [location_value(unoriented(area)), F(v.z), F(v.y), F(v.x)];
        let out = crate::test_support::call_counted(&mut w, hero, SET_LOCATION_ORIENTATION, &cells, 2);
        let read = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
        assert_eq!(read, floats(v.normalized()));
    }

    /// 0x0065B88D then 0x0065B8AD: the location first, then the vector, one location pushed (0x0065B8E5) and the stack
    /// below kept. A pop that fails ends the command with nothing pushed (0x0065B896): the vector on top fails the
    /// location's pop (0x0065B894), an int or an object among the vector's cells fails its pop (0x0065B8B4).
    #[test]
    fn set_location_orientation_0x0065b860_pops_the_location_then_the_vector() {
        let (mut w, area) = world();
        let l = location_value(unoriented(area));
        let stack = over(
            &mut w,
            SET_LOCATION_ORIENTATION,
            2,
            &[l.clone(), F(0.0), F(4.0), F(3.0)],
        )
        .unwrap();
        match &stack[..] {
            [I(BENEATH), got] => {
                let got = held(got);
                assert_eq!(got.vector(), Vec3::new(3.0, 4.0, 0.0).normalized());
                assert_eq!(got.position, unoriented(area).position);
            }
            s => panic!("{s:?}"),
        }
        for cells in [
            vec![F(0.0), F(4.0), F(3.0), l.clone()],
            vec![l.clone(), I(0), F(4.0), F(3.0)],
            vec![l, F(4.0), F(3.0), O(area)],
        ] {
            assert!(over(&mut w, SET_LOCATION_ORIENTATION, 2, &cells).is_none(), "{cells:?}");
        }
    }
}
