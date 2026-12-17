//! Frame hand-out of crossed animation marks into core's clip event dispatch.

use crate::conversation::cutscene::Acting;
use crate::creature::figure::HasFigure;
use crate::scripting::{Draws, ObjectDrawings, rules};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, ClipEvents, hand_out_clip_events};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;

use super::ClipEventCrossed;
use super::body::write_body;

pub(super) fn dispatching(clock: Option<Res<WorldClock>>, mode: Option<Res<GameModeController>>) -> bool {
    !clock.is_some_and(|c| c.world_held() || c.paused()) && mode.is_none_or(|m| m.runs_world())
}

/// Collect every frame. Modes such as the party picker can advance animation without
/// running the client pass, long enough for Bevy's messages to expire.
pub(super) fn collect_marks(
    mut crossed: MessageReader<ClipEventCrossed>,
    objects: Query<&Draws, Without<Acting>>,
    ids: Query<&ObjectId>,
    events: Option<ResMut<ClipEvents>>,
) {
    let Some(mut events) = events else {
        crossed.clear();
        return;
    };
    for mark in crossed.read() {
        let Ok(draws) = objects.get(mark.entity) else { continue };
        let Ok(&ObjectId(owner)) = ids.get(draws.0) else {
            continue;
        };
        events.raise(ClipEvent {
            owner,
            kind: ClipEventKind::of(mark.id),
            clip: mark.clip.clone(),
            text: mark.text.clone(),
        });
    }
}

/// Dispatch core's list before movement (ClientAIMaster::Update, 0x0064A2D0).
/// Snapshot the named nodes only for heads that a pending decapitation can inspect.
pub(crate) fn hand_out(mut commands: Commands, frame: HandOutFrame, events: Option<Res<ClipEvents>>) {
    let Some(events) = events.filter(|events| events.waiting() != 0) else {
        return;
    };
    let heads = events
        .pending()
        .iter()
        .filter(|event| event.kind == ClipEventKind::Decapitate)
        .map(|event| event.owner)
        .filter_map(|owner| {
            let figure = frame.figures.get(frame.drawings.entity(owner)?).ok()?.entity();
            let names = frame
                .children
                .iter_descendants(figure)
                .filter_map(|n| frame.names.get(n).ok().map(|n| n.as_str().to_owned()))
                .collect();
            Some((owner, names))
        })
        .collect();

    commands.queue(move |world: &mut World| -> Result {
        let mut body = EventBody {
            heads: &heads,
            asked: Vec::new(),
        };
        // Projectile launch delivers ability_core synchronously, before the arrow leaves the queue.
        let mut dispatch = |game: &mut paragon_core::game::Game<'_>| hand_out_clip_events(game, &mut body);
        if rules::with_game(world, |f| dispatch(&mut f.game)).is_none() {
            rules::with_tables(world, dispatch);
        }
        if !body.asked.is_empty() {
            world.run_system_cached_with(write_body, body.asked)?;
        }
        Ok(())
    });
}

/// Drawings and named figure nodes for the synchronous head lookup.
#[derive(SystemParam)]
pub(crate) struct HandOutFrame<'w, 's> {
    drawings: ObjectDrawings<'w, 's>,
    figures: Query<'w, 's, &'static HasFigure>,
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
}

/// One thing core's hand-out asked of a creature's body, made after the hand-out in the order asked: core reads none of
/// it back but whether a head part's node is there, which [`EventBody`] answers from the figures as read before the
/// call.
pub(super) enum Asked {
    ShowNode { object: u32, node: String, shown: bool },
    HeadNode { object: u32, node: String, hidden: bool },
    Movement(ClipEvent),
    BlendStart { object: u32, clip: String },
    Say(String),
}

/// What core's hand-out asks of the creatures' bodies, kept to be made after it ([`super::body::BodyWrites`]).
struct EventBody<'a> {
    /// The names of the nodes of each figure a decapitation waiting may walk, by its object.
    heads: &'a HashMap<u32, Vec<String>>,
    asked: Vec<Asked>,
}

impl ClipEventBody for EventBody<'_> {
    fn current_ability_clip(&self, world: &paragon_core::world::World, object: u32, file: &str) -> bool {
        use crate::audio::creature_sound::ClipNames;
        use crate::creature::clipset::{ClipSet, MOVEMENT_ANIMATION, event_row};

        let ecs = world.ecs();
        let Some(row) = world.playing(object).filter(|&row| row != MOVEMENT_ANIMATION) else {
            return false;
        };
        let Some(entity) = crate::scripting::objects::drawing_in(ecs, object) else {
            return false;
        };
        let Some(node) = ecs.get::<ClipSet>(entity).and_then(ClipSet::main) else {
            return false;
        };
        let graph = ecs
            .get::<AnimationGraphHandle>(entity)
            .and_then(|handle| ecs.get_resource::<Assets<AnimationGraph>>()?.get(&handle.0));
        let Some((name, _)) = graph.and_then(|g| ecs.get_resource::<ClipNames>()?.at_node(g, node)) else {
            return false;
        };
        // The graph identifies the file. The row's AnimName may map to an earlier alias.
        name.eq_ignore_ascii_case(file.strip_suffix(".ani").unwrap_or(file))
            && event_row(
                row,
                ecs.get_resource::<crate::world::level::Install>().map(|i| i.0.as_ref()),
            ) == row
    }

    fn show_node(&mut self, object: u32, node: &str, shown: bool) {
        self.asked.push(Asked::ShowNode {
            object,
            node: node.to_owned(),
            shown,
        });
    }

    /// Whether the figure has a node of that name, in any letter case, as it was read before the hand-out, which makes
    /// and renames no node.
    fn set_head_node(&mut self, object: u32, node: &str, hidden: bool) -> bool {
        let found = self
            .heads
            .get(&object)
            .is_some_and(|names| names.iter().any(|n| n.eq_ignore_ascii_case(node)));
        if found {
            self.asked.push(Asked::HeadNode {
                object,
                node: node.to_owned(),
                hidden,
            });
        }
        found
    }

    fn movement_animation_hears(&mut self, event: &ClipEvent) {
        self.asked.push(Asked::Movement(event.clone()));
    }

    fn blend_start(&mut self, object: u32, clip: &str) {
        self.asked.push(Asked::BlendStart {
            object,
            clip: clip.to_owned(),
        });
    }

    fn say(&mut self, line: String) {
        self.asked.push(Asked::Say(line));
    }
}
