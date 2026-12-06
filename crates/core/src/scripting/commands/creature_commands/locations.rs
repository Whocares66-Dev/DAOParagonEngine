//! The script commands' handlers of positions, facings and locations (GetPosition, SetFacing, Location, SetLocation),
//! each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands;
use crate::game::commands::Location;
use crate::game::commands::script_commands;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::shapes;
use crate::world::state::object::ObjectType;

#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    // Locations and places.
    pub(crate) fn get_facing(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetFacing (0x00655090, DAOLib dev/script_commands/posorient.md): the object's orientation (+0x130,
        // copied at 0x006550FD), its y negated (`FMUL -1.0` at 0x00655121) when bMirrorYAxis is EXACTLY 1 (the
        // default, `CMP 1` at 0x006550F8), then `Vector3::ToAngle` (0x00655130): atan2(-x, y) of the vector as
        // it is, from -180 to 180 with its signed zeros, so (0, -1) unmirrored reads -180, not 180. Any other
        // value gives the engine angle itself. An id `GetObjectById` (0x005D5BE0 at 0x006550EF, `World::object`)
        // does not answer, one not found or an area's, the module's or the party's, gives -1.0 (the float at
        // 0x00AE2E00, stored first at 0x006550A9).
        // Left: the -0x27E of a push out of memory (0x0065514F): `Machine::push` cannot fail.
        let object = m.pop_object()?;
        // The int is popped only with more than 1 argument (`JLE` at 0x006550CE), the flag else 1.
        let mirror = if args > 1 { m.pop_int()? } else { 1 };
        m.push(Value::Float(
            self.game
                .world
                .object(object)
                .and(self.game.world.place(object))
                .map_or(-1.0, |o| {
                    let mut v = o.orientation;
                    if mirror == 1 {
                        v.y = -v.y;
                    }
                    v.to_angle()
                }),
        ));
        Ok(())
    }

    pub(crate) fn set_facing(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetFacing (0x006551D0, posorient.md): the direction `Vector3::FromAngle` (0x0065523B) of the float as
        // given, unwrapped, its y negated (`FMUL -1.0` at 0x0065524E) when bMirrorYAxis is EXACTLY 1 (`CMP 1` at
        // 0x00655243): a script facing; any other value takes the engine angle. An active creature turns over
        // time (the facing apply 0x00655170 through SetDesiredFacing 0x00A638B0, state 4): its controller is asked and
        // its orientation left, so the host is told of no placing for it.
        let object = m.pop_object()?;
        let facing = m.pop_float()?;
        // The int is popped only with more than 2 arguments (`JLE` at 0x00655218), the flag else 1.
        let mirror = if args > 2 { m.pop_int()? } else { 1 };
        let mut direction = Vec3::from_angle(facing); // `Vector3::FromAngle` 0x004EAE30
        if mirror == 1 {
            direction.y = -direction.y;
        }
        // The apply (ScriptBackend::SetFacing 0x00655170, `apply_facing`) of the direction (-sin a, cos a, 0): an
        // object not active stores it, an active placeable is given the angle to turn to (its slot 0x78,
        // `CCPlaceable::SetFacingAngle` 0x0074BB10), turned by its update (`UpdateTurn` 0x0074CE50). The turn rate
        // (+0x63C) is the placeable_types row's TurnRate (`ReadFields` 0x00750370 at 0x007508BF; the constructor's 0,
        // `InitFields` 0x0074EC7C; `turn_rate`): with it 0 or less the update ends on the angle (0x0074CEF2), which
        // this call with no time is; with more (Ballista 2's 20) it turns on each frame's update (`object_update`).
        // Slot 0x6C of the holder at +0x70 is `IsActive` (0x00699FA0), the not-active branch above. The object is
        // `GetObjectById`'s (0x005D5BE0 at 0x00655263, `World::object`): an id not found, or an area's, the module's or
        // the party's, changes nothing (`JZ` at 0x0065526A) and the command succeeds.
        if self.game.world.object(object).is_some() {
            // SETFACING's call, 0x00655272.
            if shapes::apply_facing(self.game.world, self.game.tables(), object, direction) {
                self.game.world.after_set_location(object);
            }
        }
        Ok(())
    }

    // GetPosition 0x00655400: handler (DAOLib dev/script_commands). The game object (`GetGameObjectById` 0x005D5840)
    // cast by its slot +0x18 (0x00655455, 0x00655462) to a `CCObject`, which the module, an area and the party are
    // not (`World::object`), and that object's position (+0x120, 0x00655477); (0, 0, 0), stored first
    // (0x00655409), for any other id.
    // Left: the -0x27E of a push out of memory (0x00655493): `Machine::push` cannot fail. The fourth lane the
    // `MOVAPS` copies (+0x12C, 0x00655477): `StackPushVector` (0x00A2D6D0) pushes x, y and z alone.
    pub(crate) fn get_position(&self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        m.push_vector(
            self.game
                .world
                .object(object)
                .and(self.game.world.place(object))
                .map_or(Vec3::ZERO, |o| o.position),
        );
        Ok(())
    }

    // Vector 0x0064F0A0: pops x, y, z and pushes them as they are.
    pub(crate) fn vector(&self, m: &mut Machine) -> Result<(), String> {
        let x = m.pop_float()?;
        let y = m.pop_float()?;
        let z = m.pop_float()?;
        m.push_vector(Vec3::new(x, y, z));
        Ok(())
    }

    // Location 0x0065ACE0: handler (DAOLib dev/script_commands). The pops are the area (0x0065AD23), the position
    // (0x0065AD4F) and the facing (0x0065AD63); the new `CScriptLocation` (0x007ABD00) takes the area as popped,
    // looked up nowhere (+0x20, 0x0065AD91), the position (+0x0, 0x0065AD9A) and, as its orientation (+0x10,
    // 0x0065ADCF), `Vector3::FromAngle` (0x004EAE30 at 0x0065ADB1) of the facing as given with its y negated
    // (`FMUL -1.0` at 0x0065ADBA): the script facing's (-sin a, -cos a, 0), kept as that vector, so its readers
    // (GetFacingFromLocation, SetLocation) have the exe's bits, not those of the engine angle's own FromAngle.
    // Left: the -0x27E of a push out of memory (0x0065ADE2): `Machine::push` cannot fail. The failed operator new
    // (0x0065AD82) and the delete after the push (0x0065AE02): memory management, the location a value here.
    pub(crate) fn location(&self, m: &mut Machine) -> Result<(), String> {
        let area = m.pop_object()?;
        let position = m.pop_vector()?;
        let facing = m.pop_float()?;
        let mut orientation = Vec3::from_angle(facing);
        orientation.y = -orientation.y;
        let v = script_commands::location_value(
            Location {
                area,
                position,
                ..Location::default()
            }
            .with_vector(orientation),
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn is_location_valid(&self, m: &mut Machine) -> Result<(), String> {
        // IsLocationValid (0x0065AE20, DAOLib dev/script_commands/locations.md): its area
        // must be an area (`CClientExoApp::GetAreaById` 0x005D5960 at 0x0065AE71: an object of the area type),
        // and a location whose position is (0, 0, 0) (the three `FCOM`s with 0 at 0x0065AEBF..0x0065AED5, -0
        // equal, NaN not) and whose orientation vector (+0x10, `Location::vector`) has the magnitude 0
        // (`Vector3::Magnitude` 0x00451990 at 0x0065AEE5, `Vec3::length`, against 0.0 at 0x00B190A4) is not
        // valid either: an empty one (`Location::empty`, GetEventLocation's) and one so short its squares
        // underflow the float; a facing's unit vector never is.
        // Left: the null location (`JZ` at 0x0065AE5C, 0 pushed): `pop_location` always gives one. The -0x27E
        // of a push out of memory (0x0065AF10): `Machine::push` cannot fail. The delete after the push
        // (0x0065AF2C): memory management, the location a value here.
        let l = script_commands::pop_location(m)?;
        let empty = l.position == Vec3::ZERO && l.vector().length() == 0.0;
        let valid = !empty && self.game.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area);
        m.push(Value::Int(valid.into()));
        Ok(())
    }

    // GetLocation 0x0065B2A0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_location(&self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        // The default location (0x007ABD00: zero vectors, area -1) for an id `GetObjectById` (0x005D5BE0) does not
        // find, the module, an area and the party among them (`World::object`, the `JZ` at 0x0065B337); else the
        // object's position, orientation vector (+0x130, raw) and area.
        let world = &self.game.world;
        let l = world
            .object(object)
            .and(world.place(object))
            .map_or(Location::empty(), Location::of);
        let v = script_commands::location_value(l);
        m.push(v);
        Ok(())
    }

    pub(crate) fn set_location_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetLocation (0x0065B3B0, locations.md): at once, not a command; none is queued or
        // cleared; the place is SetPosition's (a creature's snap for a move over 0.05 m). The area changes only to an
        // area: a location whose area is not one (OBJECT_INVALID, a creature's id) still
        // places the object, at its position and facing, in the area it is in. SPAWN is not
        // SetLocation's: the add-to-area (0x006B6BC0) raises it before it calls SetLocation
        // (0x006B6C9C), on the first entry alone (World::add_to_area; DAOLib
        // dev/LOAD_EVENTS.md "SPAWN at the first entry").
        let object = m.pop_object()?;
        let l = script_commands::pop_location(m)?;
        // The location's orientation vector stored as it is (0x0065B4A3), (0, 0, 0) for a default one.
        script_commands::set_location(&mut self.game, object, l.area, l.position, Some(l.vector()));
        Ok(())
    }

    // GetPositionFromLocation 0x0065B4D0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_position_from_location(&self, m: &mut Machine) -> Result<(), String> {
        let l = script_commands::pop_location(m)?;
        m.push_vector(l.position);
        Ok(())
    }

    // GetAreaFromLocation 0x00650F90: handler (DAOLib dev/script_commands)
    pub(crate) fn get_area_from_location(&self, m: &mut Machine) -> Result<(), String> {
        let l = script_commands::pop_location(m)?;
        m.push(Value::Object(l.area));
        Ok(())
    }

    pub(crate) fn get_facing_from_location(&self, m: &mut Machine) -> Result<(), String> {
        // GetFacingFromLocation (0x0065B630, locations.md): the facing read back from the
        // orientation vector, so from -180 to 180 (a 270 given reads back as -90), not as given.
        let l = script_commands::pop_location(m)?;
        m.push(Value::Float(commands::get_facing_from_location(&l)));
        Ok(())
    }
}
