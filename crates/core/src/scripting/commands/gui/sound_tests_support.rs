//! Test helpers the sound command tests of several files share.

pub(crate) mod tests {
    use crate::gui::sound::SoundRequest;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::STOP_SOUND;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A script of `ops` then `Retn` run on `world`: the stack after, or the script's error.
    pub(crate) fn run_script(world: &mut World, mut ops: Vec<Op>) -> Result<Vec<Value>, String> {
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut Functions::new(world));
        result.map(|_| machine.stack().to_vec()).map_err(|e| e.to_string())
    }

    pub(crate) fn text(t: &str) -> Op {
        Op::Const(Value::String(Arc::from(t)))
    }

    pub(crate) fn stop_sound() -> Op {
        Op::Action {
            command: STOP_SOUND,
            args: 1,
        }
    }

    /// A world with one area and a sound object in it: the world, the area, the sound object.
    pub(crate) fn sound_world() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
        let sound = world.add(ObjectType::Sound, "fire", "fire", area, Vec3::ZERO);
        (world, area, sound)
    }

    /// A world with one area and a creature in it: the world, the area, the creature.
    pub(crate) fn creature_world() -> (World, u32, u32) {
        let (mut world, area, _) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        (world, area, creature)
    }

    pub(crate) fn sound_set(creature: u32, entry: i32, probability: f32) -> SoundRequest {
        SoundRequest::SoundSet {
            creature,
            entry,
            probability,
            force: false,
        }
    }
}
