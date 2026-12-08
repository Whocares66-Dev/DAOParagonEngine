//! What a conversation's beginning does to the people in it (`GameModeDialog::BeginConversation` 0x006913E0).

use super::*;
use crate::game_modes::staging::{EntryStep, entry_steps};

/// Whether a creature is controlled as the conversation begins.
#[derive(Clone, Copy, PartialEq)]
enum Controlled {
    One,
    Nobody,
}

/// When a conversation begins, the dialogue mode's staging shall immediately, in this order: stop the controlled
/// creature, clear the owner's commands, play its pause, hard-stop it and turn it to the partner. [BeginConversation
/// 0x006913E0: 0x0069157B..0x0069158C, 0x00691755, 0x00691771, 0x0069177E..0x0069179E, 0x006917D6; Vector3::Normalized
/// 0x00451A30]
#[test]
fn a_conversations_beginning_stops_the_controlled_and_turns_the_owner_to_the_partner() {
    struct Begun {
        case: &'static str,
        controlled: Controlled,
        owner: Option<Vec3>,
        partner: Option<Vec3>,
        steps: Vec<EntryStep>,
    }
    use EntryStep::{ClearCommands, Face, HardStop, PlayPause, StopControlled};
    let v = Vec3::new;
    let o = Some(Vec3::ZERO);
    let owners = |toward: Vec3| vec![ClearCommands, PlayPause, HardStop, Face(toward)];
    let all = |toward: Vec3| [vec![StopControlled], owners(toward)].concat();
    #[rustfmt::skip]
    let cases = [
        Begun { case: "all there, the partner along -y", controlled: Controlled::One, owner: o, partner: Some(v(0.0, -2.0, 0.0)), steps: all(v(0.0, -1.0, 0.0)) },
        Begun { case: "all there, the partner along +y", controlled: Controlled::One, owner: o, partner: Some(v(0.0, 4.0, 0.0)), steps: all(v(0.0, 1.0, 0.0)) },
        Begun { case: "no partner", controlled: Controlled::One, owner: o, partner: None, steps: vec![StopControlled] },
        Begun { case: "no owner", controlled: Controlled::One, owner: None, partner: o, steps: vec![StopControlled] },
        Begun { case: "no one", controlled: Controlled::Nobody, owner: None, partner: None, steps: vec![] },
        Begun { case: "none controlled", controlled: Controlled::Nobody, owner: o, partner: Some(v(-2.0, 0.0, 0.0)), steps: owners(v(-1.0, 0.0, 0.0)) },
        Begun { case: "the owner on the partner's spot: along +x", controlled: Controlled::Nobody, owner: Some(v(1.0, 1.0, 1.0)), partner: Some(v(1.0, 1.0, 1.0)), steps: owners(Vec3::X) },
    ];
    for case in cases {
        let steps = entry_steps(case.controlled == Controlled::One, case.owner, case.partner);
        assert_eq!(steps, case.steps, "{}", case.case);
    }
}
