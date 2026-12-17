//! Position, rotation, and orientation.

use super::location_fixtures::location_of;
use super::{call, call_counted, creature, functions};
use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;
use crate::world::World;
use std::sync::Arc;

/// The ground's height [`Templates`] and [`Ground`] answer everywhere.
pub(super) const GROUND_Z: f32 = 7.0;

/// A host whose ground is at [`GROUND_Z`] everywhere and whose safe search for SetPosition finds (1, 1) on it within
/// its reach, or nothing; `asked` keeps where it was asked.
pub(super) struct Ground {
    pub(super) finds: bool,
    pub(super) asked: std::cell::RefCell<Vec<Vec3>>,
}

/// Where [`Ground`]'s safe search puts a creature.
pub(super) const SAFE_SPOT: Vec3 = Vec3::new(1.0, 1.0, GROUND_Z);

impl Ground {
    pub(super) fn finding(finds: bool) -> Self {
        Self {
            finds,
            asked: Default::default(),
        }
    }
}

impl crate::world::game::Data for Ground {
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(GROUND_Z)
    }
    fn get_safe_location(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        at: Vec3,
        ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        // The safe SETPOSITION's: within 5 m, reachable 1, snap 1, from radius 0 (0x006554B0).
        let safe_position = crate::ai::pathfinding::placement::SafeLocationAsk {
            min_radius: 0.0,
            max_radius: crate::world::objects::script_commands::SAFE_POSITION_REACH,
            reachable: true,
            snap: true,
        };
        assert_eq!(ask, safe_position);
        self.asked.borrow_mut().push(at);
        Some(crate::test_support::found_or_nothing(self.finds.then_some(SAFE_SPOT)))
    }
}

/// A script's SetPosition(o, to, safe) (`SETPOSITION` 0x006554B0) with `host` as the host, over the cells `under` the
/// test left beneath: the run's result and the stack it leaves.
pub(super) fn set_position(w: &mut World, host: &Ground, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::machine::{Machine, Op};
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: crate::scripting::commands::names::SET_POSITION,
        args: 3,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut f = functions(w);
    f.game.tables = host;
    let mut machine = Machine::default();
    let result = machine.run(&script, &mut f).map(|_| ()).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// The cells of SetPosition(o, to, safe), as a script pushes them (the safe flag first, the object on top).
pub(super) fn position_cells(o: u32, to: Vec3, safe: bool) -> Vec<Value> {
    vec![
        Value::Int(safe.into()),
        Value::Float(to.x),
        Value::Float(to.y),
        Value::Float(to.z),
        Value::Object(o),
    ]
}

/// `c` holding a root-motion clip, as a clip's play leaves it.
pub(super) fn holding_root_motion(w: &mut World, c: u32) {
    w.creature_data_mut(c).root_motion = crate::ai::movement::root_motion::holding_a_clip();
}

/// Whether `c` still holds its root-motion clip.
pub(super) fn holds_root_motion(w: &World, c: u32) -> bool {
    w.creature_data(c).root_motion.is_root_motion_clip_held()
}

/// `a` and `b` bound to each other by a sync, both rates running, `a`'s link naming `b`.
pub(super) fn synced(w: &mut World, a: u32, b: u32) {
    for (owner, other) in [(a, b), (b, a)] {
        let record = w.sync_align_mut(owner).unwrap().record_mut();
        record.creature = Some(other);
        record.rate = 1.0;
    }
    w.sync_align_mut(a).unwrap().partner = Some(b);
}

/// Whether `c`'s sync-align rate runs.
pub(super) fn sync_runs(w: &World, c: u32) -> bool {
    w.sync_rate_runs(c)
}

/// `c` with the party byte set (`CCCreature::InPartyByte` 0x0069F140), as joining a party leaves it.
pub(super) fn party_byte(w: &mut World, c: u32) {
    w.creature_data_mut(c).timers.party_byte = true;
}

/// Load the quaternion from field 5 of the placement struct (0x00697B50).
pub(super) fn placement_loaded(w: &mut World, o: u32, rotation: crate::math::Quat) {
    w.place_mut(o).expect("the object").load_rotation(rotation);
}

/// A waypoint an area's load reads at `at` with the quaternion `rotation` (`CCArea::ReadFromSave`'s waypoints).
pub(super) fn loaded_waypoint(w: &mut World, area: u32, at: Vec3, rotation: crate::math::Quat) -> u32 {
    crate::world::area::add_waypoint(w, area, None, "wp", "wp", at, true, rotation)
}

/// `o`'s rotation as held (`CCObject` +0x140) and the rotation a save writes of it (`CCObject::SaveToStruct`
/// 0x00697EE0).
pub(super) fn rotations(w: &World, o: u32) -> (crate::math::Quat, crate::math::Quat) {
    let x = w.get(o).expect("the object");
    let x_place = w.place(o).expect("the object");
    (x_place.rotation, x_place.saved_rotation(x, w.placeable(o)))
}

/// A placeable whose model never loaded (the no-model mark).
pub(super) fn modelless(w: &mut World, p: u32) {
    if let Some(h) = w.placeable_mut(p) {
        h.no_model = true;
    }
}

/// The facing a creature loaded with `rotation` takes (`CCObject` +0x130 from the quaternion's Y axis, 0x00698F7C).
pub(super) fn loaded_facing(rotation: crate::math::Quat) -> f32 {
    crate::world::state::object::place::Place::loaded_facing(rotation)
}

/// A creature at `at` in `area` whose orientation vector (`CCObject` +0x130) is `facing`.
pub(super) fn facer(w: &mut World, area: u32, at: Vec3, facing: Vec3) -> u32 {
    let c = creature(w, area, "c", at);
    w.place_mut(c).expect("the creature").orientation = facing;
    c
}

/// `o`'s orientation vector set behind any script's back, as a load leaves it.
pub(super) fn orient(w: &mut World, o: u32, v: Vec3) {
    w.place_mut(o).expect("the object").orientation = v;
}

/// `o`'s orientation vector as it is held (`CCObject` +0x130).
pub(super) fn orientation_of(w: &World, o: u32) -> Vec3 {
    w.place(o).expect("the object").orientation
}

/// The engine facing `o` holds, in degrees.
pub(super) fn facing_of(w: &World, o: u32) -> f32 {
    w.place(o).expect("the object").facing()
}

/// The script's GetAngleBetweenObjects(a, b), run by `a`.
pub(super) fn angle_between(w: &mut World, a: u32, b: u32) -> f32 {
    let args = [Value::Object(a), Value::Object(b)];
    match call(
        w,
        a,
        crate::scripting::commands::names::GET_ANGLE_BETWEEN_OBJECTS,
        &args,
    )[..]
    {
        [Value::Float(f)] => f,
        ref other => panic!("{other:?}"),
    }
}

/// The script's GetOrientation(o), run by `caller`: the vector it pushes.
pub(super) fn get_orientation(w: &mut World, caller: u32, o: u32) -> Vec<Value> {
    call(
        w,
        caller,
        crate::scripting::commands::names::GET_ORIENTATION,
        &[Value::Object(o)],
    )
}

/// A command of (object, vector) run by `o` as a script's ACTION runs it: the vector one argument of three floats, x
/// pushed first, the object on top.
pub(super) fn with_vector(w: &mut World, o: u32, command: u16, v: Vec3) {
    let mut ops: Vec<Op> = v.to_array().iter().map(|&c| Op::Const(Value::Float(c))).collect();
    ops.push(Op::Const(Value::Object(o)));
    ops.push(Op::Action { command, args: 2 });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = o;
    machine.run(&script, &mut functions(w)).expect("the command runs");
}

/// Whether two vectors agree within [`NEAR`] in each axis.
pub(super) fn near(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    d.x.abs() < NEAR && d.y.abs() < NEAR && d.z.abs() < NEAR
}

/// The tolerance of a unit vector's float arithmetic: a few units in the last place.
pub(super) const NEAR: f32 = 1e-5;

/// The script's SetFacingObject(facer, target[, invert]) (command 24), run by the facer.
pub(super) fn set_facing_object(w: &mut World, facer: u32, target: u32, invert: Option<i32>) {
    let mut cells = vec![Value::Object(facer), Value::Object(target)];
    cells.extend(invert.map(Value::Int));
    call(w, facer, crate::scripting::commands::names::SET_FACING_OBJECT, &cells);
}

/// A location command of (location, value) run by `caller`: the location it pushes, read back.
pub(super) fn location_with(w: &mut World, caller: u32, command: u16, l: Location, value: &[Value]) -> Location {
    let cell = crate::game::commands::script_commands::location_value(l);
    let mut cells = vec![cell];
    cells.extend(value.iter().cloned());
    let args = 2;
    let made = call_counted(w, caller, command, &cells, args);
    location_of(&made[0])
}

/// The script triggers `c` is listed in.
pub(super) fn regions(w: &World, c: u32) -> Vec<u32> {
    w.creature_data(c).regions.clone()
}
