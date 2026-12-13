//! Capsule steps and writes to the rules' place or a walker's standalone drawing.

use crate::movement::ground::Ground;
use crate::vector::{ToCore, ToGlam, yaw_rotation};
use crate::world::level::Walker;
use bevy::prelude::*;
use paragon_core::ai::movement::path_search::{MIN_RADIUS, RADIUS_FACTOR};
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::world::game::Data;
use paragon_core::world::placement::{self, Controller, Placed, SafeProbe};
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

/// Inputs for the unified gather-obstacles -> capsule-step -> airborne-snap helper ([`step_and_snap`]).
pub(crate) struct StepInput<'a> {
    pub ground: &'a Ground,
    pub grid: Option<&'a paragon_core::ai::pathfinding::grid::WalkGrid>,
    pub tables: &'a dyn Data,
    pub at: Vec3,
    pub next: Vec2,
    pub dt: f32,
    /// Optional ground normal already sampled at `at` (reused when the capsule starts at `at`, avoiding a duplicate
    /// `ground_height` raycast).
    pub ground_normal: Option<[f32; 3]>,
    pub manual: bool,
    pub in_area: bool,
    pub stands: bool,
    pub has_controller: bool,
    pub capsule: Controller,
    pub mover_feet: CoreVec3,
    pub radius: f32,
    pub lift: f32,
    pub clearance: f32,
    pub move_direction: Option<CoreVec2>,
}

/// Unified production movement step shared by `walk`, root-motion/sync-align (`Move::feet`), and `physics_tests`:
/// 1. When the creature has no standing controller and is in an area, resolves the step along the walk-line
///    (`walk_without_capsule`).
/// 2. Otherwise gathers nearby standing obstacle capsules into `obstacles`, sweeps the physics capsule, and on the
///    airborne branch runs `placement::snap_ground` + `finish_airborne`.
pub(crate) fn step_and_snap<S>(
    input: &StepInput<'_>,
    place: Option<&Place>,
    walker: &mut Walker,
    obstacles: &mut Vec<(CoreVec3, Controller)>,
    gather_obstacles: impl FnOnce(&mut Vec<(CoreVec3, Controller)>),
    other_controllers: impl Fn() -> S,
) -> Vec3
where
    S: Iterator<Item = Placed>,
{
    if !input.stands
        && input.in_area
        && let Some(place) = place
    {
        let target = input.next.extend(input.at.z).core();
        let scene = crate::movement::walkgrid::SceneOf(Some(input.ground));
        return paragon_core::ai::movement::controller::walk_without_capsule(
            &scene,
            place,
            target,
            input.radius,
            input.lift,
            input.clearance,
        )
        .unwrap_or(place.position)
        .glam();
    }

    obstacles.clear();
    gather_obstacles(obstacles);

    // A step that found no ground left the capsule apart from the creature: it starts from there.
    let start = walker
        .capsule
        .take()
        .filter(|(was, _)| was.glam() == input.at)
        .map_or(input.at, |(_, c)| c.glam());
    let stepped = match input.ground_normal.filter(|_| start == input.at) {
        Some(normal) => input.ground.controller_step_with_normal(
            start.to_array(),
            [input.next.x, input.next.y],
            input.capsule,
            obstacles,
            &mut walker.slide,
            normal,
            input.dt,
        ),
        None => input.ground.controller_step(
            start.to_array(),
            [input.next.x, input.next.y],
            input.capsule,
            obstacles,
            &mut walker.slide,
            input.dt,
        ),
    };
    // `CCCreature::SyncPositionFromController` (0x006B2220) reads nothing back while the creature's manual placement is
    // set (+0x420, the JNZ at 0x006B2240): `UpdateController` (0x006B6880) has moved the capsule all the same (it tests
    // only +0x770), so the creature stays where it is and its capsule where it went.
    if input.manual {
        walker.capsule = Some((input.at.core(), stepped.feet));
        return input.at;
    }
    if stepped.grounded {
        return stepped.feet.glam();
    }
    // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and keeps its z,
    // and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the nearest safe place where it
    // overlaps something, which the creature then takes too.
    let kept = Vec3::new(stepped.feet.x, stepped.feet.y, input.at.z);
    let snapped = if input.has_controller {
        placement::snap_ground(
            input.tables,
            input.grid,
            kept.core(),
            input.move_direction,
            |g| {
                input.in_area
                    && placement::capsule_overlaps(
                        input.tables,
                        Placed {
                            controller: input.capsule,
                            feet: g,
                        },
                        other_controllers(),
                    )
            },
            || SafeProbe {
                half: (RADIUS_FACTOR * input.radius).max(MIN_RADIUS),
                others: other_controllers().collect(),
                mover: Some(Placed {
                    controller: input.capsule,
                    feet: input.mover_feet,
                }),
                discs: Vec::new(),
            },
        )
    } else {
        kept.core()
    }
    .glam();
    // If `kept.z < snapped.z`, the creature ended up below the terrain surface (e.g. walking up a
    // steep slope while momentarily ungrounded): lift it onto `snapped` so it never embeds underground.
    let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 || snapped.z > kept.z {
        snapped
    } else {
        kept
    };
    walker.capsule =
        if (creature.z - snapped.z).abs() <= 1e-3 && creature.truncate().distance(snapped.truncate()) <= 1e-3 {
            None
        } else {
            Some((creature.core(), snapped.core()))
        };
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
        let tables = data.unwrap_or(&paragon_core::game::NoTables);
        let next = Vec2::new(to, 0.0);
        let place = script.place(id);
        let model = script.model_state(id);
        let area = place.map(|p| p.area);
        let in_area = script
            .get(id)
            .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)
            && area.is_some_and(|a| {
                script
                    .get(a)
                    .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Area)
            })
            && model.is_some();
        let appearance = model.map_or(0, |m| m.appearance);
        let input = StepInput {
            ground,
            grid: area.and_then(|a| script.area_grids().get(a)),
            tables,
            at,
            next,
            dt: FRAME,
            ground_normal: None,
            manual: place.is_some_and(|p| p.placement.manual),
            in_area,
            stands: placement::controller_stands(script, tables, id),
            has_controller: placement::has_controller(script, tables, id),
            capsule: placement::controller_of(script, tables, id),
            mover_feet: place.map_or(CoreVec3::ZERO, |p| p.position),
            radius: paragon_core::game::combat::attack::reach::per_space_of(tables, appearance),
            lift: paragon_core::world::creature::appearance::creature_height(tables, script.creature(id), model),
            clearance: area.map_or(0.0, |a| script.grid_clearance(a)),
            move_direction: script.moving(id).then(|| script.move_direction(id).unwrap_or_default()),
        };
        let mut obstacles = Vec::new();
        let positions = std::collections::HashMap::new();
        step_and_snap(
            &input,
            place,
            walker,
            &mut obstacles,
            |out| {
                out.extend(paragon_core::ai::movement::obstacles(
                    script,
                    tables,
                    id,
                    &positions,
                    next.core(),
                ));
            },
            || {
                let Some(area) = area else {
                    return Vec::new().into_iter();
                };
                script
                    .scene_creatures()
                    .of(area)
                    .iter()
                    .copied()
                    .filter(|&other| other != id && placement::has_controller(script, tables, other))
                    .filter_map(|other| {
                        let p = script.place(other)?;
                        (p.area == area).then(|| Placed {
                            controller: placement::controller_of(script, tables, other),
                            feet: p.position,
                        })
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
            },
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

    /// When an ungrounded step ends up BELOW the ground surface (e.g. ascending a steep cobblestone
    /// slope without `eCOLLISION_DOWN`), `step_and_snap` must lift the creature onto `snapped.z`
    /// and clear its detached capsule rather than leaving it embedded underground.
    #[test]
    fn sync_position_from_controller_lifts_creature_below_ground_surface() {
        let ground = floor(false);
        let below_ground = Vec3::new(0.0, 0.0, GROUND_Z - 0.95);
        let (script, id) = one_creature(below_ground.to_array());
        let mut walker = Walker::default();
        let placed = step_x(&ground, &script, Some(&Ground2), id, below_ground, STEP, &mut walker);
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert!(
            (placed.z - GROUND_Z).abs() < 1e-3,
            "must lift embedded creature to ground height {GROUND_Z}, got {placed:?}"
        );
        assert!(walker.capsule.is_none(), "reconciled creature clears detached capsule");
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
