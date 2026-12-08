//! Spatial queries and character-controller movement methods for [`Collision`].

use super::{Collision, ControllerMove, ControllerMoved, Hit, SweepHit, last_error, sys};
use crate::Result;
use std::mem::MaybeUninit;

impl Collision {
    /// Runs the unmodified SDK character controller. Other controllers use the same p0/height/radius layout as
    /// `sweep_first`. Requires exclusive access: the SDK owns a scene, controllers and their query caches.
    pub fn move_controller(&mut self, movement: ControllerMove, others: &[[f32; 5]]) -> Result<ControllerMoved> {
        let raw = sys::DlControllerMove {
            centre: movement.centre,
            radius: movement.radius,
            height: movement.height,
            motion: movement.motion,
            step: movement.step_offset,
            skin: movement.contact_offset,
            slope: movement.slope_limit,
            min_distance: movement.min_distance,
            dt: movement.elapsed,
            mask: movement.mask,
        };
        let mut moved = ControllerMoved {
            centre: movement.centre,
            flags: 0,
        };
        // SAFETY: the descriptors and output buffers live for this call, and &mut self excludes other scene access.
        let ok = unsafe {
            sys::dl_collision_controller_move(
                self.0,
                &raw,
                others.as_ptr().cast(),
                u32::try_from(others.len()).unwrap_or(u32::MAX),
                moved.centre.as_mut_ptr(),
                &mut moved.flags,
            )
        };
        if ok == 0 { Err(last_error()) } else { Ok(moved) }
    }

    /// The first room `IAreaLayout::RoomAt` (0x005D1E00) would consider at a point: a ray down from 2 m above `at`
    /// under the static geometry's mask (0x20), the first hit whose actor has a room id and whose shape is not a
    /// placeable's. None where there is none; [`Self::room_hits`] has them all, for the room list's test.
    pub fn room_at(&self, at: [f32; 3]) -> Option<i32> {
        let room = unsafe { sys::dl_collision_room_at(self.0, at.as_ptr()) };
        (room != -1).then_some(room)
    }

    /// Every room id `IAreaLayout::RoomAt` (0x005D1E00) considers at a point, in the order of its ray's hits: those
    /// whose actor has a room id (not -1) and whose shape's groups lack bit 2 (the value 4, Placeables). The engine
    /// takes the first its room list holds (`GetRoomById` 0x005CFAF0), else the layout chunk. The SDK's report order is
    /// inferred nearest first.
    pub fn room_hits(&self, at: [f32; 3]) -> Vec<i32> {
        let mut rooms = [0i32; 64];
        let n = unsafe { sys::dl_collision_room_hits(self.0, at.as_ptr(), rooms.as_mut_ptr(), rooms.len() as u32) };
        let count = (n as usize).min(rooms.len());
        rooms[..count].to_vec()
    }

    /// Whether a creature's capsule stood at `feet` overlaps a shape that `mask` meets (OverlapCapsule 0x0082EC20,
    /// DAOLib #233): vertical, of `radius`, its cylinder `height` long, its centre `centre_above` over the feet. A box,
    /// sphere or capsule is solid (a capsule wholly inside overlaps), a mesh is met by its triangles where one also
    /// meets the box OverlapCapsule asks of it (centred between the caps' centres, half sizes radius, radius and the
    /// length between them, 0x0082EDE5-0x0082EF3C; DAOLib #345).
    pub fn overlaps_capsule(&self, feet: [f32; 3], radius: f32, height: f32, centre_above: f32, mask: u32) -> bool {
        unsafe { sys::dl_collision_overlap_capsule(self.0, feet.as_ptr(), radius, height, centre_above, mask) != 0 }
    }

    /// Whether a sphere at `centre` of `radius` overlaps a shape that `mask` meets (OverlapSphere 0x0082E980): shapes
    /// as [`Self::overlaps_capsule`] takes them, a mesh by its triangles alone, with no box test.
    pub fn overlaps_sphere(&self, centre: [f32; 3], radius: f32, mask: u32) -> bool {
        unsafe { sys::dl_collision_overlap_sphere(self.0, centre.as_ptr(), radius, mask) != 0 }
    }

    /// A capsule of `radius` from `from` to `from` + (0, 0, `height`) swept along `to` - `from` against the shapes
    /// `mask` meets, as `overlaps_capsule` takes them (SweepCapsule 0x0082F600, CPU PhysX): the explore camera's pick
    /// of the hits (0x006490B0), the one nearest `from`, as its point plus its normal times the radius; none where it
    /// touches nothing.
    pub fn sweep_capsule(&self, from: [f32; 3], to: [f32; 3], radius: f32, height: f32, mask: u32) -> Option<[f32; 3]> {
        let mut centre = [0.0f32; 3];
        let met = unsafe {
            sys::dl_collision_sweep_capsule(
                self.0,
                from.as_ptr(),
                to.as_ptr(),
                radius,
                height,
                mask,
                centre.as_mut_ptr(),
            )
        };
        (met != 0).then_some(centre)
    }

    /// The earliest touch of a vertical capsule moved by `motion`: from `p0` up `height` (between its caps' centres),
    /// of `radius`, against the shapes `mask` meets (as `overlaps_capsule` takes them) and against `others`, other
    /// vertical capsules given as their p0, height and radius (`[x, y, z, height, radius]`). A character controller's
    /// sweep (native/daolib_shim.h, `dl_collision_sweep_first`), backed by CPU PhysX 5.9.1; none where it touches
    /// nothing. A touch at the start (distance 0) is no touch, as PhysX's `CollideGeoms` drops it with no overlap
    /// recovery (#246).
    pub fn sweep_first(
        &self,
        p0: [f32; 3],
        height: f32,
        radius: f32,
        motion: [f32; 3],
        mask: u32,
        others: &[[f32; 5]],
    ) -> Option<SweepHit> {
        let mut hit = MaybeUninit::<sys::DlSweepHit>::uninit();
        let met = unsafe {
            sys::dl_collision_sweep_first(
                self.0,
                p0.as_ptr(),
                height,
                radius,
                motion.as_ptr(),
                mask,
                others.as_ptr().cast(),
                u32::try_from(others.len()).unwrap_or(u32::MAX),
                hit.as_mut_ptr(),
            )
        };
        (met != 0).then(|| {
            // SAFETY: `dl_collision_sweep_first` initializes every field of `hit` before returning non-zero.
            let hit = unsafe { hit.assume_init() };
            SweepHit {
                t: hit.t,
                point: hit.point,
                normal: hit.normal,
                bits0: hit.bits0,
                other: usize::try_from(hit.other).ok(),
                starts_inside: hit.starts_inside != 0,
            }
        })
    }

    /// A sphere of `radius` at `centre` moved by `motion` against the level's static shapes alone, at every bits0, and
    /// not the placeables (an effect's physics particle collides with the statics, group 5, and nothing else: DAOLib
    /// dev/COLLISION.md section 7; `dl_collision_sweep_static`). The earliest touch past the start; a sphere already
    /// overlapping a shape at its start is a hit at t 0 with `starts_inside` and its normal up (inferred: the normal
    /// PhysX 2.8 reports for it is unread). A zero `motion` asks the overlap alone.
    pub fn sweep_static(&self, centre: [f32; 3], radius: f32, motion: [f32; 3]) -> Option<SweepHit> {
        let mut hit = MaybeUninit::<sys::DlSweepHit>::uninit();
        let met = unsafe {
            sys::dl_collision_sweep_static(self.0, centre.as_ptr(), radius, motion.as_ptr(), hit.as_mut_ptr())
        };
        (met != 0).then(|| {
            // SAFETY: `dl_collision_sweep_static` initializes every field of `hit` before returning non-zero.
            let hit = unsafe { hit.assume_init() };
            SweepHit {
                t: hit.t,
                point: hit.point,
                normal: hit.normal,
                bits0: hit.bits0,
                other: None,
                starts_inside: hit.starts_inside != 0,
            }
        })
    }

    /// The nearest shape the segment `from` to `to` meets under `mask`.
    pub fn cast(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Option<Hit> {
        let mut hit = MaybeUninit::<sys::DlCollisionHit>::uninit();
        let met = unsafe { sys::dl_collision_cast(self.0, from.as_ptr(), to.as_ptr(), mask, hit.as_mut_ptr()) };
        // SAFETY: `dl_collision_cast` initializes every field of `hit` before returning non-zero.
        (met != 0).then(|| unsafe { hit.assume_init() }.into())
    }

    /// Every hit along the segment, nearest first, up to `capacity`.
    pub fn cast_all(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize) -> Vec<Hit> {
        self.cast_all_with(from, to, mask, capacity, false)
    }

    /// [`Collision::cast_all`] without the hits on a triangle's back: a mesh shape is single-sided to a ray and a solid
    /// is hit from outside only, so a ray starting inside a volume meets none of its faces (the cursor's ray; inferred,
    /// PhysX 2.8's NX_MESH_DOUBLE_SIDED off).
    pub fn cast_all_front(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize) -> Vec<Hit> {
        self.cast_all_with(from, to, mask, capacity, true)
    }

    fn cast_all_with(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize, front: bool) -> Vec<Hit> {
        const STACK_HITS: usize = 64;
        if capacity == 0 {
            return Vec::new();
        }
        let cast = if front {
            sys::dl_collision_cast_all_front
        } else {
            sys::dl_collision_cast_all
        };
        let cap = u32::try_from(capacity).unwrap_or(u32::MAX);
        if capacity <= STACK_HITS {
            let mut hits = [MaybeUninit::<sys::DlCollisionHit>::uninit(); STACK_HITS];
            // SAFETY: `cast` initializes the first `n <= capacity <= STACK_HITS` elements of `hits`.
            let n = unsafe { cast(self.0, from.as_ptr(), to.as_ptr(), mask, hits.as_mut_ptr().cast(), cap) };
            let count = (n as usize).min(capacity);
            return hits[..count]
                .iter()
                .map(|slot| Hit::from(unsafe { slot.assume_init() }))
                .collect();
        }
        let mut hits: Vec<sys::DlCollisionHit> = Vec::with_capacity(capacity);
        // SAFETY: `hits` has capacity for `capacity` elements; `cast` initializes the first `n <= capacity` elements.
        let n = unsafe { cast(self.0, from.as_ptr(), to.as_ptr(), mask, hits.as_mut_ptr(), cap) };
        let count = (n as usize).min(capacity);
        // SAFETY: the first `count` elements were initialized by `cast`.
        unsafe { hits.set_len(count) };
        hits.into_iter().map(Hit::from).collect()
    }
}
