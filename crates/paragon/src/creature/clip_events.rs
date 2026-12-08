//! The body's side of the clip events' hand-out.
//!
//! What the game does with a playing clip's events, and in what order, is core's
//! (`paragon_core::animation::clip_events`). What needs Bevy is here, in the order it happens:
//! 1. As a creature's clips are built, every mark of a clip's `.evt` file is put into the Bevy clip ([`add_events`]),
//!    so Bevy's player writes a [`ClipEventCrossed`] when a playhead crosses it: in `PostUpdate`, after the frame's
//!    update, as the exe's animation task runs after its own.
//! 2. In the next frame's [`ClipEventSet`](crate::frame::ClipEventSet), before any creature moves or steps its
//!    commands, [`hand_out`] raises each crossed mark of a creature of the script world on core's list and runs core's
//!    hand-out, answering what it asks of the body (`EventBody`): a node of the model hidden or shown, a head part's
//!    node, a target's evade asked of the attacker's performer, and the movement animation's events passed on to the
//!    walk's readers (movement/walk/start_stop.rs).
//! 3. A creature drawn already decapitated has its head parts hidden as its figure is built
//!    ([`hide_heads_of_the_decapitated`]).
//!
//! A cutscene's actor raises nothing to the game: while a cut maps a creature, the exe hands that creature's events out
//! for their sounds alone (`EC::Cutscene::Actor::DispatchMappedCreatureAnimationSounds` 0x007CE560 calls
//! `CCObject::DispatchAnimationEvents` 0x0069A600 with its sound-only argument set). A mark's sound is not handed out
//! here at all: audio/creature_sound.rs plays it from the mark itself.
//!
//! Inferred, not read: the node tree's lookup (vtable slot 0x70) is taken to be case-insensitive, as the clips' own
//! node names are (anim.rs `target_of`).

use crate::conversation::cutscene::Acting;
use crate::creature::clipset::ClipSet;
use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use crate::movement::transition::{MvmtLock, SetOffset, SetTransition};
use crate::scripting::performer::Performer;
use crate::scripting::{Draws, ObjectDrawings, ScriptTrace};
use crate::world::level::Install;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, ClipEvents, hand_out_clip_events};
use paragon_core::game::combat::CreatureData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;
use std::sync::Arc;

/// A playhead of `entity` crossed a mark of a clip: the mark's number in the clip's `.evt` file, the clip's file, and
/// the mark's text (made once with the clip, [`add_events`]).
#[derive(Message, Clone, Debug)]
pub struct ClipEventCrossed {
    pub entity: Entity,
    pub id: u32,
    pub clip: Arc<str>,
    pub text: Arc<str>,
}

pub struct ClipEventsPlugin;

impl Plugin for ClipEventsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ClipEventCrossed>()
            .add_message::<SetTransition>()
            .add_message::<MvmtLock>()
            .add_message::<SetOffset>()
            // `CCObject::DispatchAnimationEvents` (0x0069A600) is the client pass's (the head of each creature's client
            // update, before its `UpdateMovement`), which `GameModeController::Update` (0x00641F90) runs before
            // `World_Update`: the events the animation raised since the last hand-out (last frame's PostUpdate here)
            // are handed out before the movement controller and the world's pass.
            .add_systems(
                crate::scripting::world_pass::ClientPass,
                (hand_out, hide_heads_of_the_decapitated).in_set(crate::frame::ClipEventSet),
            );
    }
}

/// Every mark of a clip's `.evt` file put into the Bevy clip, each writing a [`ClipEventCrossed`] with the clip's
/// file as its playhead crosses it, while the clip has weight: a clip of no weight raises no mark (core's
/// [`marks_raised`](paragon_core::animation::clip_set::marks_raised), by the weight the clip set plays it at, which
/// Bevy hands the mark). A mark at the time a clip starts from is raised with the first step in the exe
/// (`FindEventIndex` 0x00815EE0 counts only the marks before the start, so the first sweep begins at it) and here
/// (Bevy's window starts at the last seek time, inclusive).
///
/// Left: a clip played by its share of the movement tree is weighed by its place in that tree, not by its own node's
/// tween, so its marks are raised whatever its share.
pub fn add_events(file: &str, events: &[paragon_assets::ClipEvent], clip: &mut AnimationClip) {
    let raising: Arc<str> = Arc::from(file);
    for e in events {
        let (id, text, raising) = (e.id, Arc::<str>::from(e.text.as_str()), raising.clone());
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, weight| {
            if !paragon_core::animation::clip_set::marks_raised(weight) {
                return;
            }
            commands.write_message(ClipEventCrossed {
                entity,
                id,
                clip: raising.clone(),
                text: text.clone(),
            });
        });
    }
}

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
        let install = Install::of(world);
        let rules = RulesWorld::from_ecs_mut(world);
        let dispatch = |f: &mut paragon_core::scripting::commands::Functions<'_>| hand_out_clip_events(f, &mut body);
        if let Some(install) = install {
            crate::scripting::install_data::with_install_data(rules, &install, dispatch);
        } else {
            rules.with_installed_tables(dispatch);
        }
        if !body.asked.is_empty() {
            world.run_system_cached_with(write_body, body.asked)?;
        }
        Ok(())
    });
}

fn write_body(In(asked): In<Vec<Asked>>, install: Option<Res<Install>>, mut of: Bodies) {
    let mut writes = BodyWrites {
        install: install.as_deref().map(|i| i.0.as_ref()),
        of: &mut of,
    };
    for asked in asked {
        writes.make(asked);
    }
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

/// The creatures' bodies as the hand-out's writes reach them: each object's drawing, their figures' nodes, their
/// performers, the messages the walk's readers take, and the script trace.
#[derive(SystemParam)]
pub(crate) struct Bodies<'w, 's> {
    drawings: ObjectDrawings<'w, 's>,
    figures: Query<'w, 's, &'static HasFigure>,
    lods: Query<'w, 's, &'static ModelLods>,
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    visibility: Query<'w, 's, &'static mut Visibility>,
    performers: Query<'w, 's, &'static mut Performer>,
    sets: Query<'w, 's, &'static mut ClipSet>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    transitions: MessageWriter<'w, SetTransition>,
    locks: MessageWriter<'w, MvmtLock>,
    offsets: MessageWriter<'w, SetOffset>,
    trace: Option<ResMut<'w, ScriptTrace>>,
}

/// One thing core's hand-out asked of a creature's body, made after the hand-out in the order asked: core reads none of
/// it back but whether a head part's node is there, which [`EventBody`] answers from the figures as read before the
/// call.
enum Asked {
    ShowNode { object: u32, node: String, shown: bool },
    HeadNode { object: u32, node: String, hidden: bool },
    Evade { attacker: u32, target: u32 },
    Movement(ClipEvent),
    BlendStart { object: u32, clip: String },
    Say(String),
}

/// What core's hand-out asks of the creatures' bodies, kept to be made after it ([`BodyWrites`]).
struct EventBody<'a> {
    /// The names of the nodes of each figure a decapitation waiting may walk, by its object.
    heads: &'a HashMap<u32, Vec<String>>,
    asked: Vec<Asked>,
}

impl ClipEventBody for EventBody<'_> {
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

/// The hand-out's asks made on the frame's entities, each object's found by its id ([`ObjectDrawings`]: an object the
/// hand-out destroyed still has its drawing through the frame).
struct BodyWrites<'a, 'w, 's> {
    install: Option<&'a paragon_assets::Index>,
    of: &'a mut Bodies<'w, 's>,
}

/// The figure of an object's entity, with its levels of detail where it has them.
fn figure_of<'q>(
    drawings: &ObjectDrawings,
    figures: &Query<&HasFigure>,
    lods: &'q Query<&ModelLods>,
    object: u32,
) -> Option<(Entity, Option<&'q ModelLods>)> {
    let figure = figures.get(drawings.entity(object)?).ok()?.entity();
    Some((figure, lods.get(figure).ok()))
}

impl BodyWrites<'_, '_, '_> {
    fn make(&mut self, asked: Asked) {
        match asked {
            Asked::ShowNode { object, node, shown } => self.show_node(object, &node, shown),
            Asked::HeadNode { object, node, hidden } => self.set_head_node(object, &node, hidden),
            Asked::Evade { attacker, target } => self.evade(attacker, target),
            Asked::Movement(event) => self.movement_animation_hears(&event),
            Asked::BlendStart { object, clip } => self.blend_start(object, &clip),
            Asked::Say(line) => self.say(line),
        }
    }

    /// The node of the creature's figure of that name, in any letter case, is hidden or shown
    /// (`CCCreature::OnHideShowNodeEvent` 0x006A05C0: the renderable flag 0x400 set or cleared). The flag is its own
    /// bit, apart from the level of detail's: a node shown again is still not drawn if its level of detail is not the
    /// one drawn ([`ModelLods::shows`]).
    fn show_node(&mut self, object: u32, node: &str, shown: bool) {
        let Bodies {
            drawings,
            figures,
            lods,
            children,
            names,
            visibility,
            ..
        } = &mut *self.of;
        let Some((figure, lods)) = figure_of(drawings, figures, lods, object) else {
            return;
        };
        let Some(found) = children
            .iter_descendants(figure)
            .find(|&n| names.get(n).is_ok_and(|n| n.eq_ignore_ascii_case(node)))
        else {
            return;
        };
        let Ok(mut visibility) = visibility.get_mut(found) else {
            return;
        };
        let drawn = shown && lods.is_none_or(|l| l.shows(found));
        *visibility = if drawn {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    fn set_head_node(&mut self, object: u32, node: &str, hidden: bool) {
        let Bodies {
            drawings,
            figures,
            lods,
            children,
            names,
            visibility,
            ..
        } = &mut *self.of;
        let Some((figure, lods)) = figure_of(drawings, figures, lods, object) else {
            return;
        };
        set_head_node(figure, lods, children, names, visibility, node, hidden);
    }

    /// The attacker's performer is asked for the evade, which scripting's `evade` system carries out this frame with
    /// the target's own clips and attack.
    fn evade(&mut self, attacker: u32, target: u32) {
        let attacker = self.of.drawings.entity(attacker);
        if let Some(mut performer) = attacker.and_then(|e| self.of.performers.get_mut(e).ok()) {
            performer.ask_evade_of(target);
        }
    }

    /// The movement animation's kinds, each written as the message the walk's readers take
    /// (movement/walk/start_stop.rs `set_locks`, `set_transitions`, `set_offsets`, which run after this): the cases of
    /// `MovementAnimController::OnAnimEvent` 0x00A6BFA0.
    fn movement_animation_hears(&mut self, event: &ClipEvent) {
        let Some(entity) = self.of.drawings.entity(event.owner) else {
            return;
        };
        match event.kind {
            ClipEventKind::MovementLock | ClipEventKind::MovementUnlock => {
                self.of.locks.write(MvmtLock {
                    entity,
                    locked: event.kind == ClipEventKind::MovementLock,
                    clip: event.clip.clone(),
                });
            }
            ClipEventKind::MovementSetTransition => {
                // The row the text names (`GetAnimId` 0x005CB780), 0 for a name with no row.
                let row = self.install.map_or(0, |install| {
                    crate::movement::transition::row_named(install, event.text.trim())
                });
                self.of.transitions.write(SetTransition {
                    entity,
                    row,
                    clip: event.clip.clone(),
                });
            }
            ClipEventKind::MovementSetOffset => {
                self.of.offsets.write(SetOffset {
                    entity,
                    text: event.text.clone(),
                });
            }
            _ => {}
        }
    }

    /// The clip is found by its file among the creature's clips; the set ends its main clip there if that is the one
    /// (`ClipSet::end_at_blend_start`, core's `clip_end::blend_start` of a normal clip: its Done).
    fn blend_start(&mut self, object: u32, clip: &str) {
        let Some(entity) = self.of.drawings.entity(object) else {
            return;
        };
        let Ok(performer) = self.of.performers.get(entity) else {
            return;
        };
        let Some(&(node, _)) = performer.clips.file_clip(clip) else {
            return;
        };
        if paragon_core::animation::clip_end::blend_start(performer.kinds.of(node))
            == paragon_core::animation::clip_end::BlendStart::Done
            && let Ok(mut set) = self.of.sets.get_mut(entity)
            && let Some(rows) = self.of.rows.of(entity)
        {
            set.end_at_blend_start(node, rows);
        }
    }

    fn say(&mut self, line: String) {
        debug!("{line}");
        if let Some(trace) = self.of.trace.as_deref_mut() {
            trace.push(line);
        }
    }
}

/// `CAppearance::UpdateHeadPartVisibility` (0x006A6B90) of a figure, called by `OnDecapitateEvent` (0x006AAC20, the
/// call at 0x006AAC3E) and by `SetupHeadParts` (0x006BFCD0, at 0x006C0424): which nodes are hidden is core's
/// [`paragon_core::animation::character::update_head_part_visibility`]; here each is found among the figure's nodes by
/// its name in any letter case and its `Visibility` set. The flag is the node's own bit, apart from the level of
/// detail's ([`ModelLods::shows`]).
pub fn update_head_part_visibility(
    figure: Entity,
    headless: bool,
    lods: Option<&ModelLods>,
    children: &Query<&Children>,
    names: &Query<&Name>,
    visibility: &mut Query<&mut Visibility>,
) {
    paragon_core::animation::character::update_head_part_visibility(headless, |name, hidden| {
        set_head_node(figure, lods, children, names, visibility, name, hidden)
    });
}

/// The model's node lookup `UpdateHeadPartVisibility` (0x006A6B90) is handed: the figure's node of that name, in any
/// letter case, is given the hidden flag (its `Visibility`, apart from the level of detail's, [`ModelLods::shows`]);
/// whether the figure has the node.
fn set_head_node(
    figure: Entity,
    lods: Option<&ModelLods>,
    children: &Query<&Children>,
    names: &Query<&Name>,
    visibility: &mut Query<&mut Visibility>,
    name: &str,
    hidden: bool,
) -> bool {
    let Some(node) = children
        .iter_descendants(figure)
        .find(|&n| names.get(n).is_ok_and(|n| n.eq_ignore_ascii_case(name)))
    else {
        return false;
    };
    if let Ok(mut v) = visibility.get_mut(node) {
        let drawn = !hidden && lods.is_none_or(|l| l.shows(node));
        let want = if drawn {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *v != want {
            *v = want;
        }
    }
    true
}

/// A creature drawn with its decapitated byte already set (a saved one) has its head parts hidden as its figure is
/// built: `SetupHeadParts` calls `UpdateHeadPartVisibility` (0x006A6B90) after `ApplyModelScale` for the model kinds s,
/// w, h and p (the CALL at 0x006C0424).
fn hide_heads_of_the_decapitated(
    creatures: Query<&CreatureData>,
    fresh: Query<(&Draws, &HasFigure), Added<HasFigure>>,
    figures: Query<&ModelLods>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut visibility: Query<&mut Visibility>,
) {
    for (draws, figure) in &fresh {
        if creatures.get(draws.0).is_ok_and(|o| o.decapitated) {
            let figure = figure.entity();
            update_head_part_visibility(
                figure,
                true,
                figures.get(figure).ok(),
                &children,
                &names,
                &mut visibility,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::rules;
    use paragon_core::world::objects::scene::{set_visibility_immediate, set_visible};
    use paragon_core::world::state::object::ObjectType;

    /// The numbers of the hide-node and show-node marks in a clip's file (events.gda).
    const HIDE_NODE: u32 = 39;
    const SHOW_NODE: u32 = 40;

    /// An app with the hand-out and a script world of one creature, shown: the app, the creature's entity and a node
    /// "Hood" of its figure.
    fn creature_with_a_hood() -> (App, Entity, Entity) {
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            ObjectType::Area,
            "a",
            "a",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let id = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
        set_visibility_immediate(&mut world, id, true);
        set_visible(
            &mut paragon_core::scripting::delivery::functions(&mut world).game,
            id,
            true,
            0.0,
            0.0,
        );
        assert!(
            world.visible_order().contains(&id),
            "fixture: on the client pass's list"
        );
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.add_plugins(ClipEventsPlugin);
        let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
        let figure = app
            .world_mut()
            .spawn((crate::creature::figure::FigureOf(creature), ChildOf(creature)))
            .id();
        let node = app
            .world_mut()
            .spawn((Name::new("Hood"), Visibility::Inherited, ChildOf(figure)))
            .id();
        (app, creature, node)
    }

    /// A playhead of `entity` crosses a mark, and the next client pass hands it out.
    fn cross(app: &mut App, entity: Entity, id: u32, text: &str) {
        app.world_mut().write_message(ClipEventCrossed {
            entity,
            id,
            clip: Arc::from("clip"),
            text: text.into(),
        });
        app.world_mut().run_schedule(crate::scripting::world_pass::ClientPass);
    }

    /// Fixture: a mark's time in its clip, crossed in the second of the 0.1 s steps (the first step is Bevy's first, of
    /// no time).
    const MARK_AT: f64 = 0.15;

    /// While a clip plays through Bevy's player at the weight the body gives an entry of no weight, a mark its playhead
    /// crosses shall raise nothing; at the least weight a tween holds it shall be raised.
    /// [`ModelAnimationTree::Entry::FireEvents` 0x00811D10 hands `SweepEvents` 0x00815990 `tween.currentWeight > 0.0f`]
    #[test]
    fn a_clip_of_no_weight_raises_no_mark_through_bevys_player_and_one_of_a_trace_does() {
        use bevy::animation::AnimationPlugin;
        use bevy::time::TimeUpdateStrategy;
        use paragon_core::animation::clip_end::BLEND_START_WEIGHT;
        use paragon_core::animation::clip_set::normal_weight;
        #[derive(Resource, Default)]
        struct Heard(Vec<Entity>);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(
                100,
            )))
            .add_message::<ClipEventCrossed>()
            .init_resource::<Heard>()
            .add_systems(
                Last,
                |mut crossed: MessageReader<ClipEventCrossed>, mut heard: ResMut<Heard>| {
                    heard.0.extend(crossed.read().map(|m| m.entity));
                },
            );
        let mut clip = AnimationClip::default();
        let mark = paragon_assets::ClipEvent {
            time: MARK_AT,
            id: SHOW_NODE,
            target: 0,
            text: "hood".into(),
        };
        add_events("clip", &[mark], &mut clip);
        clip.set_duration(1.0);
        let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
        let (graph, node) = AnimationGraph::from_clip(clip);
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
        let mut playing = |weight: f32| {
            let mut player = AnimationPlayer::default();
            player.play(node).repeat().set_weight(weight);
            app.world_mut()
                .spawn((player, AnimationGraphHandle(graph.clone())))
                .id()
        };
        let silent = playing(normal_weight(0.0));
        let trace = playing(normal_weight(BLEND_START_WEIGHT));
        for _ in 0..5 {
            app.update();
        }
        let heard = &app.world().resource::<Heard>().0;
        assert!(!heard.contains(&silent), "an entry of no weight raised its mark");
        assert!(
            heard.contains(&trace),
            "an entry of a trace of weight did not raise its mark"
        );
    }

    /// A node an event hides is not drawn until another event shows it (0x006A05C0); a name the model lacks does
    /// nothing.
    #[test]
    fn an_event_hides_a_named_node_and_another_shows_it() {
        let (mut app, creature, node) = creature_with_a_hood();
        cross(&mut app, creature, HIDE_NODE, "hood");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
        cross(&mut app, creature, SHOW_NODE, "nothing");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
        cross(&mut app, creature, SHOW_NODE, "HOOD");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Inherited));
    }

    /// A paused client pass keeps its marks until the next running pass. Systems ordered after the hand-out
    /// see the body writes on that pass.
    #[test]
    fn pending_marks_are_handed_out_before_the_next_client_system() {
        use crate::scripting::world_pass::ClientPass;

        #[derive(Resource, Default)]
        struct Observed(Option<Visibility>);

        let (mut app, creature, node) = creature_with_a_hood();
        app.init_resource::<Observed>().add_systems(
            ClientPass,
            (move |visibility: Query<&Visibility>, mut observed: ResMut<Observed>| {
                observed.0 = visibility.get(node).ok().copied();
            })
            .after(hand_out),
        );

        RulesWorld::from_ecs_mut(app.world_mut()).set_paused(true);
        cross(&mut app, creature, HIDE_NODE, "hood");
        assert_eq!(app.world().resource::<Observed>().0, Some(Visibility::Inherited));
        assert_eq!(app.world().resource::<ClipEvents>().waiting(), 1);

        RulesWorld::from_ecs_mut(app.world_mut()).set_paused(false);
        app.world_mut().run_schedule(ClientPass);
        assert_eq!(app.world().resource::<Observed>().0, Some(Visibility::Hidden));
        assert_eq!(app.world().resource::<ClipEvents>().waiting(), 0);
    }

    /// While a cutscene maps a creature, its clips' events go to their sounds alone
    /// (`EC::Cutscene::Actor::DispatchMappedCreatureAnimationSounds` 0x007CE560 calls the hand-out sound-only): a hide
    /// event of an actor's clip hides nothing and waits on no list.
    #[test]
    fn a_cutscenes_actor_tells_the_game_none_of_its_clips_events() {
        let (mut app, creature, node) = creature_with_a_hood();
        app.world_mut().entity_mut(creature).insert(Acting);
        cross(&mut app, creature, HIDE_NODE, "hood");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Inherited));
        assert_eq!(app.world().resource::<ClipEvents>().waiting(), 0);
    }

    /// `CAppearance::UpdateHeadPartVisibility` 0x006A6B90: headless (0x006A6CA5), every head part's nodes but the
    /// neck's are hidden and the neck's shown (0x006A6CAC), the helmet hidden (0x006A6D4D); not headless, the neck
    /// alone is hidden (0x006A6CBA); a part's walk ends at the first node number the model lacks (0x006A6C9A).
    #[test]
    fn update_head_part_visibility_0x006a6b90_shows_the_stump_and_hides_the_rest_when_headless() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        let figure = app.world_mut().spawn_empty().id();
        let mut node = |name: &str, visibility: Visibility| {
            app.world_mut()
                .spawn((Name::new(name.to_owned()), visibility, ChildOf(figure)))
                .id()
        };
        let face = node("FaceM1", Visibility::Inherited);
        let face_gap = node("FaceM3", Visibility::Inherited);
        let neck = node("NeckM1", Visibility::Hidden);
        let helmet = node("HelmetM1", Visibility::Inherited);
        let run = |app: &mut App, headless: bool| {
            app.world_mut()
                .run_system_once(
                    move |children: Query<&Children>, names: Query<&Name>, mut visibility: Query<&mut Visibility>| {
                        update_head_part_visibility(figure, headless, None, &children, &names, &mut visibility);
                    },
                )
                .unwrap();
        };
        run(&mut app, true);
        let seen = |app: &App, e: Entity| app.world().get::<Visibility>(e).copied();
        assert_eq!(seen(&app, face), Some(Visibility::Hidden));
        assert_eq!(seen(&app, neck), Some(Visibility::Inherited));
        assert_eq!(seen(&app, helmet), Some(Visibility::Hidden));
        assert_eq!(
            seen(&app, face_gap),
            Some(Visibility::Inherited),
            "FaceM2 is missing: the walk ended"
        );
        run(&mut app, false);
        assert_eq!(seen(&app, face), Some(Visibility::Inherited));
        assert_eq!(seen(&app, neck), Some(Visibility::Hidden));
        assert_eq!(seen(&app, helmet), Some(Visibility::Inherited));
    }
}
