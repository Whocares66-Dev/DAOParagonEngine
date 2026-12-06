//! The conversation's requirements: its participants (`Conversation` +0x70, a record a creature: bound, marked, the
//! ambient pattern and the pose its cut gave), who a dialogue holds still, what a cut's bind does to an object and what
//! its release gives back (`BindLookAt` 0x007F2460, `ReleaseLookAt` 0x007F2800), and the dialogue mode's box that
//! walkers are kept out of. A file a mechanism: `list` (the records), `binding`, `release`, `dialogue` (the mode's
//! holding and its box).

use super::*;
use crate::conversation::participants::{Participants, Released};
use crate::conversation::scene_objects::{AMBIENT_ANIM_PATTERN, AMBIENT_SYSTEM_STATE};
use crate::scripting::events::EventData;

mod binding;
mod dialogue;
mod list;
mod release;

/// An event delivered at once, as the receiver's handler meets it: the receiver, the event, how many commands its
/// creator still held and how many bark clears were waiting.
#[derive(Clone, Debug)]
struct Told {
    to: u32,
    event: EventData,
    commands: usize,
    bark_clears: usize,
}

/// The scripts of these requirements: each event delivered is noted (no handler runs), and each release is noted with
/// the creature's AMBIENT_SYSTEM_STATE and AMBIENT_ANIM_PATTERN as ReleaseLookAt finds them, then made by core's rule.
#[derive(Default)]
struct Watch {
    told: Vec<Told>,
    released: Vec<(u32, Option<i32>, Option<i32>)>,
}

impl Watch {
    /// The EVENT_TYPE_CREATURE_ENTERS_DIALOGUE events told.
    fn enters_dialogue(&self) -> Vec<&Told> {
        self.told
            .iter()
            .filter(|t| t.event.kind == crate::scripting::event_types::creature_enters_dialogue::KIND)
            .collect()
    }
}

impl Scripts for Watch {
    fn run(&mut self, _: &mut World, _: &str, _: u32) -> Result<Option<i32>, String> {
        Ok(None)
    }

    fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
        false
    }

    fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}

    fn release_look_at(&mut self, world: &mut World, creature: u32) -> Option<ReleaseShown> {
        let ints = world
            .script_state(creature)
            .map(|o| o.locals.ints.clone())
            .unwrap_or_default();
        self.released.push((
            creature,
            ints.get(AMBIENT_SYSTEM_STATE).copied(),
            ints.get(AMBIENT_ANIM_PATTERN).copied(),
        ));
        let_go_of(world, creature)
    }

    fn deliver_now(&mut self, world: &mut World, receiver: u32, event: EventData) {
        let commands = world.orders(event.creator).map_or(0, |o| o.commands.len());
        let bark_clears = world.bark_clears.len();
        self.told.push(Told {
            to: receiver,
            event,
            commands,
            bark_clears,
        });
    }
}

/// `o`'s AMBIENT_SYSTEM_STATE set to `state`.
fn set_ambient_state(world: &mut World, o: u32, state: i32) {
    let ints = &mut world.script_state_mut(o).unwrap().locals.ints;
    ints.insert(AMBIENT_SYSTEM_STATE.into(), state);
}

/// A world with an area holding the hero (the controlled creature) and an object of `kind` tagged `tag` at `at`.
fn world_with(kind: ObjectType, tag: &str, at: Vec3) -> (World, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.hero();
    world.put_in_area(hero, area);
    let o = world.add(kind, tag, tag, area, at);
    (world, o)
}
