//! The location script commands' handlers (a location's position, facing, orientation and area, IsLocationSafe, GetSafeLocation), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::script_commands::{
    GET_SAFE_LOCATION_RADIUS, LOCATION_SAFE_RADIUS, set_location_facing, set_location_orientation,
};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn get_orientation_from_location(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetOrientationFromLocation (0x0065B7B0, locations.md): the orientation vector, raw; a default location's
        // is (0, 0, 0), a normalized one's keeps its z. A null location handle is not ported: the exe reads +0x10 of
        // the null pointer the pop copies (0x0065B7F6) and faults; `pop_location` answers the default location's.
        let l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        m.push_vector(l.vector());
        Ok(())
    }

    // SetLocationPosition 0x0065B580: handler (DAOLib dev/script_commands)
    pub(crate) fn set_location_position(&mut self, m: &mut Machine) -> Result<(), String> {
        let mut l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        l.position = m.pop_vector()?;
        let v = crate::game::commands::script_commands::keep_location(self.game.world, l);
        m.push(v);
        Ok(())
    }

    // SetLocationFacing 0x0065B6F0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_location_facing(&mut self, m: &mut Machine) -> Result<(), String> {
        let l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        let v = set_location_facing(l, m.pop_float()?);
        let v = crate::game::commands::script_commands::keep_location(self.game.world, v);
        m.push(v);
        Ok(())
    }

    // SetLocationArea 0x00651000: handler (DAOLib dev/script_commands)
    pub(crate) fn set_location_area(&mut self, m: &mut Machine) -> Result<(), String> {
        let mut l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        l.area = m.pop_object()?;
        let v = crate::game::commands::script_commands::keep_location(self.game.world, l);
        m.push(v);
        Ok(())
    }

    pub(crate) fn set_location_orientation(&mut self, m: &mut Machine) -> Result<(), String> {
        let l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        let v = set_location_orientation(l, m.pop_vector()?);
        let v = crate::game::commands::script_commands::keep_location(self.game.world, v);
        m.push(v);
        Ok(())
    }

    pub(crate) fn is_location_safe(&mut self, m: &mut Machine) -> Result<(), String> {
        // ISLOCATIONSAFE (0x0065AF40): takes no object. No area at the location's id: 0. Else CCArea::IsLocationSafe
        // (0x0073DE70) with creatureCheck 0: the walk grid's IsFree and one ray clear of the level and every creature's
        // controller (none excepted), the radius the literal 0.5. No test of creatures' positions.
        let l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        let safe = self.game.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area) && {
            let probe = self.safe_probe_at(l.area, LOCATION_SAFE_RADIUS, None);
            match self.game.tables.and_then(|d| d.location_safe(l.position, &probe)) {
                Some(safe) => safe,
                None => probe.controllers_clear_of_ray(l.position),
            }
        };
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
        let mut l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        if self.game.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area) {
            let probe = self.safe_probe_at(l.area, LOCATION_SAFE_RADIUS, None);
            match self
                .game
                .tables
                .and_then(|d| d.safe_search(l.position, GET_SAFE_LOCATION_RADIUS, &probe))
            {
                Some(crate::world::placement::SafeSearch::Stopped(out)) => l.position = out,
                Some(crate::world::placement::SafeSearch::Nothing) => l.position = Vec3::ZERO,
                Some(crate::world::placement::SafeSearch::Found(_)) | None => {}
            }
        }
        let v = crate::game::commands::script_commands::keep_location(self.game.world, l);
        m.push(v);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    // The contracts of the script command GETSAFELOCATION (`ScriptCommand::GETSAFELOCATION` 0x0065B0D0) over
    // `CCArea::GetSafeLocation` 0x0073E370, through core's public API alone (#440, confirmed in the running game).
    //
    // The handler copies the search's `out` into the script's location only when the search answered 0 (`test eax, eax; jnz`
    // at 0x0065B1FD), so a script sees the opposite of what it asks. The grid itself is the host's: the rule that
    // `ISLOCATIONSAFE`'s first test, `Grid::CircleClear` 0x00A46FC0, reads a far off-grid point as clear is pinned over a real
    // grid in the host (`walkgrid.rs`, `a_location_far_off_the_grid_is_safe_and_its_cells_are_read_at_the_base`).
    use crate::scripting::commands::names::{
        GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION, GET_POSITION_FROM_LOCATION, GET_SAFE_LOCATION,
        IS_LOCATION_SAFE, LOCATION as LOCATION_COMMAND,
    };
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::objects::script_commands::LOCATION_SAFE_RADIUS;
    use crate::world::placement::SafeProbe;
    use crate::world::placement::SafeSearch;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A host whose search answers `search`, and asserts the call is the handler's: reach 20.0 (0x00AE72FC), the throw-away
    /// mover's radius 0.5 (`SetRadius(0.5, -1)`) as the probe's half, creatureCheck 0 (no discs), no mover to except.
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
            assert_eq!(reach, crate::world::objects::script_commands::GET_SAFE_LOCATION_RADIUS);
            assert_eq!(probe.half, LOCATION_SAFE_RADIUS);
            assert!(probe.discs.is_empty());
            assert!(probe.mover.is_none());
            Some(self.0)
        }
    }

    /// `Location(area, at, facing)`, then GetSafeLocation where `safe`, then `getter` of the location, as a script runs it
    /// over `5`; the stack it leaves.
    fn location_read(
        w: &mut World,
        (area, at, facing): (u32, Vec3, f32),
        safe: bool,
        getter: Option<u16>,
        host: &dyn Data,
    ) -> Vec<Value> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend([facing, at.x, at.y, at.z].map(|f| Op::Const(Value::Float(f))));
        ops.push(Op::Const(Value::Object(area)));
        ops.push(Op::Action {
            command: LOCATION_COMMAND,
            args: 3,
        });
        if safe {
            ops.push(Op::Action {
                command: GET_SAFE_LOCATION,
                args: 1,
            });
        }
        if let Some(command) = getter {
            ops.push(Op::Action { command, args: 1 });
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(host);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// 0x0065B1F8: reach 20.0 (0x00AE72FC), the path's radius 0.5 (0x00AE7104), creatureCheck 0 and no mover: a creature
    /// standing on the point gives the search no disc (`Search` asserts each), and the found spot is not taken.
    #[test]
    fn get_safe_location_0x0065b0d0_searches_at_20_with_radius_0_5_and_no_creature_check() {
        let (mut w, area) = world();
        let at = Vec3::new(3.0, 3.0, 0.0);
        creature(&mut w, area, 0, at);
        let host = Search(SafeSearch::Found(Vec3::new(4.0, 3.0, 0.0)));
        assert_eq!(get_safe_location(&mut w, area, at, &host), at);
    }

    /// Only the position is written (0x0065B20A, the first 16 bytes): the location's area and facing come back as they went
    /// in whatever the search answers.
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
                    location_read(&mut w, l, true, Some(getter), &host),
                    location_read(&mut w, l, false, Some(getter), &host),
                    "{answer:?} {getter}"
                );
            }
        }
        let host = Search(SafeSearch::Nothing);
        assert_eq!(
            location_read(&mut w, l, true, Some(GET_AREA_FROM_LOCATION), &host),
            [Value::Int(5), Value::Object(area)]
        );
    }

    /// 0x0065B123 and 0x0065B242: one location popped and one location pushed, the stack below left alone; a non-location
    /// on top fails the pop and the call with it (0x0065B12C).
    #[test]
    fn get_safe_location_0x0065b0d0_pops_one_location_and_pushes_one() {
        let (mut w, area) = world();
        let host = Search(SafeSearch::Nothing);
        let stack = location_read(&mut w, (area, Vec3::new(1.0, 1.0, 0.0), 0.0), true, None, &host);
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], Value::Int(5));
        assert!(
            matches!(&stack[1], Value::Engine(e) if e.kind == crate::game::commands::LOCATION),
            "{stack:?}"
        );
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(Value::Object(area)),
            Op::Action {
                command: GET_SAFE_LOCATION,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                .is_err()
        );
    }

    /// GetPositionFromLocation(GetSafeLocation(Location(area, at, 0))) as a script runs it, the host answering `host`.
    fn get_safe_location(w: &mut World, area: u32, at: Vec3, host: &dyn Data) -> Vec3 {
        let mut ops: Vec<Op> = [0.0, at.x, at.y, at.z].map(|f| Op::Const(Value::Float(f))).into();
        ops.push(Op::Const(Value::Object(area)));
        ops.push(Op::Action {
            command: LOCATION_COMMAND,
            args: 3,
        });
        ops.push(Op::Action {
            command: GET_SAFE_LOCATION,
            args: 1,
        });
        ops.push(Op::Action {
            command: GET_POSITION_FROM_LOCATION,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(host);
        machine.run(&script, &mut f).unwrap();
        match machine.stack() {
            [Value::Float(x), Value::Float(y), Value::Float(z)] => Vec3::new(*x, *y, *z),
            s => panic!("{s:?}"),
        }
    }

    /// 0x0065B1FD: the found spot is discarded. A point that is safe (answer 1) and a blocked one with a safe spot nearby
    /// (answer 1) come back as they went in, not moved and not snapped.
    #[test]
    fn get_safe_location_0x0065b0d0_gives_back_the_input_when_the_search_finds() {
        let (mut w, area) = world();
        let at = Vec3::new(45.59, 146.49, -14.43);
        for found in [at, Vec3::new(45.59, 149.49, 7.01)] {
            assert_eq!(
                get_safe_location(&mut w, area, at, &Search(SafeSearch::Found(found))),
                at
            );
        }
    }

    /// 0x0065B1FD taken (answer 0): the search's `out` is the script's result. The search that stopped at the point (blocked
    /// by geometry, 0x0073E496) wrote the point with its z on the ground; the search that found nothing wrote nothing
    /// (0x0073E750), so the handler's zeroed vector comes back, whatever the point was.
    #[test]
    fn get_safe_location_0x0065b0d0_gives_back_the_searchs_out_on_an_answer_of_zero() {
        let (mut w, area) = world();
        let at = Vec3::new(54.59, 152.49, -14.43);
        let stopped = Vec3::new(54.59, 152.49, 7.01);
        assert_eq!(
            get_safe_location(&mut w, area, at, &Search(SafeSearch::Stopped(stopped))),
            stopped
        );
        assert_eq!(
            get_safe_location(&mut w, area, at, &Search(SafeSearch::Nothing)),
            Vec3::ZERO
        );
    }

    /// 0x0065B0D0 (`GetAreaById` of the location's area answering 0 skips the search): a location in no area comes back as it was.
    #[test]
    fn get_safe_location_0x0065b0d0_leaves_a_location_in_no_area_as_it_was() {
        let (mut w, _) = world();
        let at = Vec3::new(1.0, 2.0, 3.0);
        let nowhere = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(get_safe_location(&mut w, nowhere, at, &Search(SafeSearch::Nothing)), at);
    }

    /// `MovementPath::IsFree` 0x00A62A90 answers clear when the path has no grid (`test edx, edx; mov al, 1; jz` at
    /// 0x00A62A9C-0x00A62AA0), before `CircleClear` is reached; ISLOCATIONSAFE (0x0065AF40 over `IsLocationSafe` 0x0073DE70)
    /// then goes on to its ray, so with no grid and nothing on the ray a location, however far off, is safe.
    #[test]
    fn is_location_safe_0x0065af40_takes_no_grid_as_clear_through_is_free() {
        let (mut w, area) = world();
        for at in [[1000.0, 1000.0, 0.0], [-500.0, 143.0, -14.0]] {
            let mut ops: Vec<Op> = [0.0, at[0], at[1], at[2]].map(|f| Op::Const(Value::Float(f))).into();
            ops.push(Op::Const(Value::Object(area)));
            ops.extend([
                Op::Action {
                    command: LOCATION_COMMAND,
                    args: 3,
                },
                Op::Action {
                    command: IS_LOCATION_SAFE,
                    args: 1,
                },
                Op::Retn,
            ]);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                .unwrap();
            assert_eq!(machine.stack(), [Value::Int(1)], "{at:?}");
        }
    }

    /// What a host's `location_safe` was asked: the point, the probe's half, whether a mover was excepted, how many discs
    /// (creatureCheck) and how many controllers.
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
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend([facing, at.x, at.y, at.z].map(|f| Op::Const(Value::Float(f))));
        ops.push(Op::Const(Value::Object(area)));
        ops.extend([
            Op::Action {
                command: LOCATION_COMMAND,
                args: 3,
            },
            Op::Action {
                command: IS_LOCATION_SAFE,
                args: 1,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = host;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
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
            assert_eq!(got, [Value::Int(5), Value::Int(0)], "{o}");
        }
        assert!(host.asked().is_empty());
    }

    /// `CCArea::IsLocationSafe` (0x0073DE70, called at 0x0065B03C) for the location's position, its answer pushed (0x0065B06F).
    #[test]
    fn is_location_safe_0x0065af40_answers_the_areas_test_at_the_position() {
        let (mut w, area) = world();
        let at = Vec3::new(3.0, 4.0, 1.5);
        for safe in [true, false] {
            let host = Safe::new(safe);
            let got = is_location_safe(&mut w, area, at, 0.0, Some(&host));
            assert_eq!(got, [Value::Int(5), Value::Int(safe.into())]);
            let asked = host.asked();
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].0, at);
        }
    }

    /// `SetRadius(0.5, -1)` at 0x0065B011 (the float at 0x00AE7104): the probe's half 0.5, and no mover excepted.
    #[test]
    fn is_location_safe_0x0065af40_asks_with_the_radius_0_5_and_no_mover() {
        let (mut w, area) = world();
        let host = Safe::new(true);
        is_location_safe(&mut w, area, Vec3::new(1.0, 1.0, 0.0), 0.0, Some(&host));
        let (_, half, mover, _, _) = host.asked()[0];
        assert_eq!(half, LOCATION_SAFE_RADIUS);
        assert!(!mover);
    }

    /// Only x, y and z are copied (0x0065B01A..0x0065B038): the location's facing changes neither the point asked nor the answer.
    #[test]
    fn is_location_safe_0x0065af40_ignores_the_facing() {
        let (mut w, area) = world();
        let at = Vec3::new(2.0, 7.0, 0.0);
        let host = Safe::new(false);
        for facing in [0.0, 90.0, -135.0] {
            let got = is_location_safe(&mut w, area, at, facing, Some(&host));
            assert_eq!(got, [Value::Int(5), Value::Int(0)], "{facing}");
        }
        assert!(host.asked().iter().all(|a| a.0 == at));
    }

    /// creatureCheck 0 (`PUSH 0x0` at 0x0065B01C): no creature discs, only the controllers for the ray. With no grid, a creature
    /// standing near but off the ray leaves the point safe, and one whose controller the ray crosses makes it unsafe.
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
        assert_eq!(on_ray, [Value::Int(5), Value::Int(0)]);
        assert_eq!(near, [Value::Int(5), Value::Int(1)]);
    }

    /// 0x0065AF88 and 0x0065B06F: one location popped and one int pushed, the stack below left alone; a non-location on top
    /// fails the pop and the call with it (0x0065AF91).
    #[test]
    fn is_location_safe_0x0065af40_pops_one_location_and_pushes_one_int() {
        let (mut w, area) = world();
        assert_eq!(
            is_location_safe(&mut w, area, Vec3::new(1.0, 1.0, 0.0), 0.0, None),
            [Value::Int(5), Value::Int(1)]
        );
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(Value::Object(area)),
            Op::Action {
                command: IS_LOCATION_SAFE,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                .is_err()
        );
    }
}

/// `ScriptCommand::SETLOCATIONAREA` (0x00651000): the location popped, then the object; the object's id stored at the
/// location's +0x20 (0x00651046) and the location pushed back (0x00651055).
#[cfg(test)]
mod set_location_area_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_POSITION_FROM_LOCATION,
        LOCATION, SET_LOCATION_AREA,
    };
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// `read(SetLocationArea(Location(area, at, facing), to))` as a script runs it, or `read(Location(area, at, facing))`
    /// with no `to`: the stack it leaves.
    fn run(w: &mut World, area: u32, at: Vec3, facing: f32, to: Option<u32>, read: u16) -> Vec<Value> {
        let mut ops = Vec::new();
        if let Some(to) = to {
            ops.push(Op::Const(Value::Object(to)));
        }
        ops.push(Op::Const(Value::Float(facing)));
        ops.extend(at.to_array().map(|c| Op::Const(Value::Float(c))));
        ops.push(Op::Const(Value::Object(area)));
        ops.push(Op::Action {
            command: LOCATION,
            args: 3,
        });
        if to.is_some() {
            ops.push(Op::Action {
                command: SET_LOCATION_AREA,
                args: 2,
            });
        }
        ops.push(Op::Action { command: read, args: 1 });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .unwrap();
        machine.stack().to_vec()
    }

    /// 0x00651046: the location comes back in the area of the object popped after it.
    #[test]
    fn set_location_area_0x00651000_puts_the_location_in_the_object_given() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let got = run(
            &mut w,
            area,
            Vec3::new(1.0, 2.0, 3.0),
            45.0,
            Some(other),
            GET_AREA_FROM_LOCATION,
        );
        assert_eq!(got, [Value::Object(other)]);
    }

    /// 0x00651046 writes +0x20 alone: the position, the orientation and the facing are the location's as given.
    #[test]
    fn set_location_area_0x00651000_keeps_position_orientation_and_facing() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let at = Vec3::new(4.0, -5.0, 6.5);
        for read in [
            GET_POSITION_FROM_LOCATION,
            GET_ORIENTATION_FROM_LOCATION,
            GET_FACING_FROM_LOCATION,
        ] {
            let before = run(&mut w, area, at, 30.0, None, read);
            let after = run(&mut w, area, at, 30.0, Some(other), read);
            assert_eq!(after, before, "command {read}");
        }
    }

    /// 0x00651042-0x00651046: the id is stored with no lookup, so one that is no area, or OBJECT_INVALID, is kept as given.
    #[test]
    fn set_location_area_0x00651000_stores_the_id_unchecked() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for to in [c, OBJECT_INVALID, 0x7777] {
            let got = run(&mut w, area, Vec3::ZERO, 0.0, Some(to), GET_AREA_FROM_LOCATION);
            assert_eq!(got, [Value::Object(to)], "{to:#x}");
        }
    }

    /// 0x0065101E: a first argument that is not a location fails the call (0xFFFFFD81).
    #[test]
    fn set_location_area_0x00651000_fails_on_a_non_location() {
        let (mut w, area) = world();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Object(area)),
                Op::Const(Value::Int(1)),
                Op::Action {
                    command: SET_LOCATION_AREA,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                .is_err()
        );
    }
}

/// `ScriptCommand::SETLOCATIONPOSITION` (0x0065B580): the location popped (0x0065B5AD), then the vector (0x0065B5CD);
/// the vector copied over the location's position (0x0065B5DA..0x0065B5DF) and the location pushed back (0x0065B5EF).
#[cfg(test)]
mod set_location_position_tests {
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::names::SET_LOCATION_POSITION;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call_counted, world};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn given(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: Some(Vec3::new(0.0, 0.6, 0.8)),
        }
    }

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    /// SetLocationPosition(l, v) run by the hero: the location it pushes.
    fn set_location_position(w: &mut World, l: Location, v: Vec3) -> Location {
        let hero = w.hero();
        let l = handle(w, l);
        // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
        let cells = [l, Value::Float(v.z), Value::Float(v.y), Value::Float(v.x)];
        let out = call_counted(w, hero, SET_LOCATION_POSITION, &cells, 2);
        match &out[..] {
            [
                Value::Engine(Engine {
                    kind: LOCATION_KIND,
                    id,
                }),
            ] => match w.engine(*id) {
                Some(EngineData::Location(l)) => *l,
                _ => panic!("handle {id} holds no location"),
            },
            s => panic!("{s:?}"),
        }
    }

    /// 0x0065B5DA..0x0065B5DF: the position is the vector as given, with no normalizing or snapping, whatever it was.
    #[test]
    fn set_location_position_0x0065b580_takes_the_vector_as_given() {
        let (mut w, area) = world();
        for v in [Vec3::new(10.5, -20.25, 7.0), Vec3::ZERO, Vec3::new(-1e6, 1e-6, -3.5)] {
            let l = set_location_position(&mut w, given(area), v);
            assert_eq!(l.position, v, "{v:?}");
        }
    }

    /// The copy writes the position alone (offsets 0..0xC) before the push at 0x0065B5EF: the area, the facing and the
    /// orientation come back as given, an area that is none or no object's too.
    #[test]
    fn set_location_position_0x0065b580_keeps_area_facing_and_orientation() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        for l in [given(area), given(other), given(OBJECT_INVALID), Location::empty()] {
            let v = Vec3::new(4.0, 5.0, 6.0);
            let got = set_location_position(&mut w, l, v);
            assert_eq!(got, Location { position: v, ..l });
        }
    }

    /// SetLocationPosition over the cells given (the first popped first), above an int 5; the stack left, none where the
    /// call fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: SET_LOCATION_POSITION,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065B5AD then 0x0065B5CD: the location is popped first, then the vector, and one location is pushed with the
    /// stack below left alone (0x0065B5EF).
    #[test]
    fn set_location_position_0x0065b580_pops_the_location_then_the_vector() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = |x: f32| Value::Float(x);
        let stack = over(&mut w, vec![l, f(3.0), f(2.0), f(9.0)]).unwrap();
        match &stack[..] {
            [
                Value::Int(5),
                Value::Engine(Engine {
                    kind: LOCATION_KIND,
                    id,
                }),
            ] => match w.engine(*id) {
                Some(EngineData::Location(got)) => assert_eq!(got.position, Vec3::new(9.0, 2.0, 3.0)),
                _ => panic!("handle {id} holds no location"),
            },
            s => panic!("{s:?}"),
        }
    }

    /// 0x0065B5B4: a top of the stack that is no location fails the location's pop and the call with it, the vector
    /// where the location belongs too.
    #[test]
    fn set_location_position_0x0065b580_fails_without_a_location_on_top() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = |x: f32| Value::Float(x);
        assert!(over(&mut w, vec![f(3.0), f(2.0), f(9.0), l]).is_none());
        assert!(over(&mut w, vec![Value::Int(1), f(3.0), f(2.0), f(9.0)]).is_none());
    }

    /// 0x0065B5D4: a vector's pop that fails fails the call, whichever of its cells is no float.
    #[test]
    fn set_location_position_0x0065b580_fails_without_a_vector_under_the_location() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = |x: f32| Value::Float(x);
        assert!(over(&mut w, vec![l.clone(), Value::Int(1), f(2.0), f(9.0)]).is_none());
        assert!(over(&mut w, vec![l.clone(), f(3.0), f(2.0), Value::Int(9)]).is_none());
        assert!(over(&mut w, vec![l]).is_none());
    }

    /// The location pushed is a copy (0x0065B5EF pushes the popped copy): the handle given still holds the old position.
    #[test]
    fn set_location_position_0x0065b580_leaves_the_location_given_unchanged() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = handle(&mut w, given(area));
        let cells = [l.clone(), Value::Float(70.0), Value::Float(60.0), Value::Float(50.0)];
        call_counted(&mut w, hero, SET_LOCATION_POSITION, &cells, 2);
        let Value::Engine(Engine { id, .. }) = l else {
            unreachable!()
        };
        match w.engine(id) {
            Some(EngineData::Location(old)) => assert_eq!(*old, given(area)),
            _ => panic!("handle {id} holds no location"),
        }
    }
}

/// `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0): the location popped (0x0065B70F), then the float (0x0065B72F); the
/// orientation (+0x10) made `Vector3::FromAngle(a)` with its y times -1 (0x0065B74E) and the location pushed back (0x0065B775).
#[cfg(test)]
mod set_location_facing_tests {
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{GET_ORIENTATION_FROM_LOCATION, SET_LOCATION_FACING};
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Engine;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::{call, world};
    use crate::world::World;
    use crate::world::objects::script_commands::{SET_LOCATION_FACING_Y_SCALE, set_location_facing};
    use crate::world::state::engine_structures::EngineData;
    use std::sync::Arc;

    fn given(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: Some(Vec3::new(0.0, 0.6, 0.8)),
        }
    }

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    fn held(w: &World, v: &Value) -> Location {
        match *v {
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id,
            }) => match w.engine(id) {
                Some(EngineData::Location(l)) => *l,
                _ => panic!("handle {id} holds no location"),
            },
            ref other => panic!("not a location: {other:?}"),
        }
    }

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
        // FromAngle's factor (the double at 0x00AF14C0) is a little under pi / 180: a quarter turn's cosine is 1.2e-6, not 0.
        let near = |v: Vec3, x: f32, y: f32| (v.x - x).abs() < 1e-5 && (v.y - y).abs() < 1e-5;
        assert!(near(set_location_facing(given(7), 0.0).vector(), 0.0, -1.0));
        assert!(near(set_location_facing(given(7), 90.0).vector(), -1.0, 0.0));
        assert!(near(set_location_facing(given(7), 180.0).vector(), 0.0, 1.0));
        assert!(near(set_location_facing(given(7), 270.0).vector(), 1.0, 0.0));
    }

    /// FromAngle's z is 0 (0x004EAE76) and the 16 bytes at +0x10 are written whole (0x0065B764): a tilted orientation, and
    /// the empty one of the default location, come back flat and unit.
    #[test]
    fn set_location_facing_0x0065b6f0_drops_the_orientations_z() {
        for l in [given(7), Location::empty()] {
            let v = set_location_facing(l, 37.5).vector();
            assert_eq!(v.z, 0.0);
            assert!((v.x * v.x + v.y * v.y - 1.0).abs() < 1e-6, "{v:?}");
        }
    }

    /// Only +0x10 is written before the push: the position and the area are the location's as given.
    #[test]
    fn set_location_facing_0x0065b6f0_keeps_position_and_area() {
        for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
            let got = set_location_facing(l, 120.0);
            assert_eq!(got.position, l.position);
            assert_eq!(got.area, l.area);
        }
    }

    /// Through the script: GetOrientationFromLocation (0x0065B7B0, the vector raw) reads the vector the handler stored.
    #[test]
    fn set_location_facing_0x0065b6f0_is_read_back_by_get_orientation_from_location() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = handle(&mut w, given(area));
        let out = call(&mut w, hero, SET_LOCATION_FACING, &[l, Value::Float(37.5)]);
        let v = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
        let e = set_location_facing(given(area), 37.5).vector();
        assert_eq!(v, [Value::Float(e.x), Value::Float(e.y), Value::Float(e.z)]);
        // GetFacingFromLocation (0x0065B630) mirrors the y back: the script facing given.
        let facing = crate::game::commands::get_facing_from_location(&held(&w, &out[0]));
        assert!((facing - 37.5).abs() < 1e-4, "{facing}");
    }

    /// SetLocationFacing over the cells given (the first popped first), above an int 5; the stack left, none where it fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: SET_LOCATION_FACING,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065B70F then 0x0065B72F: the location first, then the float, one location pushed and the stack below kept; the
    /// float on top fails the location's pop (0x0065B716), an int where the float is fails its pop (0x0065B736).
    #[test]
    fn set_location_facing_0x0065b6f0_pops_the_location_then_the_float() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let stack = over(&mut w, vec![l.clone(), Value::Float(90.0)]).unwrap();
        match &stack[..] {
            [Value::Int(5), got] => assert_eq!(held(&w, got), set_location_facing(given(area), 90.0)),
            s => panic!("{s:?}"),
        }
        assert!(over(&mut w, vec![Value::Float(90.0), l.clone()]).is_none());
        assert!(over(&mut w, vec![l, Value::Int(90)]).is_none());
    }
}

/// `ScriptCommand::GETORIENTATIONFROMLOCATION` (0x0065B7B0): the location popped (0x0065B7DD) and its orientation vector
/// (+0x10..+0x18) pushed as it is held (StackPushVector at 0x0065B820).
#[cfg(test)]
mod get_orientation_from_location_tests {
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_ORIENTATION_FROM_LOCATION;
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Engine;
    use crate::scripting::value::Value;
    use crate::test_support::{call, world};
    use crate::world::World;
    use crate::world::objects::script_commands::set_location_facing;
    use crate::world::state::engine_structures::EngineData;
    use std::sync::Arc;

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    /// GetOrientationFromLocation(l) run by the hero: the three floats it pushes.
    fn read(w: &mut World, l: Location) -> Vec<Value> {
        let hero = w.hero();
        let l = handle(w, l);
        call(w, hero, GET_ORIENTATION_FROM_LOCATION, &[l])
    }

    fn floats(v: Vec3) -> [Value; 3] {
        [Value::Float(v.x), Value::Float(v.y), Value::Float(v.z)]
    }

    /// 0x0065B7F6..0x0065B812: the vector as held, neither normalized nor flattened: a tilted one keeps its z, a long one
    /// its length, and SetLocationFacing's (-sin a, -cos a, 0) comes back bit for bit.
    #[test]
    fn get_orientation_from_location_0x0065b7b0_gives_the_vector_as_held() {
        let (mut w, area) = world();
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
            assert_eq!(read(&mut w, l), floats(v), "{v:?}");
        }
        let faced = set_location_facing(Location::empty(), 37.5);
        let held = faced.orientation.expect("SetLocationFacing keeps its vector");
        assert_eq!(read(&mut w, faced), floats(held));
    }

    /// No Normalize between the copy and the push: the default location's empty orientation is (0, 0, 0), not (1, 0, 0).
    #[test]
    fn get_orientation_from_location_0x0065b7b0_gives_the_empty_vector_as_zero() {
        let (mut w, _) = world();
        assert_eq!(read(&mut w, Location::empty()), floats(Vec3::ZERO));
    }

    /// GetOrientationFromLocation over the cells given (the first popped first), above an int 5; the stack left, none
    /// where the call fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: GET_ORIENTATION_FROM_LOCATION,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065B7DD then 0x0065B820: one location popped, three floats x, y, z pushed, the stack below kept; a value that is
    /// not a location fails the pop and the call (0x0065B7E4).
    #[test]
    fn get_orientation_from_location_0x0065b7b0_pops_a_location_and_pushes_a_vector() {
        let (mut w, area) = world();
        let v = Vec3::new(0.25, -0.5, 0.75);
        let l = Location {
            area,
            ..Location::default()
        }
        .with_vector(v);
        let l = handle(&mut w, l);
        let stack = over(&mut w, vec![l]).unwrap();
        let mut want = vec![Value::Int(5)];
        want.extend(floats(v));
        assert_eq!(stack, want);
        assert!(over(&mut w, vec![Value::Float(1.0)]).is_none());
        assert!(over(&mut w, vec![Value::Object(area)]).is_none());
    }
}

/// `ScriptCommand::SETLOCATIONORIENTATION` (0x0065B860): the location popped (0x0065B88D), then the vector (0x0065B8AD); the
/// vector made unit (`Vector3::Normalized`, 0x0065B8C0) stored as the orientation (0x0065B8D1) and the location pushed back.
#[cfg(test)]
mod set_location_orientation_tests {
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{GET_ORIENTATION_FROM_LOCATION, SET_LOCATION_ORIENTATION};
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Engine;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::{call, call_counted, world};
    use crate::world::World;
    use crate::world::objects::script_commands::set_location_orientation;
    use crate::world::state::engine_structures::EngineData;
    use std::sync::Arc;

    fn given(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: None,
        }
    }

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    fn held(w: &World, v: &Value) -> Location {
        match *v {
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id,
            }) => match w.engine(id) {
                Some(EngineData::Location(l)) => *l,
                _ => panic!("handle {id} holds no location"),
            },
            ref other => panic!("not a location: {other:?}"),
        }
    }

    /// 0x0065B8C0..0x0065B8D1: the orientation is `Vector3::Normalized` of the vector, bit for bit: a z kept, the length
    /// not, a flat vector stored as its own unit vector.
    #[test]
    fn set_location_orientation_0x0065b860_stores_the_vector_normalized() {
        for v in [
            Vec3::new(0.0, 3.0, 4.0),
            Vec3::new(2.0, -1.0, 0.0),
            Vec3::new(-7.0, 0.5, 2.0),
            Vec3::new(0.0, 0.0, 5.0),
        ] {
            let got = set_location_orientation(given(7), v).vector();
            assert_eq!(got, v.normalized(), "{v:?}");
            assert!((got.length_squared() - 1.0).abs() < 1e-6, "{v:?}");
        }
        let tilted = set_location_orientation(given(7), Vec3::new(0.0, 3.0, 4.0)).vector();
        assert_eq!(tilted, Vec3::new(0.0, 0.6, 0.8));
    }

    /// Normalized's guard (0x00451A64): a squared length of 1e-6 or less, (0, 0, 0) too, is stored as (1, 0, 0); one just
    /// above is scaled.
    #[test]
    fn set_location_orientation_0x0065b860_stores_a_tiny_vector_as_east() {
        for v in [Vec3::ZERO, Vec3::new(0.0005, 0.0005, 0.0), Vec3::new(0.0, 0.0, -0.0009)] {
            assert_eq!(set_location_orientation(given(7), v).vector(), Vec3::X, "{v:?}");
        }
        let above = Vec3::new(0.0, 0.002, 0.0);
        assert_eq!(set_location_orientation(given(7), above).vector(), above.normalized());
        assert_ne!(above.normalized(), Vec3::X);
    }

    /// Only +0x10 is written (0x0065B8D1) before the push: the position and the area are the location's as given.
    #[test]
    fn set_location_orientation_0x0065b860_keeps_position_and_area() {
        for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
            let got = set_location_orientation(l, Vec3::new(1.0, 1.0, 1.0));
            assert_eq!((got.position, got.area), (l.position, l.area));
        }
    }

    /// Through the script: GetOrientationFromLocation (0x0065B7B0) reads back the unit vector stored.
    #[test]
    fn set_location_orientation_0x0065b860_is_read_back_by_get_orientation_from_location() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = handle(&mut w, given(area));
        let v = Vec3::new(-7.0, 0.5, 2.0);
        // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
        let cells = [l, Value::Float(v.z), Value::Float(v.y), Value::Float(v.x)];
        let out = call_counted(&mut w, hero, SET_LOCATION_ORIENTATION, &cells, 2);
        let read = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
        let e = v.normalized();
        assert_eq!(read, [Value::Float(e.x), Value::Float(e.y), Value::Float(e.z)]);
    }

    /// SetLocationOrientation over the cells given (the first popped first), above an int 5; the stack left, none where it
    /// fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: SET_LOCATION_ORIENTATION,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// A pop that fails ends the command with nothing pushed (0x0065B896): the vector on top fails the location's pop
    /// (0x0065B894), an int or an object among the vector's cells fails its pop (0x0065B8B4).
    #[test]
    fn set_location_orientation_0x0065b860_fails_on_a_pop_that_fails() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = Value::Float;
        assert!(over(&mut w, vec![f(0.0), f(4.0), f(3.0), l.clone()]).is_none());
        assert!(over(&mut w, vec![l.clone(), Value::Int(0), f(4.0), f(3.0)]).is_none());
        assert!(over(&mut w, vec![l, f(4.0), f(3.0), Value::Object(area)]).is_none());
    }

    /// 0x0065B88D then 0x0065B8AD: the location first, then the vector, one location pushed (0x0065B8E5) and the stack
    /// below kept.
    #[test]
    fn set_location_orientation_0x0065b860_pops_the_location_then_the_vector() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = Value::Float;
        let stack = over(&mut w, vec![l, f(0.0), f(4.0), f(3.0)]).unwrap();
        match &stack[..] {
            [Value::Int(5), got] => {
                let got = held(&w, got);
                assert_eq!(got.vector(), Vec3::new(3.0, 4.0, 0.0).normalized());
                assert_eq!(got.position, given(area).position);
            }
            s => panic!("{s:?}"),
        }
    }
}
