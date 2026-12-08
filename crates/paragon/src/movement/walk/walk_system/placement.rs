//! Capsule steps and writes to the rules' place or a walker's standalone drawing.

use crate::movement::ground::Ground;
use crate::vector::{ToCore, ToGlam, yaw_rotation};
use crate::world::level::Walker;
use bevy::prelude::*;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::game::Data;
use paragon_core::world::state::object::place::Place;

/// What the walk leaves of a walker: its creature's place in the rules, put at `translation` and turned to
/// `orientation` where each is given (`UpdateController` 0x006B6880 sets +0x120, `CCObject::SetOrientation` 0x00694CE0
/// +0x130: [`paragon_core::world::World::move_place`], marked changed only where it moves), which its drawing follows
/// (scripting/performer/places.rs `draw_places`); a walker with no creature (a level shown alone), its drawing, which
/// is all it has.
pub(crate) fn leave(
    world: &mut World,
    entity: Entity,
    object: Option<u32>,
    translation: Option<Vec3>,
    orientation: Option<CoreVec3>,
) {
    if let Some(o) = object {
        super::leave_object(world, o, translation, orientation);
        return;
    }
    if let Some(mut drawn) = world.get_mut::<Transform>(entity) {
        if let Some(translation) = translation
            && drawn.translation != translation
        {
            drawn.translation = translation;
        }
        if let Some(orientation) = orientation {
            let rotation = yaw_rotation(orientation);
            if drawn.rotation != rotation {
                drawn.rotation = rotation;
            }
        }
    }
}

/// Write only the object's place, preserving its change tick when neither value changes.
pub(crate) fn leave_object(world: &mut World, object: u32, translation: Option<Vec3>, orientation: Option<CoreVec3>) {
    let Some(entity) = world
        .get_resource::<paragon_core::world::state::object_table::Objects>()
        .and_then(|objects| objects.entity(object))
    else {
        return;
    };
    if let Some(place) = world.get_mut::<Place>(entity) {
        write_place(place, translation, orientation);
    }
}

pub(crate) fn write_place(mut place: Mut<Place>, translation: Option<Vec3>, orientation: Option<CoreVec3>) {
    if let Some(position) = translation.map(ToCore::core)
        && place.position != position
    {
        place.position = position;
    }
    if let Some(orientation) = orientation
        && place.orientation != orientation
    {
        place.orientation = orientation;
    }
}

/// A creature's step to `next` by its controller (0x006B6880, from the creature update 0x006BBA30; the move of
/// PATHFINDING.md, "How a walking creature gets its z"): walls, placeables and the other creatures stop it or turn it
/// along them, and its place is the capsule's, its z the floor the capsule stands on. The walk's step is this, and so
/// is a root motion's for a victim (creature/root_motion.rs, `ApplyRootMotion` 0x006A3150's vtable 0x11c).
pub(crate) fn controller_move(
    ground: &Ground,
    world: &mut paragon_core::world::World,
    data: Option<&dyn Data>,
    object: u32,
    positions: &std::collections::HashMap<u32, CoreVec3>,
    at: Vec3,
    next: Vec2,
    walker: &mut Walker,
    dt: f32,
) -> Vec3 {
    let tables = data.unwrap_or(&paragon_core::game::NoTables);
    let target = Vec3::new(next.x, next.y, at.z).core();
    let scene = crate::movement::walkgrid::SceneOf(Some(ground));
    if let Some(moved) = paragon_core::ai::movement::no_capsule_move(world, tables, &scene, object, target) {
        return moved.glam();
    }
    // The capsule sweep and its snap only read the rules. Movement writes the result after the sweep.
    let world = &*world;
    let capsule = paragon_core::world::placement::controller_of(world, tables, object);
    let others = paragon_core::ai::movement::obstacles(world, tables, object, positions, next.core());
    let mut step = CapsuleStep {
        ground,
        capsule,
        others: &others,
        walker,
        dt,
    };
    step.move_to(
        at,
        next,
        world.place(object).is_some_and(|o| o.placement.manual),
        |kept| paragon_core::world::placement::snap_placement(world, tables, object, kept),
    )
}

pub(crate) struct CapsuleStep<'a> {
    pub ground: &'a Ground,
    pub capsule: paragon_core::world::placement::Controller,
    pub others: &'a [(CoreVec3, paragon_core::world::placement::Controller)],
    pub walker: &'a mut Walker,
    pub dt: f32,
}

impl CapsuleStep<'_> {
    pub(crate) fn move_to(
        &mut self,
        at: Vec3,
        next: Vec2,
        manual: bool,
        snap: impl FnOnce(CoreVec3) -> CoreVec3,
    ) -> Vec3 {
        let Self {
            ground,
            capsule,
            others,
            walker,
            dt,
        } = self;
        // A step that found no ground left the capsule apart from the creature: it starts from there.
        let start = walker
            .capsule
            .take()
            .filter(|(was, _)| was.glam() == at)
            .map_or(at, |(_, c)| c.glam());
        let stepped = ground.controller_step(
            start.to_array(),
            [next.x, next.y],
            *capsule,
            others,
            &mut walker.slide,
            *dt,
        );
        // `CCCreature::SyncPositionFromController` (0x006B2220) reads nothing back while the creature's manual placement is
        // set (+0x420, the JNZ at 0x006B2240): `UpdateController` (0x006B6880) has moved the capsule all the same (it tests
        // only +0x770), so the creature stays where it is and its capsule where it went.
        if manual {
            walker.capsule = Some((at.core(), stepped.feet));
            return at;
        }
        if stepped.grounded {
            stepped.feet.glam()
        } else {
            // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and
            // keeps its z, and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the
            // nearest safe place where it overlaps something, which the creature then takes too.
            let kept = Vec3::new(stepped.feet.x, stepped.feet.y, at.z);
            let snapped = snap(kept.core()).glam();
            let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 {
                snapped
            } else {
                kept
            };
            walker.capsule = Some((creature.core(), snapped.core()));
            creature
        }
    }
}

#[cfg(test)]
mod physics_tests {
    use super::*;
    use crate::vector::{ToCore, ToGlam};

    /// Fixture: how far a test's step goes along x.
    const STEP: f32 = 0.3;
    /// Fixture: a test's frame.
    const FRAME: f32 = 1.0 / 30.0;
    /// Fixture: how high a falling creature starts.
    const START_Z: f32 = 5.0;
    /// Fixture: the ground's z the host answers.
    const GROUND_Z: f32 = 2.0;

    /// A scene with a floor whose top is z 0, 40 m square about the origin (a tree's box, which the walk's mask meets),
    /// or none.
    fn floor(with: bool) -> Ground {
        let g = Ground::empty();
        if with {
            let added = g.add_trees(&[paragon_assets::TreeActor {
                objects: std::sync::Arc::new(vec![paragon_assets::TreeObject {
                    kind: 2,
                    position: [0.0, 0.0, -0.5],
                    dimensions: [20.0, 20.0, 0.5],
                    angles: [0.0; 3],
                }]),
                at: [0.0; 3],
                yaw: 0.0,
                scale: 1.0,
            }]);
            assert_eq!(added, 1);
        }
        g
    }

    /// A world with one creature in an area, at `at`.
    fn one_creature(at: [f32; 3]) -> (paragon_core::world::World, u32) {
        let mut w = paragon_core::world::World::default();
        let area = w.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO.core(),
        );
        let id = w.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            CoreVec3::from_array(at),
        );
        (w, id)
    }

    /// A host whose ground is at [`GROUND_Z`] everywhere, and nothing overlaps.
    struct Ground2;
    impl Data for Ground2 {
        fn ground_height(&self, _: CoreVec3) -> Option<f32> {
            Some(GROUND_Z)
        }
    }

    fn step_x(
        ground: &Ground,
        script: &mut paragon_core::world::World,
        data: Option<&dyn Data>,
        id: u32,
        at: Vec3,
        to: f32,
        walker: &mut Walker,
    ) -> Vec3 {
        controller_move(
            ground,
            script,
            data,
            id,
            &std::collections::HashMap::new(),
            at,
            Vec2::new(to, 0.0),
            walker,
            FRAME,
        )
    }

    fn capsule_pair(walker: &Walker, msg: &str) -> (Vec3, Vec3) {
        walker.capsule.map(|(w, c)| (w.glam(), c.glam())).expect(msg)
    }

    /// `CCCreature::SyncPositionFromController` (0x006B2220): with its manual placement set (+0x420, 0x006B2240) the
    /// creature is not placed from its controller and stays exactly where it was, while `UpdateController` (0x006B6880,
    /// which tests only +0x770) has moved the capsule; the next step goes on from the capsule.
    #[test]
    fn sync_position_from_controller_leaves_a_manually_placed_creature() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        script.place_mut(id).unwrap().placement.manual = true;
        let mut walker = Walker::default();
        assert_eq!(
            step_x(&ground, &mut script, None, id, at, STEP, &mut walker),
            at,
            "the creature does not move"
        );
        let (was, capsule) = capsule_pair(&walker, "the capsule apart from the creature");
        assert_eq!(was, at);
        assert!((capsule.x - STEP).abs() < 0.01, "the capsule moved: {capsule:?}");
        assert_eq!(step_x(&ground, &mut script, None, id, at, 2.0 * STEP, &mut walker), at);
        let (_, capsule) = capsule_pair(&walker, "still apart");
        assert!(
            (capsule.x - 2.0 * STEP).abs() < 0.01,
            "on from where it was: {capsule:?}"
        );
    }

    /// 0x006B2220 where the capsule touched ground below (slot 0x38, IsCollidingDown: byte +0xC, flag bit 4 of `Move`
    /// 0x00838240): the creature takes the capsule's place, its feet the centre less +0x784, standing on the floor;
    /// nothing is kept apart.
    #[test]
    fn sync_position_from_controller_places_a_grounded_creature_at_its_capsule() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = step_x(&ground, &mut script, None, id, at, STEP, &mut walker);
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert!(
            placed.z > -0.01 && placed.z < paragon_core::ai::movement::controller::SKIN + 0.01,
            "on the floor: {placed:?}"
        );
        assert!(walker.capsule.is_none());
    }

    /// 0x006B2220 where the capsule touched nothing below (0x006B22B3..0x006B22DF): the creature takes the capsule's x
    /// and y with its own z (+0x128), not the capsule's, which fell; then `SnapToGround(0)` (0x006B1790) puts the
    /// capsule on the ground's z (its slot 0x1C) and the creature too only where its capsule overlaps something there,
    /// which nothing does.
    #[test]
    fn sync_position_from_controller_keeps_a_falling_creatures_z_and_snaps_its_capsule() {
        let ground = floor(false);
        let at = Vec3::new(0.0, 0.0, START_Z);
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = step_x(&ground, &mut script, Some(&Ground2), id, at, STEP, &mut walker);
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert_eq!(placed.z, START_Z, "its own z, not the capsule's");
        let (was, capsule) = capsule_pair(&walker, "the capsule snapped apart");
        assert_eq!(was, placed);
        assert_eq!(
            capsule,
            Vec3::new(placed.x, placed.y, GROUND_Z),
            "the capsule on the ground"
        );
    }

    #[test]
    fn leave_preserves_standalone_transform_change_tick_when_unchanged() {
        let mut world = World::new();
        let translation = Vec3::new(1.0, 2.0, 3.0);
        let orientation = CoreVec3::Y;
        let entity = world
            .spawn(Transform {
                translation,
                rotation: yaw_rotation(orientation),
                ..Default::default()
            })
            .id();
        world.clear_trackers();
        leave(&mut world, entity, None, Some(translation), Some(orientation));
        assert_eq!(
            world
                .query_filtered::<Entity, Changed<Transform>>()
                .iter(&world)
                .count(),
            0,
            "unchanged standalone transform is not dirtied"
        );
        leave(&mut world, entity, None, Some(translation + Vec3::X), Some(orientation));
        assert_eq!(
            world
                .query_filtered::<Entity, Changed<Transform>>()
                .iter(&world)
                .count(),
            1,
            "changed standalone transform is dirtied"
        );
    }
}
