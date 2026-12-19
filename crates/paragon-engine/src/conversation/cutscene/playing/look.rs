use super::live;
use crate::conversation::cutscene::{HEADTRACKING, Headtrack, Playing, has_action};
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_formats::cutscene::Kind;

impl Playing {
    /// The head tracking live at t, by the entity that draws each actor that has one (the latest begun): the action
    /// ([`Headtrack`]: its start, speed from field 5621, and target position for non-self targets resolved by
    /// `FindActorById` 0x007D0470), and the entity of the target actor when it is drawn (none for an empty/null-model
    /// target actor whose position is still carried on [`Headtrack::target_position`], or for self/`-1`/missing).
    pub fn headtracks(&self) -> Vec<(Entity, Headtrack, Option<Entity>)> {
        let t = self.stepped;
        self.cut
            .actors
            .iter()
            .zip(&self.actors)
            .filter_map(|(actor, acted)| {
                let entity = acted.entity?;
                let (x, look) = actor
                    .actions
                    .iter()
                    .filter_map(|x| match &x.kind {
                        Kind::Headtracking(look) if live(x, t) => Some((x, look)),
                        _ => None,
                    })
                    .max_by(|a, b| a.0.start.total_cmp(&b.0.start))?;
                // -1 for none finds no actor: one of id -1 is dropped as the cut is made (`AddActor` 0x007E0D20).
                let id = look.target.cast_unsigned();
                let target_index = (id != actor.id)
                    .then_some(id)
                    .and_then(|id| self.cut.actors.iter().position(|a| a.id == id));
                let target = target_index.and_then(|i| self.actors[i].entity);
                let target_position =
                    target_index.map(|i| self.actors[i].position.unwrap_or(paragon_core::math::Vec3::ZERO));
                let track = Headtrack {
                    start: x.start,
                    speed: look.speed,
                    target_position,
                };
                Some((entity, track, target))
            })
            .collect()
    }

    /// Whether the crossing reset the look-at of the entity an actor binds to neutral since it was last asked
    /// (0x007D8692, 0x007D86A0).
    pub fn take_reset_to_neutral(&mut self, entity: Entity) -> bool {
        self.actors
            .iter_mut()
            .find(|a| a.entity == Some(entity))
            .is_some_and(|a| std::mem::take(&mut a.reset_to_neutral_due))
    }

    /// The look steps a head tracking of the actor the entity draws took since last asked (`LookAt::Apply` CALL
    /// 0x007D0E9A in `ActionHeadtracking::Update` 0x007D0D00, core's `ActorState::head_steps`), in order: the seconds
    /// each is applied for.
    pub fn take_head_steps(&mut self, entity: Entity) -> Vec<f32> {
        self.actors
            .iter_mut()
            .find(|a| a.entity == Some(entity))
            .map_or_default(|a| std::mem::take(&mut a.state.head_steps))
    }

    /// What `RealignOrientation` (0x007D0850) asks of the look-at of the entity that is a head-tracking actor's (an
    /// actor with a head-tracking action, live or not: `HasHeadtrackingAction` 0x007D09C0): its flags, and whether the
    /// step made the call, which the look-at's system answers with the placement, taking the call as made. None for an
    /// entity that is no such actor.
    pub fn take_realign(
        &mut self,
        entity: Entity,
    ) -> Option<(&mut paragon_core::conversation::cutscene::actor_realign::Realign, bool)> {
        let at = self.actors.iter().position(|a| a.entity == Some(entity))?;
        if !has_action(&self.cut.actors[at], HEADTRACKING) {
            return None;
        }
        let acted = &mut self.actors[at];
        let due = std::mem::take(&mut acted.realign_due);
        Some((&mut acted.realign, due))
    }

    /// Each actor as of t, for looking at (the remote control): its name, the object it drives,
    /// where it is in the game's frame, and its facing's yaw in degrees; and the camera's actor.
    pub fn actor_places(
        &self,
    ) -> (
        Vec<(String, Option<u32>, Option<[f32; 3]>, Option<f32>)>,
        Option<String>,
    ) {
        let places = self
            .cut
            .actors
            .iter()
            .zip(&self.actors)
            .map(|(actor, acted)| {
                // `Vector3::ToAngle` (0x004EE570) of the actor's forward, the game's degrees.
                let yaw = acted
                    .orientation
                    .map(|q| q.rotate(paragon_core::math::Vec3::Y).to_angle());
                (
                    actor.name.clone(),
                    acted.object,
                    acted.position.map(paragon_core::math::Vec3::to_array),
                    yaw,
                )
            })
            .collect();
        let camera = self.camera.and_then(|(eye, ..)| {
            self.actors
                .iter()
                .position(|a| a.position.glam() == Some(eye))
                .map(|i| self.cut.actors[i].name.clone())
        });
        (places, camera)
    }
}
