//! The script commands' handlers that say what an object is (IsObjectValid, GetObjectType, GetTag, GetObjectByTag,
//! GetArea, GetModule), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::strings::text;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    pub(in crate::scripting::commands) fn get_object_active(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetObjectActive is `GetObjectProperty` (0x00668A20) with the property 0x8D: the object is asked of
        // `CClientExoApp::GetObjectById` (0x005D5BE0), which finds none for an area, the module or the party, and the
        // 0 the answer began as is pushed.
        let (object, _, _) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(
            (self.game.world.object(object).is_some()
                && self
                    .game
                    .world
                    .activity(object)
                    .is_some_and(crate::world::state::activity::Activity::is_active))
            .into(),
        ));
        Ok(())
    }

    pub(in crate::scripting::commands) fn is_object_valid(&self, m: &mut Machine) -> Result<(), String> {
        // IsObjectValid (0x006593C0, DAOLib dev/script_commands/objects.md): any object
        // there, an area and the module too, but not the party, which the exe's object
        // array does not answer as one. An object whose destroy is pending stays valid
        // until the destroy event comes.
        let object = m.pop_object()?;
        let valid = self.game.world.get(object).is_some_and(|o| o.kind != ObjectType::Party);
        m.push(Value::Int(valid.into()));
        Ok(())
    }

    // GetObjectType 0x00659470: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_object_type(&self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        // The party is not answered by the object array's lookup (0x00659470, as IsObjectValid): type 0 (the null
        // answer's branch, 0x006594A9).
        let kind = self.game.world.get(object).filter(|o| o.kind != ObjectType::Party);
        m.push(Value::Int(kind.map_or(0, |o| o.kind.bit())));
        Ok(())
    }

    // GetResRef 0x006594E0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_res_ref(&self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        let resref = match self.game.world.get(object) {
            // The wide string at +0x1CC, the resref the creature was loaded from (CCCreature::LoadTemplate 0x006A27B0:
            // ResRef::ToCString). A pooled creature was made by CreatePoolCreatures from the pool's resource as given,
            // extension and all.
            Some(o) if o.kind.has_script_state() => self
                .game
                .world
                .creature(object)
                .and_then(|c| c.pool.as_ref())
                .map_or_else(|| o.resref.clone(), |p| p.name.clone()),
            // An object with no slot 0x18 (`JZ` at 0x0065958A) has its resref read by its type byte alone, an area's
            // (4, slot 8's ResRef at +0x80) or the module's (3, slot 0x1C's); the party, a world map and a pin are none
            // of these: the empty resref (`JNZ 0x00659641` at 0x006595EA), as an id of nothing.
            _ => String::new(),
        };
        m.push(text(resref));
        Ok(())
    }

    // GetTag 0x006596A0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_tag(&self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        let tag = match self.game.world.get(object) {
            // An object with no slot 0x18 (0x00659730) has its tag read by its type byte alone, an area's (4, +0x180),
            // the module's (3, +0x24C) or a pin's (0x11, +0x130); any other, the party and a world map, leaves the
            // empty string (`JNZ 0x0065978f` at 0x0065976F), as an id of nothing.
            Some(o) if !matches!(o.kind, ObjectType::Party | ObjectType::Map) => o.tag.clone(),
            _ => String::new(),
        };
        m.push(text(tag));
        Ok(())
    }

    // GetObjectByTag 0x006597E0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_object_by_tag(&self, m: &mut Machine) -> Result<(), String> {
        // GetObjectByTag: the module's tag index (World::by_tag); a negative nNth
        // finds nothing.
        let tag = m.pop_string()?;
        let nth = m.pop_int()?;
        let found = usize::try_from(nth).ok().and_then(|n| self.game.world.by_tag(&tag, n));
        m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
        Ok(())
    }

    pub(in crate::scripting::commands) fn get_area(&self, m: &mut Machine) -> Result<(), String> {
        // GetArea (0x00655000, objects.md): the object's area by `GetObjectById`, so an
        // area, the module or the party gives OBJECT_INVALID, not itself or the module; an item's is its own
        // stored dword like any other's (`World::area_of`, `MOV ESI, [EAX+0x254]` at 0x00655048).
        let object = m.pop_object()?;
        m.push(Value::Object(self.game.world.area_of(object)));
        Ok(())
    }

    // GetModule 0x00669850: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_module(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Object(self.game.world.module()));
        Ok(())
    }
}
