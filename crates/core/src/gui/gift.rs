//! `GameModeGUI`'s GiftItemMessage: the gift screen's give and its event.

use crate::scripting::commands::Functions;

/// EVENT_TYPE_GIFT_ITEM (script.ldf).
pub const GIFT_ITEM: i32 = 82;

/// The gift screen's give (GiftItemMessage, GameModeGUI::HandleMessage 0x00718210): an EVENT_TYPE_GIFT_ITEM (0x52, the store at
/// 0x0071828C), the item its object 0, from the hero to the follower, and nothing else, no check of the item or the follower:
/// the follower's `rules_core` reckons the approval and the module's handler moves the item (approval_h's
/// Approval_HandleGift, sp_module_item_acq). The exe delivers it at once (`AIMaster::DeliverNow`, the CALL at 0x007182A6), so
/// its handler has run when the message returns, then drains the events due (`AIMaster::Update(0)`, the CALL at 0x007182B8:
/// the unbudgeted drain, [`crate::vm::events::dispatch`](crate::scripting::events::dispatch)), which the frame's own drain would otherwise do later.
pub fn gift_item(f: &mut Functions<'_>, follower: u32, item: u32) {
    let mut event = crate::scripting::events::EventData::new(GIFT_ITEM);
    event.creator = f.game.world.hero();
    event.target = follower;
    event.data.push_object(item);
    f.run_event_script(follower, event);
    crate::scripting::delivery::drain_due(&mut f.game);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The gift screen's give is an EVENT_TYPE_GIFT_ITEM to the follower with the item as its object 0 (0x00718210), delivered
    /// at once.
    #[test]
    fn a_gift_is_an_event_to_the_follower() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "", w.module(), Vec3::ZERO);
        gift_item(&mut crate::scripting::delivery::functions(&mut w), f, item);
        let events = w.take_due_events_for_test();
        assert_eq!(events.len(), 1);
        assert_eq!(
            (events[0].kind, events[0].target, events[0].data.objects().to_vec()),
            (GIFT_ITEM, f, vec![item])
        );
        assert_eq!(events[0].creator, w.hero());
        assert!(
            events[0].data.ints().is_empty() && events[0].data.strings().is_empty(),
            "object 0 the only argument"
        );
    }

    /// `GameModeGUI::HandleMessage_GiftItemMessage` (0x00718210): after the gift's DeliverNow (0x007182A6) the message drains
    /// the events due, unbudgeted (`AIMaster::Update(0)`, the CALL at 0x007182B8): one already waiting, due now, runs inside
    /// the call, after the follower's handler.
    #[test]
    fn gift_item_drains_the_events_due_after_the_gift() {
        struct Loads(Vec<String>);
        impl crate::scripting::events::Scripts for Loads {
            fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                self.0.push(name.to_owned());
                None
            }
        }
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.script_state_mut(f).unwrap().script = "gifted".into();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        w.script_state_mut(g).unwrap().script = "waiting".into();
        let item = w.add(ObjectType::Item, "i", "", w.module(), Vec3::ZERO);
        let at = w.world_ms();
        w.queue_to(
            g,
            crate::scripting::events::Queued {
                at,
                event: crate::scripting::events::EventData::new(GIFT_ITEM),
                script: None,
            },
        );
        let mut scripts = Loads(Vec::new());
        let mut functions = crate::scripting::delivery::functions(&mut w);
        functions.game.scripts = Some(&mut scripts);
        gift_item(&mut functions, f, item);
        assert_eq!(scripts.0, ["gifted", "waiting"], "the gift first, then the drain");
        assert!(w.take_due_events_for_test().is_empty());
    }

    /// `GameModeGUI::HandleMessage_GiftItemMessage` (0x00718210): `AIMaster::DeliverNow` (the CALL at 0x007182A6) runs the
    /// follower's handler before the message returns, so nothing is left queued.
    #[test]
    fn gift_item_delivers_the_event_at_once() {
        struct Loads(Vec<String>);
        impl crate::scripting::events::Scripts for Loads {
            fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                self.0.push(name.to_owned());
                None
            }
        }
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.script_state_mut(f).unwrap().script = "gifted".into();
        let item = w.add(ObjectType::Item, "i", "", w.module(), Vec3::ZERO);
        let mut scripts = Loads(Vec::new());
        let mut functions = crate::scripting::delivery::functions(&mut w);
        functions.game.scripts = Some(&mut scripts);
        gift_item(&mut functions, f, item);
        assert_eq!(scripts.0, ["gifted"], "the handler ran inside the call");
        assert!(w.take_due_events_for_test().is_empty());
    }
}
