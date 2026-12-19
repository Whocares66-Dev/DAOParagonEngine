//! Creature selection and body capsules used by cursor picks and projectile sweeps.

use crate::creature::body_shapes::PosedBodyShape;
use crate::scripting::Draws;
use bevy::prelude::*;
use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

/// The creatures the pick looks at: entity, the object it draws, place, visibility.
pub type Creatures<'w, 's> = Query<'w, 's, (Entity, &'static Draws, &'static GlobalTransform, &'static Visibility)>;

/// The creatures' shapes in the physics scene, the half of `World::RaycastObjectIds` (0x00648FC0) the level's scene
/// ([`crate::movement::ground::Ground::object_ids`]) does not hold: each creature's selection capsule
/// ([`selection_capsule`], group 0x20000, the living's) and its model's body capsules (group 0x2, the living's and the
/// dead's), for every active creature whose physics actors are in the scene (`CCObject::SetVisible` 0x0069A950),
/// regardless of render-only stealth or dark-room hiding (`CCObject::ApplyShownInRoomFlag` 0x0069A7A0).
#[derive(bevy::ecs::system::SystemParam)]
pub struct CreatureShapes<'w, 's> {
    creatures: Creatures<'w, 's>,
    objects: Query<
        'w,
        's,
        (
            &'static paragon_core::world::state::object_table::ObjectId,
            Option<&'static paragon_core::world::state::activity::Activity>,
            Option<&'static paragon_core::world::state::object::model_state::ModelState>,
        ),
    >,
    bodies: BodyCapsules<'w, 's>,
    held: Local<'s, RefCell<Arc<ShapeBuffers>>>,
}

/// The group of a creature's model's body shapes: the Creatures bit of the Items and Creatures pair
/// `World::ClassifyHit` tests in a hit's groups (`TEST AL, 0x3` at 0x00648B77; DAOLib dev/COLLISION.md's table: the
/// `.phy` flag "Creatures").
const BODY_GROUP: u32 = 0x2;

impl CreatureShapes<'_, '_> {
    /// The shapes read out of the app's world, for a rule over the whole world that asks them within it (the
    /// projectiles' flight, scripting/abilities.rs): each active creature in the physics scene (including stealthed
    /// enemies and enemies in dark/unseen rooms hidden only from rendering), its object, its place and its model's
    /// body capsules.
    pub fn held(&self) -> HeldShapes {
        let mut cached = self.held.borrow_mut();
        // The projectile pass normally drops its snapshot before the next one is read.
        if Arc::get_mut(&mut cached).is_none() {
            *cached = Arc::default();
        }
        let held = Arc::get_mut(&mut cached).unwrap();
        held.creatures.clear();
        held.shapes.clear();
        for (entity, drawn, at, _) in &self.creatures {
            let Ok((id, activity, model)) = self.objects.get(drawn.0) else {
                continue;
            };
            // `ApplyShownInRoomFlag` (0x0069A7A0) only toggles Umbra render visibility while PhysX body and
            // coarse-selection actors remain live in the scene; gate on active + in-scene rather than `Visibility`.
            if !activity.is_some_and(|a| a.active) || !model.is_some_and(|m| m.scene.in_scene()) {
                continue;
            }
            let start = held.shapes.len();
            held.shapes.extend(self.bodies.of(entity));
            held.creatures.push(HeldCreature {
                id: id.0,
                feet: at.translation(),
                shapes: start..held.shapes.len(),
            });
        }
        HeldShapes(Arc::clone(&cached))
    }
}

/// [`CreatureShapes`] as [`CreatureShapes::held`] read them: each creature's object, place and body shapes.
pub struct HeldShapes(Arc<ShapeBuffers>);

#[derive(Default)]
struct ShapeBuffers {
    creatures: Vec<HeldCreature>,
    shapes: Vec<PosedBodyShape>,
}

struct HeldCreature {
    id: u32,
    feet: Vec3,
    shapes: Range<usize>,
}

/// Conservative bounding-sphere radius (m) around a creature's torso (`feet + Vec3::Y`) used to reject rays that pass
/// nowhere near the creature before iterating individual bone shapes (large enough for dragon death poses).
const CREATURE_PICK_BOUND: f32 = 12.0;

impl HeldShapes {
    /// A corpse is picked by its posed body alone, never by a living selection capsule.
    #[cfg(feature = "remote")]
    pub(crate) fn has_valid_body(&self, id: u32) -> bool {
        self.0.creatures.iter().any(|c| {
            c.id == id
                && c.feet.is_finite()
                && self.0.shapes[c.shapes.clone()].iter().any(|shape| match shape {
                    PosedBodyShape::Capsule { a, b, radius } => {
                        a.is_finite() && b.is_finite() && radius.is_finite() && *radius > 0.
                    }
                    PosedBodyShape::Box {
                        center,
                        rotation,
                        half_extents,
                    } => {
                        center.is_finite()
                            && rotation.is_normalized()
                            && half_extents.is_finite()
                            && half_extents.min_element() > 0.
                    }
                })
        })
    }

    /// The creatures whose shapes the segment from `from` to `to` (the game's coordinates) meets under `mask`, each
    /// with how far along the segment its nearest shape is met, nearest first: the same `RaycastAllSegment`
    /// (0x0082E420) as the level's half, so nothing for a segment too short to cast
    /// ([`paragon_core::physics::physics_scene::raycast_all_segment_casts`]) and no hit at the segment's end
    /// (`RaycastReportAll::onHit` 0x00828400 keeps `distance < maxDistance`);
    pub fn object_ids(
        &self,
        w: &paragon_core::world::World,
        install: &paragon_assets::Index,
        from: [f32; 3],
        to: [f32; 3],
        mask: u32,
    ) -> Vec<(f32, u32)> {
        let selection_mask = mask & paragon_core::input::pick::SELECTION != 0;
        let body_mask = mask & BODY_GROUP != 0;
        if !selection_mask && !body_mask {
            return Vec::new();
        }
        let bevy = |p: [f32; 3]| crate::coords::to_bevy(Vec3::from_array(p));
        let (origin, end) = (bevy(from), bevy(to));
        if !paragon_core::physics::physics_scene::raycast_all_segment_casts(from, to) {
            return Vec::new();
        }
        let reach = origin.distance(end);
        let direction = (end - origin) / reach;
        let meets = |shape: PosedBodyShape| shape.ray_hit(origin, direction, reach).filter(|&t| t < reach);
        let mut found: Vec<(f32, u32)> = self
            .0
            .creatures
            .iter()
            .filter_map(|creature| {
                if !crate::creature::body_shapes::ray_hits_sphere(
                    origin,
                    direction,
                    reach,
                    creature.feet + Vec3::Y,
                    CREATURE_PICK_BOUND,
                ) {
                    return None;
                }
                let id = creature.id;
                w.get(id)
                    .filter(|c| c.kind == paragon_core::world::state::object::ObjectType::Creature)
                    .filter(|_| w.activity(id).is_some_and(|a| a.active))?;
                let model = w.model_state(id).filter(|m| m.scene.in_scene())?;
                // The selection actor is posed by `UpdateCoarseSelectionActor` (0x006A6FF0, called at 0x006AA8CE).
                let selection = selection_mask.then(|| {
                    let (ps, height) = body_size(install, w.creature(id), model);
                    let (a, b, radius) = selection_capsule(creature.feet, ps, height, w.creature_dead(id));
                    PosedBodyShape::Capsule { a, b, radius }
                });
                let bodies = if body_mask {
                    &self.0.shapes[creature.shapes.start..creature.shapes.end]
                } else {
                    &[]
                };
                selection
                    .into_iter()
                    .chain(bodies.iter().copied())
                    .filter_map(meets)
                    .min_by(f32::total_cmp)
                    .map(|t| (t, id))
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }
}

/// A creature's body shapes in the world's space (creature/body_shapes.rs `BodyShapes`), none until its figure has
/// them.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct BodyCapsules<'w, 's> {
    figures: Query<'w, 's, &'static crate::creature::figure::HasFigure>,
    shapes: Query<'w, 's, &'static crate::creature::body_shapes::BodyShapes>,
    globals: Query<'w, 's, &'static GlobalTransform>,
}

impl BodyCapsules<'_, '_> {
    pub(super) fn of(&self, creature: Entity) -> impl Iterator<Item = PosedBodyShape> + '_ {
        self.figures
            .get(creature)
            .ok()
            .and_then(|f| self.shapes.get(f.entity()).ok())
            .into_iter()
            .flat_map(|s| s.shapes_iter(&self.globals))
    }
}

/// The script object `drawn` draws where it is an active creature: the only objects the pick's creature shapes are
/// made for.
pub(super) fn active_creature(
    w: &paragon_core::world::World,
    drawn: Draws,
) -> Option<&paragon_core::world::state::object::Object> {
    w.ecs()
        .get::<paragon_core::world::state::object::Object>(drawn.0)
        .filter(|c| c.kind == paragon_core::world::state::object::ObjectType::Creature)
        .filter(|_| {
            w.ecs()
                .get::<paragon_core::world::state::activity::Activity>(drawn.0)
                .is_some_and(|a| a.active)
        })
}

/// CreateCoarseSelectionActor (0x006A1730) uses the appearance radius and GetHeight(false)
/// (0x006A1A30). The latter reads the stored height, even when a save has since changed gender.
pub(crate) fn body_size(
    install: &paragon_assets::Index,
    creature: Option<&paragon_core::game::combat::CreatureData>,
    model: &paragon_core::world::state::object::model_state::ModelState,
) -> (f32, f32) {
    let data = paragon_data::install_data::InstallData::new(install, None);
    (
        paragon_core::game::combat::attack::reach::per_space_of(&data, model.appearance),
        paragon_core::world::creature::appearance::creature_height(creature),
    )
}

/// A creature's selection capsule (`CCCreature`'s "CoarseSelectionActor", made by 0x006A1730 and re-posed by
/// 0x006A6FF0; DAOLib dev/GUI.md, "Creatures in the cursor's mask"): a kinematic capsule of radius PerSpace `ps` and
/// cylinder height Height `h`, groups 0x20000, spanning z' to z' + h + 2 ps above the feet at z, with z' = z - 1.8 ps
/// for a living creature with 2 ps > h, z - 1.6 ps for one with 2 ps <= h (0x00B004D8, 0x00B010F0), and z - h for a
/// `dead` one (`IsDead`, 0x006A6FF0): the actor stays, lowered, and the ray meets it, though the pick keeps a selection
/// hit for the living only (0x0070ECDE). As the segment between the hemispheres' centres (Bevy is Y up). INFERRED
/// (#169): that 0x006A6FF0 runs every frame (the pose is taken as current) and that the capsule's matrix is a
/// translation alone.
pub(crate) fn selection_capsule(feet: Vec3, ps: f32, h: f32, dead: bool) -> (Vec3, Vec3, f32) {
    let bottom = feet.y - if 2.0 * ps > h { 1.8 } else { 1.6 } * ps;
    let bottom = if dead { feet.y - h } else { bottom };
    (
        Vec3::new(feet.x, bottom + ps, feet.z),
        Vec3::new(feet.x, bottom + ps + h, feet.z),
        ps,
    )
}

/// The creatures' shapes the ray meets, each with the creature's id, how far along the ray, and whether it is the
/// selection actor's: each creature's selection capsule (a dead one's lowered, [`selection_capsule`]; the selection group,
/// whose hit the pick keeps as a fallback, 0x0070ECC7) and the nearest of its body shapes (its model's `.phy` bone
/// capsules, spheres, and oriented boxes under the cursor's mask bit 2, for the living and the dead alike, `body`; a
/// hit that ends the walk); active and drawn creatures only.
pub(super) fn creature_bodies<'a, B: IntoIterator<Item = PosedBodyShape>>(
    w: &'a paragon_core::world::World,
    size: impl Fn(
        &paragon_core::world::state::object::Object,
        &paragon_core::world::state::object::model_state::ModelState,
    ) -> (f32, f32)
    + 'a,
    body: impl Fn(Entity) -> B + 'a,
    faded: impl Fn(u32) -> bool + 'a,
    ray: Ray3d,
    creatures: impl Iterator<Item = (Entity, &'a Draws, &'a GlobalTransform, &'a Visibility)> + 'a,
) -> impl Iterator<Item = (u32, f32, bool)> + 'a {
    creatures
        .filter(move |(_, _, _, v)| **v != Visibility::Hidden)
        .filter_map(move |(entity, drawn, at, _)| {
            if !crate::creature::body_shapes::ray_hits_sphere(
                ray.origin,
                *ray.direction,
                f32::MAX,
                at.translation() + Vec3::Y,
                CREATURE_PICK_BOUND,
            ) {
                return None;
            }
            // The pick passes over an object the camera rig is fading (`IsFadedObject`, the call at 0x0070EBF4).
            let c = active_creature(w, *drawn).filter(|c| !faded(c.id))?;
            let model = w
                .ecs()
                .get::<paragon_core::world::state::object::model_state::ModelState>(drawn.0)?;
            let id = c.id;
            let dead = w.creature_dead(id);
            let met = |shape: PosedBodyShape| shape.ray_hit(ray.origin, *ray.direction, f32::MAX);
            // Improvement over the exe: dead creatures lie flat on floors/slopes where thin .phy body capsules
            // (r = 8..17 cm, some sunk below z = 0 in shipped die loops like Genlocks/dogs/bears) lose to the
            // walkable floor hit. Pad narrow shapes to at least 22 cm and lift only shapes whose upper surface sits
            // below `feet_y + 0.30 m` so sunken corpses clear the floor while shapes already above the ground keep
            // their exact depth.
            let min_top = at.translation().y + 0.30;
            let pad_dead = |shape: PosedBodyShape| -> PosedBodyShape {
                if !dead {
                    return shape;
                }
                match shape {
                    PosedBodyShape::Capsule { a, b, radius } => {
                        let radius = radius.max(0.22);
                        let top = a.y.max(b.y) + radius;
                        let lift = Vec3::new(0.0, (min_top - top).max(0.0), 0.0);
                        PosedBodyShape::Capsule {
                            a: a + lift,
                            b: b + lift,
                            radius,
                        }
                    }
                    PosedBodyShape::Box {
                        center,
                        rotation,
                        half_extents,
                    } => {
                        let half_extents = half_extents.max(Vec3::splat(0.22));
                        let hy = (rotation * Vec3::X).y.abs() * half_extents.x
                            + (rotation * Vec3::Y).y.abs() * half_extents.y
                            + (rotation * Vec3::Z).y.abs() * half_extents.z;
                        let top = center.y + hy;
                        let lift = Vec3::new(0.0, (min_top - top).max(0.0), 0.0);
                        PosedBodyShape::Box {
                            center: center + lift,
                            rotation,
                            half_extents,
                        }
                    }
                }
            };
            let selection = {
                let (ps, height) = size(c, model);
                let (a, b, radius) = selection_capsule(at.translation(), ps, height, dead);
                met(PosedBodyShape::Capsule { a, b, radius }).map(|t| (id, t, true))
            };
            let bodies = body(entity)
                .into_iter()
                .map(pad_dead)
                .filter_map(met)
                .min_by(f32::total_cmp)
                .map(|t| (id, t, false));
            Some(selection.into_iter().chain(bodies))
        })
        .flatten()
}

/// Analytic surface-entry distance into a posed capsule, including its hemispherical caps (#306, #309).
/// Uses the same surface distances as the static scene, so merging hits preserves depth order.
pub(crate) fn body_hit(ray: Ray3d, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    capsule_hit(ray.origin, *ray.direction, f32::MAX, a, b, radius)
}

fn capsule_hit(origin: Vec3, direction: Vec3, reach: f32, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    use crate::vector::ToCore;
    paragon_core::world::placement::ray_capsule(origin.core(), direction.core(), reach, a.core(), b.core(), radius)
}
#[cfg(test)]
mod tests {
    use super::super::with_hero;
    use super::*;
    use crate::vector::ToCore;
    use paragon_core::world::World;
    use paragon_core::world::state::object::ObjectType;

    #[test]
    fn the_pick_uses_the_appearance_height_kept_on_load_and_the_rules_radius() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
        let install = paragon_assets::Index::build(&path, None, None).unwrap();
        let (mut world, hero, _) = with_hero();
        let creature = world.creature_mut(hero).unwrap();
        creature.appearance_height = Some(1.55);
        creature.identity.gender = 1;
        let (radius, height) = body_size(&install, world.creature(hero), world.model_state(hero).unwrap());
        assert_eq!((radius, height), (0.6, 1.55));
    }

    #[test]
    fn a_ray_meets_a_body_and_misses_beside_it() {
        let ray = |x: f32| Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
        let (a, b) = (Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, 1.4, 0.0));
        assert!(body_hit(ray(0.0), a, b, 0.4).is_some_and(|t| (t - 9.6).abs() < 1e-3));
        assert!(body_hit(ray(0.3), a, b, 0.4).is_some());
        assert!(body_hit(ray(0.5), a, b, 0.4).is_none());
        // Above the head.
        let over = Ray3d::new(Vec3::new(0.0, 2.5, 10.0), Dir3::NEG_Z);
        assert!(body_hit(over, a, b, 0.4).is_none());
    }

    /// #309: parallel rays hit the cap, and ground between entry and spine must not hide a creature.
    #[test]
    fn a_capsule_is_picked_at_its_surface_including_along_its_axis() {
        let (a, b) = (Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, 1.4, 0.0));
        let above = Ray3d::new(Vec3::new(0.0, 5.0, 0.0), Dir3::NEG_Y);
        assert!(body_hit(above, a, b, 0.4).is_some_and(|t| (t - 3.2).abs() < 1e-3));
        let sideways = Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z);
        let entry = body_hit(sideways, a, b, 0.4).unwrap();
        assert!(
            entry < 9.8,
            "surface {entry} precedes ground at 9.8, even though spine is at 10"
        );
    }

    /// What a drawing of the object of id `id` holds: the object's entity in `w`.
    fn drawing(w: &World, id: u32) -> Draws {
        Draws(
            w.ecs()
                .resource::<paragon_core::world::state::object_table::Objects>()
                .entity(id)
                .expect("the object's entity"),
        )
    }

    /// #253: the pick's creature shapes are the capsules of the active, drawn creatures: a ray passing 0.7 m beside a
    /// follower meets nobody, one through it meets it, a hidden one (its +0x23C clear, 0x0070EC01) never.
    #[test]
    fn a_ray_beside_a_follower_or_through_a_hidden_or_faded_one_meets_nobody() {
        let (mut w, _, area) = with_hero();
        let friend = w.add(
            ObjectType::Creature,
            "friend",
            "friend",
            area,
            Vec3::new(2.0, 0.0, 0.0).core(),
        );
        let (object, place) = (drawing(&w, friend), GlobalTransform::from(Transform::IDENTITY));
        let size = |_: &paragon_core::world::state::object::Object,
                    _: &paragon_core::world::state::object::model_state::ModelState| (0.4, 1.8);
        let ray = |x: f32| Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
        let pick = |ray: Ray3d, visible: Visibility| {
            creature_bodies(
                &w,
                size,
                |_| Vec::new(),
                |_| false,
                ray,
                std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
            )
            .next()
            .map(|(id, _, _)| id)
        };
        assert_eq!(pick(ray(0.0), Visibility::Inherited), Some(friend));
        assert_eq!(pick(ray(0.7), Visibility::Inherited), None);
        assert_eq!(pick(ray(0.0), Visibility::Hidden), None);
        // A creature the camera rig is fading is passed over (`IsFadedObject`, 0x0070EBF4).
        let (inherited, none) = (Visibility::Inherited, |_: Entity| Vec::new());
        let mut faded_one = creature_bodies(
            &w,
            size,
            none,
            |id| id == friend,
            ray(0.0),
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &inherited)),
        );
        assert!(faded_one.next().is_none());
    }

    /// 0x0070EC41: the one selected creature is passed over by the pick's verdict, not left out of the ray's hits: its
    /// shapes are met like any other's (with the tactical camera or an aim it is picked).
    #[test]
    fn pick_under_cursor_0x0070eaa0_the_selected_creatures_shapes_are_met() {
        let (w, hero, _) = with_hero();
        let (object, place, visible) = (
            drawing(&w, hero),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let met = creature_bodies(
            &w,
            |_, _| (0.4, 1.8),
            |_| Vec::new(),
            |_| false,
            Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z),
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        );
        assert_eq!(met.map(|(id, _, _)| id).collect::<Vec<_>>(), vec![hero]);
    }

    /// #289: a living creature's selection capsule tops at z + H + 0.4 PS (2 PS <= H) or z + H + 0.2 PS (2 PS > H):
    /// 1.89 for a human (PS 0.35, H 1.75), 2.34 for a stone golem (PS 0.85, H 2.0).
    #[test]
    fn the_selection_capsule_reaches_the_games_top() {
        let top = |ps: f32, h: f32| {
            let (_, b, r) = selection_capsule(Vec3::ZERO, ps, h, false);
            b.y + r
        };
        assert!((top(0.35, 1.75) - 1.89).abs() < 1e-4);
        assert!((top(0.85, 2.0) - 2.34).abs() < 1e-4);
    }

    /// `CCCreature::CreateCoarseSelectionActor` (0x006A1730): MakeCapsuleBody's first float is the appearance's
    /// PerSpace (+0x60, 0x006A1803): the capsule's radius is PerSpace, whatever the height. Its second float is
    /// GetHeight(0), the appearance's Height (+0x64, 0x006A1A6B): the cylinder between the hemispheres' centres is
    /// Height long, upright.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_the_radius_is_per_space_and_the_cylinder_the_height() {
        for (ps, h) in [(0.35, 1.75), (0.85, 2.0), (0.5, 0.5)] {
            let (a, b, r) = selection_capsule(Vec3::ZERO, ps, h, false);
            assert_eq!(r, ps);
            assert!(((b - a).length() - h).abs() < 1e-5);
            assert_eq!((b - a).normalize(), Vec3::Y);
        }
    }

    /// Its groups are the selection group alone (0x20000, slot +0x60 at 0x006A1978): in the cursor's mask, and not the
    /// Creatures group 0x2 the bodies are in.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_its_group_is_the_selection_group() {
        use paragon_core::input::pick::SELECTION;
        assert_eq!(SELECTION, 0x2_0000);
        assert_ne!(crate::movement::ground::CURSOR_MASK & SELECTION, 0);
        assert_eq!(SELECTION & BODY_GROUP, 0);
    }

    /// A creature `friend` at the origin, drawn and shown, met by a ray through it at the height of 1 with the body
    /// shapes given: the friend and what met it.
    fn friend_met(bodies: Vec<PosedBodyShape>) -> (u32, Vec<(u32, f32, bool)>) {
        let (mut w, _, area) = with_hero();
        let friend = w.add(ObjectType::Creature, "friend", "friend", area, Vec3::ZERO.core());
        let (object, place, visible) = (
            drawing(&w, friend),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let ray = Ray3d::new(Vec3::new(0.0, 1.0, 10.0), Dir3::NEG_Z);
        let met = creature_bodies(
            &w,
            |_, _| (0.4, 1.8),
            |_| bodies.clone(),
            |_| false,
            ray,
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        );
        (friend, met.collect())
    }

    /// It carries the creature's id (SetActorObjectId at 0x006A196B): with its group, ClassifyHit (0x00648B70) makes a
    /// hit on it that creature, and a ray meeting the capsule alone (no body shapes) meets the creature, as a selection
    /// hit.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_a_hit_on_it_is_the_creature() {
        use paragon_core::input::pick::{Met, SELECTION, classify};
        assert_eq!(classify(SELECTION, Some(7), [0.0; 3]), Met::Object(7));
        let (friend, met) = friend_met(Vec::new());
        assert_eq!(
            met.iter()
                .map(|(id, _, selection)| (*id, *selection))
                .collect::<Vec<_>>(),
            vec![(friend, true)]
        );
    }

    /// One actor a creature (the name's lookup at 0x006A17D5 makes none where one is): a ray through both the selection
    /// capsule and a body capsule meets one selection hit and, apart from it, the body's (the pick tells the two apart
    /// by the record's groups, 0x0070ECC7).
    #[test]
    fn create_coarse_selection_actor_0x006a1730_a_creature_has_one_selection_actor() {
        let body = PosedBodyShape::Capsule {
            a: Vec3::new(0.0, 0.5, 0.0),
            b: Vec3::new(0.0, 1.5, 0.0),
            radius: 0.2,
        };
        let (friend, met) = friend_met(vec![body, body]);
        assert_eq!(met.len(), 2);
        assert_eq!((met[0].0, met[0].2), (friend, true));
        assert_eq!((met[1].0, met[1].2), (friend, false));
        // The selection capsule (radius 0.4) is met before the body (0.2).
        assert!((met[0].1 - 9.6).abs() < 1e-3);
        assert!((met[1].1 - 9.8).abs() < 1e-3);
    }

    /// A dead creature whose `.phy` uses only `ShapeKind::Box` body shapes (bears, bereskarns, nugs, cats) has no
    /// selection capsule once dead and must still be picked by its oriented box body shapes so its corpse can be looted.
    #[test]
    fn dead_box_body_creature_is_still_picked_by_its_box_shapes() {
        let (mut w, _, area) = with_hero();
        let bereskarn = w.add(ObjectType::Creature, "bereskarn", "bereskarn", area, Vec3::ZERO.core());
        paragon_core::world::objects::script_commands::set_health(
            &mut paragon_core::scripting::delivery::functions(&mut w).game,
            bereskarn,
            0,
        );
        assert!(w.creature_dead(bereskarn));
        let (object, place, visible) = (
            drawing(&w, bereskarn),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let torso_box = PosedBodyShape::Box {
            center: Vec3::new(0.0, 0.4, 0.0),
            rotation: Quat::IDENTITY,
            half_extents: Vec3::new(0.8, 0.4, 0.6),
        };
        let ray = Ray3d::new(Vec3::new(0.0, 5.0, 0.0), Dir3::NEG_Y);
        let met: Vec<_> = creature_bodies(
            &w,
            |_, _| (0.9, 1.5),
            |_| std::iter::once(torso_box),
            |_| false,
            ray,
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        )
        .collect();
        // The dead creature's selection actor, lowered by its height (0x006A6FF0), is met too; the body's hit is the
        // pick's (0x0070ECDE keeps a selection hit for the living only).
        let met: Vec<_> = met.into_iter().filter(|m| !m.2).collect();
        assert_eq!(met.len(), 1);
        assert_eq!((met[0].0, met[0].2), (bereskarn, false));
        assert!(
            (met[0].1 - 4.2).abs() < 1e-4,
            "top face of torso box at y=0.8: {}",
            met[0].1
        );
    }

    /// A dead creature whose posed body capsule lies flat/sunk below the floor plane (`y = -0.1, r = 0.10`) is
    /// lifted so its upper surface clears `feet_y + 0.30` and beats a floor hit at `y = 0.0`.
    #[test]
    fn sunk_dead_capsule_is_lifted_above_floor_for_picking() {
        let (mut w, _, area) = with_hero();
        let genlock = w.add(ObjectType::Creature, "genlock", "genlock", area, Vec3::ZERO.core());
        paragon_core::world::objects::script_commands::set_health(
            &mut paragon_core::scripting::delivery::functions(&mut w).game,
            genlock,
            0,
        );
        let (object, place, visible) = (
            drawing(&w, genlock),
            GlobalTransform::from(Transform::IDENTITY),
            Visibility::Inherited,
        );
        let sunk_capsule = PosedBodyShape::Capsule {
            a: Vec3::new(-0.3, -0.1, 0.0),
            b: Vec3::new(0.3, -0.1, 0.0),
            radius: 0.10,
        };
        let ray = Ray3d::new(Vec3::new(0.0, 5.0, 0.0), Dir3::NEG_Y);
        let met: Vec<_> = creature_bodies(
            &w,
            |_, _| (0.4, 1.4),
            |_| std::iter::once(sunk_capsule),
            |_| false,
            ray,
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &visible)),
        )
        .collect();
        // The dead creature's selection actor, lowered by its height (0x006A6FF0), is met too; the body's hit is the
        // pick's (0x0070ECDE keeps a selection hit for the living only).
        let met: Vec<_> = met.into_iter().filter(|m| !m.2).collect();
        assert_eq!(met.len(), 1);
        assert_eq!((met[0].0, met[0].2), (genlock, false));
        // Floor at y = 0.0 is at t = 5.0; lifted top at y = 0.30 hits at t = 4.70.
        assert!(
            (met[0].1 - 4.7).abs() < 1e-4,
            "sunk capsule should be lifted to y=0.30 (t=4.70), got {}",
            met[0].1
        );
    }

    /// Once made it is posed by UpdateCoarseSelectionActor (0x006A6FF0 at 0x006A19C3), not left where MakeCapsuleBody
    /// put it: it stands over the creature's feet wherever they are, its bottom 1.8 PS below them for 2 PS > H.
    #[test]
    fn create_coarse_selection_actor_0x006a1730_it_is_posed_over_the_feet() {
        let feet = Vec3::new(3.0, 2.0, -4.0);
        let (ps, h) = (0.5, 0.8);
        let (a, b, r) = selection_capsule(feet, ps, h, false);
        assert_eq!((a.x, a.z), (feet.x, feet.z));
        assert_eq!((b.x, b.z), (feet.x, feet.z));
        assert!(((a.y - r) - (feet.y - 1.8 * ps)).abs() < 1e-5);
    }

    #[test]
    fn proof_projectile_body_ray_obeys_segment_bounds() {
        // World::RaycastObjectIds 0x00648FC0 uses RaycastAllSegment 0x0082E420 for every group.
        // RaycastReportAll::onHit 0x00828400 also excludes an entry exactly at the end.
        let (mut w, _, area) = with_hero();
        let id = w.add(ObjectType::Creature, "body", "", area, Vec3::ZERO.core());
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("empty-body"), None, None).unwrap();
        let held = HeldShapes(Arc::new(ShapeBuffers {
            creatures: vec![HeldCreature {
                id,
                feet: Vec3::ZERO,
                shapes: 0..1,
            }],
            shapes: vec![PosedBodyShape::Box {
                center: Vec3::X,
                rotation: Quat::IDENTITY,
                half_extents: Vec3::splat(0.5),
            }],
        }));
        let hits = |x, end| held.object_ids(&w, &index, [x, 0.0, 0.0], [end, 0.0, 0.0], 0x2).len();
        assert_eq!(hits(0.0, 1.0), 1);
        assert_eq!((hits(0.4998, 0.5002), hits(0.0, 0.5)), (0, 0));
    }

    /// Improvement over the exe (A48): `PickUnderCursor` 0x0070EAA0 casts a corpse's posed body shapes as authored, a
    /// thin capsule (8 to 17 cm) easily missed beside it or lost under the floor; Paragon pads a dead creature's narrow
    /// shapes to 22 cm, so a click 18 cm beside a 10 cm capsule lying on the floor still meets the corpse.
    #[test]
    fn a_click_beside_a_thin_corpse_meets_its_padded_body() {
        let (mut w, _, area) = with_hero();
        let id = w.add(ObjectType::Creature, "body", "", area, Vec3::ZERO.core());
        paragon_core::world::objects::script_commands::set_health(
            &mut paragon_core::scripting::delivery::functions(&mut w).game,
            id,
            0,
        );
        let object = drawing(&w, id);
        let place = GlobalTransform::IDENTITY;
        let shape = PosedBodyShape::Capsule {
            a: Vec3::ZERO,
            b: Vec3::X,
            radius: 0.1,
        };
        let ray = Ray3d::new(Vec3::new(0.5, 2.0, 0.18), Dir3::NEG_Y);
        let hits: Vec<_> = creature_bodies(
            &w,
            |_, _| (0.4, 1.8),
            |_| [shape],
            |_| false,
            ray,
            std::iter::once((Entity::PLACEHOLDER, &object, &place, &Visibility::Inherited)),
        )
        .collect();
        assert_eq!(
            hits.iter().map(|h| (h.0, h.2)).collect::<Vec<_>>(),
            [(id, false)],
            "{hits:?}"
        );
    }

    /// `CProjectile::SweepCollision` (0x007E8C10 -> `World::RaycastObjectIds` 0x00648FC0): active creatures whose
    /// physics actors are in the scene remain collidable even when Bevy `Visibility::Hidden` hides their mesh for
    /// stealth or dark/unseen rooms (`ApplyShownInRoomFlag` 0x0069A7A0), whereas inactive or out-of-scene creatures
    /// are excluded.
    #[test]
    fn held_shapes_include_hidden_in_scene_creatures_and_exclude_inactive_or_gone() {
        use bevy::ecs::system::RunSystemOnce;
        use paragon_core::input::pick::SELECTION;
        use paragon_core::world::objects::scene::Scene;

        let dir = std::env::temp_dir().join(format!("paragon-held-shapes-{}", std::process::id()));
        let index = paragon_assets::Index::build(&dir, None, None).unwrap();
        let (mut w, _, area) = with_hero();
        let stealthed = w.add(ObjectType::Creature, "stealthed", "", area, Vec3::ZERO.core());
        let inactive = w.add(ObjectType::Creature, "inactive", "", area, Vec3::ZERO.core());
        let gone = w.add(ObjectType::Creature, "gone", "", area, Vec3::ZERO.core());
        for id in [stealthed, inactive, gone] {
            w.creature_mut(id).unwrap().appearance_height = Some(1.75);
        }
        w.activity_mut(inactive).unwrap().active = false;
        w.model_state_mut(gone).unwrap().scene = Scene::gone();

        let mut app = App::new();
        w.move_into(app.world_mut());
        for (id, vis) in [
            (stealthed, Visibility::Hidden),
            (inactive, Visibility::Inherited),
            (gone, Visibility::Inherited),
        ] {
            crate::scripting::objects::spawn_drawing(app.world_mut(), id, (GlobalTransform::IDENTITY, vis));
        }

        let held = app
            .world_mut()
            .run_system_once(|shapes: CreatureShapes| shapes.held())
            .unwrap();
        let rules = crate::scripting::rules::rules(app.world());
        let hits = held.object_ids(rules, &index, [0.0, -5.0, 1.0], [0.0, 5.0, 1.0], SELECTION);
        let hit_ids: Vec<u32> = hits.into_iter().map(|(_, id)| id).collect();
        assert_eq!(hit_ids, [stealthed]);
    }
}
