//! What an approach (the walks' sub-actions 4, 14 and 15, paragon-core's `game::carry_out::step`) reads of the drawn
//! creature: its clips' travel and its trees.

/// The trees an object's animations are looked up by, from the world where its body gives none: its appearance and
/// gender, no weapon set.
pub(super) fn clip_tree_of(world: &paragon_core::world::World, object: u32) -> Option<crate::world::level::ClipTree> {
    world.get(object)?;
    Some(crate::world::level::ClipTree {
        appearance: world.model_state(object)?.appearance,
        gender: paragon_core::world::creature::appearance::gender(world.creature(object)),
    })
}

/// The stop clip's travel still to come for the creature (`MovementController::StopClipTravelLeft` 0x00A636B0, core's
/// `MovementController::stop_clip_travel_left_for`, which the approach's goal tests take: `ApproachGoalMoved`
/// 0x007A50F0 and the ranged band), its clips answered by its performer's trees and its root motion record
/// ([`crate::movement::transition::StopClips`]). The exe answers 0 before it asks any clip for a controller that is
/// not drawn (its byte +0x74, core's `controller_drawn`, the byte `CCCreature::SetVisible` 0x006AA890 stores) and for
/// one whose animation holds no trees (the null anim base): `tree` is the body's own, so a creature with no body has
/// none and the world's are not looked up in their place.
pub(super) fn stop_left(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    object: u32,
    tree: Option<crate::world::level::ClipTree>,
    walker: &crate::world::level::Walker,
    performer: Option<&super::performer::Performer>,
) -> f32 {
    let drawn = tree.is_some() && paragon_core::world::objects::scene::controller_drawn(world, object);
    walker.stop_clip_travel_left_for(
        drawn,
        &crate::movement::transition::StopClips {
            install: Some(install),
            tree,
            performer,
            record: world.creature(object).map(|c| &c.root_motion),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::performer::Performer;
    use crate::world::level::{ClipTree, Walker};
    use bevy::animation::graph::AnimationNodeIndex;
    use paragon_core::ai::movement::Motion;
    use paragon_core::ai::movement::movement_controller::MovementController;
    use paragon_core::ai::movement::root_motion::{Clip, GobClip, Record};
    use paragon_core::math::{Quat, Vec3};
    use paragon_core::world::objects::scene::set_visible;
    use paragon_core::world::state::object::ObjectType;
    use std::sync::Arc;

    /// How far the fixture's stop clip carries the creature, metres, over its one second.
    const TRAVEL: f32 = 0.5;

    /// A stop clip that carries the creature [`TRAVEL`] along its own +y in a second.
    struct Stop;

    impl GobClip for Stop {
        fn length(&self) -> f32 {
            1.0
        }
        fn translation_at(&self, seconds: f32) -> Option<Vec3> {
            Some(Vec3::new(0.0, TRAVEL * seconds, 0.0))
        }
        fn rotation_at(&self, _seconds: f32) -> Option<Quat> {
            None
        }
    }

    /// `StopClipTravelLeft` (0x00A636B0) opens with `if (visible && speed > 0)` and then needs the anim base: a
    /// creature stopping at speed whose root motion holds a stop clip answers the clip's travel left while its
    /// controller is drawn and it has a body, and 0 once `SetVisible(0)` has cleared the controller's byte +0x74 or
    /// where it has no body, whatever clips the world could name for its appearance.
    #[test]
    fn stop_clip_travel_left_0x00a636b0_is_zero_for_a_controller_not_drawn_or_a_creature_with_no_body() {
        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-approach-stop-left"), None, None).unwrap();
        let mut world = paragon_core::world::World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.creature_mut(c).unwrap().root_motion =
            Record::start(Clip(Arc::new(Stop)), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        let walker = Walker {
            controller: MovementController {
                speed: 3.0,
                motion: Motion::Stopping,
                ..Default::default()
            },
            ..Default::default()
        };
        let performer = Performer::new(AnimationNodeIndex::new(0), Default::default());
        let body = Some(ClipTree {
            appearance: 1,
            gender: 1,
        });
        let left =
            |world: &paragon_core::world::World, tree| stop_left(&install, world, c, tree, &walker, Some(&performer));

        assert!(
            (left(&world, body) - TRAVEL).abs() < 1e-6,
            "drawn: {}",
            left(&world, body)
        );
        assert_eq!(left(&world, None), 0.0, "no body, the controller drawn");
        set_visible(
            &mut paragon_core::scripting::delivery::functions(&mut world).game,
            c,
            false,
            0.0,
        );
        assert!(!paragon_core::world::objects::scene::controller_drawn(&world, c));
        assert_eq!(left(&world, body), 0.0, "a body, the controller not drawn");
    }
}
