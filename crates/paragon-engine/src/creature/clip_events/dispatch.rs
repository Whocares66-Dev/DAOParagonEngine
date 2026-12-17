//! Frame hand-out of crossed animation marks into core's clip event dispatch.

use crate::conversation::cutscene::Acting;
use crate::creature::figure::HasFigure;
use crate::scripting::{Draws, ObjectDrawings, rules};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, ClipEvents, hand_out_clip_events};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;

use super::ClipEventCrossed;
use super::body::write_body;

/// The frame's hand-out: the marks crossed since the last are raised on core's list, each for the creature its entity
/// is in the script world, and core hands them out (`ClientAIMaster::Update` 0x0064A2D0, [`hand_out_clip_events`]). An
/// entity that is no object of the script world has no game to tell, and a cutscene's actor tells the game nothing
/// (0x007CE560).
///
/// The rule can change the script world, so dispatch it through a command. Its synchronous head lookup uses a
/// snapshot of the named nodes for pending decapitations. Body writes run in dispatch order before movement.
pub(crate) fn hand_out(
    mut commands: Commands,
    mut frame: HandOutFrame,
    events: Option<ResMut<ClipEvents>>,
    clock: Option<Res<WorldClock>>,
    mode: Option<Res<GameModeController>>,
    mut decapitating: Local<HashSet<u32>>,
) {
    let Some(mut events) = events else {
        frame.crossed.clear();
        return;
    };
    for mark in frame.crossed.read() {
        let Ok((draws, false)) = frame.objects.get(mark.entity) else {
            continue;
        };
        let Ok(&ObjectId(owner)) = frame.ids.get(draws.0) else {
            continue;
        };
        let kind = ClipEventKind::of(mark.id);
        if kind == ClipEventKind::Decapitate {
            decapitating.insert(owner);
        }
        events.raise(ClipEvent {
            owner,
            kind,
            clip: mark.clip.clone(),
            text: mark.text.clone(),
        });
    }
    if events.waiting() == 0
        || clock.is_some_and(|c| c.world_held() || c.paused())
        || mode.is_some_and(|m| !m.runs_world())
    {
        return;
    }
    let heads = decapitating
        .drain()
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

/// The marks crossed and the drawings and named figure nodes they refer to.
#[derive(SystemParam)]
pub(crate) struct HandOutFrame<'w, 's> {
    crossed: MessageReader<'w, 's, ClipEventCrossed>,
    objects: Query<'w, 's, (&'static Draws, Has<Acting>)>,
    ids: Query<'w, 's, &'static ObjectId>,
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
    Evade { attacker: u32, target: u32 },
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

    fn evade(&mut self, attacker: u32, target: u32) {
        self.asked.push(Asked::Evade { attacker, target });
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
