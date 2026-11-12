//! The explore mode's script-requested targeting and the party's auto level-up on entering it (read 2026-11-06 in the GOG exe):
//!
//! - **`RequestTarget`** (`ScriptCommand::REQUESTTARGET` 0x00664840) pops, in this order, an int `A`, two floats `B` and `C`, an
//!   int `D`, an object `E` and, with more than four arguments, a string, and asks the mode of the game (explore 0 or combat 1; any
//!   other mode nothing) to `BeginScriptTargeting` (0x0070BB70). That keeps `A` (+0x54, the target-type mask the aim is
//!   judged by in place of an ability's), `D` (+0x5C, the event number), the calling object (+0x60), `E` (+0x64, the event's
//!   recipient) and the string (+0x68); the aim's size is `B` (0x00C35F78) and its length 0, a circle where `B` is not 0. `C` is
//!   not used. [`ScriptTarget`] is that record and [`Interface::request_target`] the command's side of it.
//! - **`DeliverTargetEvent`** (0x0070D8D0): when the player picks, the aim ends with an event of number `D` made by the controlled
//!   creature, object 0 the target (or none), location 0 the point, the string (where it has one) string 0, delivered at once
//!   (`AIMaster::DeliverNow(caller, E, 10, event)`): [`ScriptTarget::event`].
//! - **`AutoLevelUpParty`** (0x0070D760): `GameModeExplore::Enter` (0x0070E820, 0x0070E966; not the combat mode's, whose +0x5C is 1)
//!   sends each party member that can level up and has auto level-up on (`GetAutoLevelUp` not 0) an `AutoLevelUpMessage` to the
//!   level-up scene, whose handler (`GUICharGenBase` 0x007FCF60) raises the chargen event 56 ([`auto_level_up_party`]).
//!
//! The string goes to the event's own script, the wstring at +0x2C (0x0070D959-0x0070D966: where the string's length, +0x7C, is not
//! 0, `LEA ECX,[ESI+0x2C]` and the assignment 0x004C2AB0), which delivery runs in place of the receiver's own (DAOLib
//! dev/script_commands/events.md), not string 0 of the data arrays; the calling object (+0x60) is `DeliverNow`'s sender
//! (0x0070D97A, the argument pushed first), which the script event does not carry.

use crate::commands::Location;
use crate::vm::events::EventData;
use crate::world::World;

/// A script's request for a target (`BeginScriptTargeting`), kept while the player aims.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptTarget {
    /// The target-type mask the aim is judged by, `ValidTarget`'s bits (`GetAimTargetType` answers it while no ability is aimed).
    pub target_type: i32,
    /// The event number delivered on a pick.
    pub event: i32,
    /// The object that asked (`OBJECT_SELF`).
    pub caller: u32,
    /// The object that gets the event.
    pub receiver: u32,
    /// The event's own script (+0x2C), empty for none.
    pub text: String,
    /// The aim's size: the radius of a circle, 0 for a creature's shape (0x00C35F78).
    pub size: f32,
}

impl ScriptTarget {
    /// Part of `GameModeExplore::DeliverTargetEvent`: `DeliverTargetEvent` (0x0070D8D0): the event for a pick of `target` (an object, or none for the ground) at `point`, made by
    /// the controlled creature and sent to the receiver.
    pub fn build_target_event(&self, world: &World, target: u32, point: [f32; 3]) -> EventData {
        let mut e = EventData::new(self.event);
        e.creator = crate::party::controlled(world);
        e.target = self.receiver;
        e.objects = vec![target];
        e.locations = vec![Location {
            area: world.get(target).map_or(crate::vm::value::OBJECT_INVALID, |t| t.area),
            position: point,
            facing: 0.0,
            ..Location::default()
        }];
        e
    }

    /// The event's own script (+0x2C), where the request gave a string.
    pub fn own_script(&self) -> Option<&str> {
        Some(self.text.as_str()).filter(|s| !s.is_empty())
    }
}

impl super::Interface {
    /// `ScriptCommand::REQUESTTARGET`'s call of `BeginScriptTargeting` (0x00664840): the request is taken only in the explore and
    /// combat modes (the command's own test, 0x00664933); the host begins the aim from it.
    #[allow(clippy::too_many_arguments)]
    pub fn request_target(
        &mut self,
        caller: u32,
        target_type: i32,
        radius: f32,
        event: i32,
        receiver: u32,
        text: String,
    ) -> bool {
        if !self.game_mode.is_explore_or_combat() {
            return false;
        }
        self.target_request = Some(ScriptTarget {
            target_type,
            event,
            caller,
            receiver,
            text,
            size: radius,
        });
        true
    }
}

/// `GameModeExplore::AutoLevelUpParty` (0x0070D760): the party members, in the party's order, that the mode's enter sends the
/// auto level-up to: one that can level up (+0xB84) and whose auto level-up setting (the party data's, `GetAutoLevelUp`) is not 0.
pub fn auto_level_up_party(world: &World) -> Vec<u32> {
    crate::party::members_in_order(world)
        .into_iter()
        .filter(|o| {
            world.interface.can_level_up.contains(o) && world.interface.auto_level_up.get(o).is_some_and(|a| *a != 0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;

    /// A request is taken in explore and combat alone, as the script command tests the mode before it begins the aim.
    #[test]
    fn a_target_is_requested_only_in_explore_or_combat() {
        let mut w = World::default();
        for (mode, taken) in [
            (super::super::GameMode::Explore, true),
            (super::super::GameMode::Combat, true),
            (super::super::GameMode::Dialog, false),
            (super::super::GameMode::Gui, false),
        ] {
            w.interface.game_mode = mode;
            w.interface.target_request = None;
            assert_eq!(
                w.interface.request_target(1, 4, 0.0, 1001, 2, String::new()),
                taken,
                "{mode:?}"
            );
            assert_eq!(w.interface.target_request.is_some(), taken);
        }
    }

    /// A pick reaches the script's receiver as the event it asked for, from the player's creature, naming the target and the point.
    #[test]
    fn a_pick_is_the_asked_event_to_its_receiver() {
        let mut w = World::default();
        let area = w.module();
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, [0.0; 3]);
        crate::party::set_follower_state(&mut w, hero, 1);
        crate::set_selection_list(&mut w, &[hero], true);
        let foe = w.add(ObjectType::Creature, "foe", "foe", area, [3.0, 0.0, 0.0]);
        let ask = ScriptTarget {
            target_type: 4,
            event: 1001,
            caller: hero,
            receiver: area,
            text: "tag".into(),
            size: 0.0,
        };
        let e = ask.build_target_event(&w, foe, [3.0, 0.0, 0.0]);
        assert_eq!((e.kind, e.creator, e.target), (1001, hero, area));
        assert_eq!(e.objects, vec![foe]);
        assert_eq!(e.locations[0].position, [3.0, 0.0, 0.0]);
        // The string is the event's own script (+0x2C, 0x0070D966), not string 0 of its data arrays.
        assert!(e.strings.is_empty());
        assert_eq!(ask.own_script(), Some("tag"));
        // Without text, no script.
        let plain = ScriptTarget {
            text: String::new(),
            ..ask
        };
        assert!(plain.own_script().is_none());
    }

    /// Only a member that can level up and has auto level-up on is sent; the rest are left to the player.
    #[test]
    fn only_members_with_auto_level_up_on_are_levelled_on_entering() {
        let mut w = World::default();
        let area = w.module();
        let mut member = |tag: &str| {
            let c = w.add(ObjectType::Creature, tag, tag, area, [0.0; 3]);
            crate::party::set_follower_state(&mut w, c, 1);
            c
        };
        let (a, b, c) = (member("a"), member("b"), member("c"));
        w.interface.can_level_up.extend([a, b]);
        w.interface.auto_level_up.insert(a, 2);
        w.interface.auto_level_up.insert(b, 0);
        w.interface.auto_level_up.insert(c, 1);
        assert_eq!(auto_level_up_party(&w), vec![a]);
    }
}
