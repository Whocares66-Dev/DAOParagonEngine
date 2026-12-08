//! Rows of the animation table played: asked, started, replayed, the idle's plays and twitches, the statues.

use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{clip_event_ms, load_row, row_file};
use crate::scripting::{Draws, rules};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::performing::row_transition;
use paragon_core::world::state::object_table::ObjectId;
use std::time::Duration;

/// A row of the animation tables played on a creature outside its commands, through its slot 44 (0x006AA7E0, then
/// 0x0069B3D0) as a conversation's line with no cut asks it: ShowLine (0x0068E250, at 0x0068E973) plays the line's
/// ConversationLineAnimation at speed 1.0 with the blend code -2.0, a fade over a fifth of the clip's length, and the
/// reply taken after a line marked RevertAnim (0x0068D8F0, at 0x0068D98C) plays row 1, the pause, the same way
/// (lib-agent-2, DAOLib dev/ANIMATION.md, "Conversation gestures on a line with no cut"). No command is queued: nothing
/// ends it but the next clip. The same clip again does nothing.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRow {
    pub object: u32,
    pub row: i32,
}

/// A row played with the blend code -1.0, the weight jumping to the clip at once (`CCCreature::Play` with blend -1.0,
/// DAOLib dev/ANIMATION.md, "The blend"): the pause `BeginConversation` (0x006913E0) gives its owner. Otherwise as
/// [`PlayRow`].
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRowNow {
    pub object: u32,
    pub row: i32,
}

/// The current animation played again after `SetCombatTrees` (0x006A7F30 at 0x006A8301: `Play(anim, 1.0, 2.5, 1)`): as
/// [`PlayRow`] with the blend rate [`paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND`] in place of the
/// fifth-of-the-clip code.
#[derive(Message, Clone, Copy, Debug)]
pub struct ReplayRow {
    pub object: u32,
    pub row: i32,
}

/// The row a creature is placed in as its next animation (`ChooseAmbientIdle` 0x006A26D0's `SetNextAnimation`): played
/// at once by [`start_rows`] when its performer is there.
#[derive(Component, Clone, Copy, Debug)]
pub struct StartRow(pub i32);

/// Each placed creature's [`StartRow`] asked of [`play_rows`] once its clips are in, the weight at the clip at once.
pub(in crate::scripting) fn start_rows(
    mut commands: Commands,
    placed: Query<(Entity, &Draws, &StartRow), With<Performer>>,
    ids: Query<&ObjectId>,
    mut rows: MessageWriter<PlayRowNow>,
) {
    for (entity, draws, row) in &placed {
        if let Ok(&ObjectId(object)) = ids.get(draws.0) {
            rows.write(PlayRowNow { object, row: row.0 });
        }
        commands.entity(entity).remove::<StartRow>();
    }
}

/// The row a creature restored from a save was saved looping (SavegameObjectLoopingAnimation,
/// `CCObject::LoadFromStruct` 0x00698ED0): played by [`saved_animations`] when its performer is there.
#[derive(Component, Clone, Copy, Debug)]
pub struct SavedAnimation(pub i32);

/// The next rows of the creatures not drawn (core's [`KeptRows`](paragon_core::animation::playing::KeptRows)): given
/// back by a saved game's load (the hero and the pool, [`LoopingRows::of_party`]; an area's creatures, `spawn_area`),
/// kept from a drawing let go while its creature stays ([`keep_drawn_rows`]), taken up by [`give_kept_rows`] when the
/// creature is drawn, and written by a save while it is not (the capture's `LoopingNow`).
#[derive(Resource, Default, Clone, Debug)]
pub struct LoopingRows(pub paragon_core::animation::playing::KeptRows);

impl LoopingRows {
    /// The rows a saved game's load gives back to the hero and each member of the party's pool, where their structs
    /// have one: their loads reach `CCObject::LoadFromStruct` (0x00698ED0) as an area creature's does (the hero's from
    /// `CCPlayer::LoadFromSavegame` 0x0069DBB0, a pool member's from `CCParty::Load` 0x00637D50, each through
    /// `CCCreature::Load` 0x006ABDC0), and they are drawn after the load's area.
    pub fn of_party(save: &paragon_assets::save::Save) -> Self {
        let mut kept = paragon_core::animation::playing::KeptRows::default();
        for c in std::iter::once(&save.hero).chain(&save.party.pool) {
            if let Some(row) = c.looping_animation {
                kept.keep(c.id, row as i32);
            }
        }
        Self(kept)
    }
}

/// Each creature drawn whose next row is kept given it as a restored creature's [`SavedAnimation`], played by
/// [`saved_animations`] as the load plays it (`CCObject::LoadFromStruct` 0x00698ED0): the row its save gave back, or
/// the one its drawing let go of left, which the exe's body, never let go, plays on.
pub(in crate::scripting) fn give_kept_rows(
    mut commands: Commands,
    mut kept: ResMut<LoopingRows>,
    drawn: Query<(Entity, &Draws), (With<ClipSet>, Without<SavedAnimation>)>,
    ids: Query<&ObjectId>,
) {
    if kept.0.is_empty() {
        return;
    }
    for (entity, draws) in &drawn {
        let Ok(&ObjectId(object)) = ids.get(draws.0) else {
            continue;
        };
        if let Some(row) = kept.0.take(object) {
            commands.entity(entity).insert(SavedAnimation(row));
        }
    }
}

/// The next rows of the drawn creatures that stay while their drawing goes with the level's root (an area left within
/// the list in memory keeps its objects, core's `areas_to_let_go`): kept until they are drawn again, as the exe's body
/// is the creature's own (`CCObject::CreateAnimBase` 0x00694DB0, from the template's read) and plays on. The hero and
/// the party travel and are drawn again at once in the area entered: theirs are not kept. A creature let go (an area of
/// another list, dropped by `leave_areas`) is no longer in the world and keeps nothing.
pub(crate) fn keep_drawn_rows(world: &mut bevy::ecs::world::World) {
    if !rules::has_rules(world) {
        return;
    }
    let script = rules::rules(world);
    let (hero, travelling) = (script.hero(), paragon_core::game::party::membership::travelling(script));
    let Some(mut drawn) = world.try_query::<(Entity, &Draws, &ClipSet)>() else {
        return;
    };
    let rows: Vec<(u32, i32)> = drawn
        .iter(world)
        .filter_map(|(entity, draws, _)| Some((entity, draws.id(world)?)))
        .filter(|&(_, o)| o != hero && !travelling.contains(&o) && script.creature(o).is_some())
        .filter_map(|(entity, o)| crate::creature::clipset::rows_in(world, entity).map(|r| (o, r.next())))
        .collect();
    let mut kept = world.get_resource_or_init::<LoopingRows>();
    for (object, row) in rows {
        kept.0.keep(object, row);
    }
}

/// Each restored creature's [`SavedAnimation`] given to its animation set as the load gives it, once its clips are in:
/// not through `CCObject::Play` (no replacement row, no draw for the pause's speed, no look-at resumed), but straight
/// to the base (`AnimBase::SetCurrentAnimation` 0x00A5FCC0, the call at 0x00699045: speed 1.0, the blend
/// [`LOAD_BLEND`](paragon_core::animation::playing::LOAD_BLEND)), the row made the next first
/// ([`ClipSet::load_saved`]). A creature whose trees have no clip for the row keeps the pause. Before [`start_rows`]
/// and [`play_rows`], so that a command the load resumed plays over it, as it does in the exe.
pub(in crate::scripting) fn saved_animations(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut placed: Query<(
        Entity,
        &SavedAnimation,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
    mut bodies: crate::creature::clipset::RowsMut,
) {
    let data = InstallData::new(&install.0, None);
    for (entity, saved, mut performer, mut player, mut set, graph, rest, tree) in &mut placed {
        commands.entity(entity).remove::<SavedAnimation>();
        let row = saved.0;
        let node = if row == crate::creature::clipset::PAUSE_ROW {
            Some(performer.pause)
        } else {
            load_row(
                &install.0,
                &mut graphs,
                &mut clip_assets,
                graph,
                rest,
                *tree,
                &mut performer,
                row,
            )
            .map(|(node, _)| node)
        };
        let (Some(node), Some(mut recorded)) = (node, bodies.of_mut(entity)) else {
            continue;
        };
        let blend = Duration::from_secs_f32(1.0 / paragon_core::animation::playing::LOAD_BLEND);
        let playing = set.load_saved(&mut recorded, &mut player, row, node, blend);
        // The clip repeats as the node of the body's trees says, once its model is built
        // (`AnimBase::IsAnimationLooping` 0x00A5E940 asks the same node), though the rows' next was the table's.
        if body_animation_loops(&data, Some(recorded.trees()), row) {
            playing.repeat();
        }
    }
}

/// A creature made a statue (`CCCreature::SetIsStatue` 0x0069F4A0): its clips stand paused at speed 0 until it is made
/// a creature again.
#[derive(Component, Clone, Copy, Debug)]
pub struct Statue;

/// The statue changes each `SetIsStatue` (0x0069F4A0) told
/// ([`StatueChange`](paragon_core::world::creature::setters::StatueChange)), in the order of the calls: a new statue's
/// next animation (`GetNextAnimation` 0x00695700, AnimBase +0x140, nothing for 0) played again from its start, as slot
/// 0xB0's `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1 does ([`PlayRow`]'s fifth of the clip), and the creature marked
/// [`Statue`] for [`freeze_statues`]; a creature made one again unpaused (slot 0x4C at 0x0069F515) at speed 1 (slot
/// 0x58 at 0x0069F524).
pub(in crate::scripting) fn statues(
    mut told: MessageReader<paragon_core::world::creature::setters::StatueChange>,
    mut commands: Commands,
    mut rows: MessageWriter<PlayRow>,
    mut creatures: Query<(Entity, &ClipSet, &mut AnimationPlayer)>,
    bodies: crate::creature::clipset::Rows,
    objects: crate::scripting::ObjectDrawings,
) {
    for change in told.read() {
        let object = change.creature;
        let Some((entity, _, mut player)) = objects.entity(object).and_then(|e| creatures.get_mut(e).ok()) else {
            continue;
        };
        if change.statue {
            let row = bodies
                .of(entity)
                .map_or(crate::creature::clipset::MOVEMENT_ANIMATION, PlayingRows::next);
            if row != crate::creature::clipset::MOVEMENT_ANIMATION {
                rows.write(PlayRow { object, row }); // CALL [slot 0xB0] at 0x0069F4F1
            }
            commands.entity(entity).insert(Statue);
        } else {
            player.resume_all(); // SetAnimationPaused(false), 0x0069F515
            for (_, active) in player.playing_animations_mut() {
                active.set_speed(1.0); // SetAnimationSpeed(1.0), 0x0069F524
            }
            commands.entity(entity).remove::<Statue>();
        }
    }
}

/// A new statue's clips, its replay among them, paused (slot 0x4C at 0x0069F4C9) at speed 0 (slot 0x58 at 0x0069F500),
/// after the replay's play.
pub(in crate::scripting) fn freeze_statues(mut statues: Query<&mut AnimationPlayer, Added<Statue>>) {
    for mut player in &mut statues {
        player.pause_all();
        for (_, active) in player.playing_animations_mut() {
            active.set_speed(0.0);
        }
    }
}

/// The rows asked by `PlayRow` played, and a one-shot of them, done, handed to its TransitionTo as the animation set's
/// Done does (0x00696C50, at 3.0: `TRANSITION_BLEND`): a gesture back to the pause, an enter clip on to its loop (800
/// to 802). A row loops as its body's trees say, any other is a one-shot. Besides the app's asks, the rows the rules
/// tell it plays at once, as each `Play` call is made at once in the exe: the pause a jump plays
/// ([`PausePlay`](paragon_core::animation::play::PausePlay), `CSSubActionHandler::JumpToLocation` 0x007A4100's
/// `Play(1, 1.0, -2.0, 1)` at 0x007A41F5) at the fifth of the clip; the idle row a pooled creature's reset plays
/// ([`IdlePlay`](paragon_core::animation::play::IdlePlay), `ResetPooledCreature`'s `Play(1, 1.0, -1.0, 1)`,
/// 0x006ABA30), the row `CCObject::ReplayEffectAnimation` (0x006964D0) plays on an object whose effects were resumed
/// ([`EffectAnimationReplay`](paragon_core::game::effects::suspend::EffectAnimationReplay), `CCObject::ResumeEffects`
/// 0x006978F0, CALL at 0x00697904: `vfunction45(row, 1.0, -1.0)` then `SetNextAnimation`) and the rows a clip's own
/// events play ([`ClipEventPlay`](paragon_core::animation::clip_events::ClipEventPlay): a deathblow's second clips,
/// `OnDeathblowAttackEvent` 0x006AABB0 and `OnAnimEventDeathblowDieMerge` 0x006BFC80, `Play(row, 1.0, -1.0, 0)`), each
/// at the blend code -1.0. Of several asks of one creature in a frame the last is played, the kinds in this order.
///
/// Each creature is played in query order, preserving the pause speed's random draws. The row play reads and
/// writes its rules through direct resources and components.
pub(in crate::scripting) fn play_rows(
    install: Option<Res<crate::world::level::Install>>,
    mut b: PlayBodies,
    mut rules: RowRules,
) {
    let Some(install) = install else { return };
    let install = install.0.as_ref();
    let (asked, creatures) = {
        // Each ask with the blend code it plays at: the fifth of the clip, the jump (-1.0), or `SetCombatTrees`' replay
        // rate.
        let fifth = paragon_core::game::performing::BLEND_CODE_FIFTH;
        let pause = paragon_core::game::performing::PAUSE_ROW;
        let at_once = |object: u32, row: i32| (PlayRow { object, row }, -1.0);
        let mut asked: Vec<(PlayRow, f32)> = b.asked.read().map(|a| (*a, fifth)).collect();
        asked.extend(b.pauses.read().map(|p| {
            (
                PlayRow {
                    object: p.creature,
                    row: pause,
                },
                fifth,
            )
        }));
        asked.extend(b.asked_now.read().map(|a| at_once(a.object, a.row)));
        asked.extend(b.idles.read().map(|p| at_once(p.creature, pause)));
        asked.extend(b.effect_replays.read().map(|r| at_once(r.object, r.row)));
        asked.extend(b.clip_plays.read().map(|p| at_once(p.creature, p.row)));
        asked.extend(b.replayed.read().map(|a| {
            (
                PlayRow {
                    object: a.object,
                    row: a.row,
                },
                paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND,
            )
        }));
        let creatures: Vec<(Entity, u32)> = b
            .creatures
            .iter()
            .filter_map(|(entity, draws, ..)| Some((entity, b.ids.get(draws.0).ok()?.0)))
            .collect();
        (asked, creatures)
    };
    let data = InstallData::new(install, None);
    for (entity, object) in creatures {
        let Some((row, code)) = asked
            .iter()
            .rev()
            .find(|a| a.0.object == object)
            .map(|a| (a.0.row, a.1))
        else {
            continue;
        };
        // The creature's clips for the row asked, its replacement where it has none (`CCObject::Play` 0x0069B3D0 over
        // `HasAnimation`), the chain of lengths its step (`AnimationStepLength`) sums where the fade is a code, and the
        // step's clip events of each row of the chain.
        let (own, replacement, lengths, events, trees) = {
            let Ok((_, _, mut performer, _, _, graph, rest, tree)) = b.creatures.get_mut(entity) else {
                continue;
            };
            // The body's trees, which `CCObject::IsAnimationLooping` (0x00695390) asks before the table.
            let trees = b.rows.of(entity).map(|r| r.trees().clone());
            let pause_length = || {
                install
                    .anim_clip(tree.appearance, tree.gender, 1)
                    .and_then(|f| paragon_data::animation_clips::read_clip(install, &f).ok())
                    .map_or(0.0, |c| c.length)
            };
            let pause_node = performer.pause;
            let mut load = |performer: &mut Performer, r: i32| {
                if r == 1 {
                    Some((pause_node, pause_length()))
                } else {
                    load_row(
                        install,
                        &mut b.graphs,
                        &mut b.clip_assets,
                        graph,
                        rest,
                        *tree,
                        performer,
                        r,
                    )
                }
            };
            let own = load(&mut performer, row);
            let replacement = if own.is_none() {
                let r = paragon_core::animation::rows::get_anim_replacement(&data, row & 0xffff);
                load(&mut performer, r).map(|c| (r, c))
            } else {
                None
            };
            let lengths = if code == -1.0 {
                std::collections::HashMap::new()
            } else {
                paragon_core::game::performing::death_chain_lengths(&data, row, |r| {
                    load(&mut performer, r).map(|c| c.1)
                })
            };
            let events: std::collections::HashMap<(i32, i32), Option<i32>> = std::iter::once(row)
                .chain(lengths.keys().copied())
                .flat_map(|r| STEP_EVENTS.map(|id| (r, id)))
                .map(|(r, id)| {
                    let ms = row_file(install, *tree, &performer, r)
                        .and_then(|(file, _)| clip_event_ms(install, &file, id as u32));
                    ((r, id), ms)
                })
                .collect();
            (own, replacement, lengths, events, trees)
        };
        let played = {
            let killer = rules.killer_rows(object);
            let events = |r: i32, id: i32| events.get(&(r, id)).copied().flatten();
            let step_ms = |r: i32| {
                paragon_core::animation::animation_step_length(
                    &paragon_core::animation::StepRows {
                        length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
                        has_node: &|r| lengths.contains_key(&r),
                        loops: &|r| body_animation_loops(&data, trees.as_ref(), r),
                        transition_to: &|r| row_transition(&data, r),
                        event_ms: &events,
                        killer,
                    },
                    r,
                )
            };
            // The code -2.0 fades over a fifth of the step; -1.0 is the weight jumping at once (`CCCreature::Play`).
            let blend_code = code;
            let has = |r: i32| (r == row && own.is_some()) || replacement.is_some_and(|(alt, _)| r == alt);
            rules.play(
                &mut b.commands,
                &data,
                trees.as_ref(),
                object,
                row,
                1.0,
                blend_code,
                &paragon_core::animation::play::Animation {
                    base: true,
                    has: &has,
                    step_ms: &step_ms,
                },
            )
        };
        let Some(played) = played else {
            continue;
        };
        let (shown, (node, length)) = match (own, replacement) {
            (Some(c), _) if played.row == row => (row, c),
            (_, Some((r, c))) => (r, c),
            _ => continue,
        };
        let Ok((_, _, mut performer, mut player, mut transitions, graph, rest, tree)) = b.creatures.get_mut(entity)
        else {
            continue;
        };
        if transitions.main() == Some(node) {
            continue;
        }
        let Some(mut recorded) = b.rows.of_mut(entity) else {
            continue;
        };
        // The blend is a rate per second (1000 over the fade's milliseconds), a negative one the jump.
        let blend = if played.blend > 0.0 {
            Duration::from_secs_f32(1.0 / played.blend)
        } else {
            Duration::ZERO
        };
        let one_shot = !body_animation_loops(&data, trees.as_ref(), shown);
        let playing = transitions.play(&mut recorded, &mut player, shown, node, blend);
        if one_shot {
            // The clip's TransitionTo when it is done (Done, 0x00696C50), and on from a one-shot of its own: a gesture
            // back to the pause, an enter clip on to its loop (800 to 802).
            let pause = performer.pause;
            transitions.follow(
                shown,
                pause,
                |r| row_transition(&data, r),
                |r| body_animation_loops(&data, trees.as_ref(), r),
                |r| {
                    load_row(
                        install,
                        &mut b.graphs,
                        &mut b.clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        r,
                    )
                    .map(|c| c.0)
                },
            );
        } else {
            playing.repeat();
        }
        if let Some(active) = player.animation_mut(node) {
            active.set_speed(played.speed);
        }
        debug!("object {object} plays row {shown} ({length:.2} s)");
    }
}

/// The rules touched by a row play, split so playback does not borrow the whole world.
#[derive(SystemParam)]
pub(in crate::scripting) struct RowRules<'w, 's> {
    rules: rules::Rules<'w, 's>,
    table: Res<'w, paragon_core::world::state::object_table::Objects>,
    effects: Query<'w, 's, &'static paragon_core::world::state::effects_holder::Effects>,
    random: ResMut<'w, paragon_core::random::Randoms>,
    requests: Query<'w, 's, &'static mut paragon_core::animation::play::Requests>,
    looks: Query<'w, 's, &'static mut paragon_core::animation::looking::LookAtWrites>,
}

impl RowRules<'_, '_> {
    fn killer_rows(&self, object: u32) -> Option<(i32, i32)> {
        let own = self.rules.creature(object)?;
        let effects = self.effects.get(self.table.entity(object)?).ok()?;
        // EFFECT_TYPE_DEATH, including invalid entries as core's killer_rows does.
        let killer = effects
            .with_invalid()
            .iter()
            .find(|e| e.kind == 7)
            .and_then(|e| self.rules.creature(e.creator));
        Some((
            paragon_core::animation::get_deathblow_attack_animation_id(own.combat.weapon_set()),
            killer.map_or(0, |k| {
                paragon_core::animation::get_killer_death_animation(k.combat.weapon_set())
            }),
        ))
    }

    /// `animation::play::play` over the row player's direct resources and components.
    pub(super) fn play(
        &mut self,
        commands: &mut Commands,
        data: &dyn paragon_core::world::game::Data,
        trees: Option<&paragon_core::animation::trees::TreeSet>,
        object: u32,
        row: i32,
        speed: f32,
        blend: f32,
        animation: &paragon_core::animation::play::Animation,
    ) -> Option<paragon_core::animation::play::Played> {
        let blend = if blend <= -2.0 {
            1000.0 / paragon_core::game::performing::blend_length((animation.step_ms)(row), blend) as f32
        } else {
            blend
        };
        let entity = self.table.entity(object);
        if paragon_core::animation::play::is_request_row(data, row) {
            if let Some(entity) = entity {
                let loops = body_animation_loops(data, trees, row);
                if let Ok(mut requests) = self.requests.get_mut(entity) {
                    requests.queue_play_request(row, loops, speed);
                } else {
                    commands
                        .entity(entity)
                        .entry::<paragon_core::animation::play::Requests>()
                        .or_default()
                        .and_modify(move |mut requests| requests.queue_play_request(row, loops, speed));
                }
            }
            return None;
        }
        let creature = self
            .rules
            .get(object)
            .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature);
        let played = if (animation.has)(row) {
            animation.base.then(|| {
                let speed = if row == paragon_core::game::performing::PAUSE_ROW {
                    speed + (f64::from(self.random.crt_rand() % 90) / 100.0 - 0.45) as f32
                } else {
                    speed
                };
                paragon_core::animation::play::Played { row, speed, blend }
            })
        } else {
            let row = paragon_core::animation::rows::play_target(data, row, creature, animation.has)?;
            Some(paragon_core::animation::play::Played { row, speed, blend })
        };
        if creature && let Some(entity) = entity {
            if let Ok(mut look) = self.looks.get_mut(entity) {
                look.resume();
            } else {
                commands
                    .entity(entity)
                    .entry::<paragon_core::animation::looking::LookAtWrites>()
                    .or_default()
                    .and_modify(|mut look| look.resume());
            }
        }
        played
    }
}

/// The clip events `AnimationStepLength` (0x006957A0) asks of a row's clip: 0x1F (the killer's deathblow attack row's
/// length added) and 0x20 (the killer's death row's), read before the play ([`play_rows`]).
const STEP_EVENTS: [i32; 2] = [0x1f, 0x20];

/// What [`play_rows`] reads the asks from and plays them with: the messages, the graphs, the clips and the bodies.
#[derive(SystemParam)]
pub(in crate::scripting) struct PlayBodies<'w, 's> {
    commands: Commands<'w, 's>,
    asked: MessageReader<'w, 's, PlayRow>,
    pauses: MessageReader<'w, 's, paragon_core::animation::play::PausePlay>,
    asked_now: MessageReader<'w, 's, PlayRowNow>,
    idles: MessageReader<'w, 's, paragon_core::animation::play::IdlePlay>,
    effect_replays: MessageReader<'w, 's, paragon_core::game::effects::suspend::EffectAnimationReplay>,
    clip_plays: MessageReader<'w, 's, paragon_core::animation::clip_events::ClipEventPlay>,
    replayed: MessageReader<'w, 's, ReplayRow>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
        ),
    >,
    /// The ids of the objects the bodies draw.
    ids: Query<'w, 's, &'static ObjectId>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
}

/// The animation requests queued on creatures (`CCObject::Play` of a row whose Type has bit 2) as
/// `CCObject::UpdateMovement` (0x00697C90) runs them: a request not yet started is played on the creature's base at its
/// speed and weight 1.0 (the base's slot 0x58), a held one's end taken off it (slot 0x60), only while the creature is
/// active and its playing animation is not 0 (`paragon_core::animation::play::Requests::update_movement`; none with no
/// [`ClipSet`]).
///
/// The playing rows are read from the bodies, then the requests and their clips are updated directly.
pub(in crate::scripting) fn animation_requests(
    install: Option<Res<crate::world::level::Install>>,
    time: Res<Time>,
    mut b: RequestBodies,
    mut requests: Query<(
        &mut paragon_core::animation::play::Requests,
        Option<&paragon_core::world::state::activity::Activity>,
    )>,
) {
    let Some(install) = install else { return };
    let install = install.0.as_ref();
    let dt = time.delta_secs();
    if requests.is_empty() {
        return;
    }
    let data = InstallData::new(install, None);
    for (entity, draws, mut performer, mut player, graph, rest, tree, set) in &mut b.creatures {
        let Ok((mut requests, activity)) = requests.get_mut(draws.0) else {
            continue;
        };
        let recorded = set.and_then(|_| b.rows.of(entity)).map(PlayingRows::current);
        let playing = paragon_core::animation::play::get_playing_animation(recorded);
        let active = activity.is_some_and(|o| o.active);
        let steps = requests.update_movement(active, Some(playing), dt);
        for step in steps {
            match step {
                paragon_core::animation::play::RequestStep::Start { row, speed } => {
                    let Some((node, _)) = load_row(
                        install,
                        &mut b.graphs,
                        &mut b.clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        row,
                    ) else {
                        continue;
                    };
                    let playing = player.play(node);
                    playing.set_speed(speed).set_weight(1.0);
                    let trees = b.rows.of(entity).map(PlayingRows::trees);
                    if body_animation_loops(&data, trees, row) {
                        playing.repeat();
                    }
                }
                paragon_core::animation::play::RequestStep::Stop { row } => {
                    if let Some(&(node, _)) = performer.clips.get(&row) {
                        player.stop(node);
                    }
                }
            }
        }
    }
}

/// What [`animation_requests`] plays the requests on: the graphs, the clips and the bodies.
#[derive(SystemParam)]
pub(in crate::scripting) struct RequestBodies<'w, 's> {
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
            Option<&'static ClipSet>,
        ),
    >,
    rows: crate::creature::clipset::Rows<'w, 's>,
}

/// The engine's idle twitch (lib-agent-2, animidle 1.2: `CCCreature::UpdateIdleTwitch`, 0x006AB6E0): a creature out of
/// combat, in its pause (base animation row 1) with no current command, plays one of the twitches when its countdown
/// has run out.
///
/// The tests are the exe's, in its order (0x006AB708 to 0x006AB793): not in the combat state (0x006A2580), the pause
/// the base animation (0x006956B0 == 1), no current command (0x0073C600), and below AI level 2 a party member within 50
/// m on the ground (0x006AB749: 0x00630120, squared 2500); the countdown (`paragon_core::animation::idle_twitch`,
/// `ResetTwitchCountdown` 0x006A59D0) then runs down by the frame's time, so what it keeps while the creature is busy
/// is not lost. The creature's own update (`CCCreature::Update`) must run: active, not held, in an AI level list. The
/// pause is the recorded row (core's `PlayingRows`): a mover's is the movement controller's 0, a dead creature's its
/// death's.
///
/// The countdown is rolled at the creature's load (`OnCreated` 0x006C2118, its initial offset), at every command's end
/// (`EndShared`, core's `TwitchReset`) and when it runs out, whatever else happens then (0x006AB8DC). When it runs out
/// and the creature has no active ability with a blend tree (0x0071A530), the weapons are first brought to the area's
/// WeaponsDrawn (0x006A8580(0, 0), read 2026-10-23: a Sheathing queued at the back, a draw (int 0 = 1) where
/// WeaponsDrawn says so, else the toggle (2), with no delay, and no twitch follows); a creature with a weapon drawn
/// (0x007C34C0) stays; else the commands `paragon_core::animation::idle_twitch::queued_commands` gives are queued at
/// the back, a PlayAnimation 111 while the combat trees are on and the twitch itself, which then runs as any
/// PlayAnimation does. `rand()` is the C runtime's (`Randoms::crt_rand`), a stream of its own.
///
/// Exclusive, at the creature's turn in the world pass: the countdown and the commands it queues are core's.
pub(in crate::scripting) fn idle_twitch(
    install: Option<Res<crate::world::level::Install>>,
    time: Option<Res<Time>>,
    pass: Option<Res<crate::scripting::world_pass::PassCreature>>,
    mut commands: Commands,
    If(mut twitch): If<IdleTwitch>,
) {
    use paragon_core::animation::idle_twitch as idle;
    use paragon_core::game::commands::{CommandData, SHEATHING};
    let (Some(install), Some(time), Some(pass)) = (install, time, pass) else {
        return;
    };
    let ended = twitch.table.entity(pass.id).is_some_and(|entity| {
        let due = twitch.resets.contains(entity);
        if due {
            commands.entity(entity).remove::<idle::TwitchReset>();
        }
        due
    });
    let Some((entity, object, playing, combat_trees)) = pass.entity.and_then(|drawing| {
        let (draws, performer) = twitch.bodies.get(drawing).ok()?;
        let object = draws.id_in(&twitch.ids)?;
        Some((
            twitch.table.entity(object)?,
            object,
            twitch.rows.of(drawing)?.current(),
            performer.clips.combat_trees(),
        ))
    }) else {
        return;
    };
    let data = InstallData::new(&install.0, None);
    let mode = twitch.mode.mode();
    let base = |twitch: &IdleTwitch| {
        let controlled = paragon_core::game::party::selection::controlled(&twitch.party);
        let hostile = twitch_hostile(twitch, entity, controlled);
        (
            idle::base_ms(&data, mode, twitch.party.membership.active().contains(&object), hostile),
            hostile,
        )
    };
    let mut countdown = if let Ok(left) = twitch.countdowns.get(entity) {
        *left
    } else {
        let (base, hostile) = base(&twitch);
        idle::initial_countdown(&data, base, hostile, &mut twitch.random)
    };
    if ended {
        countdown = idle::reset_countdown(base(&twitch).0, &mut twitch.random);
    }
    let elapsed = twitch
        .slice
        .update_ms(object, paragon_core::ai::ai_slice::ms_of(time.delta_secs())) as i32;
    if let Ok((_, Some(place), activity, creature, _)) = twitch.parts.get(entity)
        && idle::can_tick_countdown(creature, twitch.orders.get(entity).ok(), Some(playing))
        && (activity.is_some_and(|a| a.ai_level.level >= 2) || twitch.party_near(place.position))
        && idle::tick_countdown(&mut countdown, elapsed)
        && let Some(creature) = creature
    {
        use paragon_core::world::game::Data;
        let drawn = creature.combat.weapons_drawn();
        let template = creature.combat.keeps_weapons_drawn();
        if !idle::has_blend_tree_ability(&creature.modal, |a| {
            data.m2da_string(idle::ABILITIES_TABLE, "BlendTree", a, "")
        }) {
            if drawn != template {
                let command = CommandData {
                    kind: SHEATHING,
                    ints: vec![if template { 1 } else { 2 }, 0],
                    silent: true,
                    ..default()
                };
                twitch.queue(entity, command);
            } else if !drawn {
                let row = idle::pick_pause_twitch_animation(mode, &mut twitch.random);
                for command in idle::queued_commands(combat_trees, row) {
                    twitch.queue(entity, command);
                }
                if row != 0 {
                    if let Ok(mut look) = twitch.looks.get_mut(entity) {
                        look.disable();
                    } else {
                        commands
                            .entity(entity)
                            .entry::<paragon_core::animation::looking::LookAtWrites>()
                            .or_default()
                            .and_modify(|mut look| look.disable());
                    }
                }
            }
        }
        countdown = idle::reset_countdown(base(&twitch).0, &mut twitch.random);
    }
    if let Ok(mut left) = twitch.countdowns.get_mut(entity) {
        *left = countdown;
    } else {
        commands.entity(entity).insert(countdown);
    }
}

type TwitchParts = (
    &'static paragon_core::world::state::object::Object,
    Option<&'static paragon_core::world::state::object::place::Place>,
    Option<&'static paragon_core::world::state::activity::Activity>,
    Option<&'static paragon_core::game::combat::CreatureData>,
    Option<&'static paragon_core::world::state::standing::Standing>,
);

#[derive(SystemParam)]
pub(in crate::scripting) struct IdleTwitch<'w, 's> {
    table: Res<'w, paragon_core::world::state::object_table::Objects>,
    party: Res<'w, paragon_core::game::party::PartyData>,
    mode: Res<'w, paragon_core::game_modes::game_mode_controller::GameModeController>,
    hostility: Res<'w, paragon_core::world::creature::group_hostility::GroupHostility>,
    slice: Res<'w, paragon_core::ai::ai_slice::SliceState>,
    random: ResMut<'w, paragon_core::random::Randoms>,
    sequence: ResMut<'w, paragon_core::world::resources::CommandSequence>,
    bodies: Query<'w, 's, (&'static Draws, &'static Performer), With<ClipSet>>,
    ids: Query<'w, 's, &'static ObjectId>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    parts: Query<'w, 's, TwitchParts>,
    countdowns: Query<'w, 's, &'static mut paragon_core::animation::idle_twitch::TwitchCountdown>,
    resets: Query<'w, 's, (), With<paragon_core::animation::idle_twitch::TwitchReset>>,
    orders: Query<'w, 's, &'static mut paragon_core::game::commands::queue::Orders>,
    looks: Query<'w, 's, &'static mut paragon_core::animation::looking::LookAtWrites>,
}

impl IdleTwitch<'_, '_> {
    fn party_near(&self, at: paragon_core::math::Vec3) -> bool {
        self.party.membership.active().iter().any(|&member| {
            self.table
                .entity(member)
                .and_then(|e| self.parts.get(e).ok())
                .is_some_and(|(o, place, ..)| {
                    o.kind == paragon_core::world::state::object::ObjectType::Creature
                        && place.is_some_and(|place| {
                            let d = at - place.position;
                            d.x * d.x + d.y * d.y < 2500.0
                        })
                })
        })
    }

    fn queue(&mut self, entity: Entity, mut command: paragon_core::game::commands::CommandData) {
        command.id = self.sequence.next_id();
        if let Ok(mut orders) = self.orders.get_mut(entity) {
            orders.commands.push_back(command);
        }
    }
}

fn twitch_hostile(twitch: &IdleTwitch, entity: Entity, controlled: u32) -> bool {
    use paragon_core::world::state::object::ObjectType::Creature;
    let allegiance = |entity| {
        let (object, _, _, _, standing) = twitch.parts.get(entity).ok()?;
        (object.kind == Creature).then_some(&standing?.allegiance)
    };
    let (Some(a), Some(b)) = (allegiance(entity), twitch.table.entity(controlled).and_then(allegiance)) else {
        return false;
    };
    if a.group != b.group && (a.reaction_set == 1 || b.reaction_set == 1) {
        a.reaction_value == 1 || b.reaction_value == 1
    } else {
        twitch.hostility.hostile(a.group as u32, b.group as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::performer::tests_support::creature;
    use paragon_core::game::commands::{CommandData, WAIT};
    use paragon_core::math::Vec3;
    use paragon_core::world::creature::setters::set_is_statue;
    use paragon_core::world::state::object::ObjectType;

    struct RowData;

    impl paragon_core::world::game::Data for RowData {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            (table == paragon_core::tables::anim_base::ID && column == "Type" && row == 50).then_some(2)
        }
    }

    /// Multiple plays before a deferred flush must keep every request and resume, and draw the pause speed exactly
    /// as core does, including when the components do not exist at the beginning of the system.
    #[test]
    fn direct_row_rules_match_core_plays() {
        use bevy::ecs::system::RunSystemOnce;
        let make = || {
            let mut world = paragon_core::world::World::default();
            let object = world.add(ObjectType::Creature, "c", "", world.module(), Vec3::ZERO);
            (world, object)
        };
        let (mut expected, object) = make();
        let (made, actual_object) = make();
        assert_eq!(object, actual_object);
        let animation = || paragon_core::animation::play::Animation {
            base: true,
            has: &|_| true,
            step_ms: &|_| 1000,
        };
        let rows = [1, 50, 1, 50, 5];
        let wanted: Vec<_> = rows
            .into_iter()
            .map(|row| {
                paragon_core::animation::play::play(&mut expected, &RowData, object, row, 1.0, -2.0, &animation())
            })
            .collect();
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        let actual = app
            .world_mut()
            .run_system_once(move |mut rules: RowRules, mut commands: Commands| {
                rows.into_iter()
                    .map(|row| rules.play(&mut commands, &RowData, None, object, row, 1.0, -2.0, &animation()))
                    .collect::<Vec<_>>()
            })
            .unwrap();
        assert_eq!(actual, wanted);
        let actual = rules::rules(app.world());
        assert_eq!(actual.animation_requests(object), expected.animation_requests(object));
        assert_eq!(
            actual.look_at_written(object).unwrap().resumes(),
            expected.look_at_written(object).unwrap().resumes()
        );
        assert_eq!(actual.random(), expected.random());
    }

    /// When a creature's command ends, its next twitch pass (`UpdateIdleTwitch` 0x006AB6E0, at its turn) shall take the
    /// roll of its countdown that the end owes it (`EndShared` 0x00746900 calls `ResetTwitchCountdown` 0x006A59D0),
    /// once: the pass after it owes none.
    #[test]
    fn a_creatures_twitch_pass_takes_the_roll_its_command_end_owes_it() {
        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-twitch-install"), None, None)
                .unwrap();
        let install = std::sync::Arc::new(install);
        let mut made = paragon_core::world::World::default();
        let area = made.add(ObjectType::Area, "a", "a", made.module(), Vec3::ZERO);
        let id = made.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), made);
        app.insert_resource(crate::world::level::Install(install))
            .init_resource::<Time>()
            .add_schedule(crate::scripting::world_pass::schedule(
                crate::scripting::world_pass::CreatureTwitch,
            ))
            .add_systems(crate::scripting::world_pass::CreatureTwitch, idle_twitch);
        let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
        {
            let w = rules::rules_mut(app.world_mut());
            w.orders_mut(id).unwrap().current = Some(CommandData {
                kind: WAIT,
                ..Default::default()
            });
            w.clear_all_commands(&paragon_core::game::NoTables, id);
            assert!(w.twitch_reset_due(id), "the end owes the roll");
        }
        app.world_mut()
            .insert_resource(crate::scripting::world_pass::PassCreature {
                id,
                entity: Some(creature),
                ..Default::default()
            });
        app.world_mut()
            .run_schedule(crate::scripting::world_pass::CreatureTwitch);
        assert!(
            !rules::rules(app.world()).twitch_reset_due(id),
            "taken at the creature's twitch pass"
        );
    }

    /// The statue byte a test's script sets in the next frame.
    #[derive(Resource, Default)]
    struct Asked(Option<bool>);

    /// When a script makes a creature a statue in a frame, its drawing shall be marked a statue by that frame's end;
    /// made a creature again in a later frame, it shall be unmarked by that frame's end. [`CCCreature::SetIsStatue`
    /// 0x0069F4A0: the clips paused at 0x0069F4C9, unpaused at 0x0069F515, inside the call]
    #[test]
    fn a_statue_change_reaches_the_body_in_the_frame_it_is_made() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        let (entity, id) = creature(&mut app);
        let ask = move |world: &mut World| {
            if let Some(statue) = world.resource_mut::<Asked>().0.take() {
                set_is_statue(rules::rules_mut(world), &paragon_core::game::NoTables, id, statue);
            }
        };
        app.add_message::<PlayRow>()
            .init_resource::<Asked>()
            .add_systems(Update, (ask, statues, freeze_statues).chain());
        app.update();
        assert!(app.world().get::<Statue>(entity).is_none(), "nothing asked");
        app.world_mut().resource_mut::<Asked>().0 = Some(true);
        app.update();
        assert!(app.world().get::<Statue>(entity).is_some(), "made a statue");
        app.update();
        assert!(
            app.world().get::<Statue>(entity).is_some(),
            "still a statue, nothing asked again"
        );
        app.world_mut().resource_mut::<Asked>().0 = Some(false);
        app.update();
        assert!(app.world().get::<Statue>(entity).is_none(), "a creature again");
    }
}
