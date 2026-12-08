//! Areas of effect (#322): `CCAreaOfEffectObject`, made by an EFFECT_TYPE_AOE's apply, its shape from `persistent.gda`,
//! its scan listing the creatures inside (their +0xBA8) and sending ENTER and EXIT to its own script, its first
//! heartbeat and its end. Read in the GOG exe with Ghidra's decompiler (DAOLib dev/script_commands/aoe.md has the
//! layout and the first reading; the addresses below are GOG's). Each rule cites its address; the eight #322
//! left were read on 2026-10-30 (DAOParagonEngine #169).

use crate::game::Game;
use crate::game::combat::run_object_event;
use crate::game::effects::EffectData;
use crate::game::effects::life;
use crate::game::effects::life::Notify;
use crate::game::effects::visuals;
use crate::game::party::follow;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::events;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::area_index;
use crate::world::destroy;
use crate::world::game::Data;
use crate::world::interact;
use crate::world::objects::trigger::TriggerOutline;
use crate::world::state::effects_holder::Effects;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use bevy_ecs::entity::Entity;
use bevy_ecs::query::With;
use bevy_ecs::world::EntityRef;

/// m2da_base's `VFX PERSISTENT`, `persistent.gda`: an area's shape by its row.
const TABLE_PERSISTENT: i32 = 96;

/// events_h's `EVENT_TYPE_ENTER`, `EVENT_TYPE_EXIT`, `EVENT_TYPE_AOE_HEARTBEAT`.
pub(crate) const ENTER: i32 = crate::scripting::event_types::region::ENTER;
pub(crate) const EXIT: i32 = crate::scripting::event_types::region::EXIT;
pub(crate) const HEARTBEAT: i32 = crate::scripting::event_types::heartbeat::KIND;

/// script.ldf's `EFFECT_DURATION_TYPE_PERMANENT` (the timed one is `crate::game::effects::DURATION_TEMPORARY`).
const PERMANENT: i32 = 3;

/// Internal typed view of [`AoeData::shape`] (`'S'` sphere, `'R'` rectangle, `0` none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AoeShape {
    None,
    Sphere,
    Rectangle,
}

impl AoeShape {
    fn from_byte(byte: u8) -> Self {
        match byte {
            b'S' => Self::Sphere,
            b'R' => Self::Rectangle,
            _ => Self::None,
        }
    }
}

/// An area of effect's own values, by the exe's offsets (aoe.md "Layout"; its save 0x007E4C70 writes them).
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
pub struct AoeData {
    /// Its row of `persistent.gda` (+0x4CC).
    pub row: i32,
    /// 'S' a sphere, 'R' a rectangle, 0 none (+0x483).
    pub shape: u8,
    /// +0x468, +0x46C, +0x470.
    pub radius: f32,
    pub width: f32,
    pub length: f32,
    /// Its creator (+0x4AC): the effect's, none where that is not a `CCObject` (an area).
    pub creator: u32,
    /// Its own duration (+0x4B8, milliseconds left) and duration type (+0x4BC): the constructor's 0 and PERMANENT
    /// (0x007E5F10), which the apply does not change (0x007A0230 writes neither), so only a load gives it a TEMPORARY
    /// one; an applied area ends with its effect.
    pub duration_ms: u32,
    pub duration_type: i32,
    /// The effect's ability (+0x4D4).
    pub ability: i32,
    /// GetAOEFlags and SetAOEFlags' word (+0x4DC).
    pub flags: i32,
    /// Applied at a location (+0x4A4): 1 at a location, 0 on an object.
    pub stationary: bool,
    /// Its placing at its owner pending (+0x4C4, saved as 16611): 0 from the constructor and the apply; set by slot 87
    /// (0x007E6410, which also lists it among the creature's own, +0xB98) for an owner that is a creature; the update
    /// (0x007E4AF0) then places it at the owner's area and position and clears it (`update_areas_of_effect`).
    pub linked: bool,
    /// The rectangle's four corners in the area's axes, laid by the add to the area (+0x4C8, 0x007E60D0) and not again:
    /// the containment test reads them where they were laid, though the area of effect has been moved since
    /// ([`Self::place_corners`]).
    pub corners: [Vec2; 4],
    /// What holds its effect and what it is attached to: one field, +0x118 (read: the event-11 handler 0x007E4A50, the
    /// update 0x007E4AF0, slot 87 0x007E6410, the re-attach 0x007E5D80 and the attach 0x007E64D0, which writes it, all
    /// use +0x118; the decompiler's `offset_0x114`, which DAOLib's aoe.md copies, is the same word, its member offsets
    /// being 4 short; only the older save format's `LinkedToObject` is read into it, by the load 0x007E5060). The area
    /// for one at a location, else the object. A new-format load does not give it back: the owner's effect, applied
    /// again, attaches it where it is still -1 (0x007A0230 at 0x007A0360, `update_areas_of_effect`).
    pub owner: u32,
    /// The id of the effect that made it (+0x49C), -1 for none.
    pub effect: i32,
    /// Its first heartbeat still to run (+0x4D8, 1 from the constructor).
    pub heartbeat_pending: bool,
}

impl Default for AoeData {
    /// The constructor's (0x007E5F10): no shape, creator -1, PERMANENT, effect -1, the first heartbeat pending.
    fn default() -> Self {
        Self {
            row: 0,
            shape: 0,
            radius: 0.0,
            width: 0.0,
            length: 0.0,
            creator: OBJECT_INVALID,
            duration_ms: 0,
            duration_type: PERMANENT,
            ability: 0,
            flags: 0,
            stationary: false,
            linked: false,
            corners: [Vec2::ZERO; 4],
            owner: OBJECT_INVALID,
            effect: -1,
            heartbeat_pending: true,
        }
    }
}

impl AoeData {
    fn shape_kind(&self) -> AoeShape {
        AoeShape::from_byte(self.shape)
    }

    /// Its shape from its row (0x007E4DA0 with 0x007E4920): `Shape` "C" a sphere of `Radius`; "R" a rectangle of
    /// `Width` and `Length` ([`Self::set_shape`]); anything else no shape. With it the row's `Label` (the column of
    /// hash 0xB49CA166), which 0x007E4DA0 makes the area of effect's tag: 0x00696590 is the tag's setter, the one
    /// ScriptCommand::SETTAG (0x006693E0, at 0x006694EB) calls between taking the object out of the module's tag index
    /// and putting it back, and the one the object's load (CCObject vfunction35, at 0x0069939D) calls with field 16222
    /// after reading the event script (16221) into +0x26C. Seen in the running game (2026-10-30): GetTag of a bdn210
    /// floor plate's area of effect answers AOE_PRESSURE_PLATE_SQR_DWF, row 10's Label, before and after a load.
    fn shaped(data: &dyn Data, row: i32) -> (Self, String) {
        let mut a = Self { row, ..Self::default() };
        let d = data;
        let float = |column| d.m2da_float(TABLE_PERSISTENT, column, row, "").unwrap_or(0.0);
        match d.m2da_string(TABLE_PERSISTENT, "Shape", row, "").as_deref() {
            Some("C") => {
                a.shape = b'S';
                a.radius = float("Radius");
            }
            Some("R") => {
                a.shape = b'R';
                a.width = float("Width");
                a.length = float("Length");
            }
            _ => {}
        }
        a.set_shape();
        let tag = d.m2da_string(TABLE_PERSISTENT, "Label", row, "").unwrap_or_default();
        (a, tag)
    }

    /// Its shape set (0x007E4920), as its row's read and its load do: a rectangle's radius its half diagonal (read in
    /// the x87 listing, whose argument the decompiler loses: hw = 0.5 * width and hl = 0.5 * length, each stored as a
    /// float (0.5 is the double at 0x00AE70F8), then `_CIsqrt` of hw * hw + hl * hl); a sphere's as it is.
    pub fn set_shape(&mut self) {
        if self.shape_kind() == AoeShape::Rectangle {
            let (hw, hl) = (0.5 * self.width, 0.5 * self.length);
            self.radius = (hw * hw + hl * hl).sqrt();
        }
    }

    /// The rectangle's corners laid where it is added to its area (slot 62, 0x007E60D0 through 0x007E4730, read): each
    /// the centre plus the rotation (the one taking +y to the orientation vector, 0x004EDF80; the orientation (-sin a,
    /// cos a, 0) is [`crate::game::party::follow::forward`]) of the local vector (length / 2, width / 2, 0), then
    /// (length / 2, -width / 2, 0), (-length / 2, -width / 2, 0) and (-length / 2, width / 2, 0). So the length lies
    /// across the facing, to its right (the local x, (cos a, sin a)), and the width along it (the local y). Only a
    /// rectangle with its corners (+0x4C8) is laid.
    pub fn place_corners(&mut self, centre: Vec3, facing: f32) {
        if self.shape_kind() != AoeShape::Rectangle {
            return;
        }
        let Vec2 { x: fx, y: fy } = follow::forward(facing);
        let (l, w) = (self.length * 0.5, self.width * 0.5);
        let corner = |x: f32, y: f32| Vec2::new(centre.x + fy * x + fx * y, centre.y - fx * x + fy * y);
        self.corners = [corner(l, w), corner(l, -w), corner(-l, -w), corner(-l, w)];
    }

    /// Whether a point is inside: slot 97, 0x007E4810. Within the 3D radius of the centre (its position now) first;
    /// then a sphere is, and a rectangle is when the point is on the inner side of its four edges (the 2D cross
    /// product of each corner to the next with the point not above 0), the corners where [`Self::place_corners`] laid
    /// them; no shape never.
    pub fn contains(&self, centre: Vec3, at: Vec3) -> bool {
        let d = [at.x - centre.x, at.y - centre.y, at.z - centre.z];
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > self.radius * self.radius {
            return false;
        }
        match self.shape_kind() {
            AoeShape::Sphere => true,
            AoeShape::Rectangle => (0..4).all(|i| {
                let (p, q) = (self.corners[i], self.corners[(i + 1) % 4]);
                (at.y - p.y) * (q.x - p.x) - (q.y - p.y) * (at.x - p.x) <= 0.0
            }),
            AoeShape::None => false,
        }
    }
}

/// The top of the segment's share: the double 1.0 at 0x00ADE218 (`FCOM` at 0x004EEE5F).
const SHARE_MAX: f32 = 1.0;
/// The bottom of the segment's share: the double 0.0 at 0x00ADE210 (`FCOM` at 0x004EEE78).
const SHARE_MIN: f32 = 0.0;

/// The point of the segment from `a` to `b` nearest `p`: `Geometry::NearestPointOnSegment` (0x004EED50). `a` where the
/// two are equal in x, y and z (`Vector3::Equals` 0x004D4EB0, exact; a NaN is never equal), else `a` + t * (`b` - `a`)
/// with t = (`p` - `a`) . (`b` - `a`) / |`b` - `a`|², 0 where that length is 0 (the `FUCOM` at 0x004EEE1C; a NaN
/// divides), over 1 taken as 1 and under 0 as 0 (a NaN kept).
fn nearest_point_on_segment(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    if a == b {
        return a;
    }
    let (Vec3 { x: ax, y: ay, z: az }, Vec3 { x: bx, y: by, z: bz }, Vec3 { x: px, y: py, z: pz }) = (a, b, p);
    // b - a by SUBPS (0x004EEDC0).
    let (abx, aby, abz) = (bx - ax, by - ay, bz - az);
    let wide = |v: f32| f64::from(v);
    // Each square stored as a float (0x004EEDE8, 0x004EEDF6, 0x004EEE06), summed y² + x² then + z² on the x87 stack and
    // stored (0x004EEE12): the sums wider than a float, done in f64 here.
    let square = |v: f32| wide(v * v);
    let len2 = ((square(aby) + square(abx)) + square(abz)) as f32;
    let t = if len2 == 0.0 {
        len2
    } else {
        // p - a by SUBPS (0x004EEE31).
        let (apx, apy, apz) = (px - ax, py - ay, pz - az);
        // The products and sums kept on the x87 stack, the dot stored as a float (0x004EEE4F), then divided
        // (0x004EEE53).
        let dot = (wide(apy) * wide(aby) + wide(abx) * wide(apx) + wide(abz) * wide(apz)) as f32;
        dot / len2
    };
    // Over 1 taken as 1 (0x004EEE5F), under 0 as 0 (0x004EEE78); a NaN fails both compares and is kept, as clamp keeps
    // it.
    let t = t.clamp(SHARE_MIN, SHARE_MAX);
    // Each t * (b - a) stored as a float (0x004EEE9E-0x004EEEAE), added to `a` by ADDPS (0x004EEEB7).
    Vec3::new(ax + t * abx, ay + t * aby, az + t * abz)
}

/// Whether the creature is listed in the area of effect or trigger (IsInAOE, 0x006AE2B0 on its +0xBA8).
pub(crate) fn listed(world: &World, creature: u32, region: u32) -> bool {
    world.creature(creature).is_some_and(|c| c.regions.contains(&region))
}

/// GetCreaturesInAOE (337, `GetObjectsInAreaOrAOE` 0x00672CC0 → 0x007E5E60): the area's creatures (its +0x680 list)
/// listed in the area of effect; none for an id that is not one. In the list's own order, the order the creatures
/// joined the area (`AddToObjectLists` 0x00682450 adds a creature, type 6, 7 or 9, to it by 0x00682420, a push where
/// absent: the call at 0x0068243f; the type switch of 0x00682450 reaches it at 0x00682480; the walk by index at
/// 0x007E5E90, `GetCreaturesInside` 0x007E5E60, called at 0x00672DF9): [`World::mobile_objects`].
pub(crate) fn creatures_in(world: &World, aoe: u32) -> Vec<u32> {
    let Some(area) = world.aoe(aoe).and(world.place(aoe)).map(|o| o.area) else {
        return Vec::new();
    };
    world
        .mobile_objects(area)
        .iter()
        .copied()
        .filter(|&c| listed(world, c, aoe))
        .collect()
}

fn list_in(world: &mut World, creature: u32, region: u32, listed: bool) {
    if let Some(c) = world.creature_mut(creature) {
        c.regions.retain(|&x| x != region);
        if listed {
            c.regions.push(region);
        }
    }
}

/// Whether an area of effect's ENTER is withheld from the creature (0x006A2960): in a conversation (the game mode's
/// +0x5C is 4) for a creature `GameModeDialog::IsParticipant` (0x0068CC30, [`World::is_participant`]) names, the
/// running conversation's ones (DAOLib dev/PARTY.md: the creature update skips the same ones). It is listed all the
/// same.
fn enter_withheld(world: &World, creature: u32) -> bool {
    world.game_mode_controller().mode() == GameMode::Dialog && world.is_participant(creature)
}

/// ENTER or EXIT to an area of effect's or a trigger's own script (`CCObject` slot 96, 0x00698850; their +0x17C, the
/// AOE's stub 0x007E4A30 and the trigger's 0x00799850): its target the creature, object 0 the area of effect or
/// trigger; for an area of effect its creator the area's creator (+0x4AC) and int 0 its ability (+0x4D4), for a
/// trigger its creator the creature and int 0 0 (DAOLib dev/AUDIO.md: then its slot +0x1E4 or +0x1E8, which only the
/// audio triggers act on). None where the object has switched the type off (0x00698490, +0x28C), or is not there, or
/// while its area is being built from the save tree (the area's +0x234, tested first at 0x00698850:
/// [`crate::save::marks::SaveMarks::built_from_tree`]): the creature is listed in it all the same, in silence.
fn region_event(world: &World, region: u32, enter: bool, creature: u32) -> Option<EventData> {
    world.get(region)?;
    let place = world.place(region)?;
    if world.save_marks().built_from_tree(place.area) {
        return None;
    }
    let kind = if enter { ENTER } else { EXIT };
    if events::gated(world, region, kind) {
        return None;
    }
    let (creator, ability) = match world.aoe(region) {
        Some(a) => (a.creator, a.ability),
        None => (creature, 0),
    };
    Some(crate::scripting::event_types::region::region(
        kind, creator, creature, ability, region,
    ))
}

/// The event queued through `AIMaster::AddEventDeltaTime(0, 0, creature, region, 10, event)` (bNow 0, the scan's and
/// the creature side's).
fn queue_region_event(world: &mut World, region: u32, enter: bool, creature: u32) {
    if let Some(event) = region_event(world, region, enter, creature) {
        world.add_event_now(region, event);
    }
}

/// The areas of effect and triggers a creature stands in (0x0073EFE0 over the area's +0x1C0 vector): every area of
/// effect of its area and every trigger of `World::trigger_outline` (the area's script triggers the host walks;
/// `CCTrigger::SetLocation` 0x0079B6B0 leaves the reverb and volume ones off +0x1C0, DAOLib dev/AUDIO.md) whose
/// containment (+0x180) holds for its position as a point: an area of effect's in 3D ([`AoeData::contains`]), a
/// trigger's in x and y by its outline (0x00799130, an even-odd crossing count:
/// [`crate::world::interact::contains_point`]). No active test on either. In the order of the area's vector
/// (`GetAreasOfEffectAffecting` 0x0073EFE0 walks +0x1C0 from its first, 0x0073F000), which is the order its members
/// were pushed: an area of effect as it joins its area (0x007E63C6, unless already in it) and a trigger as it is placed
/// in it (`CCTrigger::SetLocation` 0x0079B6B0 at 0x0079B716), each with its entry into the area's objects, so the
/// area's static objects in the order they entered ([`crate::world::area_objects::Area::statics`]) give it: one that
/// left the area and came back is the latest, whatever its id. Empty for a creature with no area, not active (slot
/// 0x6C, 0x00699FA0) or dead (slot 0x1D0).
pub fn regions_at(world: &World, creature: u32) -> Vec<u32> {
    let mut regions = Vec::new();
    regions_among(world, creature, &region_candidates(world), &mut regions);
    regions
}

/// The regions that could hold a creature: every area of effect and every trigger walked, whatever their area.
fn region_candidates(world: &World) -> Vec<(u32, Entity)> {
    let mut candidates = Vec::new();
    fill_region_candidates(world, &mut candidates);
    candidates.sort_unstable_by_key(|&(id, _)| id);
    candidates
}

fn fill_region_candidates(world: &World, candidates: &mut Vec<(u32, Entity)>) {
    let ecs = world.ecs();
    candidates.clear();
    // Query each component separately: either type may not have been registered in this world yet.
    if let Some(mut query) = ecs.try_query::<(Entity, &ObjectId, &Object, &AoeData)>() {
        candidates.extend(query.iter(ecs).map(|(entity, id, ..)| (id.0, entity)));
    }
    if let Some(mut query) = ecs.try_query::<(EntityRef, &ObjectId, &Object, &TriggerOutline)>() {
        candidates.extend(
            query
                .iter(ecs)
                .filter(|(entity, _, object, _)| object.kind == ObjectType::Trigger && !entity.contains::<AoeData>())
                .map(|(entity, id, ..)| (id.0, entity.id())),
        );
    }
}

/// [`regions_at`] among `candidates` only: those of the world that may be regions.
fn regions_among(world: &World, creature: u32, candidates: &[(u32, Entity)], set: &mut Vec<u32>) {
    set.clear();
    let (Some(_), Some(c_place)) = (world.get(creature), world.place(creature)) else {
        return;
    };
    if world.get(c_place.area).is_none()
        || !world
            .activity(creature)
            .is_some_and(crate::world::state::activity::Activity::is_active)
        || world.creature_dead(creature)
    {
        return;
    }
    let at = c_place.position;
    let ecs = world.ecs();
    let Some(mut query) = ecs.try_query::<(EntityRef, &Object, &Place)>() else {
        return;
    };
    set.extend(candidates.iter().filter_map(|&(id, entity)| {
        let (entity, object, place) = query.get(ecs, entity).ok()?;
        (place.area == c_place.area
            && match entity.get::<AoeData>() {
                Some(a) => a.contains(place.position, at),
                None => {
                    object.kind == ObjectType::Trigger
                        && entity
                            .get::<TriggerOutline>()
                            .is_some_and(|outline| interact::contains_point(Vec2::new(at.x, at.y), &outline.0))
                }
            })
        .then_some(id)
    }));
    if set.len() > 1 {
        // The area's own order; one the area does not list (none is made so) after those it does, by id.
        let listed = world.area_lists(c_place.area).map_or(&[][..], |a| a.statics());
        set.sort_unstable_by_key(|id| {
            listed
                .iter()
                .position(|s| s == id)
                .map_or((1, *id as usize), |at| (0, at))
        });
    }
}

/// The areas of effect a creature holds (its list +0xB9C, which `ReattachAreasOfEffect` 0x006B3070 carries with it):
/// those whose owner it is, in id order (the attach order is not kept, and shows only in which of two scans of one
/// centre runs first).
pub(crate) fn owned_areas_of_effect(world: &World, creature: u32) -> Vec<u32> {
    let ecs = world.ecs();
    let Some(mut query) = ecs.try_query::<(&ObjectId, &AoeData)>() else {
        return Vec::new();
    };
    let mut owned: Vec<u32> = query
        .iter(ecs)
        .filter(|(_, aoe)| aoe.owner == creature)
        .map(|(id, _)| id.0)
        .collect();
    owned.sort_unstable();
    owned
}

/// `CCAreaOfEffectObject::AttachToObject` (0x007E64D0): the area of effect attached to `owner`, as the effect's apply
/// does on making it (0x007A0430) and on finding one a load left without an owner (0x007A0370). The old owner's lists
/// and the new one's are derived from the one link (+0x118, written whatever the owner is: 0x007E65FD, 0x007E6610,
/// 0x007E661F): the old one's `VectorRemoveValue` on +0xB98 (0x007E6533) and `RemoveAttachedObject` (0x006983D0) are
/// its leaving the old owner, and the new one's push on +0xB98 where absent (0x007E65B8) and `AddAttachedObject`
/// (0x00698C70) its being the new owner's: [`owned_areas_of_effect`], [`move_linked_objects`]. Both are reached through
/// the object's creature cast (slot 0x10, 0x007E6512 and 0x007E657F), so only a creature holds it on those lists. In
/// the loading mode (`GetGameMode` 9, 0x007E65D7) the new owner, a creature, also has the area of effect's id on its
/// regions (+0xBA8, `FindOrAppend` 0x0076B540 at 0x007E65F3) where absent: it counts as inside with no ENTER sent, the
/// join's scan finding it listed already.
pub(crate) fn attach_to_object(world: &mut World, aoe: u32, owner: u32) {
    let loading = world.game_mode_controller().mode() == GameMode::Loading;
    if loading
        && let Some(c) = world.creature_mut(owner)
        && !c.regions.contains(&aoe)
    {
        c.regions.push(aoe);
    }
    if let Some(a) = world.aoe_mut(aoe) {
        a.owner = owner; // 0x007E65FD, 0x007E6610, 0x007E661F
    }
}

/// The areas-of-effect steps of `CCCreature::RemoveFromArea` (slot 0xFC, 0x006B6E60): `ReattachAreasOfEffect`
/// (0x006B3070) with a zero vector and the area id -1 (CALL 0x006B6ED2), which finds no area (`GetAreaById` none), so
/// carries nothing and only diffs the creature's regions against an empty set when it held any (0x006B31AB;
/// [`enter_regions`]: EXIT to each), then slot 0xFC of each area of effect it holds (+0xB9C; the loop at 0x006B6EE0,
/// CALL EAX at 0x006B6F32, slot 0xFC of `CCAreaOfEffectObject`'s vftable 0x00B23854 being [`remove_from_area`],
/// 0x007E5670: EXIT now to those listed and inside), in id order as
/// [`carry_attached`](crate::game::combat::aoe::carry_attached) takes them.
pub(crate) fn leave_areas_of_effect(game: &mut Game<'_>, creature: u32) {
    if game.world.creature(creature).is_some_and(|c| !c.regions.is_empty()) {
        enter_regions(game.world, creature, Vec::new());
    }
    for aoe in owned_areas_of_effect(game.world, creature) {
        remove_from_area(game, aoe);
    }
}

/// A creature's regions set to `set` (0x006AE100, from 0x006B2F70 and 0x006B3070): each id of its +0xBA8 not in the set
/// sent EXIT, then each of the set not in it sent ENTER (an area of effect's withheld in a conversation:
/// [`enter_withheld`]), both queued. One no longer there is dropped silently (GetObjectById answers none). +0xBA8
/// becomes the set only where one of them was raised (`UpdateTriggerSet` answers whether it called a region's slot
/// +0x17C, and `RefreshTriggerMembership` 0x006B2F70 stores the set only on that answer, `cmp al, 1` at 0x006B302D): an
/// ENTER withheld, or a region gone, with nothing else changed leaves the set as it was, so the ENTER is tried again at
/// the next refresh.
pub fn enter_regions(world: &mut World, creature: u32, mut set: Vec<u32>) {
    update_regions(world, creature, &mut set);
}

fn update_regions(world: &mut World, creature: u32, set: &mut Vec<u32>) {
    let Some(count) = world.creature(creature).map(|c| c.regions.len()) else {
        return;
    };
    let mut raised = false;
    // Queuing events leaves the creature's regions available for the rest of the diff.
    for i in 0..count {
        let region = world.creature(creature).unwrap().regions[i];
        if !set.contains(&region) && world.get(region).is_some() {
            queue_region_event(world, region, false, creature);
            raised = true;
        }
    }
    for &region in set.iter() {
        if listed(world, creature, region) {
            continue;
        }
        let Some(aoe) = world.get(region).map(|_| world.aoe(region).is_some()) else {
            continue;
        };
        if !(aoe && enter_withheld(world, creature)) {
            queue_region_event(world, region, true, creature);
            raised = true;
        }
    }
    if raised && let Some(c) = world.creature_mut(creature) {
        std::mem::swap(&mut c.regions, set);
    }
}

/// `CCCreature::RefreshTriggerMembership` (0x006B2F70) at the creature's position: nothing for a creature with no area;
/// else the regions it stands in ([`regions_at`] over the area's script triggers the host gave,
/// `World::trigger_outline`; none where it is not active or is dead) diffed with its +0xBA8 ([`enter_regions`]), where
/// either is not empty.
pub fn refresh_trigger_membership(world: &mut World, creature: u32) {
    let (Some(_), Some(c_place)) = (world.get(creature), world.place(creature)) else {
        return;
    };
    if world.get(c_place.area).is_none() {
        return;
    }
    let mut scratch = take_region_scratch(world);
    fill_region_candidates(world, &mut scratch.candidates);
    regions_among(world, creature, &scratch.candidates, &mut scratch.membership);
    update_regions(world, creature, &mut scratch.membership);
    world.ecs_mut().insert_resource(scratch);
}

/// A creature's position set (`OnPositionChanged`, called by `SetPosition(p, 0)`): where the second argument is 0 the
/// creature's regions are refreshed inside the call, so a script that reads `IsInTrigger` straight after `SetPosition`
/// sees the new set and the EXIT and ENTER are queued by then. Before that, for any kind of object,
/// `CCObject::OnPositionChanged` (0x00697AE0, which each kind's own runs: CCCreature 0x006B5EF0, CCPlaceable
/// 0x0074BB70, CCSoundObject 0x007C2010, CCAreaOfEffectObject 0x007E64A0) takes the areas of effect attached to it to
/// its new place inside the call ([`move_linked_objects`], CALL at 0x00697AE3); a placeable's does not follow it, as no
/// list but a creature's holds any (`AttachToObject` 0x007E64D0). The rest of it is kept elsewhere: the area's list by
/// x (`ResortObjectByX` 0x0067F660, the CALL at 0x00697B0C, only where `CCObject::Area` finds one) is
/// [`crate::world::World::objects_by_x`], built from the current positions; the model's place (`AnimBase::SetPosition`
/// 0x00A5CD50) is the host's; the x and y attributes (+0x88, +0x98) are `Place::position` itself.
///
/// `left` is the place the object was at before the move (`SetPosition` pushes it to slot 31, 0x00695540). For an area
/// of effect, `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0) runs the base and then, where the object's area id
/// (+0x254) is not -1 (the `JZ` at 0x007E64BA), its enter and exit scan (`ScanCreatures` 0x007E5950, CALL at
/// 0x007E64C6) from its current centre (+0x120, pushed at 0x007E64C3) with the centre it left as the override:
/// [`scan_area_of_effect`]. The scan's own test for no area (`GetArea` null, 0x007E5977) covers the gate.
pub(crate) fn position_set(world: &mut World, object: u32, left: Vec3) {
    move_linked_objects(world, object); // CALL 0x006969F0 at 0x00697AE3
    match world
        .get(object)
        .zip(world.place(object))
        .map(|(o, place)| (o.kind, place.position))
    {
        Some((ObjectType::Creature, _)) => {
            refresh_trigger_membership(world, object); // CALL 0x006B2F70 at 0x006B610A, the end of OnPositionChanged
        }
        Some((ObjectType::AreaOfEffect, at)) => {
            scan_area_of_effect(world, object, Some(at), Some(left)); // CALL 0x007E5950 at 0x007E64C6
        }
        _ => {}
    }
}

/// `CCObject::SetPosition(aoe, at, false)` (0x00695540) of an area of effect: nothing where it stands at `at`
/// already, else its position set and its own scan run with the centre it is at and the one it left (slot 31).
fn set_position(world: &mut World, aoe: u32, at: Vec3) {
    if let Some(left) = world.place(aoe).map(|o| o.position).filter(|&p| p != at) {
        if let Some(o) = world.place_mut(aoe) {
            o.position = at;
        }
        scan_area_of_effect(world, aoe, Some(at), Some(left)); // the current centre and the one it left
    }
}

/// `CCObject::MoveLinkedObjects` (0x006969F0), which `CCObject::OnPositionChanged` (0x00697AE0) calls first of all
/// (CALL at 0x00697AE3) for every position change of an object (a creature's walking included, 0x006B5EF0 calls it
/// through the base): each area of effect attached to `owner` (the exe's id vector at +0x10C, in attach order) is set
/// to the owner's position (`SetPosition(linked, owner + 0x120, false)`, CALL 0x00696A4C). The attachment is the area
/// of effect's `owner` link (the exe's list is derived from it, `RemoveAttachedObject` 0x006983D0), taken in id order:
/// the attach order is not kept, and the order shows only in which of two scans of one centre runs first. The host
/// reports a position by its frame's diff, as [`creatures_moved`] does for the regions: an owner that has not moved
/// moves none of its area of effect, since `SetPosition` does nothing for a place it holds already. Only a creature's
/// list holds any: its one filler, `AddAttachedObject` (0x00698C70), is reached from `AttachToObject` (0x007E64D0)
/// through the owner's creature cast and from slot 87 (0x007E6410) for a creature owner, so a placeable or an area
/// moves none.
pub(crate) fn move_linked_objects(world: &mut World, owner: u32) {
    let Some(at) = creature_position(world, owner) else {
        return;
    };
    for aoe in owned_areas_of_effect(world, owner) {
        set_position(world, aoe, at); // CALL 0x00695540 at 0x00696A4C
    }
}

fn creature_position(world: &World, creature: u32) -> Option<Vec3> {
    world
        .get(creature)
        .filter(|o| o.kind == ObjectType::Creature)
        .and(world.place(creature))
        .map(|o| o.position)
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct RegionScratch {
    creatures: Vec<u32>,
    candidates: Vec<(u32, Entity)>,
    membership: Vec<u32>,
    attached: Vec<(u32, u32)>,
}

fn take_region_scratch(world: &mut World) -> RegionScratch {
    std::mem::take(world.ecs_mut().get_resource_or_init::<RegionScratch>().into_inner())
}

/// The creatures' own crossings, each frame: [`enter_regions`] with [`regions_at`] for every creature. The engine diffs
/// a creature's regions where its position changes (`SetPosition` 0x006B5EF0, every frame it moved), where it goes
/// active or inactive (0x006B5D90), revives or dies (0x006BC4B0, slot 0x78 0x006B3620), joins or leaves an area or
/// jumps (0x006B3070), and as it is destroyed (an empty set: `World::destroy`) (DAOLib dev/script_commands/aoe.md, "A
/// creature walking in"); between those its position and state stand, and an area of effect that moves or joins scans
/// for itself, so the diff of every creature each frame finds what those calls find. The triggers are those the host
/// gave the world (`World::trigger_outline`), with their outlines.
pub fn creatures_moved(world: &mut World) {
    let mut scratch = take_region_scratch(world);
    let ecs = world.ecs();
    if let Some(mut query) = ecs.try_query::<(&ObjectId, &Object)>() {
        scratch.creatures.extend(
            query
                .iter(ecs)
                .filter(|(_, object)| object.kind == ObjectType::Creature)
                .map(|(id, _)| id.0),
        );
    }
    refresh_regions(world, &mut scratch);
    scratch.creatures.clear();
    world.ecs_mut().insert_resource(scratch);
}

/// [`creatures_moved`] for `creatures` alone, in id order: each one's regions diffed against those it stands in. A
/// save's load runs it while the areas' built-from-the-tree words are set, so the creatures it placed are listed in the
/// regions they stand in with no ENTER ([`crate::save::game_load`]).
pub fn regions_found_again(world: &mut World, mut creatures: Vec<u32>) {
    let mut scratch = take_region_scratch(world);
    std::mem::swap(&mut scratch.creatures, &mut creatures);
    refresh_regions(world, &mut scratch);
    scratch.creatures = creatures;
    world.ecs_mut().insert_resource(scratch);
}

fn refresh_regions(world: &mut World, scratch: &mut RegionScratch) {
    scratch.creatures.sort_unstable();
    // These scans only queue events, so their region candidates and owner links stay valid for the whole pass.
    fill_region_candidates(world, &mut scratch.candidates);
    scratch.attached.clear();
    let ecs = world.ecs();
    if let Some(mut query) = ecs.try_query::<(&ObjectId, &AoeData)>() {
        scratch
            .attached
            .extend(query.iter(ecs).map(|(id, aoe)| (aoe.owner, id.0)));
    }
    scratch.attached.sort_unstable();
    for &creature in &scratch.creatures {
        // OnPositionChanged moves the owner's effects before checking its own crossings.
        let first = scratch.attached.partition_point(|&(owner, _)| owner < creature);
        if scratch.attached.get(first).is_some_and(|&(owner, _)| owner == creature)
            && let Some(at) = creature_position(world, creature)
        {
            for &(_, aoe) in scratch.attached[first..]
                .iter()
                .take_while(|&&(owner, _)| owner == creature)
            {
                set_position(world, aoe, at);
            }
        }
        regions_among(world, creature, &scratch.candidates, &mut scratch.membership);
        let same = world.creature(creature).is_some_and(|c| {
            c.regions.len() == scratch.membership.len() && scratch.membership.iter().all(|r| c.regions.contains(r))
        });
        if !same {
            update_regions(world, creature, &mut scratch.membership);
        }
    }
}

/// `CCAreaOfEffectObject::ReadFields` (0x007E5060) as an area's load from a save reaches it:
/// `CCArea::ReadAreaEffectList` (0x0067E0D0) hands it the save's struct alone (no GFF3 struct, 0x0067E1E8), so `id` is
/// an area of effect already made and given its object's saved fields (`CCObject::LoadFromStruct` 0x00698ED0), and
/// `saved` holds its own fields as saved (16603-16611, 16750-16752). Its shape is set again (0x007E53B2..0x007E53F0,
/// [`AoeData::set_shape`]: a rectangle's radius from its width and length, a sphere's radius as saved, any other byte
/// left as it is); its first heartbeat is not to run (+0x4D8 = 0, 0x007E53F5); and its tag is its row's Label again
/// (0x007E5442 through the setter 0x00696590, then listed in the module's tag index, 0x00602650), over the tag its
/// object's fields gave it, so a tag a script set is not kept across a load; a row with no Label gives the empty tag.
///
/// Not ported: the older format's branch (0x007E50BB..0x007E5248), taken only for an area with no saved struct whose
/// `.are` has an `AreaEffectList` (0x0067E22A..0x0067E2DA). It reads `AreaEffectId`, `Shape`, `SpellLeve`, `Radius`,
/// `Length`, `Width`, `LinkedToObject`, `CreatorId`, `LastEntered`, `LastLeft`, `Duration` and `DurationType`, and
/// skips the tag block (0x007E540B). Paragon's `.are` reader keeps no such list, and no shipped `.are` is known to have
/// one.
pub fn read_fields(world: &mut World, tables: &dyn Data, id: u32, mut saved: AoeData) {
    saved.set_shape();
    saved.heartbeat_pending = false;
    let label = tables
        .m2da_string(TABLE_PERSISTENT, "Label", saved.row, "")
        .unwrap_or_default();
    if world.get(id).is_none() {
        return;
    }
    world.insert_part(id, saved);
    world.retag(id, &label);
}

/// What the apply of an area-of-effect effect did (`ApplyAreaOfEffect` 0x007A0230's answer 0, 1 or 3, which the apply
/// answers in turn: `AddEffect` 0x007A1920 marks the effect invalid on a 1). Neither a script nor a save sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AreaOfEffectApplied {
    /// The area of effect is made (0, 0x007A04E3).
    Made,
    /// The effect's area of effect was made before; its visual is started again where the holder is in an area
    /// (3, 0x007A0375).
    MadeAlready,
    /// The holder is in no area, and nothing is made: with the holder's scripts told the effect is refused (1), quiet
    /// it stands (3) (`SETZ AL; LEA EAX,[EAX+EAX+1]` at 0x007A04EC).
    NoArea(Notify),
    /// The holder is not there: the effect is refused (1, 0x007A028E).
    NoHolder,
}

impl AreaOfEffectApplied {
    /// Whether the apply refuses the effect (the exe's answer 1).
    pub(crate) fn refuses(self) -> bool {
        matches!(self, Self::NoArea(Notify::Told) | Self::NoHolder)
    }
}

/// EFFECT_TYPE_AOE's apply handler (0x007A0230, from the manager's table at 0x007A1840; DAOLib dev/COMBAT.md), the
/// effect not yet kept on `holder`. An area holder means a location: the place the effect's vector 0 and the facing its
/// vector 1; any other holder its own place and facing. The area of effect is made only once per effect (its +0x78
/// still -1; here object 0 not yet an area of effect): its creator the effect's (0x007E4720), none where that is not a
/// `CCObject`; its shape and tag from the effect's int 0 (0x007E4DA0); stationary at a location; the ability; the
/// effect's string 0, where there is one, its script (0x00651A90); attached to the holder (0x007E64D0); added to the
/// area at the place (slot 62, 0x007E60D0), whose scan lists those already inside and sends them ENTER only when the
/// holder's events byte (+4, [`Notify::Told`]) is set: the area of effect's ENTER is switched to that byte for the join
/// and put back after (0x007A0435..0x007A047D). The byte is its constructor's 1 (0x0079F460) but for the holder's bulk
/// passes over its effects (0x007A16F0, slot 7's 0x007A1710 and slot 6's 0x007A17D0, which sets it to its argument, 0
/// from every caller): an effect kept through a removal of them all (`remove_all_effects_keep`, its object 0 put back
/// to none) and applied again with them makes a new area of effect that sends no ENTER. Then the effect's id kept
/// (+0x49C) and its object 0 the area of effect. One made already is only attached again, in the area of effect's own
/// update (`Functions::attach_loaded`: only a load leaves one without an owner, 0x007A0360). "Made already" is the
/// effect still holding an id, whether or not an object of that id is still there: the exe keeps the id in its own word
/// (+0x78, saved as the effect's second resource) beside object 0 and sets the two together, here and in the remove
/// handler, so object 0 stands for both.
///
/// The area is the holder itself where it is an area (slot 8), else the area of a holder that is a `CCObject` (slot
/// 0x18, then its slot 0xA0); none for any other holder (the module) or an object in no area. `StartEffectVisual`
/// (0x0079FC10, CALLs at 0x007A0348 and 0x007A0396) runs only where there is an area, both for one made already and
/// before one is made.
///
/// The answer ([`AreaOfEffectApplied`]) is the handler's, which the apply answers (0x007A0E30) and on which `AddEffect`
/// (0x007A1920) marks the effect invalid where it refuses.
pub(crate) fn apply_area_of_effect(
    world: &mut World,
    tables: &dyn Data,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
) -> AreaOfEffectApplied {
    let (Some(h), Some(h_place)) = (world.get(holder), world.place(holder)) else {
        return AreaOfEffectApplied::NoHolder;
    };
    let at_location = h.kind == ObjectType::Area;
    let in_area = |area: u32| world.get(area).is_some_and(|a| a.kind == ObjectType::Area);
    let (area, centre, facing) = if at_location {
        let v = |i: usize| e.script.vectors().get(i).copied().unwrap_or(Vec3::ZERO);
        (Some(holder), v(0), v(1).x)
    } else if h.kind.is_object() && in_area(h_place.area) {
        (Some(h_place.area), h_place.position, h_place.facing())
    } else {
        (None, Vec3::ZERO, 0.0)
    };
    // The test is the effect's own word alone (+0x78 not -1, `CMP EAX, -1` on `effect->aoeObjectId`): an effect whose
    // area of effect is gone (destroyed by a script, or left with its area) still holds its id, since only the remove
    // handler puts it back to -1, and makes no second one.
    if e.script.objects().first().is_some_and(|&made| made != OBJECT_INVALID) {
        if area.is_some() {
            visuals::make_named(world, holder, e); // CALL 0x0079FC10 at 0x007A0348
        }
        return AreaOfEffectApplied::MadeAlready;
    }
    let Some(area) = area else {
        return AreaOfEffectApplied::NoArea(notify);
    };
    visuals::make_named(world, holder, e); // CALL 0x0079FC10 at 0x007A0396
    let row = e.script.ints().first().copied().unwrap_or(0);
    let (mut a, tag) = AoeData::shaped(tables, row);
    // The effect's creator stays when no object has that id (a destroyed caster); only one found that is not a CCObject
    // (an area, slot 0x18 answering 0) is reset to -1 (`ApplyAreaOfEffect` 0x007A04BA).
    a.creator = match world.get(e.creator) {
        Some(o) if !o.kind.is_object() => OBJECT_INVALID,
        _ => e.creator,
    };
    a.stationary = at_location;
    a.ability = e.ability;
    a.effect = e.id;
    let id = world.add(ObjectType::AreaOfEffect, &tag, "", area, centre);
    a.place_corners(centre, facing);
    if let Some(o) = world.place_mut(id) {
        o.set_facing(facing);
    }
    world.insert_part(id, a);
    // The effect's string 0 its event script where it is not empty (0x00651A90: +0x26C, and +0x288 so the save
    // writes it); else none, the constructor's.
    if let Some(s) = e.script.strings().first().filter(|s| !s.is_empty())
        && let Some(state) = world.script_state_mut(id)
    {
        state.script = s.clone();
    }
    e.script.set_object(0, id);
    attach_to_object(world, id, holder); // CALL 0x007E64D0 at 0x007A0430
    count_on_walk_grid(world, id); // slot 62, 0x007E6286
    // The join's ENTERs pass only with the holder's events byte set: the type is switched to it for the join and put
    // back after (0x007A0435..0x007A047D), a new area of effect having it on.
    let enter_enabled = world
        .script_state(id)
        .is_some_and(|o| !o.disabled_events.contains(&ENTER)); // 0x007A043D
    world.set_event_enabled(id, ENTER, notify == Notify::Told);
    scan_area_of_effect(world, id, None, None);
    world.set_event_enabled(id, ENTER, enter_enabled);
    AreaOfEffectApplied::Made
}

/// `EffectsManager::RemoveAreaOfEffect` (0x007A0520), EFFECT_TYPE_AOE's remove handler (DAOLib
/// dev/script_commands/aoe.md): the area of effect the effect's object 0 names (+0x78; one that is not an area of
/// effect, slot 0xC null, is left alone, 0x007A0568) has its +0x49C set to -1 and its destroy asked (slot +0x198,
/// 0x00696A60: `DestroyObject(0)`, nothing where one is pending), whose event then ends it (`update_areas_of_effect`);
/// then, whatever object 0 named, the effect's object 0 is -1 (`SetObject(0, -1)` at 0x007A058F, with +0x78 at
/// 0x007A0588), so an effect kept and applied again makes a new area of effect; an effect with no object yet (its +0x78
/// -1: it never made one) gets its object 0 all the same, `SetObject` (0x00A5B950) growing the array to hold it
/// (0x00A5B9CF). Its visual's stop (`RemoveVisualEffect` 0x007A0150, CALL at 0x007A0598) is its callers'
/// (`VISUAL_REMOVE_HANDLER_TYPES`).
///
/// Left: the exits for a holder not there (0x007A053F) and a null effect (0x007A0548), which neither caller
/// (`end_effect`, `run_remove_handlers`: an effect read off a holder found) can take. Its answer is 1 on every path
/// (0x007A059F), which `RemoveEffect` (0x007A08E0) answers in turn (the JMP at 0x007A096C to its return): what follows
/// from a 1 is its callers', `EndEffect` (the CMP at 0x007A0AB9: the holder's slot 0x34 and the effect kept invalid,
/// `end_effect`) and `RemoveEffectKeep` (the CMP at 0x007A0C64: the holder's slot 0x34), so nothing is answered here.
pub(crate) fn remove_area_of_effect(world: &mut World, e: &mut EffectData) {
    if let Some(o) = e.script.objects().first().copied() {
        area_of_effect_effect_ended(world, o);
    }
    e.script.set_object(0, OBJECT_INVALID);
}

/// Its removal from its area (slot 64, 0x007E5670, from `CCObject::EventHandler`'s destroy at 0x00698B41): the EXITs
/// of [`exit_listed_inside`](crate::game::combat::aoe::exit_listed_inside). Then it is gone.
fn destroy_area_of_effect(game: &mut Game<'_>, aoe: u32) {
    remove_from_area(game, aoe);
    game.world.destroy(aoe);
}

/// 0x007E5560 (bNow 1): EXIT at once to each creature of the area listed in the area of effect and still inside its
/// shape, taken off; one listed but outside gets none; in the order of [`creatures_in`].
fn exit_listed_inside(game: &mut Game<'_>, aoe: u32) {
    let Some((a, centre)) = game
        .world
        .aoe(aoe)
        .zip(game.world.place(aoe))
        .map(|(a, place)| (a.clone(), place.position))
    else {
        return;
    };
    // 0x007E5594: the walk of the area's own list by index, in the order the creatures joined it (not by id).
    for creature in creatures_in(game.world, aoe) {
        let inside = game
            .world
            .place(creature)
            .is_some_and(|c| a.contains(centre, c.position));
        if !inside {
            continue;
        }
        list_in(game.world, creature, aoe, false);
        if let Some(e) = region_event(game.world, aoe, false, creature) {
            run_object_event(game, aoe, e, format_args!("area of effect {aoe}: event {EXIT}"));
        }
    }
}

/// Its destroy event (AI event 11). With its effect still on (+0x49C not -1), the handler 0x007E4A50 removes that
/// effect from its owner (0x007A1740, the removal by id 0x007A0C90; an area or an object) and goes no further: the
/// effect's remove asks for the destroy again
/// ([`remove_area_of_effect`](crate::game::combat::aoe::remove_area_of_effect)), whose event ends it; where the owner
/// holds no such effect it stays. Else `CCObject`'s handler: destroyed where destroyable
/// ([`destroy_area_of_effect`](crate::game::combat::aoe::destroy_area_of_effect)), its destroy otherwise pending for
/// ever, as `world::destroy::deliver` keeps it. Delivered by the drain at the event's place in the queue
/// (`AIMaster::ProcessEvent` 0x0064A8C0, `World::next_due_event`).
pub(crate) fn area_of_effect_destroy_event(game: &mut Game<'_>, aoe: u32) {
    let destroyable = game.world.destroyable(aoe);
    let Some((owner, effect)) = game.world.aoe(aoe).map(|a| (a.owner, a.effect)) else {
        return;
    };
    if effect >= 0 {
        // The pending flag (+0x2BD) is cleared before the owner is looked up (0x007E4A5C..0x007E4AA3).
        if let Some(o) = game.world.activity_mut(aoe) {
            o.destroy_pending = false;
        }
        if game.world.get(owner).is_some() {
            life::remove_effect_by_id(game, owner, effect); // CALL 0x007E4A91
            return;
        }
        // Neither an area nor an object (JZ at 0x007E4AAA): on to CCObject::EventHandler (0x007E4AD8).
    }
    if destroyable {
        destroy_area_of_effect(game, aoe);
    } else if let Some(o) = game.world.activity_mut(aoe) {
        o.destroy_pending = true;
    }
}

/// `CCAreaOfEffectObject::RemoveFromArea` (slot 64, 0x007E5670): where `CCObject::Area` (0x00695180) finds an area,
/// `ExitListedCreatures(1)` (0x007E5689) and the area of effect taken off the area's lists (`CCArea::RemoveObject`
/// 0x0068B050 at 0x007E569B, which queues EXIT only for the controlled creature, and the area's list of areas of
/// effect, +0x1C0, at 0x007E56B6); with none (`JZ` at 0x007E567E) no EXIT is raised. Either way its area id (+0x254) is
/// set to -1 (0x007E5742, 0x007E5751, 0x007E575F; [`World::remove_area_of_effect_object`]): it is in no area after, so
/// an add to the same area joins it again (slot 62, 0x007E60D0, finds it among the area's objects no longer:
/// [`join_area`](crate::game::combat::aoe::join_area)), and one whose owner is not put back stays in none.
///
/// The walk grid's cells it counted are given back then (0x007E56BB..0x007E573D, [`give_back_on_walk_grid`]).
fn remove_from_area(game: &mut Game<'_>, aoe: u32) {
    if game.world.area(aoe).is_some() {
        exit_listed_inside(game, aoe);
    }
    give_back_on_walk_grid(game.world, aoe);
    game.world.remove_area_of_effect_object(aoe);
}

/// The area of effect's part of [`remove_area_of_effect`](crate::game::combat::aoe::remove_area_of_effect) on the world
/// alone: the removal of EFFECT_TYPE_AOE's native handler (0x007A0520) raises no script event, so a holder destroyed
/// (`World::destroy`: its effects ended with the script events off, 0x007A16F0) ends it the same way. Only an area of
/// effect (slot 0xC, 0x007A0564; none for any other object or an id no object has) is touched.
pub(crate) fn area_of_effect_effect_ended(world: &mut World, aoe: u32) {
    let Some(a) = world.aoe_mut(aoe) else {
        return;
    };
    a.effect = -1; // 0x007A056C
    destroy::queue(world, aoe, 0); // slot 0x198 at 0x007A0580
}

/// The walk grid's part of a stationary area of effect's placement (`CCAreaOfEffectObject::SetLocation`, slot 62,
/// 0x007E60D0, 0x007E6286-0x007E63B5): the cells round its centre that it holds (its own containment,
/// [`AoeData::contains`] at its position, slot 0x180 at 0x007E6365) counted into their placeable counters on its area's
/// grid ([`crate::ai::pathfinding::grid::WalkGrid::mark_area_of_effect`]; `AreaGridMap::Find` 0x00A486A0 for the area's
/// id), the counter the pathfinder's cost and the counted free test read. Nothing for an area of effect on an object
/// (stationary +0x4A4 clear), an area whose grid is not loaded (0x007E62C3), or one counted already (the placement is
/// refused while the area lists it, 0x007E6100).
fn count_on_walk_grid(world: &mut World, aoe: u32) {
    let Some((area, at, a)) = world
        .aoe(aoe)
        .zip(world.place(aoe))
        .filter(|(a, _)| a.stationary)
        .map(|(a, place)| (place.area, place.position, a.clone()))
    else {
        return;
    };
    let Some(grid) = world.walk_grid_mut(area) else { return };
    if grid.area_of_effect_marked(aoe) {
        return;
    }
    grid.mark_area_of_effect(aoe, at, a.radius, |p| a.contains(at, p));
    world.area_grids_mut().changed();
}

/// The walk grid's part of its removal from its area (slot 64, `RemoveFromArea` 0x007E5670, 0x007E56BB..0x007E573D):
/// the cells it counted given back ([`crate::ai::pathfinding::grid::WalkGrid::unmark_area_of_effect`]).
fn give_back_on_walk_grid(world: &mut World, aoe: u32) {
    let Some(area) = world.place(aoe).map(|o| o.area) else {
        return;
    };
    let Some(grid) = world.walk_grid_mut(area) else { return };
    if !grid.area_of_effect_marked(aoe) {
        return;
    }
    grid.unmark_area_of_effect(aoe);
    world.area_grids_mut().changed();
}

/// A grid read again for `area` ([`World::set_walk_grid`]): every stationary area of effect already in it counted as
/// its placement counted it into the grid the exe had from the area's load on (the load places them, 0x0067E0D0 to slot
/// 62).
pub(crate) fn count_areas_of_effect_on_walk_grid(world: &mut World, area: u32) {
    let ecs = world.ecs_mut();
    let mut query = ecs.query_filtered::<(&ObjectId, &Place), With<AoeData>>();
    let mut placed: Vec<u32> = query
        .iter(ecs)
        .filter(|(_, place)| place.area == area)
        .map(|(id, _)| id.0)
        .collect();
    placed.sort_unstable();
    for id in placed {
        count_on_walk_grid(world, id);
    }
}

/// What the enter and exit scan (0x007E5950) starts short of the least x by, beside the radius: the double at
/// 0x00AE70F8 (`FSUB` at 0x007E5A18).
const SCAN_MARGIN: f32 = 0.5;

/// The enter and exit scan (0x007E5950), run when an area of effect joins its area (0x007E63F9), moves (slot 31, +0x7C,
/// 0x007E64A0, which `CCObject::SetPosition` 0x00695540 calls with the centre it left) and is attached again
/// (0x007E5E46). Nothing for one in no area (`GetArea` slot 0xA0 null, 0x007E5977). It walks the area's list by x
/// (+0x690, [`crate::world::World::objects_by_x`]) from the first index whose x is not below the least x of the centres
/// less the radius and 0.5 (`FindObjectIndexByX` 0x0067CD00, [`crate::world::area_index::find_index_by_x`]; where it
/// finds none, every object below, the index stays the 0 it was set to at 0x007E59C7 and the whole list is walked), and
/// stops after an object, not inside, whose x is more than the radius past the greatest (0x007E5CB3). An object not
/// there, not active (slot 0x6C, 0x00699FA0) or dead is stepped past without that stop. Only an active creature (type
/// byte 6) not dead (ForScript_IsDead, asked of every object: `World::is_dead`) counts: [`area_of_effect_membership`].
/// Its two arguments are `from` (param_2: for a move the sphere's current centre, the move's slot pushing its own
/// +0x120) and `centre`, the override (param_3, tested against null at 0x007E597F: the centre it left; null for the
/// others, and then the object's own +0x120, `MOVAPS XMM0,[ESI+0x120]` at 0x007E5986, else `MOVAPS XMM0,[EDI]` at
/// 0x007E5981).
pub(crate) fn scan_area_of_effect(world: &mut World, aoe: u32, from: Option<Vec3>, centre: Option<Vec3>) {
    let Some((own, radius)) = world
        .aoe(aoe)
        .zip(world.place(aoe))
        .map(|(a, place)| (place.position, a.radius))
    else {
        return;
    };
    let Some(area) = world.area(aoe) else {
        return; // 0x007E5977
    };
    let centre = centre.unwrap_or(own);
    let (low, high) = from.map_or((centre.x, centre.x), |f| (f.x.min(centre.x), f.x.max(centre.x)));
    let list = world.objects_by_x(area);
    let x_of = |id: u32| world.place(id).map(|o| o.position.x);
    let start = area_index::find_index_by_x(&list, low - radius - SCAN_MARGIN, x_of).unwrap_or(0);
    for &id in &list[start..] {
        let Some(o) = world.get(id).filter(|o| o.kind.is_object()) else {
            continue;
        };
        if !world
            .activity(id)
            .is_some_and(crate::world::state::activity::Activity::is_active)
            || world.is_dead(id)
        {
            continue;
        }
        let creature = o.kind == ObjectType::Creature;
        let inside = creature && area_of_effect_membership(world, aoe, id, from, centre);
        // 0x007E5C95: the object's x read again, after its events were queued.
        if !inside && world.place(id).is_some_and(|o| o.position.x - high > radius) {
            return;
        }
    }
}

/// One creature's part of the scan (0x007E5950, 0x007E5B23–0x007E5D57): whether it is inside now. A sphere scanned with
/// a `from` first enters a creature not listed that the segment from `centre` to `from` passed within the radius of
/// while it is not within the radius of `from` (pushed and ENTER; then the test below takes it off with an EXIT,
/// 0x007E5B4D). The point the segment is measured to is the creature's position plus `centre` (read, 0x007E5B29 to
/// 0x007E5B56: the listing adds the two, where the nearest point to the creature would take its position alone), so it
/// finds one only near the origin or on a line through it: the exe's own reading, kept. Inside (a sphere: the 3D
/// distance to `from` within the radius, 0x007E5C17, or to the centre where there is no `from`, 0x007E5CBE; anything
/// else: slot 0x180, [`AoeData::contains`]) and not listed: pushed onto the creature's +0xBA8 (0x0076B540) and sent
/// ENTER unless withheld ([`enter_withheld`]). Outside and listed: taken off (0x004E9640) and sent EXIT. All queued.
fn area_of_effect_membership(world: &mut World, aoe: u32, creature: u32, from: Option<Vec3>, centre: Vec3) -> bool {
    let Some((a, place)) = world.aoe(aoe).zip(world.place(aoe)) else {
        return false;
    };
    let Some(at) = world.place(creature).map(|c| c.position) else {
        return false;
    };
    let mut was = listed(world, creature, aoe);
    let inside = if a.shape_kind() == AoeShape::Sphere {
        let radius = a.radius;
        let distance = at.distance(from.unwrap_or(centre));
        if let Some(from) = from
            && !was
            && at.distance(nearest_point_on_segment(centre, from, at + centre)) <= radius // 0x007E5B4D, 0x007E5B95
            && distance > radius
        // 0x007E5BC5
        {
            mark_membership(world, aoe, creature, true, true);
            was = true;
        }
        distance <= radius // 0x007E5C17 (`from`), 0x007E5CBE (null `from`)
    } else {
        a.contains(place.position, at)
    };
    if inside && !was {
        mark_membership(world, aoe, creature, true, !enter_withheld(world, creature));
    } else if !inside && was {
        mark_membership(world, aoe, creature, false, true);
    }
    inside
}

fn mark_membership(world: &mut World, aoe: u32, creature: u32, enter: bool, queue: bool) {
    list_in(world, creature, aoe, enter);
    if queue {
        queue_region_event(world, aoe, enter, creature);
    }
}

/// One area of effect's update at its turn in the world pass (`CCAreaOfEffectObject::Update` 0x007E4AF0, slot 0x15C,
/// run by `World_Update` 0x0064B010 in AI level 0, where its constructor puts it: `AIMaster::SetAILevel(this, 0)` at
/// 0x007E6085), not held (`World::update_held`):
/// - one still without an owner (+0x118 -1, as a load leaves it) held by an effect of an object or area is attached to
///   it (the apply handler's second branch, 0x007A0230 at 0x007A0360, run again when the holder's effects are applied
///   after a load: `Functions::attach_loaded`);
/// - one whose placing at its owner is pending (+0x4C4, `AoeData::linked`) and whose owner is there (0x007E4AF0): put
///   in the owner's area at its position (slot 62, 0x007E60D0, which does nothing for an area it is in already), the
///   flag cleared. Nothing else moves an area of effect with its owner: walking does not (read: the update scans
///   nothing and the owner's `SetPosition` 0x006B5EF0 reaches only its own crossings), a creature's location set does
///   ([`carry_attached`](crate::game::combat::aoe::carry_attached));
/// - `CCAreaOfEffectObject::Update` (vfunction88, 0x007E4AF0): its first update runs AOE_HEARTBEAT (74) at once on its
///   script (creator +0x4AC, object 0 itself, int 0 its ability; later heartbeats are its scripts' `DelayEvent`); a one
///   of duration type 2 (+0x4BC == 2, `EFFECT_DURATION_TYPE_TEMPORARY`) counts its milliseconds (+0x4B8) down by its
///   `ObjectTimer` +8, the milliseconds since its own last update (`ObjectTimer::Update` 0x006FA1D0, read after the
///   heartbeat), and, when those are as many or more, destroys itself (slot 103, `DestroyObject(0)`) and returns there
///   (0x007E4C18-0x007E4C3A), before its effects holder (+0x70 slot +0x10, 0x007E4C43) and its `StepCommands`
///   (0x007E4C52), which run only when it goes on. Its re-placing at its owner after a load (+0x4C4) is not modelled,
///   as no area of effect is saved (#322). It does no scan.
///
/// Whether the update goes on to the effects and the step: not where it destroyed itself, nor where it did not run.
pub fn update_area_of_effect(game: &mut Game<'_>, aoe: u32, frame_ms: f32) -> bool {
    if game.world.update_held(aoe) || game.world.aoe(aoe).is_none() {
        return false;
    }
    // The update's `ObjectTimer` +8 (whole milliseconds: `ObjectTimer::Update` 0x006FA1D0).
    let elapsed_ms = game.world.update_ms(aoe, frame_ms) as u32;

    attach_loaded(game.world, aoe);
    place_at_owner(game, aoe);
    let Some(a) = game.world.aoe_mut(aoe) else { return false };
    if std::mem::take(&mut a.heartbeat_pending) {
        let e = crate::scripting::event_types::heartbeat::first_update(a.creator, aoe, a.ability);
        run_object_event(game, aoe, e, format_args!("area of effect {aoe}: event {HEARTBEAT}"));
    }
    let Some(a) = game.world.aoe_mut(aoe) else { return false };
    // 0x007E4BFE `CMP byte [ESI+0x4BC], 0x2`; 0x007E4C16 `CMP EAX, ECX; JA` (time left above the update's: counted
    // down); else slot 0x198 (`DestroyObject(0)`) and `RET`.
    if a.duration_type == crate::game::effects::DURATION_TEMPORARY {
        if a.duration_ms <= elapsed_ms {
            destroy::queue(game.world, aoe, 0);
            return false;
        }
        a.duration_ms -= elapsed_ms;
    }
    true
}

/// Every area of effect's update by id: what a test of them runs in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn update_areas_of_effect(functions: &mut crate::scripting::commands::Functions<'_>, elapsed_ms: u32) {
    let ecs = functions.game.world.ecs_mut();
    let mut query = ecs.query_filtered::<&ObjectId, With<AoeData>>();
    let mut areas: Vec<_> = query.iter(ecs).map(|id| id.0).collect();
    areas.sort_unstable();
    for aoe in areas {
        update_area_of_effect(&mut functions.game, aoe, elapsed_ms as f32);
    }
}

/// The apply handler's second branch (0x007A0230 at 0x007A0360): an area of effect with no owner yet (+0x118 -1) is
/// attached (0x007E64D0) to the object or area whose effect names it in its object 0, where the effect is of the
/// native area-of-effect type. After a load the effects are on their holders and the areas of effect restored
/// without owners (the new save format keeps none: the load 0x007E5060 reads +0x118 only from `LinkedToObject`).
fn attach_loaded(world: &mut World, aoe: u32) {
    if !world.aoe(aoe).is_some_and(|a| a.owner == OBJECT_INVALID) {
        return;
    }
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &Effects)>();
    // The old ascending scan chose the least id when multiple holders named this AOE.
    let holder = query
        .iter(ecs)
        .filter(|(_, effects)| {
            effects
                .valid()
                .any(|e| e.kind == crate::game::effects::TYPE_AOE && e.script.objects().first() == Some(&aoe))
        })
        .map(|(id, _)| id.0)
        .min();
    if let Some(holder) = holder {
        attach_to_object(world, aoe, holder); // CALL 0x007E64D0 at 0x007A0370
    }
}

/// The update's placing at the owner (0x007E4AF0): where +0x4C4 is set and the owner (+0x118) is an object there, the
/// area of effect is added to the owner's area at its position (slot 62, 0x007E60D0: nothing where it is in that area
/// already, else its leaving the old one, [`exit_listed_inside`](crate::game::combat::aoe::exit_listed_inside), and its
/// join, scan and all); the flag is cleared.
fn place_at_owner(game: &mut Game<'_>, aoe: u32) {
    let Some(owner) = game.world.aoe(aoe).filter(|a| a.linked).map(|a| a.owner) else {
        return;
    };
    let Some((area, at)) = game
        .world
        .object(owner)
        .and(game.world.place(owner))
        .map(|o| (o.area, o.position))
    else {
        return;
    };
    join_area(game, aoe, area, at);
    if let Some(a) = game.world.aoe_mut(aoe) {
        a.linked = false;
    }
}

/// Slot 62, 0x007E60D0: the area of effect added to `area` at `at`. For one in that area already it does nothing
/// (its id is among the area's objects, 0x007E6100). Else it leaves its old area (`CCObject::SetLocation`'s slot
/// 64, 0x007E5670: EXIT now to those listed and inside) and takes the place (`SetPosition` 0x00695540 at 0x00696FD4,
/// in no area then, so its scan does nothing) and the area, joining its lists as the latest (`CCArea::AddObject`
/// 0x0068BF90 at 0x00697001, [`World::add_object`]); its rectangle's corners are laid again, and
/// the cells one at a location holds are counted on the area's walk grid (0x007E6286-0x007E63B5,
/// [`count_on_walk_grid`]), and the join's scan runs (ENTER to those inside).
fn join_area(game: &mut Game<'_>, aoe: u32, area: u32, at: Vec3) {
    if game.world.place(aoe).is_none_or(|o| o.area == area) {
        return;
    }
    remove_from_area(game, aoe);
    if let Some(o) = game.world.place_mut(aoe) {
        o.position = at;
    }
    game.world
        .add_object(aoe, area, crate::world::area_objects::Entry::Arrival);
    let facing = game
        .world
        .place(aoe)
        .map_or(0.0, crate::world::state::object::place::Place::facing);
    if let Some(a) = game.world.aoe_mut(aoe) {
        a.place_corners(at, facing);
    }
    count_on_walk_grid(game.world, aoe);
    scan_area_of_effect(game.world, aoe, None, None);
}

/// What a creature's location set does to the areas of effect attached to it (read): the loop at the end of the
/// creature's add to its area (`CCCreature` slot 62, 0x006B6BC0 at 0x006B6C9C: slot 62 of each area of effect it holds,
/// [`join_area`](crate::game::combat::aoe::join_area)) and `0x006B3070`, run after it and by the jump commands, which
/// re-attaches each (0x007E5D80): the creature's own listing of it taken off, EXIT now to those inside (0x007E5560),
/// the area of effect set at the creature's position (`CCObject::SetPosition` 0x00695540, force 0: its own scan with
/// the centre it left, slot 31, when it is not there already; its rectangle's corners stay where they were), the
/// creature listed in it again and one more scan. Walking does not come here (it is [`move_linked_objects`]'s,
/// 0x006969F0: the position only): an area change (a script's SetLocation to another area, command 458) and a jump (the
/// host's, `paragon::scripting`) do. A creature that holds none does nothing. The attached are taken in id order (the
/// creature's +0xB98 order is that of attaching).
pub fn carry_attached(game: &mut Game<'_>, creature: u32) {
    let Some((area, at)) = game
        .world
        .get(creature)
        .filter(|c| c.kind == ObjectType::Creature)
        .and(game.world.place(creature))
        .map(|c| (c.area, c.position))
    else {
        return;
    };
    // `CCCreature::ReattachAreasOfEffect` (0x006B3070): the regions the place is in are gathered, and the attached
    // areas of effect carried, only for an area that is there (0x006B30F6), a creature that is active (slot 0x6C,
    // 0x006B3114) and not dead (slot 0x1D0, 0x006B3131); the carrying also not for one in a conversation
    // (`IsInConversation` 0x006A2960, 0x006B3150). `regions_at` is empty for one not active or dead.
    let carries = game.world.get(area).is_some() && !game.world.creature_dead(creature);
    let carries = carries && game.world.activity(creature).is_some_and(|c| c.active);
    let had = game.world.creature(creature).is_some_and(|c| !c.regions.is_empty());
    // The regions the place is in, gathered first (`CCArea::GetAreasOfEffectAffecting` at the head of 0x006B3070), the
    // attached areas of effect where they stood.
    let mut set = if carries {
        regions_at(game.world, creature)
    } else {
        Vec::new()
    };
    let gathered = !set.is_empty();
    let attached = if carries && !enter_withheld(game.world, creature) {
        owned_areas_of_effect(game.world, creature)
    } else {
        Vec::new()
    };
    for aoe in attached {
        join_area(game, aoe, area, at);
        // `ReattachToOwner` goes on only where the area of effect's area (slot 0xA0) is the area argument (`JNZ`
        // 0x007E5DB0).
        if game.world.place(aoe).is_some_and(|o| o.area == area) {
            // The id is taken off the creature's list under a test (listed, or the creature not active, or dead:
            // 0x007E5DDA); an id not listed is taken off a list that does not hold it, so the test changes no list and
            // the removal is made whole.
            list_in(game.world, creature, aoe, false);
            exit_listed_inside(game, aoe);
            set_position(game.world, aoe, at);
            list_in(game.world, creature, aoe, true);
            scan_area_of_effect(game.world, aoe, None, None);
        }
        // Each attached one found is in the set, carried or not (`local.FindOrAppend` after `ReattachToOwner`): the
        // creature leaves none of its own, and one whose shape does not hold it is entered again.
        if !set.contains(&aoe) {
            set.push(aoe);
        }
    }
    // Then, when the old set was not empty or the gather found any (0x006B31AB, the gather's answer, before the
    // appends), the set diffed with the old (`UpdateTriggerSet`, [`enter_regions`]: ENTER and EXIT now, the set stored
    // where one was raised, 0x006B31C2).
    if had || gathered {
        enter_regions(game.world, creature, set);
    }
}

impl World {
    /// An area of effect's own values (`CCAreaOfEffectObject`'s), the part of the object of id `id`: none for an id
    /// naming no object and for an object of another kind.
    pub fn aoe(&self, id: u32) -> Option<&AoeData> {
        self.part(id)
    }

    /// [`World::aoe`], to change it: the part is marked changed, not the object.
    pub fn aoe_mut(&mut self, id: u32) -> Option<&mut AoeData> {
        self.part_mut(id)
    }
}

/// A creature's triggers (its +0xBA8, the set `IsInTrigger` reads) as the deathblow's end refreshes them through its
/// position set (`Commands::DeathblowEnd` 0x00747360): the commands' rule, kept here beside its fixture. The region
/// diff itself is the ground's requirements' (`ground_contract_tests/aoe/regions.rs`).
#[cfg(test)]
mod trigger_membership_tests {
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::commands::names::IS_IN_TRIGGER;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, events, set_health, world};
    use crate::world::state::object::ObjectType;

    use super::ENTER;

    /// A world with a plate trigger over (-1..1, -1..1) and a living, active creature at `at`, its trigger set not yet
    /// refreshed.
    fn plate(at: Vec3) -> (crate::world::World, u32, u32) {
        let (mut w, area) = world();
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.script_state_mut(trigger).unwrap().script = "plate".into();
        w.set_trigger_outlines(vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )]);
        let c = creature(&mut w, area, 0, at);
        set_health(&mut w, c, 10.0);
        (w, trigger, c)
    }

    /// Fixture: The one safe place the walk grid below finds, inside the plate trigger of [`plate`].
    const SAFE: Vec3 = Vec3::new(0.5, 0.0, 0.0);
    /// Fixture: Where the creature stands before the deathblow ends, outside the plate.
    const OUTSIDE: Vec3 = Vec3::new(3.0, 0.0, 0.0);

    /// A walk grid that finds the one safe place [`SAFE`].
    fn safe_place() -> crate::test_support::Collision {
        crate::test_support::Collision {
            snap: Some(Some(SAFE)),
            ..crate::test_support::Collision::default()
        }
    }

    /// `c`'s deathblow command ended as cleared, over [`safe_place`]'s walk grid: its end (`Commands::DeathblowEnd`
    /// 0x00747360) looks for the safe place inside it.
    fn end_deathblow(w: &mut crate::world::World, c: u32) {
        w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::DEATHBLOW,
            ..Default::default()
        });
        assert!(w.clear_current_command(&safe_place(), c, true, true));
    }

    /// `Commands::DeathblowEnd` 0x00747403 to 0x00747459: the creature is put on the safe place by
    /// `CCObject::SetPosition(found, 0)` (0x00695540), whose handler `CCCreature::OnPositionChanged` (0x006B5EF0) ends
    /// with `RefreshTriggerMembership` (0x006B610A): the triggers it now stands in are its set at once, its ENTER
    /// queued.
    #[test]
    fn deathblow_end_0x00747403_refreshes_the_triggers_as_set_position_does() {
        let (mut w, trigger, c) = plate(OUTSIDE);
        end_deathblow(&mut w, c);
        assert_eq!(w.place(c).unwrap().position, SAFE);
        assert_eq!(
            call(&mut w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]),
            [Value::Int(1)]
        );
        assert!(events(&mut w).iter().any(|e| e.0 == trigger && e.1 == ENTER));
    }

    /// `Commands::DeathblowEnd`'s `SetPosition(found, 0)` (0x00695540) with the found place equal to the creature's
    /// own: nothing (0x0069555E), its stale set kept and nothing queued. Exact equality, not a tolerance.
    #[test]
    fn deathblow_end_at_its_own_place_refreshes_nothing_0x0069555e() {
        let (mut w, trigger, c) = plate(SAFE);
        w.creature_data_mut(c).regions.clear();
        end_deathblow(&mut w, c);
        assert_eq!(w.place(c).unwrap().position, SAFE);
        assert!(w.creature_data(c).regions.is_empty(), "no refresh");
        assert!(!events(&mut w).iter().any(|e| e.0 == trigger));
    }
}

#[cfg(test)]
mod query_tests {
    use super::*;

    /// Query iteration order changes with archetypes and rekeys; scans must still use ObjectId order.
    #[test]
    fn region_and_owned_queries_follow_rekeyed_ids() {
        let (mut world, area) = crate::test_support::world();
        let owner = world.hero();
        let first = world.add(ObjectType::AreaOfEffect, "first", "", area, Vec3::ZERO);
        let second = world.add(ObjectType::AreaOfEffect, "second", "", area, Vec3::ZERO);
        for id in [first, second] {
            world.aoe_mut(id).unwrap().owner = owner;
        }
        world.rekey(first, second + 100);
        let expected = [second, second + 100];
        assert_eq!(owned_areas_of_effect(&world, owner), expected);
        assert_eq!(
            region_candidates(&world).iter().map(|&(id, _)| id).collect::<Vec<_>>(),
            expected
        );
    }

    /// An outline is sufficient even before AoeData has ever been registered in this world.
    #[test]
    fn region_query_finds_triggers_without_any_aoe() {
        let (mut world, area) = crate::test_support::world();
        let trigger = world.add(ObjectType::Trigger, "trigger", "", area, Vec3::ZERO);
        world.insert_trigger_outline(trigger, Vec::new());
        assert_eq!(
            region_candidates(&world),
            [(trigger, world.entity_of(trigger).unwrap())]
        );
    }
}
