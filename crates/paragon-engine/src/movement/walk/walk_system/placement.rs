//! Capsule steps and writes to the rules' place or a walker's standalone drawing.

use crate::movement::ground::Ground;
use crate::vector::{ToCore, ToGlam, yaw_rotation};
use crate::world::level::Walker;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::game::Data;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;

/// What the walk leaves of a walker: its creature's place in the rules, put at `translation` and turned to
/// `orientation` where each is given (`UpdateController` 0x006B6880 sets +0x120, `CCObject::SetOrientation` 0x00694CE0
/// +0x130: [`paragon_core::world::World::move_place`], marked changed only where it moves), which its drawing follows
/// (scripting/performer/places.rs `draw_places`); a walker with no creature (a level shown alone), its drawing, which
/// is all it has.
pub(crate) fn leave(
    objects: Option<&Objects>,
    places: &mut Query<&mut Place>,
    transforms: &mut Query<&mut Transform>,
    entity: Entity,
    object: Option<u32>,
    translation: Option<Vec3>,
    orientation: Option<CoreVec3>,
) {
    if let Some(o) = object {
        if let Some(objects) = objects {
            super::leave_object(objects, places, o, translation, orientation);
        }
        return;
    }
    if let Ok(mut drawn) = transforms.get_mut(entity) {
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
pub(crate) fn leave_object(
    objects: &Objects,
    places: &mut Query<&mut Place>,
    object: u32,
    translation: Option<Vec3>,
    orientation: Option<CoreVec3>,
) {
    let Some(entity) = objects.entity(object) else {
        return;
    };
    if let Ok(place) = places.get_mut(entity) {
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

/// Compute the accepted walk-line destination for a creature without a physics controller so the caller can write
/// `Place` through typed ECS queries.
pub(in crate::movement::walk) fn walk_without_capsule_move(
    ground: &Ground,
    tables: &dyn Data,
    place: &Place,
    model: &ModelState,
    creature: Option<&CreatureData>,
    clearance: f32,
    target: CoreVec3,
) -> Vec3 {
    let radius = paragon_core::game::combat::attack::reach::per_space_of(tables, model.appearance);
    let lift = paragon_core::world::creature::appearance::creature_height(tables, creature, Some(model));
    let scene = crate::movement::walkgrid::SceneOf(Some(ground));
    paragon_core::ai::movement::controller::walk_without_capsule(&scene, place, target, radius, lift, clearance)
        .unwrap_or(place.position)
        .glam()
}

/// Read-only preparation for a creature's movement step before mutating its `Walker`.
#[cfg(test)]
enum PreparedMove {
    /// Creature has no physics controller and resolved its step along the walk line.
    Walked(Vec3),
    /// Creature sweeps its physics capsule against the ground and nearby obstacles.
    Capsule {
        capsule: paragon_core::world::placement::Controller,
        others: Vec<(CoreVec3, paragon_core::world::placement::Controller)>,
        manual: bool,
    },
}

/// Read-only equivalent of `paragon_core::ai::movement::no_capsule_move`: computes the accepted walk-line destination
/// for a creature without a physics controller so the caller can write `Place` through typed ECS queries.
#[cfg(test)]
fn walk_without_capsule_in(
    ground: &Ground,
    world: &paragon_core::world::World,
    tables: &dyn Data,
    object: u32,
    target: CoreVec3,
) -> Option<Vec3> {
    if world.get(object)?.kind != paragon_core::world::state::object::ObjectType::Creature {
        return None;
    }
    let model = world.model_state(object)?;
    let place = world.place(object)?;
    let area = place.area;
    if world.get(area)?.kind != paragon_core::world::state::object::ObjectType::Area
        || paragon_core::world::placement::controller_stands(world, tables, object)
    {
        return None;
    }
    Some(walk_without_capsule_move(
        ground,
        tables,
        place,
        model,
        world.creature(object),
        world.grid_clearance(area),
        target,
    ))
}

/// A creature's step to `next` prepared from a read-only rules world view (0x006B6880, from the creature update
/// 0x006BBA30; the move of PATHFINDING.md, "How a walking creature gets its z"): either a direct walk-line move for a
/// creature without a physics controller, or the capsule and nearby obstacles for [`CapsuleStep`].
#[cfg(test)]
fn controller_move(
    ground: &Ground,
    world: &paragon_core::world::World,
    data: Option<&dyn Data>,
    object: u32,
    positions: &std::collections::HashMap<u32, CoreVec3>,
    at: Vec3,
    next: Vec2,
) -> PreparedMove {
    let tables = data.unwrap_or(&paragon_core::game::NoTables);
    let standing = paragon_core::world::placement::controller_stands(world, tables, object);
    if !standing {
        let target = Vec3::new(next.x, next.y, at.z).core();
        if let Some(moved) = walk_without_capsule_in(ground, world, tables, object, target) {
            return PreparedMove::Walked(moved);
        }
    }
    PreparedMove::Capsule {
        capsule: paragon_core::world::placement::controller_of(world, tables, object),
        others: paragon_core::ai::movement::obstacles(world, tables, object, positions, next.core()),
        manual: world.place(object).is_some_and(|o| o.placement.manual),
    }
}

/// Outcome of the physics capsule sweep before any airborne ground snap.
pub(in crate::movement::walk) enum CapsuleOutcome {
    Landed(Vec3),
    Airborne { kept: Vec3 },
}

pub(crate) struct CapsuleStep<'a> {
    pub ground: &'a Ground,
    pub capsule: paragon_core::world::placement::Controller,
    pub others: &'a [(CoreVec3, paragon_core::world::placement::Controller)],
    pub walker: &'a mut Walker,
    pub dt: f32,
}

impl CapsuleStep<'_> {
    pub(in crate::movement::walk) fn step_capsule(&mut self, at: Vec3, next: Vec2, manual: bool) -> CapsuleOutcome {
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
            return CapsuleOutcome::Landed(at);
        }
        if stepped.grounded {
            CapsuleOutcome::Landed(stepped.feet.glam())
        } else {
            // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and
            // keeps its z, and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the
            // nearest safe place where it overlaps something, which the creature then takes too.
            CapsuleOutcome::Airborne {
                kept: Vec3::new(stepped.feet.x, stepped.feet.y, at.z),
            }
        }
    }

    pub(crate) fn move_to(
        &mut self,
        at: Vec3,
        next: Vec2,
        manual: bool,
        snap: impl FnOnce(CoreVec3) -> CoreVec3,
    ) -> Vec3 {
        match self.step_capsule(at, next, manual) {
            CapsuleOutcome::Landed(feet) => feet,
            CapsuleOutcome::Airborne { kept } => {
                let snapped = snap(kept.core()).glam();
                finish_airborne(self.walker, kept, snapped)
            }
        }
    }
}

/// Complete the airborne branch of `SyncPositionFromController` (0x006B2220) after snapping the capsule.
pub(in crate::movement::walk) fn finish_airborne(walker: &mut Walker, kept: Vec3, snapped: Vec3) -> Vec3 {
    let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 {
        snapped
    } else {
        kept
    };
    walker.capsule = Some((creature.core(), snapped.core()));
    creature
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
        script: &paragon_core::world::World,
        data: Option<&dyn Data>,
        id: u32,
        at: Vec3,
        to: f32,
        walker: &mut Walker,
    ) -> Vec3 {
        let next = Vec2::new(to, 0.0);
        match controller_move(ground, script, data, id, &std::collections::HashMap::new(), at, next) {
            PreparedMove::Walked(feet) => feet,
            PreparedMove::Capsule {
                capsule,
                others,
                manual,
                ..
            } => {
                let tables = data.unwrap_or(&paragon_core::game::NoTables);
                CapsuleStep {
                    ground,
                    capsule,
                    others: &others,
                    walker,
                    dt: FRAME,
                }
                .move_to(at, next, manual, |kept| {
                    paragon_core::world::placement::snap_placement(script, tables, id, kept)
                })
            }
        }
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
            step_x(&ground, &script, None, id, at, STEP, &mut walker),
            at,
            "the creature does not move"
        );
        let (was, capsule) = capsule_pair(&walker, "the capsule apart from the creature");
        assert_eq!(was, at);
        assert!((capsule.x - STEP).abs() < 0.01, "the capsule moved: {capsule:?}");
        assert_eq!(step_x(&ground, &script, None, id, at, 2.0 * STEP, &mut walker), at);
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
        let (script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = step_x(&ground, &script, None, id, at, STEP, &mut walker);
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
        let (script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = step_x(&ground, &script, Some(&Ground2), id, at, STEP, &mut walker);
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
        use bevy::ecs::system::RunSystemOnce;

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
        world
            .run_system_once(
                move |mut places: Query<&mut Place>, mut transforms: Query<&mut Transform>| {
                    leave(
                        None,
                        &mut places,
                        &mut transforms,
                        entity,
                        None,
                        Some(translation),
                        Some(orientation),
                    );
                },
            )
            .unwrap();
        assert_eq!(
            world
                .query_filtered::<Entity, Changed<Transform>>()
                .iter(&world)
                .count(),
            0,
            "unchanged standalone transform is not dirtied"
        );
        world
            .run_system_once(
                move |mut places: Query<&mut Place>, mut transforms: Query<&mut Transform>| {
                    leave(
                        None,
                        &mut places,
                        &mut transforms,
                        entity,
                        None,
                        Some(translation + Vec3::X),
                        Some(orientation),
                    );
                },
            )
            .unwrap();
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
