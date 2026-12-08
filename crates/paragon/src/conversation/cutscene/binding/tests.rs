use super::*;
use crate::conversation::cutscene::ANIMATION;
use crate::conversation::cutscene::LineKey;
use crate::conversation::cutscene::tests_support::{
    IDENTITY_TURN, a_line, action_of, blank_actor, blank_cut, blank_kind, cut_of, play, play_line, timed,
};
use crate::conversation::cutscene::{Acted, Acting, Figure, Playing, Released};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::actor::DEFAULT_HEIGHT;
use paragon_core::conversation::participants::Participants;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::cutscene::Actor;
use paragon_formats::cutscene::Cutscene;
use release::{BOUND_AT, FINAL_AT};

/// A cut whose actors are each bound to a new object of `kinds` in `area`, standing at [`BOUND_AT`] as bound, drawn
/// there, its track having moved it, its FinalPos [`FINAL_AT`] on an identity stage.
fn bound_cut(
    ecs: &mut World,
    world: &mut paragon_core::world::World,
    area: u32,
    kinds: &[ObjectType],
    line: Option<LineKey>,
) -> (Playing, Vec<(Entity, u32)>) {
    bound_cut_on(ecs, world, area, kinds, line, (Vec3::ZERO, Quat::IDENTITY))
}

/// [`bound_cut`] on a stage.
fn bound_cut_on(
    ecs: &mut World,
    world: &mut paragon_core::world::World,
    area: u32,
    kinds: &[ObjectType],
    line: Option<LineKey>,
    stage: (Vec3, Quat),
) -> (Playing, Vec<(Entity, u32)>) {
    let actor = Actor {
        final_position: FINAL_AT.to_array(),
        final_orientation: IDENTITY_TURN,
        ..blank_actor()
    };
    let cut = cut_of(0.0, vec![actor; kinds.len()]);
    let mut playing = Playing::new("t".into(), cut, stage, line);
    let mut bound = Vec::new();
    for (i, &kind) in kinds.iter().enumerate() {
        let tag = format!("o{i}");
        let object = world.add(kind, &tag, &tag, area, BOUND_AT.core());
        let entity = ecs.spawn(Transform::from_translation(BOUND_AT)).id();
        let acted = &mut playing.actors[i];
        acted.bind_drawing(entity, object, Transform::from_translation(BOUND_AT));
        acted.position = Some(Vec3::new(4.0, 4.0, 0.0)).core();
        record_bind(&mut playing.player, &playing.cut.actors[i], object, world);
        bound.push((entity, object));
    }
    (playing, bound)
}

/// The objects whose throttle the rules stored the wake-up value in since the last look, in id order, every store
/// taken ([`paragon_core::game::creature_throttle::ThrottleStore`]).
fn woken(world: &mut paragon_core::world::World) -> Vec<u32> {
    use paragon_core::game::creature_throttle::ThrottleStore;
    world
        .ids()
        .into_iter()
        .filter(|&o| world.remove_part::<ThrottleStore>(o).is_some_and(|s| s.wake))
        .collect()
}

/// Fixture: a new area of `tag` in the module.
fn area_of(world: &mut paragon_core::world::World, tag: &str) -> u32 {
    let module = world.module();
    world.add(ObjectType::Area, tag, tag, module, Vec3::ZERO.core())
}

/// Fixture: a world of two areas, the player's `area` (the stage's) and `other`: (world, area, other).
fn staged_areas() -> (paragon_core::world::World, u32, u32) {
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let elsewhere = area_of(&mut world, "other");
    world.module_lists_mut().stage_area = Some(area);
    (world, area, elsewhere)
}

fn release_now(
    ecs: &mut World,
    playing: Playing,
    world: &mut paragon_core::world::World,
    participants: Option<&mut Participants>,
) {
    let mut queue = bevy::ecs::world::CommandQueue::default();
    release(&mut queue, playing, world, participants, None);
    queue.apply(ecs);
}

mod binding;
mod release;
mod visibility;
