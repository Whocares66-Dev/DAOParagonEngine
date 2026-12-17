//! The scene raycast and its object, creature and ground verdicts.

#[cfg(feature = "remote")]
use super::LastPick;
use super::creatures::{BodyCapsules, active_creature, creature_bodies};
use super::{Creatures, body_size, selection_capsule};
use crate::camera::projection::Segment;
use crate::movement::ground::{CURSOR_HITS, Ground};
use bevy::prelude::*;
use paragon_core::input::InputState;
use paragon_core::input::pick::{Hit, Met, Picked, Verdict, creature_verdict, pick};

/// Where a remote pick's ray comes from.
#[cfg(feature = "remote")]
pub enum PickFrom {
    /// A screen point of the camera as it stands.
    Cursor(Vec2),
    /// A ray given outright (Bevy's space): the game's camera's, for a comparison from one eye.
    Ray(Ray3d),
}

/// What the cursor's pick answers at a screen point (or along a ray) from the camera as it stands, for the remote
/// control's `paragon/pick`: "object" with its id, "ground" with whether it is walkable, or "nothing". The pick's
/// flag B is the camera's own either way.
#[cfg(feature = "remote")]
pub fn pick_at(world: &mut World, from: PickFrom) -> Result<(&'static str, Option<u32>, bool, Vec<String>), String> {
    use bevy::ecs::system::RunSystemOnce;
    world
        .run_system_once_with(pick_system, from)
        .map_err(|e| e.to_string())?
}

/// The pick's cast, from the cursor as `CastCursorRay` (0x0070B590) makes it.
#[cfg(feature = "remote")]
fn pick_system(
    In(from): In<PickFrom>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures,
    install: Res<crate::world::level::Install>,
    scene: PickScene,
    world: &World,
    last: Res<LastPick>,
    kinds: Res<paragon_core::input::pick::RecordKinds>,
) -> Result<(&'static str, Option<u32>, bool, Vec<String>), String> {
    let (camera, eye) = cameras.iter().find(|(c, _)| c.is_active).ok_or("no camera")?;
    let cast = match from {
        PickFrom::Cursor(cursor) => {
            crate::camera::projection::cursor_segment(camera, eye, cursor, scene.aspect.0, *scene.clip)
                .ok_or("the cursor is off the camera's viewport")?
        }
        // A ray from the eye: the cast goes from the near plane to the far one along it.
        PickFrom::Ray(ray) => Segment {
            from: ray.origin + *ray.direction * scene.clip.near,
            to: ray.origin + *ray.direction * scene.clip.far,
        },
    };
    let w = paragon_core::world::World::from_ecs(world);
    let collision = scene.scene().ok_or("the area has no physics scene")?;
    let mut trace = Vec::new();
    // A pick beside the cursor's: the id the cursor's pick keeps is read, not written.
    let mut kept = last.0;
    let picked = cursor_pick(
        w,
        &install.0,
        cast,
        &mut kept,
        &mut { *kinds },
        collision,
        &scene,
        &creatures,
        Some(&mut trace),
    );
    Ok(match picked {
        Picked::Object(id) => ("object", Some(id), true, trace),
        Picked::Ground { walkable, .. } => ("ground", None, walkable, trace),
        Picked::Nothing => ("nothing", None, false, trace),
    })
}

/// What the cursor's pick needs of the world beside the script objects: the collision scene, the rooms' seen states,
/// and the explore camera and the area's cutoff (the pick's flag B).
#[derive(bevy::ecs::system::SystemParam)]
pub struct PickScene<'w, 's> {
    ground: Option<Res<'w, crate::movement::ground::Ground>>,
    rooms: Res<'w, crate::world::rooms::RoomVisibility>,
    input: Res<'w, InputState>,
    cutoff: Option<Res<'w, crate::camera::cutoff::Cutoff>>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    near_fade: Option<Res<'w, crate::camera::near_fade::NearFade>>,
    pub(crate) aspect: Res<'w, crate::camera::projection::PixelAspect>,
    pub(crate) clip: Res<'w, crate::camera::projection::SceneClip>,
    bodies: BodyCapsules<'w, 's>,
}

impl PickScene<'_, '_> {
    /// Part of `CameraRig::IsFadedObject` (0x006C37A0): the rig's list (core's) asked of the creature (no rig, none
    /// faded).
    fn is_faded_object(&self, creature: u32) -> bool {
        self.near_fade.as_ref().is_some_and(|n| n.is_faded_object(creature))
    }

    fn body_shapes(&self, creature: Entity) -> impl Iterator<Item = crate::creature::body_shapes::PosedBodyShape> + '_ {
        self.bodies.of(creature)
    }

    /// The scene the pick is cast through: the area's one scene (`CastCursorRay` 0x0070B590), its placeables' shapes
    /// alone where the level has no static physics.
    pub(super) fn scene(&self) -> Option<&Ground> {
        self.ground.as_deref()
    }

    /// The pick's flag B (0x0070EAA0, DAOLib dev/GUI.md "The cursor's pick"): true when the GameModeController's +0x60,
    /// the CameraControllerExplore, is null or its slot 0x38 (0x0076F6E0, the cutoff's test, camera/cutoff.rs) answers
    /// true, the camera more than the cutoff height above the orbit's focus. No explore camera here is a null
    /// controller.
    fn flag_b(&self) -> bool {
        match (&self.camera, &self.cutoff) {
            (Some(camera), Some(cutoff)) => cutoff.camera_above(camera),
            _ => true,
        }
    }

    pub(super) fn aiming(&self) -> bool {
        self.input.aim.is_in_targeting_mode()
    }

    /// The creature the pick passes over (0x0070EC41 to 0x0070EC88, core's `pick_skips`): by the explore camera
    /// controller's `IsTacticalCamera` (slot 0x3C, 0x0076EF50) and the targeting attribute (`g_abilityTargeting`
    /// 0x00C35F60).
    fn skips(&self, w: &paragon_core::world::World) -> u32 {
        let tactical = self.camera.as_ref().is_some_and(|c| c.is_tactical_view());
        paragon_core::gui::system::pick_skips(w, tactical, self.aiming())
    }
}

/// The engine's pick of what is under the cursor (#256): `GameModeExplore::CastCursorRay` (0x0070B590) casts the ray
/// through the physics scene (ground.rs `cursor_hits`: `World::Raycast` 0x006497A0, mask 0x2607 and the selection
/// group, nearest the camera first by `World::CompareHitsByCameraDistance` 0x0070B1A0), the creatures' selection actors
/// and bodies merged in by distance, and the pick (0x0070EAA0) walks them ([`pick`]), `last` the id it keeps between
/// picks (+0x6E8). What is drawn plays no part: an invisible area exit (a `.phy` and no mesh) is met, and a ray between
/// an open gate's wings meets the ground behind. Each hit it walks (distance, kind, groups, owner) is also written to
/// `trace` when given: the remote control's `paragon/pick` shows them, for comparing a pick with the game's.
pub(super) fn cursor_pick(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    cast: Segment,
    last: &mut Option<u32>,
    kinds: &mut paragon_core::input::pick::RecordKinds,
    collision: &Ground,
    scene: &PickScene,
    creatures: &Creatures,
    trace: Option<&mut Vec<String>>,
) -> Picked {
    let game = |v: Vec3| crate::coords::to_game(v).to_array();
    // The cast starts at the camera's near point and runs on without a length: CastCursorRay (0x0070B590) unprojects
    // the pixel to the near and far points only to find the direction, and World::Raycast gets an origin and that
    // direction (0x0070B683). Nothing nearer than the near plane is met; beyond the far plane is.
    let Some(ray) = cast.ray() else {
        return Picked::Nothing;
    };
    let raw = collision.cursor_hits(game(ray.origin), game(*ray.direction)); // the pick that calls it at 0x0070EB21
    if let Some(trace) = trace {
        let tag = |id: u32| w.get(id).map_or_else(|| id.to_string(), |o| o.tag.clone());
        trace.extend(raw.iter().map(|(h, owner)| {
            format!(
                "{:.2} m bits0 {:#x} owner {} at {:.2},{:.2},{:.2}",
                h.distance,
                h.bits0,
                owner.map_or_else(|| "level".to_owned(), tag),
                h.point[0],
                h.point[1],
                h.point[2]
            )
        }));
        for (entity, drawn, at, v) in creatures.iter() {
            let Some(c) = active_creature(w, *drawn) else {
                continue;
            };
            let Some(model) = w.model_state(c.id) else {
                continue;
            };
            let (ps, height) = body_size(install, w.creature(c.id), model);
            let selection = (!w.creature_dead(c.id)).then(|| {
                let (a, b, radius) = selection_capsule(at.translation(), ps, height);
                (
                    "selection",
                    crate::creature::body_shapes::PosedBodyShape::Capsule { a, b, radius },
                )
            });
            let bodies = scene.body_shapes(entity).map(|b| ("bone", b));
            for (what, shape) in selection.into_iter().chain(bodies) {
                if let Some(t) = shape.ray_hit(ray.origin, *ray.direction, f32::MAX) {
                    let desc = match shape {
                        crate::creature::body_shapes::PosedBodyShape::Capsule { radius, .. } => {
                            format!("capsule r {radius:.2}")
                        }
                        crate::creature::body_shapes::PosedBodyShape::Box { half_extents, .. } => {
                            format!("box {:.2}x{:.2}x{:.2}", half_extents.x, half_extents.y, half_extents.z)
                        }
                    };
                    trace.push(format!(
                        "{t:.2} m {what} {desc} of {} (PS {ps:.2} H {height:.2}, shown {})",
                        c.tag,
                        *v != Visibility::Hidden
                    ));
                }
            }
        }
    }
    let mut hits = PickHits::new();
    for (hit, owner) in raw {
        hits.insert(Hit::of(hit.distance, hit.bits0, owner, hit.point));
    }
    for (id, distance, selection) in creature_bodies(
        w,
        |c, model| body_size(install, w.creature(c.id), model),
        |e| scene.body_shapes(e),
        |e| scene.is_faded_object(e),
        ray,
        creatures.iter(),
    ) {
        hits.insert(Hit {
            distance,
            met: Met::Object(id),
            selection,
        });
    }
    // `CCArea::RoomAt` (0x0067B3A0, the area layout's slot +8 at +0x658: `IAreaLayout::RoomAt` 0x005D1E00, read
    // 2026-11-07) of the ground's point, as `Ground::room_at` has it (placeable shapes skipped, the room list, the
    // layout chunk): its room's seen state (+0x100) 0, never seen.
    let hidden_room = |at: [f32; 3]| {
        scene.rooms.state_of(collision.room_at(at)) == Some(paragon_core::world::rooms::RoomSeen::NeverSeen)
    };
    let (skips, aim_target_type) = (scene.skips(w), scene.input.aim.aim_target_type());
    kinds.reuse(&mut hits.entries[..hits.len]);
    pick(
        hits.as_slice(),
        scene.flag_b(),
        last,
        hidden_room,
        |id| object_verdict(w, install, skips, aim_target_type, id),
        |id| !w.creature_dead(id), // slot 0x1D0 (`CCCreature::IsDead` 0x006A3660) at 0, 0x0070ECDE
    )
}

/// The game's bounded pick record buffer. Scene hits are inserted first, and ties keep insertion order.
struct PickHits {
    entries: [Hit; CURSOR_HITS],
    len: usize,
}

impl PickHits {
    fn new() -> Self {
        const EMPTY: Hit = Hit {
            distance: 0.0,
            met: Met::Other {
                owner: None,
                walkable: false,
                at: [0.0; 3],
            },
            selection: false,
        };
        Self {
            entries: [EMPTY; CURSOR_HITS],
            len: 0,
        }
    }

    fn as_slice(&self) -> &[Hit] {
        &self.entries[..self.len]
    }

    fn insert(&mut self, hit: Hit) {
        let index = self
            .as_slice()
            .partition_point(|h| h.distance.total_cmp(&hit.distance).is_le());
        if index < CURSOR_HITS {
            self.len = (self.len + 1).min(CURSOR_HITS);
            self.entries.copy_within(index..self.len - 1, index + 1);
            self.entries[index] = hit;
        }
    }
}

/// An object the pick met (0x0070EAA0; DAOLib dev/GUI.md "The slots the pick asks"):
///
/// - none by its id (`GetObjectById`): the walk ends with it, nothing picked;
/// - passed over unless its byte +0x23C is set and its slot 0x190 answers true. A placeable's +0x23C is set by
///   0x0074D8C0 (slot 0x160, through slot 0x134, 0x0074BDC0,
///   `paragon_core::world::objects::placeables::placeable_ai_update`) when its rooms are seen, and its slot 0x190
///   (0x00750ED0) is its interactive byte +0x42C with its rooms' state +0x6E4 (0x0074BDE0, the same update) 1, in view
///   (`paragon_core::world::objects::placeables::is_pickable`). A creature's +0x23C is its own (in a room under 0.7
///   dark, DAOLib dev/EFFECTS.md), here its being drawn (the bodies), and its slot 0x190 (0x006BA810) `(+0x42C &&
///   !stealth +0x7F0) || +0x4F8`. So a placeable that is not interactive is passed over, and the ray goes on through it
///   to what is behind;
/// - a creature: core's `creature_verdict` (the one selected creature passed over outside the tactical camera and an
///   aim, a dead one with no lootable body bag, one the aim at the ground refuses; else as its slot 0x194, its
///   interactive byte, answers);
/// - a placeable: picked when slot 0x194 (0x00750F90: +0x42C and not +0x6CC) answers, else nothing at all, ground
///   included. SetPlaceableState (0x0074F9D0) sets +0x6CC when 0x00695390 answers false for the new state's animation
///   and clears it when true, and the animation-done handler (0x0074D200) clears it: `Placeable::transition_playing`,
///   kept in the core and read through `paragon_core::world::objects::placeable::is_usable_now`.
fn object_verdict(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    skips: u32,
    aim_target_type: i32,
    id: u32,
) -> Verdict {
    let (Some(o), Some(standing)) = (w.get(id), w.standing(id)) else {
        return Verdict::Stop;
    };
    match o.kind {
        paragon_core::world::state::object::ObjectType::Creature => {
            creature_verdict(w, id, skips, aim_target_type, || {
                // CALL 0x006ab100 at 0x0070eca1
                crate::scripting::install_data::lootable_body_bag(w, install, id).is_some()
            })
        }
        paragon_core::world::state::object::ObjectType::Placeable => {
            // Slot 0x190 (`IsPickable` 0x00750ED0).
            if w.model_state(id).is_some_and(|m| m.shown_in_room)
                && paragon_core::world::objects::placeables::is_pickable(w.placeable(id), standing)
            {
                // Slot 0x194 (`IsUsableNow` 0x00750F90) after slot 0x190: with the transition byte (+0x6CC) set it
                // answers false and the walk ends with nothing picked.
                let usable = paragon_core::world::objects::placeable::is_usable_now(w.placeable(id), standing); // 0x00750F90, called at 0x0070ED90
                if usable { Verdict::Take } else { Verdict::Stop }
            } else {
                Verdict::Skip
            }
        }
        _ => Verdict::Stop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_nearest_hits_and_preserves_scene_and_creature_ties() {
        let mut hits = PickHits::new();
        let record = |distance, id| Hit {
            distance,
            met: Met::Object(id),
            selection: false,
        };
        for i in (0..CURSOR_HITS).rev() {
            hits.insert(record(i as f32, i as u32));
        }
        // A creature tying the last scene hit does not displace it.
        hits.insert(record((CURSOR_HITS - 1) as f32, 100));
        assert_eq!(
            hits.as_slice()[CURSOR_HITS - 1].met,
            Met::Object((CURSOR_HITS - 1) as u32)
        );
        // Two closer creature hits preserve their order behind a scene hit at the same distance.
        hits.insert(record(1.0, 101));
        hits.insert(record(1.0, 102));
        assert_eq!(hits.as_slice().len(), CURSOR_HITS);
        assert_eq!(
            hits.as_slice()[1..4],
            [record(1.0, 1), record(1.0, 101), record(1.0, 102)]
        );
        assert_eq!(hits.as_slice()[CURSOR_HITS - 1].distance, (CURSOR_HITS - 3) as f32);
    }
}
