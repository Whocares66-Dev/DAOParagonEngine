//! Direct animation row playback (`play_rows`) and the rule state (`RowRules`) touched by a play.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{clip_event_ms, load_row, row_file};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::performing::row_transition;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::ObjectId;
use std::cell::OnceCell;
use std::time::Duration;

use super::{PlayRow, PlayRowNow, ReplayRow};

/// The clip events `AnimationStepLength` (0x006957A0) asks of a row's clip: 0x1F (the killer's deathblow attack row's
/// length added) and 0x20 (the killer's death row's), read once from the clip's `.evt` file when needed.
fn step_event_times(install: &paragon_assets::Index, file: &str) -> (Option<i32>, Option<i32>) {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let Some(events) = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| paragon_assets::clip_events(&b).ok())
    else {
        return (None, None);
    };
    (
        paragon_core::animation::event_time_ms(events.iter().map(|e| (e.id, e.time)), 0x1f),
        paragon_core::animation::event_time_ms(events.iter().map(|e| (e.id, e.time)), 0x20),
    )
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
    let fifth = paragon_core::game::performing::BLEND_CODE_FIFTH;
    let pause = paragon_core::game::performing::PAUSE_ROW;
    let at_once = |object, row| (object, (row, -1.0));
    let pending = &mut *b.pending;
    pending.clear();
    pending.extend(b.asked.read().map(|a| (a.object, (a.row, fifth))));
    pending.extend(b.pauses.read().map(|p| (p.creature, (pause, fifth))));
    pending.extend(b.asked_now.read().map(|a| at_once(a.object, a.row)));
    pending.extend(b.idles.read().map(|p| at_once(p.creature, pause)));
    pending.extend(b.effect_replays.read().map(|r| at_once(r.object, r.row)));
    pending.extend(b.clip_plays.read().map(|p| at_once(p.creature, p.row)));
    pending.extend(b.replayed.read().map(|a| {
        (
            a.object,
            (a.row, paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND),
        )
    }));
    if pending.is_empty() {
        return;
    }
    let data = InstallData::new(install, None);
    for (entity, draws, mut performer, mut player, mut transitions, graph, rest, tree) in &mut b.creatures {
        let Ok(&ObjectId(object)) = b.ids.get(draws.0) else {
            continue;
        };
        let Some(&(row, code)) = pending.get(&object) else {
            continue;
        };
        // The creature's clips for the row asked, its replacement where it has none (`CCObject::Play` 0x0069B3D0 over
        // `HasAnimation`), and the chain of lengths its step (`AnimationStepLength`) sums where the fade is a code.
        let (own, replacement, lengths) = {
            let pause_length = || {
                install
                    .anim_clip(tree.appearance, tree.gender, 1)
                    .and_then(|f| paragon_data::animation_clips::read_clip(install, &f).ok())
                    .map_or(0.0, |c| c.length)
            };
            let pause_node = performer.pause;
            let mut load = |performer: &mut Mut<'_, Performer>, r: i32| {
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
            // Only the fifth-of-the-clip blend reads the transition chain.
            let lengths = if code <= -2.0 {
                paragon_core::game::performing::death_chain_lengths(&data, row, |r| {
                    if r == row {
                        own.map(|c| c.1)
                    } else {
                        load(&mut performer, r).map(|c| c.1)
                    }
                })
            } else {
                Default::default()
            };
            (own, replacement, lengths)
        };
        let played = {
            // The body's trees, which `CCObject::IsAnimationLooping` (0x00695390) asks before the table.
            let trees = b.rows.of(entity).map(PlayingRows::trees);
            let killer = rules.killer_rows(draws.0);
            let cached_step_events = OnceCell::new();
            let events = |r: i32, id: i32| {
                if r == row && matches!(id, 0x1f | 0x20) {
                    let &(attack, death) = cached_step_events.get_or_init(|| {
                        row_file(install, *tree, &performer, row)
                            .map_or((None, None), |(file, _)| step_event_times(install, &file))
                    });
                    if id == 0x1f { attack } else { death }
                } else {
                    row_file(install, *tree, &performer, r)
                        .and_then(|(file, _)| clip_event_ms(install, &file, id as u32))
                }
            };
            let step_ms = |r: i32| {
                paragon_core::animation::animation_step_length(
                    &paragon_core::animation::StepRows {
                        length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
                        has_node: &|r| lengths.contains_key(&r),
                        loops: &|r| body_animation_loops(&data, trees, r),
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
                trees,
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
        let one_shot = !body_animation_loops(&data, Some(recorded.trees()), shown);
        let playing = transitions.play(&mut recorded, &mut player, shown, node, blend);
        if one_shot {
            // The clip's TransitionTo when it is done (Done, 0x00696C50), and on from a one-shot of its own: a gesture
            // back to the pause, an enter clip on to its loop (800 to 802).
            let pause = performer.pause;
            transitions.follow(
                shown,
                pause,
                |r| row_transition(&data, r),
                |r| body_animation_loops(&data, Some(recorded.trees()), r),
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
    objects: Query<'w, 's, &'static Object>,
    creatures: Query<'w, 's, &'static CreatureData>,
    table: Res<'w, paragon_core::world::state::object_table::Objects>,
    effects: Query<'w, 's, &'static paragon_core::world::state::effects_holder::Effects>,
    random: ResMut<'w, paragon_core::random::Randoms>,
    requests: Query<'w, 's, &'static mut paragon_core::animation::play::Requests>,
    looks: Query<'w, 's, &'static mut paragon_core::animation::looking::LookAtWrites>,
}

impl RowRules<'_, '_> {
    fn killer_rows(&self, entity: Entity) -> Option<(i32, i32)> {
        let own = self.creatures.get(entity).ok()?;
        let effects = self.effects.get(entity).ok()?;
        // EFFECT_TYPE_DEATH, including invalid entries as core's killer_rows does.
        let killer = effects
            .with_invalid()
            .iter()
            .find(|e| e.kind == 7)
            .and_then(|e| self.creatures.get(self.table.entity(e.creator)?).ok());
        Some((
            paragon_core::animation::get_deathblow_attack_animation_id(own.combat.weapon_set()),
            killer.map_or(0, |k| {
                paragon_core::animation::get_killer_death_animation(k.combat.weapon_set())
            }),
        ))
    }

    /// `animation::play::play` over the row player's direct resources and components.
    pub(in crate::scripting::performer) fn play(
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
        let creature = entity
            .and_then(|entity| self.objects.get(entity).ok())
            .is_some_and(|o| o.kind == ObjectType::Creature);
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

/// What [`play_rows`] reads the asks from and plays them with: the messages, the graphs, the clips and the bodies.
#[derive(SystemParam)]
pub(in crate::scripting) struct PlayBodies<'w, 's> {
    commands: Commands<'w, 's>,
    asked: MessageReader<'w, 's, PlayRow>,
    pending: Local<'s, std::collections::HashMap<u32, (i32, f32)>>,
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
