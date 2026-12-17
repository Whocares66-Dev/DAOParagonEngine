use super::AimShape;
use crate::{gui::GameMode, math::Vec3, scripting::events::EventData, world::World};

/// A script's request for a target (`BeginScriptTargeting`), kept while the player aims.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptTarget {
    /// The target-type mask the aim is judged by, `ValidTarget`'s bits (`GetAimTargetType` answers it while no ability
    /// is aimed).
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
    /// `GameModeExplore::DeliverTargetEvent` (0x0070D8D0) delivers the pick immediately, including the
    /// request's own script. The caller ends the aim after delivery.
    pub fn deliver_target_event(&self, world: &mut World, target: u32, point: Option<Vec3>) {
        let at = point
            .or_else(|| world.place(target).map(|o| o.position))
            .unwrap_or_default();
        let event = self.build_target_event(world, target, at);
        world.deliver_now(self.receiver, event, self.own_script().map(str::to_owned));
    }

    /// Part of `GameModeExplore::DeliverTargetEvent` (0x0070D8D0): the event for a pick of `target` (an object, or none
    /// for the ground) at `point`. Its number is the request's (+0x5C, 0x0070D943), its creator the controlled creature
    /// (`GetControlledCreature` 0x00694990, its id at 0x0070D939), its target the receiver (`DeliverNow`'s, +0x64),
    /// object 0 `target` as given (`SetObject(0)` 0x00A5B950 at 0x0070D946) and vector 0 `point` (`SetVector(0)`
    /// 0x00A5A9B0 at 0x0070D954): a position alone, no area or facing, as an event's vector is (`GetEventLocation`
    /// 0x00658470 puts the creator's area to it). No ints, floats or strings; the request's string is the event's own
    /// script ([`Self::own_script`], 0x0070D966), which the host delivers with it at once.
    pub(super) fn build_target_event(&self, world: &World, target: u32, point: Vec3) -> EventData {
        use crate::scripting::event_types::script_target::{POINT, TARGET};
        let mut event = EventData::from_creator(
            self.event,
            crate::game::party::selection::controlled(world.party_state()),
        );
        event.target = self.receiver;
        event.data.set(TARGET, target);
        event.data.set(POINT, point);
        event
    }

    /// Part of `GameModeExplore::BeginScriptTargeting` (0x0070BB70): the shape, size and length of the aim the request
    /// begins.
    /// The size is the radius (0x00C35F78, 0x0070BBEF) and the length 0 (0x00C35F7C, 0x0070BBF7); the shape is a circle
    /// (0x00C35F74 = 1, 0x0070BC06) unless the radius compares equal to 0 (the `JNP` at 0x0070BC04 skips the store on
    /// equal alone, so a NaN is a circle too), where it stays the creature's that `ResetAbilityTargeting` (0x0070AB60,
    /// called first at 0x0070BBA0) set. The request itself is what the aim keeps of the rest: the mask (+0x54), the
    /// event (+0x5C), the caller (+0x60), the receiver (+0x64) and the string (+0x68); the reset leaves the aim no
    /// ability (+0x40) and no caster (+0x50, -1), and nothing here writes either.
    pub fn begin_script_targeting(&self) -> (AimShape, f32, f32) {
        let shape = if self.size == 0.0 {
            AimShape::Creature
        } else {
            AimShape::Circle
        };
        (shape, self.size, 0.0)
    }

    /// The event's own script (+0x2C), where the request gave a string.
    pub fn own_script(&self) -> Option<&str> {
        Some(self.text.as_str()).filter(|s| !s.is_empty())
    }
}

impl crate::input::aim::CursorTarget {
    /// `ScriptCommand::REQUESTTARGET`'s call of `BeginScriptTargeting` (0x00664840): in the explore and combat modes
    /// alone (the command's own test, 0x00664933) the aim is begun before the command returns to the machine.
    pub fn request_target(
        &mut self,
        mode: GameMode,
        caller: u32,
        target_type: i32,
        radius: f32,
        event: i32,
        receiver: u32,
        text: String,
    ) -> bool {
        if !mode.is_explore_or_combat() {
            return false;
        }
        self.begin_script_targeting(ScriptTarget {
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

#[cfg(test)]
#[path = "script_tests.rs"]
mod tests;
