use crate::scripting::commands::gui::tests_support::tests::run_one_argument;
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;

/// StackPopString (0x00A2F4C0) asks for a string's tag 5 (0x00A2F4E7): an int, a float, an object or a resource
/// (tag 0x60) on top fails the pop, and the command returns -639 (0x0065D034), failing the script; it answers 0 for
/// a stack with no cell (the JG at 0x00A2F4D5 not taken), which fails the same.
#[test]
fn play_or_stop_music_0x0065cfd0_fails_the_script_without_a_string() {
    use crate::scripting::commands::names::{PLAY_MUSIC, STOP_MUSIC};
    for command in [PLAY_MUSIC, STOP_MUSIC] {
        assert!(run_one_argument(command, &[I(3)]).0.is_err());
        assert!(run_one_argument(command, &[Value::Float(1.0)]).0.is_err());
        assert!(run_one_argument(command, &[Value::Object(7)]).0.is_err());
        assert!(run_one_argument(command, &[Value::Resource("mus_a".into())]).0.is_err());
        // A string beneath the top cell is not looked for: only the top is asked.
        assert!(
            run_one_argument(command, &[Value::String("mus_a".into()), I(3)])
                .0
                .is_err()
        );
        assert!(run_one_argument(command, &[]).0.is_err(), "an empty stack");
    }
}

/// After the pop only SoundManager::Get (0x0065D03B), its answer unused: no sound is asked of the host, nothing is
/// printed, and the end-credits music flag stays as it was.
#[test]
fn play_or_stop_music_0x0065cfd0_asks_for_no_sound() {
    use crate::scripting::commands::names::{PLAY_MUSIC, STOP_MUSIC};
    use crate::{
        scripting::machine::{Machine, Op, Script},
        world::World,
    };
    use std::sync::Arc;
    for command in [PLAY_MUSIC, STOP_MUSIC] {
        let mut w = World::default();
        let ops = vec![
            Op::Const(Value::String("mus_a".into())),
            Op::Action { command, args: 1 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        {
            let mut f = crate::scripting::delivery::functions(&mut w);
            assert!(machine.run(&script, &mut f).is_ok());
            assert!(f.game.printed().is_empty());
        }
        assert!(w.told::<crate::gui::sound::SoundRequest>().is_empty());
        assert!(!w.interface().end_credits_music);
    }
}

/// One cell popped, the name: the cell beneath it stays.
#[test]
fn play_or_stop_music_0x0065cfd0_pops_the_name_alone() {
    use crate::scripting::commands::names::{PLAY_MUSIC, STOP_MUSIC};
    for command in [PLAY_MUSIC, STOP_MUSIC] {
        let (result, stack) = run_one_argument(command, &[I(5), Value::String("mus_a".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }
}
