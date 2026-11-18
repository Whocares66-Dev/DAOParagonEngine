//! Areas of effect (#322): `CCAreaOfEffectObject`, made by an EFFECT_TYPE_AOE's apply, its shape from `persistent.gda`,
//! its scan listing the creatures inside (their +0xBA8) and sending ENTER and EXIT to its own script, its first
//! heartbeat and its end. Read in the GOG exe with Ghidra's decompiler (DAOLib dev/script_commands/aoe.md has the
//! layout and the first reading; the addresses below are GOG's). Each rule cites its address; the eight #322
//! left were read on 2026-10-30 (DAOParagonEngine #169).

use crate::game::effects::EffectData;
use crate::game::effects::life::Notify;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// m2da_base's `VFX PERSISTENT`, `persistent.gda`: an area's shape by its row.
const TABLE_PERSISTENT: i32 = 96;

/// events_h's `EVENT_TYPE_ENTER`, `EVENT_TYPE_EXIT`, `EVENT_TYPE_AOE_HEARTBEAT`.
pub(crate) const ENTER: i32 = 8;
pub(crate) const EXIT: i32 = 9;
pub(crate) const HEARTBEAT: i32 = 74;

/// script.ldf's `EFFECT_DURATION_TYPE_PERMANENT` (the timed one is `crate::game::effects::DURATION_TEMPORARY`).
const PERMANENT: i32 = 3;

/// An area of effect's own values, by the exe's offsets (aoe.md "Layout"; its save 0x007E4C70 writes them).
#[derive(Clone, Debug, PartialEq)]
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
    /// (0x007E4AF0) then places it at the owner's area and position and clears it ([`update_areas_of_effect`]).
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
    /// again, attaches it where it is still -1 (0x007A0230 at 0x007A0360, [`update_areas_of_effect`]).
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
    /// Its shape from its row (0x007E4DA0 with 0x007E4920): `Shape` "C" a sphere of `Radius`; "R" a rectangle of `Width`
    /// and `Length` ([`Self::set_shape`]); anything else no shape. With it the row's `Label` (the column of hash
    /// 0xB49CA166), which 0x007E4DA0 makes the area of effect's tag: 0x00696590 is the tag's setter, the one
    /// ScriptCommand::SETTAG (0x006693E0, at 0x006694EB) calls between taking the object out of the module's tag index and
    /// putting it back, and the one the object's load
    /// (CCObject vfunction35, at 0x0069939D) calls with field 16222 after reading the event script (16221) into +0x26C.
    /// Seen in the running game (2026-10-30): GetTag of a bdn210 floor plate's area of effect answers
    /// AOE_PRESSURE_PLATE_SQR_DWF, row 10's Label, before and after a load.
    fn shaped(data: Option<&dyn crate::world::game::Data>, row: i32) -> (Self, String) {
        let mut a = Self { row, ..Self::default() };
        let Some(d) = data else {
            return (a, String::new());
        };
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
        if self.shape == b'R' {
            let (hw, hl) = (0.5 * self.width, 0.5 * self.length);
            self.radius = (hw * hw + hl * hl).sqrt();
        }
    }

    /// The rectangle's corners laid where it is added to its area (slot 62, 0x007E60D0 through 0x007E4730, read): each
    /// the centre plus the rotation (the one taking +y to the orientation vector, 0x004EDF80; the orientation
    /// (-sin a, cos a, 0) is [`crate::game::party::follow::forward`]) of the local vector (length / 2, width / 2, 0), then
    /// (length / 2, -width / 2, 0), (-length / 2, -width / 2, 0) and (-length / 2, width / 2, 0). So the length lies
    /// across the facing, to its right (the local x, (cos a, sin a)), and the width along it (the local y). Only a
    /// rectangle with its corners (+0x4C8) is laid.
    pub fn place_corners(&mut self, centre: Vec3, facing: f32) {
        if self.shape != b'R' {
            return;
        }
        let Vec2 { x: fx, y: fy } = crate::game::party::follow::forward(facing);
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
        match self.shape {
            b'S' => true,
            b'R' => (0..4).all(|i| {
                let (p, q) = (self.corners[i], self.corners[(i + 1) % 4]);
                (at.y - p.y) * (q.x - p.x) - (q.y - p.y) * (at.x - p.x) <= 0.0
            }),
            _ => false,
        }
    }
}

/// The top of the segment's share: the double 1.0 at 0x00ADE218 (`FCOM` at 0x004EEE5F).
const SHARE_MAX: f32 = 1.0;
/// The bottom of the segment's share: the double 0.0 at 0x00ADE210 (`FCOM` at 0x004EEE78).
const SHARE_MIN: f32 = 0.0;

/// The point of the segment from `a` to `b` nearest `p`: `Geometry::NearestPointOnSegment` (0x004EED50). `a` where the two
/// are equal in x, y and z (`Vector3::Equals` 0x004D4EB0, exact; a NaN is never equal), else `a` + t * (`b` - `a`) with
/// t = (`p` - `a`) . (`b` - `a`) / |`b` - `a`|², 0 where that length is 0 (the `FUCOM` at 0x004EEE1C; a NaN divides),
/// over 1 taken as 1 and under 0 as 0 (a NaN kept).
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
    let t = if len2 != 0.0 {
        // p - a by SUBPS (0x004EEE31).
        let (apx, apy, apz) = (px - ax, py - ay, pz - az);
        // The products and sums kept on the x87 stack, the dot stored as a float (0x004EEE4F), then divided (0x004EEE53).
        let dot = (wide(apy) * wide(aby) + wide(abx) * wide(apx) + wide(abz) * wide(apz)) as f32;
        dot / len2
    } else {
        len2
    };
    // Over 1 taken as 1 (0x004EEE5F), under 0 as 0 (0x004EEE78); a NaN fails both compares and is kept, as clamp keeps it.
    let t = t.clamp(SHARE_MIN, SHARE_MAX);
    // Each t * (b - a) stored as a float (0x004EEE9E-0x004EEEAE), added to `a` by ADDPS (0x004EEEB7).
    Vec3::new(ax + t * abx, ay + t * aby, az + t * abz)
}

/// Whether the creature is listed in the area of effect or trigger (IsInAOE, 0x006AE2B0 on its +0xBA8).
pub(crate) fn listed(world: &World, creature: u32, region: u32) -> bool {
    world
        .get(creature)
        .is_some_and(|c| c.kind == ObjectType::Creature && c.creature.regions.contains(&region))
}

/// GetCreaturesInAOE (337, `GetObjectsInAreaOrAOE` 0x00672CC0 → 0x007E5E60): the area's creatures (its +0x680 list)
/// listed in the area of effect; none for an id that is not one. In the list's own order, the order the creatures joined
/// the area (`AddToObjectLists` 0x00682450 adds a creature, type 6, 7 or 9, to it by 0x00682420, a push where absent: the call at 0x0068243f; the type switch
/// of 0x00682450 reaches it at 0x00682480;
/// the walk by index at 0x007E5E90, `GetCreaturesInside` 0x007E5E60, called at 0x00672DF9): [`World::mobile_objects`].
pub(crate) fn creatures_in(world: &World, aoe: u32) -> Vec<u32> {
    let Some(area) = world.get(aoe).filter(|o| o.aoe.is_some()).map(|o| o.area) else {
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
    if let Some(c) = world.get_mut(creature) {
        c.creature.regions.retain(|&x| x != region);
        if listed {
            c.creature.regions.push(region);
        }
    }
}

/// Whether an area of effect's ENTER is withheld from the creature (0x006A2960): in a conversation (the game mode's
/// +0x5C is 4) for a creature `GameModeDialog::IsParticipant` (0x0068CC30, [`World::is_participant`]) names, the running
/// conversation's ones (DAOLib dev/PARTY.md: the creature update skips the same ones). It is listed all the same.
fn enter_withheld(world: &World, creature: u32) -> bool {
    world.game_mode_controller.mode() == GameMode::Dialog && world.is_participant(creature)
}

/// ENTER or EXIT to an area of effect's or a trigger's own script (`CCObject` slot 96, 0x00698850; their +0x17C, the
/// AOE's stub 0x007E4A30 and the trigger's 0x00799850): its target the creature, object 0 the area of effect or
/// trigger; for an area of effect its creator the area's creator (+0x4AC) and int 0 its ability (+0x4D4), for a
/// trigger its creator the creature and int 0 0 (DAOLib dev/AUDIO.md: then its slot +0x1E4 or +0x1E8, which only the
/// audio triggers act on). None where the object has switched the type off (0x00698490, +0x28C), or is not there, or
/// while its area is being built from the save tree (the area's +0x234, tested first at 0x00698850:
/// [`crate::save::marks::SaveMarks::built_from_tree`]): the creature is listed in it all the same, in silence.
fn region_event(world: &World, region: u32, enter: bool, creature: u32) -> Option<EventData> {
    let o = world.get(region)?;
    if world.save_marks.built_from_tree(o.area) {
        return None;
    }
    let kind = if enter { ENTER } else { EXIT };
    if crate::scripting::events::gated(world, region, kind) {
        return None;
    }
    let (creator, ability) = match &o.aoe {
        Some(a) => (a.creator, a.ability),
        None => (creature, 0),
    };
    let mut e = EventData::new(kind);
    e.creator = creator;
    e.target = creature;
    e.ints = vec![ability];
    e.objects = vec![region];
    Some(e)
}

/// The event queued through `AIMaster::AddEventDeltaTime(0, 0, creature, region, 10, event)` (bNow 0, the scan's and
/// the creature side's).
fn queue_region_event(world: &mut World, region: u32, enter: bool, creature: u32) {
    if let Some(event) = region_event(world, region, enter, creature) {
        let at = world.now;
        world.queue_delayed_to(
            region,
            Queued {
                at,
                event,
                script: None,
            },
        );
    }
}

/// The areas of effect and triggers a creature stands in (0x0073EFE0 over the area's +0x1C0 vector): every area of
/// effect of its area and every trigger of `World::triggers` (the area's script triggers the host walks;
/// `CCTrigger::SetLocation` 0x0079B6B0 leaves the reverb and volume ones off +0x1C0, DAOLib dev/AUDIO.md) whose
/// containment (+0x180) holds for its position as a point: an area of effect's in 3D ([`AoeData::contains`]), a
/// trigger's in x and y by its outline
/// (0x00799130, an even-odd crossing count: [`crate::world::interact::contains_point`]). No active test on either. In id order: the vector's own is
/// the order its members were pushed, an area of effect as it joins its area (0x007E63C6, unless already in it) and a
/// trigger as the area is made (read), which the ids follow so long as they are given in the order of joining. Empty
/// for a creature with no area, not active (slot 0x6C, 0x00699FA0) or dead (slot 0x1D0).
pub fn regions_at(world: &World, creature: u32) -> Vec<u32> {
    regions_among(world, creature, &region_candidates(world))
}

/// The outline of a trigger the host walks, none for any other id.
fn trigger_outline(world: &World, id: u32) -> Option<&[Vec2]> {
    world.triggers.iter().find(|t| t.0 == id).map(|t| t.1.as_slice())
}

/// The regions that could hold a creature: every area of effect and every trigger walked, whatever their area.
fn region_candidates(world: &World) -> Vec<u32> {
    world
        .ids()
        .into_iter()
        .filter(|&id| {
            world.get(id).is_some_and(|o| {
                o.aoe.is_some() || o.kind == ObjectType::Trigger && trigger_outline(world, id).is_some()
            })
        })
        .collect()
}

/// [`regions_at`] among `candidates` only: those of the world that may be regions.
fn regions_among(world: &World, creature: u32, candidates: &[u32]) -> Vec<u32> {
    let Some(c) = world.get(creature) else {
        return Vec::new();
    };
    if world.get(c.area).is_none() || !c.is_active() || world.creature_dead(creature) {
        return Vec::new();
    }
    let at = c.position;
    let mut set: Vec<u32> = candidates
        .iter()
        .copied()
        .filter(|&id| {
            world.get(id).is_some_and(|o| {
                o.area == c.area
                    && match &o.aoe {
                        Some(a) => a.contains(o.position, at),
                        None => {
                            o.kind == ObjectType::Trigger
                                && trigger_outline(world, id)
                                    // The call through slot 0x180 of the trigger's vftable.
                                    .is_some_and(|outline| {
                                        crate::world::interact::contains_point(Vec2::new(at.x, at.y), outline)
                                    }) // 0x0073F07B
                        }
                    }
            })
        })
        .collect();
    set.sort_unstable();
    set
}

/// The areas of effect a creature holds (its list +0xB9C, which `ReattachAreasOfEffect` 0x006B3070 carries with it): those whose
/// owner it is, in id order (the attach order is not kept, and shows only in which of two scans of one centre runs first).
pub(crate) fn owned_areas_of_effect(world: &World, creature: u32) -> Vec<u32> {
    let mut owned: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .and_then(|o| o.aoe.as_ref())
                .is_some_and(|a| a.owner == creature)
        })
        .collect();
    owned.sort_unstable();
    owned
}

/// `CCAreaOfEffectObject::AttachToObject` (0x007E64D0): the area of effect attached to `owner`, as the effect's apply
/// does on making it (0x007A0430) and on finding one a load left without an owner (0x007A0370). The old owner's lists
/// and the new one's are derived from the one link (+0x118, written whatever the owner is: 0x007E65FD, 0x007E6610,
/// 0x007E661F): the old one's `VectorRemoveValue` on +0xB98 (0x007E6533) and `RemoveAttachedObject` (0x006983D0) are its
/// leaving the old owner, and the new one's push on +0xB98 where absent (0x007E65B8) and `AddAttachedObject`
/// (0x00698C70) its being the new owner's: [`owned_areas_of_effect`], [`move_linked_objects`]. Both are reached through
/// the object's creature cast (slot 0x10, 0x007E6512 and 0x007E657F), so only a creature holds it on those lists. In the
/// loading mode (`GetGameMode` 9, 0x007E65D7) the new owner, a creature, also has the area of effect's id on its regions
/// (+0xBA8, `FindOrAppend` 0x0076B540 at 0x007E65F3) where absent: it counts as inside with no ENTER sent, the join's scan
/// finding it listed already.
pub(crate) fn attach_to_object(world: &mut World, aoe: u32, owner: u32) {
    let loading = world.game_mode_controller.mode() == GameMode::Loading;
    if loading
        && let Some(c) = world.get_mut(owner).filter(|c| c.kind == ObjectType::Creature)
        && !c.creature.regions.contains(&aoe)
    {
        c.creature.regions.push(aoe);
    }
    if let Some(a) = world.get_mut(aoe).and_then(|o| o.aoe.as_mut()) {
        a.owner = owner; // 0x007E65FD, 0x007E6610, 0x007E661F
    }
}

/// The areas-of-effect steps of `CCCreature::RemoveFromArea` (slot 0xFC, 0x006B6E60): `ReattachAreasOfEffect` (0x006B3070) with a
/// zero vector and the area id -1 (CALL 0x006B6ED2), which finds no area (`GetAreaById` none), so carries nothing and only
/// diffs the creature's regions against an empty set when it held any (0x006B31AB; [`enter_regions`]: EXIT to each), then slot
/// 0xFC of each area of effect it holds (+0xB9C; the loop at 0x006B6EE0, CALL EAX at 0x006B6F32, slot 0xFC of
/// `CCAreaOfEffectObject`'s vftable 0x00B23854 being [`remove_from_area`], 0x007E5670: EXIT now to those listed and inside), in
/// id order as [`Functions::carry_attached`] takes them.
pub(crate) fn leave_areas_of_effect(f: &mut Functions<'_>, creature: u32) {
    if f.world.get(creature).is_some_and(|c| !c.creature.regions.is_empty()) {
        enter_regions(f.world, creature, Vec::new());
    }
    for aoe in owned_areas_of_effect(f.world, creature) {
        remove_from_area(f, aoe);
    }
}

/// A creature's regions set to `set` (0x006AE100, from 0x006B2F70 and 0x006B3070): each id of its +0xBA8 not in the
/// set sent EXIT, then each of the set not in it sent ENTER (an area of effect's withheld in a conversation:
/// [`enter_withheld`]), both queued. One no longer there is dropped silently (GetObjectById answers none). +0xBA8 becomes
/// the set only where one of them was raised (`UpdateTriggerSet` answers whether it called a region's slot +0x17C, and
/// `RefreshTriggerMembership` 0x006B2F70 stores the set only on that answer, `cmp al, 1` at 0x006B302D): an ENTER withheld,
/// or a region gone, with nothing else changed leaves the set as it was, so the ENTER is tried again at the next refresh.
pub fn enter_regions(world: &mut World, creature: u32, set: Vec<u32>) {
    let Some(was) = world.get(creature).map(|c| c.creature.regions.clone()) else {
        return;
    };
    let mut raised = false;
    for &region in was.iter().filter(|r| !set.contains(r)) {
        if world.get(region).is_some() {
            queue_region_event(world, region, false, creature);
            raised = true;
        }
    }
    for &region in set.iter().filter(|r| !was.contains(r)) {
        let Some(aoe) = world.get(region).map(|o| o.aoe.is_some()) else {
            continue;
        };
        if !(aoe && enter_withheld(world, creature)) {
            queue_region_event(world, region, true, creature);
            raised = true;
        }
    }
    if raised && let Some(c) = world.get_mut(creature) {
        c.creature.regions = set;
    }
}

/// `CCCreature::RefreshTriggerMembership` (0x006B2F70) at the creature's position: nothing for a creature with no area;
/// else the regions it stands in ([`regions_at`] over the area's script triggers the host gave, `World::triggers`; none
/// where it is not active or is dead) diffed with its +0xBA8 ([`enter_regions`]), where either is not empty.
pub fn refresh_trigger_membership(world: &mut World, creature: u32) {
    let Some(c) = world.get(creature) else { return };
    if world.get(c.area).is_none() {
        return;
    }
    let had = !c.creature.regions.is_empty();
    let set = regions_at(world, creature);
    if had || !set.is_empty() {
        enter_regions(world, creature, set);
    }
}

/// A creature's position set (`OnPositionChanged`, called by `SetPosition(p, 0)`): where the second argument is 0 the creature's
/// regions are refreshed inside the call, so a script that reads `IsInTrigger` straight after `SetPosition` sees the new set and
/// the EXIT and ENTER are queued by then. Before that, for any kind of object, `CCObject::OnPositionChanged` (0x00697AE0, which
/// each kind's own runs: CCCreature 0x006B5EF0, CCPlaceable 0x0074BB70, CCSoundObject 0x007C2010, CCAreaOfEffectObject
/// 0x007E64A0) takes the areas of effect attached to it to its new place inside the call ([`move_linked_objects`], CALL at
/// 0x00697AE3); a placeable's does not follow it, as no list but a creature's holds any (`AttachToObject` 0x007E64D0). The rest of it is
/// kept elsewhere: the area's list by x (`ResortObjectByX` 0x0067F660, the CALL at 0x00697B0C, only where `CCObject::Area`
/// finds one) is [`crate::world::World::objects_by_x`], built from the current positions; the model's place (`AnimBase::SetPosition`
/// 0x00A5CD50) is the host's; the x and y attributes (+0x88, +0x98) are `Object::position` itself.
///
/// `left` is the place the object was at before the move (`SetPosition` pushes it to slot 31, 0x00695540). For an area of
/// effect, `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0) runs the base and then, where the object's area id
/// (+0x254) is not -1 (the `JZ` at 0x007E64BA), its enter and exit scan (`ScanCreatures` 0x007E5950, CALL at 0x007E64C6)
/// from its current centre (+0x120, pushed at 0x007E64C3) with the centre it left as the override: [`scan_area_of_effect`].
/// The scan's own test for no area (`GetArea` null, 0x007E5977) covers the gate.
pub(crate) fn position_set(world: &mut World, object: u32, left: Vec3) {
    move_linked_objects(world, object); // CALL 0x006969F0 at 0x00697AE3
    match world.get(object).map(|o| (o.kind, o.position)) {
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
    if let Some(left) = world.get(aoe).map(|o| o.position).filter(|&p| p != at) {
        if let Some(o) = world.get_mut(aoe) {
            o.position = at;
        }
        scan_area_of_effect(world, aoe, Some(at), Some(left)); // the current centre and the one it left
    }
}

/// `CCObject::MoveLinkedObjects` (0x006969F0), which `CCObject::OnPositionChanged` (0x00697AE0) calls first of all
/// (CALL at 0x00697AE3) for every position change of an object (a creature's walking included, 0x006B5EF0 calls it
/// through the base): each area of effect attached to `owner` (the exe's id vector at +0x10C, in attach order) is
/// set to the owner's position (`SetPosition(linked, owner + 0x120, false)`, CALL 0x00696A4C). The attachment is the
/// area of effect's `owner` link (the exe's list is derived from it, `RemoveAttachedObject` 0x006983D0), taken in id
/// order: the attach order is not kept, and the order shows only in which of two scans of one centre runs first. The
/// host reports a position by its frame's diff, as [`creatures_moved`] does for the regions: an owner that has not
/// moved moves none of its area of effect, since `SetPosition` does nothing for a place it holds already. Only a creature's
/// list holds any: its one filler, `AddAttachedObject` (0x00698C70), is reached from `AttachToObject` (0x007E64D0) through
/// the owner's creature cast and from slot 87 (0x007E6410) for a creature owner, so a placeable or an area moves none.
pub(crate) fn move_linked_objects(world: &mut World, owner: u32) {
    let Some(at) = world
        .get(owner)
        .filter(|o| o.kind == ObjectType::Creature)
        .map(|o| o.position)
    else {
        return;
    };
    let mut attached: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .and_then(|o| o.aoe.as_ref())
                .is_some_and(|a| a.owner == owner)
        })
        .collect();
    attached.sort_unstable();
    for aoe in attached {
        set_position(world, aoe, at); // CALL 0x00695540 at 0x00696A4C
    }
}

/// The creatures' own crossings, each frame: [`enter_regions`] with [`regions_at`] for every creature. The engine diffs
/// a creature's regions where its position changes (`SetPosition` 0x006B5EF0, every frame it moved), where it goes
/// active or inactive (0x006B5D90), revives or dies (0x006BC4B0, slot 0x78 0x006B3620), joins or leaves an area or jumps
/// (0x006B3070), and as it is destroyed (an empty set: `World::destroy`) (DAOLib dev/script_commands/aoe.md, "A
/// creature walking in"); between those its position and state stand, and an area of effect that moves or joins scans
/// for itself, so the diff of every creature each frame finds what those calls find. The triggers are those the host
/// gave the world (`World::triggers`), with their outlines.
pub fn creatures_moved(world: &mut World) {
    let creatures: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| world.get(id).is_some_and(|o| o.kind == ObjectType::Creature))
        .collect();
    regions_found_again(world, creatures);
}

/// [`creatures_moved`] for `creatures` alone, in id order: each one's regions diffed against those it stands in. A save's
/// load runs it while the areas' built-from-the-tree words are set, so the creatures it placed are listed in the regions
/// they stand in with no ENTER ([`crate::save::game_load`]).
pub fn regions_found_again(world: &mut World, mut creatures: Vec<u32>) {
    creatures.sort_unstable();
    // The regions sought once for all the creatures, not over every object for each (#333): `enter_regions` only
    // queues events, so none is made or lost in between.
    let candidates = region_candidates(world);
    for creature in creatures {
        // OnPositionChanged's first act (0x00697AE3): the areas of effect attached go to the creature's place.
        move_linked_objects(world, creature);
        let set = regions_among(world, creature, &candidates);
        let same = world.get(creature).is_some_and(|c| {
            c.creature.regions.len() == set.len() && set.iter().all(|r| c.creature.regions.contains(r))
        });
        if !same {
            enter_regions(world, creature, set);
        }
    }
}

/// `CCAreaOfEffectObject::ReadFields` (0x007E5060) as an area's load from a save reaches it: `CCArea::ReadAreaEffectList`
/// (0x0067E0D0) hands it the save's struct alone (no GFF3 struct, 0x0067E1E8), so `id` is an area of effect already made
/// and given its object's saved fields (`CCObject::LoadFromStruct` 0x00698ED0), and `saved` holds its own fields as saved
/// (16603-16611, 16750-16752). Its shape is set again (0x007E53B2..0x007E53F0, [`AoeData::set_shape`]: a rectangle's
/// radius from its width and length, a sphere's radius as saved, any other byte left as it is); its first heartbeat
/// is not to run (+0x4D8 = 0, 0x007E53F5); and its tag is its row's Label again (0x007E5442 through the setter
/// 0x00696590, then listed in the module's tag index, 0x00602650), over the tag its object's fields gave it, so a tag a
/// script set is not kept across a load. With no tables to read (`data` none) the tag stays as it is.
///
/// Not ported: the older format's branch (0x007E50BB..0x007E5248), taken only for an area with no saved struct whose
/// `.are` has an `AreaEffectList` (0x0067E22A..0x0067E2DA). It reads `AreaEffectId`, `Shape`, `SpellLeve`, `Radius`,
/// `Length`, `Width`, `LinkedToObject`, `CreatorId`, `LastEntered`, `LastLeft`, `Duration` and `DurationType`, and skips
/// the tag block (0x007E540B). Paragon's `.are` reader keeps no such list, and no shipped `.are` is known to have one.
pub fn read_fields(functions: &mut Functions<'_>, id: u32, mut saved: AoeData) {
    saved.set_shape();
    saved.heartbeat_pending = false;
    let label = functions.data.map(|d| {
        d.m2da_string(TABLE_PERSISTENT, "Label", saved.row, "")
            .unwrap_or_default()
    });
    let world = &mut *functions.world;
    let Some(o) = world.get_mut(id) else { return };
    o.aoe = Some(saved);
    if let Some(label) = label {
        world.retag(id, &label);
    }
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
        matches!(
            self,
            AreaOfEffectApplied::NoArea(Notify::Told) | AreaOfEffectApplied::NoHolder
        )
    }
}

impl Functions<'_> {
    /// EFFECT_TYPE_AOE's apply handler (0x007A0230, from the manager's table at 0x007A1840; DAOLib dev/COMBAT.md), the
    /// effect not yet kept on `holder`. An area holder means a location: the place the effect's vector 0 and the facing
    /// its vector 1; any other holder its own place and facing. The area of effect is made only once per effect (its
    /// +0x78 still -1; here object 0 not yet an area of effect): its creator the effect's (0x007E4720), none where that
    /// is not a `CCObject`; its shape and tag from the effect's int 0 (0x007E4DA0); stationary at a location; the
    /// ability; the effect's string 0, where there is one, its script (0x00651A90); attached to the holder (0x007E64D0);
    /// added to the area at the place (slot 62, 0x007E60D0), whose scan lists those already inside and sends them ENTER
    /// only when the holder's events byte (+4, [`Notify::Told`]) is set: the area of effect's ENTER is switched to that byte for
    /// the join and put back after (0x007A0435..0x007A047D). The byte is its constructor's 1 (0x0079F460) but for the
    /// holder's bulk passes over its effects (0x007A16F0, slot 7's 0x007A1710 and slot 6's 0x007A17D0, which sets it to
    /// its argument, 0 from every caller): an effect kept through a removal of them all (`remove_all_effects_keep`, its
    /// object 0 put back to none) and applied again with them makes a new area of effect that sends no ENTER. Then the
    /// effect's id kept (+0x49C) and its object 0 the area of effect. One made already is only attached again, in the
    /// area of effect's own update (`Functions::attach_loaded`: only a load leaves one without an owner, 0x007A0360).
    ///
    /// The area is the holder itself where it is an area (slot 8), else the area of a holder that is a `CCObject` (slot
    /// 0x18, then its slot 0xA0); none for any other holder (the module) or an object in no area. `StartEffectVisual`
    /// (0x0079FC10, CALLs at 0x007A0348 and 0x007A0396) runs only where there is an area, both for one made already and
    /// before one is made.
    ///
    /// The answer ([`AreaOfEffectApplied`]) is the handler's, which the apply answers (0x007A0E30) and on which
    /// `AddEffect` (0x007A1920) marks the effect invalid where it refuses.
    pub(crate) fn apply_area_of_effect(
        &mut self,
        holder: u32,
        e: &mut EffectData,
        notify: Notify,
    ) -> AreaOfEffectApplied {
        let Some(h) = self.world.get(holder) else {
            return AreaOfEffectApplied::NoHolder;
        };
        let at_location = h.kind == ObjectType::Area;
        let in_area = |area: u32| self.world.get(area).is_some_and(|a| a.kind == ObjectType::Area);
        let (area, centre, facing) = if at_location {
            let v = |i: usize| e.script.vectors.get(i).copied().unwrap_or(Vec3::ZERO);
            (Some(holder), v(0), v(1).x)
        } else if h.kind.is_object() && in_area(h.area) {
            (Some(h.area), h.position, h.facing())
        } else {
            (None, Vec3::ZERO, 0.0)
        };
        if let Some(&made) = e.script.objects.first()
            && self.world.get(made).is_some_and(|o| o.aoe.is_some())
        {
            if area.is_some() {
                crate::game::effects::visuals::make_named(self.world, holder, e); // CALL 0x0079FC10 at 0x007A0348
            }
            return AreaOfEffectApplied::MadeAlready;
        }
        let Some(area) = area else {
            return AreaOfEffectApplied::NoArea(notify);
        };
        crate::game::effects::visuals::make_named(self.world, holder, e); // CALL 0x0079FC10 at 0x007A0396
        let row = e.script.ints.first().copied().unwrap_or(0);
        let (mut a, tag) = AoeData::shaped(self.data, row);
        // The effect's creator stays when no object has that id (a destroyed caster); only one found that is not a CCObject
        // (an area, slot 0x18 answering 0) is reset to -1 (`ApplyAreaOfEffect` 0x007A04BA).
        a.creator = match self.world.get(e.creator) {
            Some(o) if !o.kind.is_object() => OBJECT_INVALID,
            _ => e.creator,
        };
        a.stationary = at_location;
        a.ability = e.ability;
        a.effect = e.id;
        let id = self.world.add(ObjectType::AreaOfEffect, &tag, "", area, centre);
        a.place_corners(centre, facing);
        if let Some(o) = self.world.get_mut(id) {
            o.set_facing(facing);
            // The effect's string 0 its event script where it is not empty (0x00651A90: +0x26C, and +0x288 so the save
            // writes it); else none, the constructor's.
            if let Some(s) = e.script.strings.first().filter(|s| !s.is_empty()) {
                o.script = s.clone();
            }
            o.aoe = Some(a);
        }
        match e.script.objects.first_mut() {
            Some(o) => *o = id,
            None => e.script.objects.push(id),
        }
        attach_to_object(self.world, id, holder); // CALL 0x007E64D0 at 0x007A0430
        count_on_walk_grid(self.world, id); // slot 62, 0x007E6286
        // The join's ENTERs pass only with the holder's events byte set: the type is switched to it for the join and put
        // back after (0x007A0435..0x007A047D), a new area of effect having it on.
        let enter_enabled = self.world.get(id).is_some_and(|o| !o.disabled_events.contains(&ENTER)); // 0x007A043D
        self.world.set_event_enabled(id, ENTER, notify == Notify::Told);
        scan_area_of_effect(self.world, id, None, None);
        self.world.set_event_enabled(id, ENTER, enter_enabled);
        AreaOfEffectApplied::Made
    }

    /// `EffectsManager::RemoveAreaOfEffect` (0x007A0520), EFFECT_TYPE_AOE's remove handler (DAOLib
    /// dev/script_commands/aoe.md): the area of effect the effect's object 0 names (+0x78; one that is not an area of effect,
    /// slot 0xC null, is left alone, 0x007A0568) has its +0x49C set to -1 and its destroy asked (slot +0x198, 0x00696A60:
    /// `DestroyObject(0)`, nothing where one is pending), whose event then ends it ([`update_areas_of_effect`]); then,
    /// whatever object 0 named, the effect's object 0 is -1 (`SetObject(0, -1)` at 0x007A058F, with +0x78 at 0x007A0588), so
    /// an effect kept and applied again makes a new area of effect; an effect with no object yet (its +0x78 -1: it never
    /// made one) gets its object 0 all the same, `SetObject` (0x00A5B950) growing the array to hold it (0x00A5B9CF). Its
    /// visual's stop (`RemoveVisualEffect` 0x007A0150, CALL at 0x007A0598) is its callers' (`VISUAL_REMOVE_HANDLER_TYPES`).
    ///
    /// Left: the exits for a holder not there (0x007A053F) and a null effect (0x007A0548), which neither caller
    /// (`end_effect`, `run_remove_handlers`: an effect read off a holder found) can take. Its answer is 1 on every path (0x007A059F), which `RemoveEffect`
    /// (0x007A08E0) answers in turn (the JMP at 0x007A096C to its return): what follows from a 1 is its callers', `EndEffect`
    /// (the CMP at 0x007A0AB9: the holder's slot 0x34 and the effect kept invalid, `end_effect`) and `RemoveEffectKeep` (the
    /// CMP at 0x007A0C64: the holder's slot 0x34), so nothing is answered here.
    pub(crate) fn remove_area_of_effect(&mut self, e: &mut EffectData) {
        match e.script.objects.first_mut() {
            Some(o) => {
                area_of_effect_effect_ended(self.world, *o);
                *o = OBJECT_INVALID;
            }
            None => e.script.objects.push(OBJECT_INVALID),
        }
    }

    /// Its removal from its area (slot 64, 0x007E5670, from `CCObject::EventHandler`'s destroy at 0x00698B41): the EXITs
    /// of [`Self::exit_listed_inside`]. Then it is gone.
    fn destroy_area_of_effect(&mut self, aoe: u32) {
        remove_from_area(self, aoe);
        self.world.destroy(aoe);
    }

    /// 0x007E5560 (bNow 1): EXIT at once to each creature of the area listed in the area of effect and still inside its
    /// shape, taken off; one listed but outside gets none; in the order of [`creatures_in`].
    fn exit_listed_inside(&mut self, aoe: u32) {
        let Some((a, centre)) = self.world.get(aoe).and_then(|o| o.aoe.clone().map(|a| (a, o.position))) else {
            return;
        };
        // 0x007E5594: the walk of the area's own list by index, in the order the creatures joined it (not by id).
        for creature in creatures_in(self.world, aoe) {
            let inside = self.world.get(creature).is_some_and(|c| a.contains(centre, c.position));
            if !inside {
                continue;
            }
            list_in(self.world, creature, aoe, false);
            if let Some(e) = region_event(self.world, aoe, false, creature)
                && let Err(error) = self.run_on_object(aoe, e)
            {
                self.log.push(format!("area of effect {aoe}: event {EXIT}: {error}"));
            }
        }
    }

    /// Its destroy event (AI event 11). With its effect still on (+0x49C not -1), the handler 0x007E4A50 removes that
    /// effect from its owner (0x007A1740, the removal by id 0x007A0C90; an area or an object) and goes no further: the
    /// effect's remove asks for the destroy again ([`Self::remove_area_of_effect`]), whose event ends it; where
    /// the owner holds no such effect it stays. Else `CCObject`'s handler: destroyed where destroyable
    /// ([`Self::destroy_area_of_effect`]), its destroy otherwise pending for ever, as `world::destroy::deliver` keeps it.
    /// Delivered by the drain at the event's place in the queue (`AIMaster::ProcessEvent` 0x0064A8C0,
    /// `World::next_due_event`).
    pub(crate) fn area_of_effect_destroy_event(&mut self, aoe: u32) {
        let Some((owner, effect, destroyable)) = self
            .world
            .get(aoe)
            .and_then(|o| o.aoe.as_ref().map(|a| (a.owner, a.effect, o.destroyable())))
        else {
            return;
        };
        if effect >= 0 {
            // The pending flag (+0x2BD) is cleared before the owner is looked up (0x007E4A5C..0x007E4AA3).
            if let Some(o) = self.world.get_mut(aoe) {
                o.destroy_pending = false;
            }
            if self.world.get(owner).is_some() {
                crate::game::effects::life::remove_effect_by_id(self, owner, effect); // CALL 0x007E4A91
                return;
            }
            // Neither an area nor an object (JZ at 0x007E4AAA): on to CCObject::EventHandler (0x007E4AD8).
        }
        if destroyable {
            self.destroy_area_of_effect(aoe);
        } else if let Some(o) = self.world.get_mut(aoe) {
            o.destroy_pending = true;
        }
    }
}

/// `CCAreaOfEffectObject::RemoveFromArea` (slot 64, 0x007E5670): where `CCObject::Area` (0x00695180) finds an area,
/// `ExitListedCreatures(1)` (0x007E5689) and the area of effect taken off the area's lists (`CCArea::RemoveObject`
/// 0x0068B050 at 0x007E569B, which queues EXIT only for the controlled creature, and the area's list of areas of effect,
/// +0x1C0, at 0x007E56B6); with none (`JZ` at 0x007E567E) no EXIT is raised. Either way its area id (+0x254) is set to
/// -1 (0x007E5742, 0x007E5751, 0x007E575F; [`World::remove_area_of_effect_object`]): it is in no area after, so an add to the same area joins it again (slot 62,
/// 0x007E60D0, finds it among the area's objects no longer: [`Functions::join_area`]), and one whose owner is not put back
/// stays in none.
///
/// The walk grid's cells it counted are given back then (0x007E56BB..0x007E573D, [`give_back_on_walk_grid`]).
fn remove_from_area(f: &mut Functions<'_>, aoe: u32) {
    if f.world.area(aoe).is_some() {
        f.exit_listed_inside(aoe);
    }
    give_back_on_walk_grid(f.world, aoe);
    f.world.remove_area_of_effect_object(aoe);
}

/// The area of effect's part of [`Functions::remove_area_of_effect`] on the world alone: the removal of EFFECT_TYPE_AOE's
/// native handler (0x007A0520) raises no script event, so a holder destroyed (`World::destroy`: its effects ended with the
/// script events off, 0x007A16F0) ends it the same way. Only an area of effect (slot 0xC, 0x007A0564; none for any other
/// object or an id no object has) is touched.
pub(crate) fn area_of_effect_effect_ended(world: &mut World, aoe: u32) {
    let now = world.now;
    let Some(a) = world.get_mut(aoe).and_then(|o| o.aoe.as_mut()) else {
        return;
    };
    a.effect = -1; // 0x007A056C
    crate::world::destroy::queue(world, aoe, now); // slot 0x198 at 0x007A0580
}

/// The walk grid's part of a stationary area of effect's placement (`CCAreaOfEffectObject::SetLocation`, slot 62,
/// 0x007E60D0, 0x007E6286-0x007E63B5): the cells round its centre that it holds (its own containment, [`AoeData::contains`]
/// at its position, slot 0x180 at 0x007E6365) counted into their placeable counters on its area's grid
/// ([`crate::ai::pathfinding::grid::WalkGrid::mark_area_of_effect`]; `AreaGridMap::Find` 0x00A486A0 for the area's id), the
/// counter the pathfinder's cost and the counted free test read. Nothing for an area of effect on an object (stationary
/// +0x4A4 clear), an area whose grid is not loaded (0x007E62C3), or one counted already (the placement is refused while the
/// area lists it, 0x007E6100).
pub(crate) fn count_on_walk_grid(world: &mut World, aoe: u32) {
    let Some((area, at, a)) = world.get(aoe).and_then(|o| {
        o.aoe
            .as_ref()
            .filter(|a| a.stationary)
            .map(|a| (o.area, o.position, a.clone()))
    }) else {
        return;
    };
    let Some(grid) = world.walk_grid_mut(area) else { return };
    if grid.area_of_effect_marked(aoe) {
        return;
    }
    grid.mark_area_of_effect(aoe, at, a.radius, |p| a.contains(at, p));
    world.walk_grids.changed();
}

/// The walk grid's part of its removal from its area (slot 64, `RemoveFromArea` 0x007E5670, 0x007E56BB..0x007E573D): the
/// cells it counted given back ([`crate::ai::pathfinding::grid::WalkGrid::unmark_area_of_effect`]).
fn give_back_on_walk_grid(world: &mut World, aoe: u32) {
    let Some(area) = world.get(aoe).map(|o| o.area) else {
        return;
    };
    let Some(grid) = world.walk_grid_mut(area) else { return };
    if !grid.area_of_effect_marked(aoe) {
        return;
    }
    grid.unmark_area_of_effect(aoe);
    world.walk_grids.changed();
}

/// A grid read again for `area` ([`World::set_walk_grid`]): every stationary area of effect already in it counted as its
/// placement counted it into the grid the exe had from the area's load on (the load places them, 0x0067E0D0 to slot 62).
pub(crate) fn count_areas_of_effect_on_walk_grid(world: &mut World, area: u32) {
    let placed: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| world.get(id).is_some_and(|o| o.area == area && o.aoe.is_some()))
        .collect();
    for id in placed {
        count_on_walk_grid(world, id);
    }
}

/// What the enter and exit scan (0x007E5950) starts short of the least x by, beside the radius: the double at 0x00AE70F8
/// (`FSUB` at 0x007E5A18).
const SCAN_MARGIN: f32 = 0.5;

/// The enter and exit scan (0x007E5950), run when an area of effect joins its area (0x007E63F9), moves (slot 31, +0x7C,
/// 0x007E64A0, which `CCObject::SetPosition` 0x00695540 calls with the centre it left) and is attached again
/// (0x007E5E46). Nothing for one in no area (`GetArea` slot 0xA0 null, 0x007E5977). It walks the area's list by x
/// (+0x690, [`crate::world::World::objects_by_x`]) from the first index whose x is not below the least x of the centres
/// less the radius and 0.5 (`FindObjectIndexByX` 0x0067CD00, [`crate::world::area_index::find_index_by_x`]; where it finds none,
/// every object below, the index stays the 0 it was set to at 0x007E59C7 and the whole list is walked), and stops after an
/// object, not inside, whose x is more than the radius past the greatest (0x007E5CB3). An object not there, not active
/// (slot 0x6C, 0x00699FA0) or dead is stepped past without that stop. Only an active creature (type byte 6) not dead
/// (ForScript_IsDead, asked of every object: `World::is_dead`) counts: [`area_of_effect_membership`]. Its two arguments are `from`
/// (param_2: for a move the sphere's current centre, the move's slot pushing its own +0x120) and `centre`, the override
/// (param_3, tested against null at 0x007E597F: the centre it left; null for the others, and then the object's own +0x120, `MOVAPS XMM0,[ESI+0x120]` at 0x007E5986,
/// else `MOVAPS XMM0,[EDI]` at 0x007E5981).
pub(crate) fn scan_area_of_effect(world: &mut World, aoe: u32, from: Option<Vec3>, centre: Option<Vec3>) {
    let Some((own, radius)) = world
        .get(aoe)
        .and_then(|o| o.aoe.as_ref().map(|a| (o.position, a.radius)))
    else {
        return;
    };
    let Some(area) = world.area(aoe) else {
        return; // 0x007E5977
    };
    let centre = centre.unwrap_or(own);
    let (low, high) = from.map_or((centre.x, centre.x), |f| (f.x.min(centre.x), f.x.max(centre.x)));
    let list = world.objects_by_x(area);
    let x_of = |id: u32| world.get(id).map(|o| o.position.x);
    let start = crate::world::area_index::find_index_by_x(&list, low - radius - SCAN_MARGIN, x_of).unwrap_or(0);
    for &id in &list[start..] {
        let Some(o) = world.get(id).filter(|o| o.kind.is_object()) else {
            continue;
        };
        if !o.is_active() || world.is_dead(id) {
            continue;
        }
        let creature = o.kind == ObjectType::Creature;
        let inside = creature && area_of_effect_membership(world, aoe, id, from, centre);
        // 0x007E5C95: the object's x read again, after its events were queued.
        if !inside && world.get(id).is_some_and(|o| o.position.x - high > radius) {
            return;
        }
    }
}

/// One creature's part of the scan (0x007E5950, 0x007E5B23–0x007E5D57): whether it is inside now. A sphere scanned with a `from`
/// first enters a creature not listed that the segment from `centre` to `from` passed within the radius of while it is
/// not within the radius of `from` (pushed and ENTER; then the test below takes it off with an EXIT, 0x007E5B4D). The point
/// the segment is measured to is the creature's position plus `centre` (read, 0x007E5B29 to 0x007E5B56: the listing adds the
/// two, where the nearest point to the creature would take its position alone), so it finds one only near the origin
/// or on a line through it: the exe's own reading, kept. Inside (a sphere: the 3D distance to `from` within the radius, 0x007E5C17,
/// or to the centre where there is no `from`, 0x007E5CBE; anything else: slot 0x180, [`AoeData::contains`]) and not listed: pushed
/// onto the creature's +0xBA8 (0x0076B540) and sent ENTER unless withheld ([`enter_withheld`]). Outside and listed:
/// taken off (0x004E9640) and sent EXIT. All queued.
fn area_of_effect_membership(world: &mut World, aoe: u32, creature: u32, from: Option<Vec3>, centre: Vec3) -> bool {
    let Some((a, own)) = world.get(aoe).and_then(|o| o.aoe.clone().map(|a| (a, o.position))) else {
        return false;
    };
    let Some(at) = world.get(creature).map(|c| c.position) else {
        return false;
    };
    let mut was = listed(world, creature, aoe);
    let inside = if a.shape == b'S' {
        if let Some(from) = from
            && !was
            && at.distance(nearest_point_on_segment(centre, from, at + centre)) <= a.radius // 0x007E5B4D, 0x007E5B95
            && at.distance(from) > a.radius
        // 0x007E5BC5
        {
            list_in(world, creature, aoe, true);
            queue_region_event(world, aoe, true, creature);
            was = true;
        }
        at.distance(from.unwrap_or(centre)) <= a.radius // 0x007E5C17 (`from`), 0x007E5CBE (null `from`)
    } else {
        a.contains(own, at)
    };
    if inside && !was {
        list_in(world, creature, aoe, true);
        if !enter_withheld(world, creature) {
            queue_region_event(world, aoe, true, creature);
        }
    } else if !inside && was {
        list_in(world, creature, aoe, false);
        queue_region_event(world, aoe, false, creature);
    }
    inside
}

/// One area of effect's update at its turn in the world pass (`CCAreaOfEffectObject::Update` 0x007E4AF0, slot 0x15C, run by
/// `World_Update` 0x0064B010 in AI level 0, where its constructor puts it: `AIMaster::SetAILevel(this, 0)` at 0x007E6085), not
/// held (`World::update_held`):
/// - one still without an owner (+0x118 -1, as a load leaves it) held by an effect of an object or area is attached to
///   it (the apply handler's second branch, 0x007A0230 at 0x007A0360, run again when the holder's effects are applied
///   after a load: `Functions::attach_loaded`);
/// - one whose placing at its owner is pending (+0x4C4, `AoeData::linked`) and whose owner is there (0x007E4AF0): put in
///   the owner's area at its position (slot 62, 0x007E60D0, which does nothing for an area it is in already), the
///   flag cleared. Nothing else moves an area of effect with its owner: walking does not (read: the update scans
///   nothing and the owner's `SetPosition` 0x006B5EF0 reaches only its own crossings), a creature's location set
///   does ([`Functions::carry_attached`]);
/// - `CCAreaOfEffectObject::Update` (vfunction88, 0x007E4AF0): its first update runs AOE_HEARTBEAT (74) at once on its
///   script (creator +0x4AC, object 0 itself, int 0 its ability; later heartbeats are its scripts' `DelayEvent`); a
///   one of duration type 2 (+0x4BC == 2, `EFFECT_DURATION_TYPE_TEMPORARY`) counts its milliseconds (+0x4B8) down by its `ObjectTimer` +8, the milliseconds since its
///   own last update (`ObjectTimer::Update` 0x006FA1D0, read after the heartbeat), and, when those are as many or more,
///   destroys itself (slot 103, `DestroyObject(0)`) and returns there (0x007E4C18-0x007E4C3A), before its effects holder
///   (+0x70 slot +0x10, 0x007E4C43) and its `StepCommands` (0x007E4C52), which run only when it goes on. Its re-placing at
///   its owner after a load (+0x4C4) is not modelled, as no area of effect is saved (#322). It does no scan.
///
/// Whether the update goes on to the effects and the step: not where it destroyed itself, nor where it did not run.
pub fn update_area_of_effect(functions: &mut Functions<'_>, aoe: u32, frame_ms: f32) -> bool {
    if functions.world.update_held(aoe) || functions.world.get(aoe).is_none_or(|o| o.aoe.is_none()) {
        return false;
    }
    let now = functions.world.now;
    // The update's `ObjectTimer` +8 (whole milliseconds: `ObjectTimer::Update` 0x006FA1D0).
    let elapsed_ms = functions.world.update_ms(aoe, frame_ms) as u32;

    functions.attach_loaded(aoe);
    functions.place_at_owner(aoe);
    let Some(o) = functions.world.get_mut(aoe) else {
        return false;
    };
    let Some(a) = o.aoe.as_mut() else { return false };
    if std::mem::take(&mut a.heartbeat_pending) {
        let mut e = EventData::new(HEARTBEAT);
        e.creator = a.creator;
        e.objects = vec![aoe];
        e.ints = vec![a.ability];
        if let Err(error) = functions.run_on_object(aoe, e) {
            functions
                .log
                .push(format!("area of effect {aoe}: event {HEARTBEAT}: {error}"));
        }
    }
    let Some(o) = functions.world.get_mut(aoe) else {
        return false;
    };
    let Some(a) = o.aoe.as_mut() else { return false };
    // 0x007E4BFE `CMP byte [ESI+0x4BC], 0x2`; 0x007E4C16 `CMP EAX, ECX; JA` (time left above the update's: counted down);
    // else slot 0x198 (`DestroyObject(0)`) and `RET`.
    if a.duration_type == crate::game::effects::DURATION_TEMPORARY {
        if a.duration_ms <= elapsed_ms {
            crate::world::destroy::queue(functions.world, aoe, now);
            return false;
        }
        a.duration_ms -= elapsed_ms;
    }
    true
}

/// Every area of effect's update by id: what a test of them runs in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn update_areas_of_effect(functions: &mut Functions<'_>, elapsed_ms: u32) {
    for aoe in functions.world.ids() {
        update_area_of_effect(functions, aoe, elapsed_ms as f32);
    }
}

impl Functions<'_> {
    /// The apply handler's second branch (0x007A0230 at 0x007A0360): an area of effect with no owner yet (+0x118 -1) is
    /// attached (0x007E64D0) to the object or area whose effect names it in its object 0, where the effect is of the
    /// native area-of-effect type. After a load the effects are on their holders and the areas of effect restored
    /// without owners (the new save format keeps none: the load 0x007E5060 reads +0x118 only from `LinkedToObject`).
    fn attach_loaded(&mut self, aoe: u32) {
        if !self
            .world
            .get(aoe)
            .and_then(|o| o.aoe.as_ref())
            .is_some_and(|a| a.owner == OBJECT_INVALID)
        {
            return;
        }
        let holder = self.world.ids().into_iter().find(|&id| {
            self.world.get(id).is_some_and(|h| {
                h.effects
                    .valid()
                    .any(|e| e.kind == crate::game::effects::TYPE_AOE && e.script.objects.first() == Some(&aoe))
            })
        });
        if let Some(holder) = holder {
            attach_to_object(self.world, aoe, holder); // CALL 0x007E64D0 at 0x007A0370
        }
    }

    /// The update's placing at the owner (0x007E4AF0): where +0x4C4 is set and the owner (+0x118) is an object there, the
    /// area of effect is added to the owner's area at its position (slot 62, 0x007E60D0: nothing where it is in that
    /// area already, else its leaving the old one, [`Self::exit_listed_inside`], and its join, scan and all); the flag
    /// is cleared.
    fn place_at_owner(&mut self, aoe: u32) {
        let Some(owner) = self
            .world
            .get(aoe)
            .and_then(|o| o.aoe.as_ref())
            .filter(|a| a.linked)
            .map(|a| a.owner)
        else {
            return;
        };
        let Some((area, at)) = self.world.object(owner).map(|o| (o.area, o.position)) else {
            return;
        };
        self.join_area(aoe, area, at);
        if let Some(a) = self.world.get_mut(aoe).and_then(|o| o.aoe.as_mut()) {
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
    fn join_area(&mut self, aoe: u32, area: u32, at: Vec3) {
        if self.world.get(aoe).is_none_or(|o| o.area == area) {
            return;
        }
        remove_from_area(self, aoe);
        if let Some(o) = self.world.get_mut(aoe) {
            o.position = at;
        }
        self.world
            .add_object(aoe, area, crate::world::area_objects::Entry::Arrival);
        if let Some(o) = self.world.get_mut(aoe) {
            let facing = o.facing();
            if let Some(a) = o.aoe.as_mut() {
                a.place_corners(at, facing);
            }
        }
        count_on_walk_grid(self.world, aoe);
        scan_area_of_effect(self.world, aoe, None, None);
    }

    /// What a creature's location set does to the areas of effect attached to it (read): the loop at the end of the
    /// creature's add to its area (`CCCreature` slot 62, 0x006B6BC0 at 0x006B6C9C: slot 62 of each area of effect it
    /// holds, [`Self::join_area`]) and `0x006B3070`, run after it and by the jump commands, which re-attaches each
    /// (0x007E5D80): the creature's own listing of it taken off, EXIT now to those inside (0x007E5560), the area of
    /// effect set at the creature's position (`CCObject::SetPosition` 0x00695540, force 0: its own scan with the centre
    /// it left, slot 31, when it is not there already; its rectangle's corners stay where they were), the creature
    /// listed in it again and one more scan. Walking does not come here (it is [`move_linked_objects`]'s, 0x006969F0:
    /// the position only): an area change (a script's SetLocation to another area, command 458) and a jump (the
    /// host's, `paragon::scripting`) do. A creature that
    /// holds none does nothing. The attached are taken in id order (the creature's +0xB98 order is that of attaching).
    pub fn carry_attached(&mut self, creature: u32) {
        let Some((area, at)) = self
            .world
            .get(creature)
            .filter(|c| c.kind == ObjectType::Creature)
            .map(|c| (c.area, c.position))
        else {
            return;
        };
        // `CCCreature::ReattachAreasOfEffect` (0x006B3070): the regions the place is in are gathered, and the attached
        // areas of effect carried, only for an area that is there (0x006B30F6), a creature that is active (slot 0x6C,
        // 0x006B3114) and not dead (slot 0x1D0, 0x006B3131); the carrying also not for one in a conversation
        // (`IsInConversation` 0x006A2960, 0x006B3150). `regions_at` is empty for one not active or dead.
        let carries = self.world.get(area).is_some() && !self.world.creature_dead(creature);
        let carries = carries && self.world.get(creature).is_some_and(|c| c.active);
        let had = self.world.get(creature).is_some_and(|c| !c.creature.regions.is_empty());
        let attached = if carries && !enter_withheld(self.world, creature) {
            owned_areas_of_effect(self.world, creature)
        } else {
            Vec::new()
        };
        for aoe in attached {
            self.join_area(aoe, area, at);
            // `ReattachToOwner` goes on only where the area of effect's area (slot 0xA0) is the area argument (`JNZ` 0x007E5DB0).
            if self.world.get(aoe).is_none_or(|o| o.area != area) {
                continue;
            }
            // The id is taken off the creature's list under a test (listed, or the creature not active, or dead: 0x007E5DDA); an id
            // not listed is taken off a list that does not hold it, so the test changes no list and the removal is made whole.
            list_in(self.world, creature, aoe, false);
            self.exit_listed_inside(aoe);
            set_position(self.world, aoe, at);
            list_in(self.world, creature, aoe, true);
            scan_area_of_effect(self.world, aoe, None, None);
        }
        // Then, when the old set was not empty or the gather found any (0x006B31AB), the set diffed with the old
        // (`UpdateTriggerSet`, [`enter_regions`]: ENTER and EXIT now, the set stored where one was raised, 0x006B31C2).
        // The gather is made here, after the carrying, not before it as the exe does: `regions` also holds the listing of
        // the creature's own areas of effect (+0xB98 in the exe, a list apart from the trigger set +0xBA8), and a set
        // gathered while they still stand where they were would have the creature leave them.
        let set = if carries {
            regions_at(self.world, creature)
        } else {
            Vec::new()
        };
        if had || !set.is_empty() {
            enter_regions(self.world, creature, set);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::{
        DESTROY_OBJECT, EFFECT_AREA_OF_EFFECT, ENGINE_APPLY_EFFECT_AT_LOCATION, ENGINE_APPLY_EFFECT_ON_OBJECT,
        GET_AOE_FLAGS, GET_CREATURES_IN_AOE, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT,
        GET_EVENT_TARGET, GET_EVENT_TYPE, IS_IN_AOE, PRINT_INTEGER, PRINT_OBJECT, SET_AOE_FLAGS,
    };
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Value;
    use Value::{Int as I, Object as O};
    use std::sync::Arc;

    /// objects.rs's array of objects (`object[]`).
    const OBJECTS: u8 = 0x43;

    /// A world with an area, a creature in it, a trigger and an area of effect: (world, creature, trigger, area of effect).
    fn regions_world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData::default());
        (w, c, trigger, aoe)
    }

    /// The ENTER and EXIT events queued, in order: (to whom, kind).
    fn crossings(w: &mut World) -> Vec<(u32, i32)> {
        crate::test_support::events(w)
            .into_iter()
            .filter(|e| e.1 == ENTER || e.1 == EXIT)
            .map(|e| (e.0, e.1))
            .collect()
    }

    fn regions(w: &World, c: u32) -> Vec<u32> {
        w.get(c).unwrap().creature.regions.clone()
    }

    /// A living creature standing at `at` in an area holding a sphere area of effect of radius 1 at the origin and a
    /// walked trigger over (-1..1, -1..1): (world, area, creature, trigger, area of effect).
    fn affecting_world(at: Vec3) -> (World, u32, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, at);
        w.set_dead_for_test(c, false);
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 1.0,
            ..AoeData::default()
        });
        (w, area, c, trigger, aoe)
    }

    /// Slot +0x180 of an area of effect (0x0073F084) holds for the creature's position: it is affecting.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_lists_an_area_of_effect_holding_the_position() {
        let (w, _, c, _, aoe) = affecting_world(Vec3::new(0.0, 0.0, 0.5));
        assert!(regions_at(&w, c).contains(&aoe));
    }

    /// An area of effect's test is in 3D: right above its centre but past its radius, it is not listed.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_leaves_an_area_of_effect_not_holding_the_position() {
        let (w, _, c, _, aoe) = affecting_world(Vec3::new(0.0, 0.0, 2.0));
        assert!(!regions_at(&w, c).contains(&aoe));
    }

    /// A trigger's slot +0x180 (0x00799130) counts crossings of its outline in x and y: far above it, it holds.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_lists_a_trigger_by_its_outline_whatever_the_height() {
        let (w, _, c, trigger, _) = affecting_world(Vec3::new(0.5, 0.0, 50.0));
        assert_eq!(regions_at(&w, c), [trigger]);
    }

    /// Outside both the trigger's outline and the sphere: nothing listed.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_leaves_a_trigger_outside_its_outline() {
        let (w, _, c, _, _) = affecting_world(Vec3::new(2.0, 0.0, 0.0));
        assert!(regions_at(&w, c).is_empty());
    }

    /// Only the creature's own area's +0x1C0 vector is walked: a region of another area holding the place is not listed.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_walks_only_the_creatures_own_area() {
        let (mut w, _, c, trigger, aoe) = affecting_world(Vec3::new(0.5, 0.0, 0.0));
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let far = w.add(ObjectType::AreaOfEffect, "f", "f", other, Vec3::ZERO);
        w.get_mut(far).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 1.0,
            ..AoeData::default()
        });
        let far_trigger = w.add(ObjectType::Trigger, "g", "g", other, Vec3::ZERO);
        let outline = w.triggers[0].1.clone();
        w.triggers.push((far_trigger, outline));
        let mut want = vec![trigger, aoe];
        want.sort_unstable();
        assert_eq!(regions_at(&w, c), want);
    }

    /// VectorContains (0x0073F033) keeps each region once: holding both, each is listed exactly once.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_lists_each_region_once() {
        let (w, _, c, trigger, aoe) = affecting_world(Vec3::new(0.5, 0.0, 0.0));
        let set = regions_at(&w, c);
        assert_eq!(set.len(), 2);
        assert_eq!(set.iter().filter(|&&r| r == trigger).count(), 1);
        assert_eq!(set.iter().filter(|&&r| r == aoe).count(), 1);
    }

    /// The answer (EBX, 1 only once one is pushed at 0x0073F092) gates `RefreshTriggerMembership`'s diff (0x006B301F):
    /// nothing found and an empty old set raises nothing; one found is stored and sent ENTER.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_answers_whether_any_was_found() {
        let (mut w, _, c, trigger, _) = affecting_world(Vec3::new(2.0, 0.0, 0.0));
        refresh_trigger_membership(&mut w, c);
        assert!(crossings(&mut w).is_empty());
        assert!(regions(&w, c).is_empty());
        w.get_mut(c).unwrap().position = Vec3::new(0.5, 0.0, 50.0);
        refresh_trigger_membership(&mut w, c);
        assert_eq!(regions(&w, c), [trigger]);
        assert_eq!(crossings(&mut w), [(trigger, ENTER)]);
    }

    /// A member whose object is gone (GetObjectById null, 0x0073F073) is skipped, not listed.
    #[test]
    fn get_areas_of_effect_affecting_0x0073efe0_skips_a_member_gone() {
        let (mut w, _, c, trigger, aoe) = affecting_world(Vec3::new(0.5, 0.0, 0.0));
        w.destroy(aoe);
        assert_eq!(regions_at(&w, c), [trigger]);
    }

    /// Every event queued, in order: (to whom, the event).
    fn queued(w: &mut World) -> Vec<(u32, EventData)> {
        std::iter::from_fn(|| w.next_due_to())
            .map(|(to, q)| (to, q.event))
            .collect()
    }

    /// The event `CCObject::RaiseEnterOrExitEvent` (0x00698850) builds for a trigger: its creator and target the
    /// creature, int 0 0, object 0 the trigger.
    fn trigger_event(w: &mut World, trigger: u32, c: u32, kind: i32) {
        let due = queued(w);
        assert_eq!(due.len(), 1);
        let (to, e) = &due[0];
        assert_eq!(
            (*to, e.kind, e.creator, e.target, e.ints.clone(), e.objects.clone()),
            (trigger, kind, c, c, vec![0], vec![trigger])
        );
    }

    /// The area of effect's stub (0x007E4A30) puts its own creator (+0x4AC) and ability (+0x4D4) in the event, not the
    /// creature passed: its ENTER and EXIT carry them.
    #[test]
    fn raise_enter_or_exit_event_0x007e4a30_carries_the_area_of_effects_creator_and_ability() {
        let (mut w, c, _, aoe) = regions_world();
        let caster = w.add(ObjectType::Creature, "k", "k", w.get(c).unwrap().area, Vec3::ZERO);
        let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
        a.creator = caster;
        a.ability = 7;
        enter_regions(&mut w, c, vec![aoe]);
        enter_regions(&mut w, c, Vec::new());
        let due = queued(&mut w);
        let got: Vec<_> = due.iter().map(|(_, e)| (e.kind, e.creator, e.ints.clone())).collect();
        assert_eq!(got, [(ENTER, caster, vec![7]), (EXIT, caster, vec![7])]);
    }

    /// The stub passes the creature through as the target (0x007E4A44 to 0x00698850): the event goes to the area of
    /// effect's own script, its target the creature, its object 0 the area of effect; a creator of none stays none.
    #[test]
    fn raise_enter_or_exit_event_0x007e4a30_targets_the_creature_with_itself_as_object_0() {
        let (mut w, c, _, aoe) = regions_world();
        enter_regions(&mut w, c, vec![aoe]);
        let due = queued(&mut w);
        assert_eq!(due.len(), 1);
        let (to, e) = &due[0];
        assert_eq!(
            (*to, e.kind, e.creator, e.target, e.ints.clone(), e.objects.clone()),
            (aoe, ENTER, OBJECT_INVALID, c, vec![0], vec![aoe])
        );
    }

    /// 0x00799850's CALL 0x00698850 with entering 1: ENTER to the trigger, the creature its creator and target.
    #[test]
    fn raise_enter_or_exit_event_0x00799850_raises_enter_to_the_trigger() {
        let (mut w, c, trigger, _) = regions_world();
        enter_regions(&mut w, c, vec![trigger]);
        trigger_event(&mut w, trigger, c, ENTER);
    }

    /// 0x00799850's CALL 0x00698850 with entering 0: EXIT to the trigger, with the same creator, target and arguments.
    #[test]
    fn raise_enter_or_exit_event_0x00799850_raises_exit_to_the_trigger() {
        let (mut w, c, trigger, _) = regions_world();
        w.get_mut(c).unwrap().creature.regions = vec![trigger];
        enter_regions(&mut w, c, Vec::new());
        trigger_event(&mut w, trigger, c, EXIT);
    }

    /// The base's gate (0x00698490 on +0x28C): a trigger that switched EXIT off is sent none.
    #[test]
    fn raise_enter_or_exit_event_0x00799850_sends_nothing_where_the_type_is_switched_off() {
        let (mut w, c, trigger, _) = regions_world();
        w.get_mut(trigger).unwrap().disabled_events.insert(EXIT);
        w.get_mut(c).unwrap().creature.regions = vec![trigger];
        enter_regions(&mut w, c, Vec::new());
        assert!(queued(&mut w).is_empty());
    }

    /// Nothing in 0x00799850 or 0x00698850 asks whether the trigger is active: an inactive one is sent ENTER.
    #[test]
    fn raise_enter_or_exit_event_0x00799850_does_not_ask_whether_the_trigger_is_active() {
        let (mut w, c, trigger, _) = regions_world();
        w.get_mut(trigger).unwrap().active = false;
        enter_regions(&mut w, c, vec![trigger]);
        trigger_event(&mut w, trigger, c, ENTER);
    }

    /// A script trigger's slots +0x1E4 and +0x1E8 are `Stub::NoOp_4` (0x00455850): an enter and a leave queue the one
    /// event each and nothing else, and touch no other object.
    #[test]
    fn raise_enter_or_exit_event_0x00799850_does_nothing_more_for_a_script_trigger() {
        let (mut w, c, trigger, aoe) = regions_world();
        let state = |w: &World| {
            let o = w.get(aoe).unwrap();
            (o.position, o.area, o.active)
        };
        let before = state(&w);
        enter_regions(&mut w, c, vec![trigger]);
        trigger_event(&mut w, trigger, c, ENTER);
        assert_eq!(regions(&w, c), [trigger]);
        enter_regions(&mut w, c, Vec::new());
        trigger_event(&mut w, trigger, c, EXIT);
        assert!(regions(&w, c).is_empty());
        assert_eq!(state(&w), before);
    }

    /// Slot +0x17C with 0 at 0x006AE1C2: a region left is sent EXIT, the creature its target, and the set is stored.
    #[test]
    fn update_trigger_set_0x006ae100_sends_exit_to_a_region_left() {
        let (mut w, c, trigger, _) = regions_world();
        w.get_mut(c).unwrap().creature.regions = vec![trigger];
        enter_regions(&mut w, c, Vec::new());
        let due: Vec<_> = std::iter::from_fn(|| w.next_due_to()).collect();
        assert_eq!(due.len(), 1);
        assert_eq!(
            (due[0].0, due[0].1.event.kind, due[0].1.event.target),
            (trigger, EXIT, c)
        );
        assert!(regions(&w, c).is_empty());
    }

    /// Slot +0x17C with 1 at 0x006AE276: a region entered is sent ENTER, and the creature is listed in it.
    #[test]
    fn update_trigger_set_0x006ae100_sends_enter_to_a_region_entered() {
        let (mut w, c, trigger, aoe) = regions_world();
        enter_regions(&mut w, c, vec![trigger, aoe]);
        assert_eq!(crossings(&mut w), [(trigger, ENTER), (aoe, ENTER)]);
        assert_eq!(regions(&w, c), [trigger, aoe]);
        assert!(listed(&w, c, aoe));
    }

    /// The old list is walked first (0x006AE120-0x006AE1D0), the new set after (0x006AE1F0-0x006AE295): EXIT before ENTER.
    #[test]
    fn update_trigger_set_0x006ae100_raises_exits_before_enters() {
        let (mut w, c, trigger, aoe) = regions_world();
        w.get_mut(c).unwrap().creature.regions = vec![aoe];
        enter_regions(&mut w, c, vec![trigger]);
        assert_eq!(crossings(&mut w), [(aoe, EXIT), (trigger, ENTER)]);
        assert_eq!(regions(&w, c), [trigger]);
    }

    /// VectorContains at 0x006AE165 and 0x006AE21A: a region both in the old list and the new set is sent nothing.
    #[test]
    fn update_trigger_set_0x006ae100_sends_nothing_to_a_region_kept() {
        let (mut w, c, trigger, aoe) = regions_world();
        w.get_mut(c).unwrap().creature.regions = vec![trigger];
        enter_regions(&mut w, c, vec![trigger, aoe]);
        assert_eq!(crossings(&mut w), [(aoe, ENTER)]);
    }

    /// 0x006AE240-0x006AE24D: in a conversation an area of effect's ENTER is withheld, a trigger's is not.
    #[test]
    fn update_trigger_set_0x006ae100_withholds_an_aoes_enter_in_a_conversation() {
        let (mut w, c, trigger, aoe) = regions_world();
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        w.frozen.insert(c);
        enter_regions(&mut w, c, vec![trigger, aoe]);
        assert_eq!(crossings(&mut w), [(trigger, ENTER)]);
    }

    /// Nothing raised answers 0 and `RefreshTriggerMembership` stores nothing (`cmp al, 1` at 0x006B302D): an ENTER withheld
    /// alone leaves the regions as they were, and the next refresh after the conversation sends it.
    #[test]
    fn update_trigger_set_0x006ae100_stores_nothing_when_nothing_was_raised() {
        let (mut w, c, _, aoe) = regions_world();
        let mode = w.game_mode_controller.mode();
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        w.frozen.insert(c);
        enter_regions(&mut w, c, vec![aoe]);
        assert!(crossings(&mut w).is_empty());
        assert!(regions(&w, c).is_empty());
        w.game_mode_controller.set_mode_for_test(mode);
        w.frozen.remove(&c);
        enter_regions(&mut w, c, vec![aoe]);
        assert_eq!(crossings(&mut w), [(aoe, ENTER)]);
        assert_eq!(regions(&w, c), [aoe]);
    }

    /// GetObjectById null (0x006AE19D, 0x006AE233): an id naming no object is sent nothing and raises nothing, so a gone
    /// region left alone does not change the stored set.
    #[test]
    fn update_trigger_set_0x006ae100_skips_a_region_gone() {
        let (mut w, c, _, _) = regions_world();
        let gone = 0xDEAD;
        w.get_mut(c).unwrap().creature.regions = vec![gone];
        enter_regions(&mut w, c, Vec::new());
        assert!(crossings(&mut w).is_empty());
        assert_eq!(regions(&w, c), [gone]);
        enter_regions(&mut w, c, vec![gone]);
        assert!(crossings(&mut w).is_empty());
    }

    /// Slot +0x17C is called whatever the region does with the event: a region that has switched ENTER off queues none, yet the
    /// set is stored.
    #[test]
    fn update_trigger_set_0x006ae100_counts_a_switched_off_region_as_raised() {
        let (mut w, c, trigger, _) = regions_world();
        w.get_mut(trigger).unwrap().disabled_events.insert(ENTER);
        enter_regions(&mut w, c, vec![trigger]);
        assert!(crossings(&mut w).is_empty());
        assert_eq!(regions(&w, c), [trigger]);
    }

    /// 0x004EED78: ends equal in x, y and z give `a` whatever `p` is, untouched: a -0 against a +0 is equal
    /// (Vector3::Equals 0x004D4EB0's FUCOMPP), so the -0 is kept.
    #[test]
    fn nearest_point_on_segment_with_equal_ends_is_the_first_end() {
        assert_eq!(
            nearest_point_on_segment(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(7.0, 7.0, 7.0)
            ),
            Vec3::new(1.0, 2.0, 3.0)
        );
        let got = nearest_point_on_segment(
            Vec3::new(-0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(5.0, 5.0, 5.0),
        );
        assert_eq!(got.x.to_bits(), (-0.0f32).to_bits(), "a's -0 kept");
    }

    /// 0x004EEE27-0x004EEEBA: a point whose projection falls inside gives a + t * (b - a), t its share of the length.
    #[test]
    fn nearest_point_on_segment_projects_onto_the_segment() {
        assert_eq!(
            nearest_point_on_segment(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(4.0, 0.0, 0.0),
                Vec3::new(1.0, 3.0, 0.0)
            ),
            Vec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(
            nearest_point_on_segment(
                Vec3::new(2.0, 2.0, 0.0),
                Vec3::new(2.0, 6.0, 0.0),
                Vec3::new(-1.0, 5.0, 4.0)
            ),
            Vec3::new(2.0, 5.0, 0.0)
        );
    }

    /// The dot product and the length are 3D: z counts.
    #[test]
    fn nearest_point_on_segment_counts_z() {
        assert_eq!(
            nearest_point_on_segment(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 2.0),
                Vec3::new(5.0, 5.0, 1.0)
            ),
            Vec3::new(0.0, 0.0, 1.0)
        );
    }

    /// 0x004EEE5F: a share over 1 is held to 1: a point past `b` gives `b`.
    #[test]
    fn nearest_point_on_segment_past_the_second_end_is_the_second_end() {
        assert_eq!(
            nearest_point_on_segment(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(4.0, 0.0, 0.0),
                Vec3::new(9.0, 1.0, 0.0)
            ),
            Vec3::new(4.0, 0.0, 0.0)
        );
    }

    /// 0x004EEE78: a share under 0 is held to 0: a point before `a` gives `a`.
    #[test]
    fn nearest_point_on_segment_before_the_first_end_is_the_first_end() {
        assert_eq!(
            nearest_point_on_segment(
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(4.0, 1.0, 0.0),
                Vec3::new(-3.0, 2.0, 0.0)
            ),
            Vec3::new(1.0, 1.0, 0.0)
        );
    }

    /// 0x004EEE1C: unequal ends whose squared length is 0 as a float divide nothing: t is 0, and a + 0 * (b - a) turns
    /// a's -0 into +0 (where the equal ends keep it).
    #[test]
    fn nearest_point_on_segment_of_no_length_but_unequal_ends_adds_zero() {
        let got = nearest_point_on_segment(
            Vec3::new(-0.0, 0.0, 0.0),
            Vec3::new(1.0e-30, 0.0, 0.0),
            Vec3::new(5.0, 5.0, 5.0),
        );
        assert_eq!(got, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(got.x.to_bits(), 0.0f32.to_bits(), "+0, not a's -0");
    }

    /// Vector3::Equals 0x004D4EB0 compares exactly: ends one float step apart are unequal, so the share is worked and a
    /// point far past `b` gives `b`, not `a`.
    #[test]
    fn nearest_point_on_segment_with_ends_one_float_step_apart_projects() {
        let b = Vec3::new(f32::from_bits(1.0f32.to_bits() + 1), 1.0, 1.0);
        assert_eq!(
            nearest_point_on_segment(Vec3::new(1.0, 1.0, 1.0), b, Vec3::new(5.0, 1.0, 1.0)),
            b
        );
    }

    /// 0x004EEE6A, 0x004EEE83: a NaN share is held to neither 1 nor 0, so the result is NaN; NaN ends are never equal
    /// (Vector3::Equals' JP), so they too are worked through to NaN rather than giving `a`.
    #[test]
    fn nearest_point_on_segment_keeps_a_nan() {
        let got = nearest_point_on_segment(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(f32::NAN, 0.0, 0.0),
        );
        assert!(got.to_array().iter().all(|v| v.is_nan()), "{got:?}");
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);
        let got = nearest_point_on_segment(nan, nan, Vec3::new(1.0, 1.0, 1.0));
        assert!(got.to_array().iter().all(|v| v.is_nan()), "{got:?}");
    }

    /// persistent.gda's rows the tests use: 10 the dwarven pressure plate (a 1.5 by 1.5 rectangle), 1 a sphere of 3.
    const PERSISTENT: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[
            (TABLE_PERSISTENT, "Width", 10, 1.5),
            (TABLE_PERSISTENT, "Length", 10, 1.5),
            (TABLE_PERSISTENT, "Radius", 1, 3.0),
        ],
        strings: &[
            (TABLE_PERSISTENT, "Shape", 10, "R"),
            (TABLE_PERSISTENT, "Shape", 1, "C"),
            (TABLE_PERSISTENT, "Label", 10, "AOE_PRESSURE_PLATE_SQR_DWF"),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// The area of effect's script: prints its event's type, creator, target, int 0 and object 0, and whether the
    /// target is listed in OBJECT_SELF (IsInAOE).
    fn plate_script() -> Arc<Script> {
        let int = |i| Op::Const(Value::Int(i));
        let ev = || Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        };
        let print = |command: u16, mut get: Vec<Op>| {
            let mut ops = vec![int(0)];
            ops.append(&mut get);
            ops.push(Op::Action { command, args: 2 });
            ops
        };
        let mut ops = Vec::new();
        ops.extend(print(
            PRINT_INTEGER,
            vec![
                ev(),
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
            ],
        ));
        ops.extend(print(
            PRINT_OBJECT,
            vec![
                ev(),
                Op::Action {
                    command: GET_EVENT_CREATOR,
                    args: 1,
                },
            ],
        ));
        ops.extend(print(
            PRINT_OBJECT,
            vec![
                ev(),
                Op::Action {
                    command: GET_EVENT_TARGET,
                    args: 1,
                },
            ],
        ));
        ops.extend(print(
            PRINT_INTEGER,
            vec![
                int(0),
                ev(),
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
            ],
        ));
        ops.extend(print(
            PRINT_OBJECT,
            vec![
                int(0),
                ev(),
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
            ],
        ));
        ops.extend(print(
            PRINT_INTEGER,
            vec![
                Op::SelfObject,
                ev(),
                Op::Action {
                    command: GET_EVENT_TARGET,
                    args: 1,
                },
                Op::Action {
                    command: IS_IN_AOE,
                    args: 2,
                },
            ],
        ));
        ops.push(Op::Retn);
        Arc::new(Script::assemble("plate", ops))
    }

    struct Table;

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "plate").then(plate_script)
        }
    }

    /// What one event printed: type, creator, target, int 0, object 0, IsInAOE(target, self).
    fn printed(kind: i32, creator: u32, target: u32, ability: i32, aoe: u32, listed: bool) -> Vec<String> {
        vec![
            kind.to_string(),
            format!("{creator:x}"),
            format!("{target:x}"),
            ability.to_string(),
            format!("{aoe:x}"),
            i32::from(listed).to_string(),
        ]
    }

    fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<String> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut scripts = Table;
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut scripts);
        functions.data = Some(&PERSISTENT);
        machine.run(&script, &mut functions).unwrap();
        functions.log
    }

    /// One frame: the areas of effect's update, then the events due.
    fn frame(world: &mut World, ms: u32) -> Vec<String> {
        let mut scripts = Table;
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut scripts);
        functions.data = Some(&PERSISTENT);
        update_areas_of_effect(&mut functions, ms);
        let mut log = std::mem::take(&mut functions.log);
        creatures_moved(world);
        log.extend(crate::scripting::events::dispatch(world, &mut Table, Some(&PERSISTENT)).log);
        log
    }

    fn expire(world: &mut World) -> Vec<String> {
        let mut scripts = Table;
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut scripts);
        functions.data = Some(&PERSISTENT);
        crate::game::effects::age::expire_effects(&mut functions);
        functions.log
    }

    /// `ApplyEffectOnObject(duration_type, EffectAreaOfEffect(row, "plate.ncs"), target, duration)` by `caller`.
    fn apply_on(
        world: &mut World,
        caller: u32,
        target: u32,
        row: i32,
        duration_type: i32,
        duration: f32,
    ) -> Vec<String> {
        run(
            world,
            caller,
            vec![
                Op::Const(I(0)),
                Op::SelfObject,
                Op::Const(Value::Float(duration)),
                Op::Const(O(target)),
                Op::Const(I(0)),
                Op::Const(Value::Resource(Arc::from("plate.ncs"))),
                Op::Const(I(row)),
                Op::Action {
                    command: EFFECT_AREA_OF_EFFECT,
                    args: 3,
                },
                Op::Const(I(duration_type)),
                Op::Action {
                    command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                    args: 6,
                },
                Op::Retn,
            ],
        )
    }

    fn the_aoe(world: &World) -> Option<u32> {
        world
            .ids()
            .into_iter()
            .find(|&id| world.get(id).is_some_and(|o| o.kind == ObjectType::AreaOfEffect))
    }

    /// `ApplyAreaOfEffect` (0x007A0230) hands the effect's string 0 to `CCObject::SetEventScript` (0x00651A90): the area of
    /// effect's event script (+0x26C) is that name (EffectAreaOfEffect's "plate.ncs", kept as "plate"), the one its events
    /// run and its save writes (+0x288 set).
    #[test]
    fn apply_area_of_effect_0x00651a90_makes_the_effects_string_its_script() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(1.0, 2.0, 0.0));
        w.get_mut(plate).unwrap().state.insert("health", 1);
        apply_on(&mut w, plate, plate, 10, 2, 30.0);
        let aoe = the_aoe(&w).expect("an area of effect made");
        assert_eq!(w.get(aoe).unwrap().script, "plate");
    }

    /// An EFFECT_TYPE_AOE effect of persistent.gda row `row` (PERSISTENT: 1 a sphere of 3), its script "plate", its
    /// visual marked stopped so a run of `StartEffectVisual` (0x0079FC10, which clears it) shows.
    fn aoe_effect(row: i32) -> EffectData {
        EffectData {
            id: 41,
            kind: crate::game::effects::TYPE_AOE,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            creator: OBJECT_INVALID,
            ability: 7,
            engine: crate::game::effects::Arguments {
                ints: vec![0, 0, 5],
                ..Default::default()
            },
            visual: crate::game::effects::Visual::None,
            script: crate::game::effects::Arguments {
                ints: vec![row],
                strings: vec!["plate".into()],
                ..crate::game::effects::Arguments::default()
            },
            ..Default::default()
        }
    }

    /// `ApplyAreaOfEffect` (0x007A0230) on `holder`, the holder's events byte set: its answer.
    fn apply_handler(w: &mut World, holder: u32, e: &mut EffectData) -> AreaOfEffectApplied {
        let mut f = Functions::new(w);
        f.data = Some(&PERSISTENT);
        f.apply_area_of_effect(holder, e, Notify::Told)
    }

    fn areas_of_effect(w: &World) -> usize {
        w.ids()
            .into_iter()
            .filter(|&id| w.get(id).is_some_and(|o| o.kind == ObjectType::AreaOfEffect))
            .count()
    }

    /// The area holder (slot 8): at the effect's vector 0, facing its vector 1, stationary (+0x4A4 1).
    #[test]
    fn apply_area_of_effect_0x007a0230_at_an_area_takes_the_effects_place_and_facing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        e.script.vectors = vec![Vec3::new(2.0, 3.0, 0.0), Vec3::new(45.0, 0.0, 0.0)];
        assert_eq!(apply_handler(&mut w, area, &mut e), AreaOfEffectApplied::Made);
        let o = w.get(the_aoe(&w).unwrap()).unwrap();
        assert_eq!((o.area, o.position), (area, Vec3::new(2.0, 3.0, 0.0)));
        assert!((o.facing() - 45.0).abs() < 1e-3, "{}", o.facing());
        assert!(o.aoe.as_ref().unwrap().stationary);
    }

    /// An object holder (slot 0x18, its area slot 0xA0): at its position (+0x120) and facing (+0x130), not stationary.
    #[test]
    fn apply_area_of_effect_0x007a0230_on_an_object_takes_its_area_place_and_facing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(4.0, 5.0, 0.0));
        w.get_mut(c).unwrap().set_facing(30.0);
        let mut e = aoe_effect(1);
        assert_eq!(apply_handler(&mut w, c, &mut e), AreaOfEffectApplied::Made);
        let o = w.get(the_aoe(&w).unwrap()).unwrap();
        assert_eq!((o.area, o.position), (area, Vec3::new(4.0, 5.0, 0.0)));
        assert!((o.facing() - 30.0).abs() < 1e-3, "{}", o.facing());
        assert!(!o.aoe.as_ref().unwrap().stationary);
    }

    /// An object in no area (slot 0xA0 null): nothing made, object 0 untouched, the answer 1 (0x007A04E7 with +4 set), on
    /// which the effect is listed invalid (`AddEffect` 0x007A1920).
    #[test]
    fn apply_area_of_effect_0x007a0230_in_no_area_makes_nothing_and_refuses_the_effect() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let mut e = aoe_effect(1);
        assert_eq!(
            apply_handler(&mut w, c, &mut e),
            AreaOfEffectApplied::NoArea(Notify::Told)
        );
        assert!(e.script.objects.is_empty());
        assert_eq!(areas_of_effect(&w), 0);
        // Through the script's apply: listed, invalid.
        apply_on(&mut w, c, c, 1, 2, 30.0);
        assert_eq!(areas_of_effect(&w), 0);
        let held = &w.get(c).unwrap().effects;
        assert_eq!(held.len(), 1);
        assert!(held[0].invalid);
    }

    /// No area, no `StartEffectVisual`: the effect's visual is left as it was.
    #[test]
    fn apply_area_of_effect_0x007a0230_in_no_area_starts_no_visual() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let mut e = aoe_effect(1);
        apply_handler(&mut w, c, &mut e);
        assert!(!e.visual.is_made());
        assert_eq!(e.engine.ints, [0, 0, 5]);
    }

    /// `StartEffectVisual` (CALL at 0x007A0396) runs before the area of effect is made: the visual's row is kept, started.
    #[test]
    fn apply_area_of_effect_0x007a0230_starts_the_visual_where_it_makes_one() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        assert_eq!(apply_handler(&mut w, area, &mut e), AreaOfEffectApplied::Made);
        assert!(e.visual.is_made());
        assert_eq!(e.shown_row(), Some(5));
    }

    /// `SetCreatorId` (0x007E4720) with the effect's creator: kept for a creature and for an id no object has; reset to -1
    /// for one found that is not a `CCObject` (slot 0x18 null, 0x007A04C9).
    #[test]
    fn apply_area_of_effect_0x007a0230_takes_the_effects_creator_unless_not_an_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for (creator, want) in [(caster, caster), (0xBEEF, 0xBEEF), (area, OBJECT_INVALID)] {
            let mut e = aoe_effect(1);
            e.creator = creator;
            apply_handler(&mut w, area, &mut e);
            let made = e.script.objects[0];
            assert_eq!(
                w.get(made).unwrap().aoe.as_ref().unwrap().creator,
                want,
                "creator {creator:x}"
            );
        }
    }

    /// `SetAreaEffectId` (0x007E4DA0) with the effect's int 0: its shape and tag from that row of persistent.gda.
    #[test]
    fn apply_area_of_effect_0x007a0230_shapes_it_by_the_effects_int_0() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(10);
        apply_handler(&mut w, area, &mut e);
        let o = w.get(e.script.objects[0]).unwrap();
        let a = o.aoe.as_ref().unwrap();
        assert_eq!((a.row, a.shape, a.width, a.length), (10, b'R', 1.5, 1.5));
        assert_eq!(o.tag, "AOE_PRESSURE_PLATE_SQR_DWF");
    }

    /// persistent.gda rows of `SetAreaEffectId`'s tests (0x007E4DA0), each row's every size cell given, whatever its
    /// shape: 2 "R" 3 wide and 4 long; 3 "C" of radius 2; 4 "X"; 5 "c"; 6 "r". Each row's Label is "ROW_" and its number.
    const SHAPE_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[],
        floats: &[
            (TABLE_PERSISTENT, "Width", 2, 3.0),
            (TABLE_PERSISTENT, "Length", 2, 4.0),
            (TABLE_PERSISTENT, "Radius", 2, 2.0),
            (TABLE_PERSISTENT, "Width", 3, 3.0),
            (TABLE_PERSISTENT, "Length", 3, 4.0),
            (TABLE_PERSISTENT, "Radius", 3, 2.0),
            (TABLE_PERSISTENT, "Width", 4, 3.0),
            (TABLE_PERSISTENT, "Length", 4, 4.0),
            (TABLE_PERSISTENT, "Radius", 4, 2.0),
            (TABLE_PERSISTENT, "Width", 5, 3.0),
            (TABLE_PERSISTENT, "Length", 5, 4.0),
            (TABLE_PERSISTENT, "Radius", 5, 2.0),
            (TABLE_PERSISTENT, "Width", 6, 3.0),
            (TABLE_PERSISTENT, "Length", 6, 4.0),
            (TABLE_PERSISTENT, "Radius", 6, 2.0),
        ],
        strings: &[
            (TABLE_PERSISTENT, "Shape", 2, "R"),
            (TABLE_PERSISTENT, "Label", 2, "ROW_2"),
            (TABLE_PERSISTENT, "Shape", 3, "C"),
            (TABLE_PERSISTENT, "Label", 3, "ROW_3"),
            (TABLE_PERSISTENT, "Shape", 4, "X"),
            (TABLE_PERSISTENT, "Label", 4, "ROW_4"),
            (TABLE_PERSISTENT, "Shape", 5, "c"),
            (TABLE_PERSISTENT, "Label", 5, "ROW_5"),
            (TABLE_PERSISTENT, "Shape", 6, "r"),
            (TABLE_PERSISTENT, "Label", 6, "ROW_6"),
        ],
    };

    /// The area of effect `ApplyAreaOfEffect` makes in a new area from an effect of persistent.gda row `row` of
    /// [`SHAPE_ROWS`]: (world, its id).
    fn shaped_by_row(row: i32) -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(row);
        let mut f = Functions::new(&mut w);
        f.data = Some(&SHAPE_ROWS);
        assert_eq!(
            f.apply_area_of_effect(area, &mut e, Notify::Told),
            AreaOfEffectApplied::Made
        );
        let id = e.script.objects[0];
        (w, id)
    }

    fn aoe_of(w: &World, id: u32) -> &AoeData {
        w.get(id).unwrap().aoe.as_ref().unwrap()
    }

    /// The row it is given is kept as its row (+0x4CC, 0x007E4DE5).
    #[test]
    fn set_area_effect_id_0x007e4da0_keeps_the_row() {
        let (w, id) = shaped_by_row(3);
        assert_eq!(aoe_of(&w, id).row, 3);
    }

    /// Shape "C": a sphere ('S') of the row's Radius; SetShape's 'S' branch writes no width or length.
    #[test]
    fn set_area_effect_id_0x007e4da0_c_is_a_sphere_of_the_rows_radius() {
        let (w, id) = shaped_by_row(3);
        let a = aoe_of(&w, id);
        assert_eq!((a.shape, a.radius, a.width, a.length), (b'S', 2.0, 0.0, 0.0));
    }

    /// Shape "R": a rectangle ('R'), Width as its width (+0x46C) and Length as its length (+0x470), not swapped; its
    /// radius the half diagonal, sqrt(1.5² + 2²) = 2.5, not the row's Radius.
    #[test]
    fn set_area_effect_id_0x007e4da0_r_is_a_rectangle_of_the_rows_width_and_length() {
        let (w, id) = shaped_by_row(2);
        let a = aoe_of(&w, id);
        assert_eq!((a.shape, a.width, a.length, a.radius), (b'R', 3.0, 4.0, 2.5));
    }

    /// Any other Shape: SetShape is not called, the constructor's no shape and sizes 0 kept; a point at its very
    /// centre is not inside.
    #[test]
    fn set_area_effect_id_0x007e4da0_another_shape_is_none() {
        let (w, id) = shaped_by_row(4);
        let a = aoe_of(&w, id);
        assert_eq!((a.shape, a.radius, a.width, a.length), (0, 0.0, 0.0, 0.0));
        let centre = w.get(id).unwrap().position;
        assert!(!a.contains(centre, centre));
    }

    /// The Shape compare is case-sensitive: "c" and "r" are neither shape.
    #[test]
    fn set_area_effect_id_0x007e4da0_shape_compare_is_case_sensitive() {
        for row in [5, 6] {
            let (w, id) = shaped_by_row(row);
            let a = aoe_of(&w, id);
            assert_eq!((a.shape, a.radius, a.width, a.length), (0, 0.0, 0.0, 0.0), "row {row}");
        }
    }

    /// Its tag the row's Label, with a shape and without one.
    #[test]
    fn set_area_effect_id_0x007e4da0_tags_it_with_the_rows_label() {
        for row in [2, 3, 4] {
            let (w, id) = shaped_by_row(row);
            assert_eq!(w.get(id).unwrap().tag, format!("ROW_{row}"));
        }
    }

    /// An area of effect made in a new area, tagged "SET_BY_SCRIPT" as its object's load left it, then given `saved`
    /// by `ReadFields` (0x007E5060) with [`SHAPE_ROWS`]: (world, its id).
    fn loaded(saved: AoeData) -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let id = w.add(ObjectType::AreaOfEffect, "SET_BY_SCRIPT", "", area, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.data = Some(&SHAPE_ROWS);
        read_fields(&mut f, id, saved);
        (w, id)
    }

    /// 16603-16611 and 16750-16752 kept as saved (0x007E5266..0x007E53AC); a shape byte of none, so no SetShape.
    #[test]
    fn read_fields_0x007e5060_keeps_the_saved_fields() {
        let saved = AoeData {
            row: 4,
            shape: 0,
            radius: 7.0,
            width: 8.0,
            length: 9.0,
            creator: 33,
            duration_ms: 1200,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            linked: true,
            ability: 11,
            flags: 5,
            stationary: true,
            ..AoeData::default()
        };
        let (w, id) = loaded(saved.clone());
        let a = aoe_of(&w, id);
        assert_eq!(
            (
                a.row,
                a.shape,
                a.radius,
                a.width,
                a.length,
                a.creator,
                a.duration_ms,
                a.duration_type
            ),
            (4, 0, 7.0, 8.0, 9.0, 33, 1200, crate::game::effects::DURATION_TEMPORARY)
        );
        assert_eq!((a.linked, a.ability, a.flags, a.stationary), (true, 11, 5, true));
    }

    /// A saved 'R': SetShape from the saved width and length (0x007E53D9), its radius the half diagonal, sqrt(1.5² + 2²)
    /// = 2.5, not the saved radius.
    #[test]
    fn read_fields_0x007e5060_a_rectangle_takes_its_radius_from_width_and_length() {
        let (w, id) = loaded(AoeData {
            row: 2,
            shape: b'R',
            radius: 9.0,
            width: 3.0,
            length: 4.0,
            ..AoeData::default()
        });
        let a = aoe_of(&w, id);
        assert_eq!((a.shape, a.width, a.length, a.radius), (b'R', 3.0, 4.0, 2.5));
    }

    /// A saved 'S': SetShape with the saved radius (0x007E53C3); the saved width and length, which its 'S' branch does
    /// not write, stay.
    #[test]
    fn read_fields_0x007e5060_a_sphere_keeps_its_saved_sizes() {
        let (w, id) = loaded(AoeData {
            row: 3,
            shape: b'S',
            radius: 5.0,
            width: 3.0,
            length: 4.0,
            ..AoeData::default()
        });
        let a = aoe_of(&w, id);
        assert_eq!((a.shape, a.radius, a.width, a.length), (b'S', 5.0, 3.0, 4.0));
    }

    /// Another shape byte: no SetShape (0x007E53C1), the byte and its sizes as saved.
    #[test]
    fn read_fields_0x007e5060_another_shape_byte_is_left_as_saved() {
        let (w, id) = loaded(AoeData {
            row: 4,
            shape: b'X',
            radius: 5.0,
            width: 3.0,
            length: 4.0,
            ..AoeData::default()
        });
        let a = aoe_of(&w, id);
        assert_eq!((a.shape, a.radius, a.width, a.length), (b'X', 5.0, 3.0, 4.0));
    }

    /// Its first heartbeat not to run (+0x4D8 = 0, 0x007E53F5), though the record came with it pending.
    #[test]
    fn read_fields_0x007e5060_clears_the_first_heartbeat() {
        let (w, id) = loaded(AoeData {
            row: 2,
            heartbeat_pending: true,
            ..AoeData::default()
        });
        assert!(!aoe_of(&w, id).heartbeat_pending);
    }

    /// Its tag its saved row's Label (0x007E5442, 0x00696590), over the one its object's load gave it.
    #[test]
    fn read_fields_0x007e5060_tags_it_with_its_rows_label() {
        let (w, id) = loaded(AoeData {
            row: 3,
            ..AoeData::default()
        });
        assert_eq!(w.get(id).unwrap().tag, "ROW_3");
        assert!(w.tagged("SET_BY_SCRIPT").is_empty());
    }

    /// Listed in the module's tag index under its Label (0x00602650 at 0x007E54A5), newest of that tag: found before an
    /// object made earlier with the same tag.
    #[test]
    fn read_fields_0x007e5060_lists_it_under_its_label_first() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let id = w.add(ObjectType::AreaOfEffect, "SET_BY_SCRIPT", "", area, Vec3::ZERO);
        let older = w.add(ObjectType::Placeable, "ROW_2", "p", area, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.data = Some(&SHAPE_ROWS);
        read_fields(
            &mut f,
            id,
            AoeData {
                row: 2,
                ..AoeData::default()
            },
        );
        assert_eq!(w.tagged("ROW_2"), vec![id, older]);
        assert_eq!(w.by_tag("ROW_2", 0), Some(id));
    }

    /// Listed in the module's tag index under its Label (0x00602650), inserted before an object already there with
    /// that tag: found first by it.
    #[test]
    fn set_area_effect_id_0x007e4da0_lists_it_in_the_tag_index_under_its_label() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let older = w.add(ObjectType::Placeable, "ROW_2", "p", area, Vec3::ZERO);
        let mut e = aoe_effect(2);
        let mut f = Functions::new(&mut w);
        f.data = Some(&SHAPE_ROWS);
        assert_eq!(
            f.apply_area_of_effect(area, &mut e, Notify::Told),
            AreaOfEffectApplied::Made
        );
        let id = e.script.objects[0];
        assert_eq!(w.tagged("ROW_2"), vec![id, older]);
        assert_eq!(w.by_tag("ROW_2", 0), Some(id));
    }

    /// +0x4D4 the effect's ability (+0x44), +0x49C its id (+0x20).
    #[test]
    fn apply_area_of_effect_0x007a0230_keeps_the_effects_ability_and_id() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        apply_handler(&mut w, area, &mut e);
        let a = w.get(e.script.objects[0]).unwrap().aoe.clone().unwrap();
        assert_eq!((a.ability, a.effect), (7, 41));
    }

    /// `SetEventScript` (0x00651A90) only where the string 0 is not empty (`CMP [ESP+0x58], 0` at 0x007A0409).
    #[test]
    fn apply_area_of_effect_0x007a0230_sets_no_script_from_an_empty_string() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        apply_handler(&mut w, area, &mut e);
        assert_eq!(w.get(e.script.objects[0]).unwrap().script, "plate");
        let mut e = aoe_effect(1);
        e.script.strings = vec![String::new()];
        apply_handler(&mut w, area, &mut e);
        assert_eq!(w.get(e.script.objects[0]).unwrap().script, "");
    }

    /// `AttachToObject` (0x007E64D0) with the holder's id: its owner (+0x118) the holder.
    #[test]
    fn apply_area_of_effect_0x007a0230_attaches_it_to_the_holder() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(20.0, 0.0, 0.0));
        let mut e = aoe_effect(1);
        apply_handler(&mut w, c, &mut e);
        assert_eq!(w.get(e.script.objects[0]).unwrap().aoe.as_ref().unwrap().owner, c);
    }

    /// An area, a living creature in it at the origin and an area of effect of radius 3 there with no owner: (area,
    /// creature, area of effect).
    fn unattached(w: &mut World) -> (u32, u32, u32) {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            ..AoeData::default()
        });
        (area, c, aoe)
    }

    fn owner_of(w: &World, aoe: u32) -> u32 {
        w.get(aoe).unwrap().aoe.as_ref().unwrap().owner
    }

    /// `AttachToObject` (0x007E64D0) writes +0x118 on every path (0x007E65FD, 0x007E6610, 0x007E661F), whatever the
    /// holder: a creature's, a placeable's and an area's area of effect each has its holder for its owner.
    #[test]
    fn attach_to_object_0x007e64d0_owns_it_whatever_the_holder() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(20.0, 0.0, 0.0));
        for holder in [c, p, area] {
            let mut e = aoe_effect(1);
            e.script.vectors = vec![Vec3::new(40.0, 0.0, 0.0), Vec3::ZERO];
            apply_handler(&mut w, holder, &mut e);
            assert_eq!(owner_of(&w, e.script.objects[0]), holder);
        }
    }

    /// `AttachToObject` (0x007E64D0) puts the area of effect on a creature owner's attached list (`AddAttachedObject`
    /// 0x00698C70 at 0x007E65C7): the creature's `SetPosition` takes it along (`MoveLinkedObjects` 0x006969F0).
    #[test]
    fn attach_to_object_0x007e64d0_a_creature_owner_takes_it_along() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut e = aoe_effect(1);
        apply_handler(&mut w, c, &mut e);
        let aoe = e.script.objects[0];
        w.get_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        move_linked_objects(&mut w, c);
        assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
    }

    /// `AttachToObject` (0x007E64D0) to another takes it off the old owner first (`VectorRemoveValue` on +0xB98 at
    /// 0x007E6533, `RemoveAttachedObject` at 0x007E6542): the old owner's move leaves it, the new one's takes it.
    #[test]
    fn attach_to_object_0x007e64d0_moves_it_from_the_old_owner_to_the_new() {
        let mut w = World::default();
        let (area, c, aoe) = unattached(&mut w);
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::new(-5.0, 0.0, 0.0));
        attach_to_object(&mut w, aoe, c);
        attach_to_object(&mut w, aoe, other);
        assert_eq!(owner_of(&w, aoe), other);
        assert!(owned_areas_of_effect(&w, c).is_empty());
        assert_eq!(owned_areas_of_effect(&w, other), [aoe]);
        w.get_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        move_linked_objects(&mut w, c);
        assert_eq!(
            w.get(aoe).unwrap().position,
            Vec3::ZERO,
            "the old owner's move leaves it"
        );
        w.get_mut(other).unwrap().position = Vec3::new(-8.0, 0.0, 0.0);
        move_linked_objects(&mut w, other);
        assert_eq!(
            w.get(aoe).unwrap().position,
            Vec3::new(-8.0, 0.0, 0.0),
            "the new owner's takes it"
        );
    }

    /// In the loading mode (`GetGameMode` 9 at 0x007E65D7) `AttachToObject` (0x007E64D0) puts the area of effect's id on
    /// the creature owner's regions (+0xBA8, `FindOrAppend` at 0x007E65F3): the apply's join scan finds it listed, so it
    /// is in the area of effect and no ENTER is queued for it.
    #[test]
    fn attach_to_object_0x007e64d0_lists_the_owner_in_the_loading_mode() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        w.game_mode_controller.set_mode_for_test(GameMode::Loading);
        let mut e = aoe_effect(1);
        apply_handler(&mut w, c, &mut e);
        let aoe = e.script.objects[0];
        assert!(listed(&w, c, aoe));
        assert_eq!(regions(&w, c), [aoe], "listed once");
        assert!(crossings(&mut w).is_empty());
    }

    /// Outside the loading mode (the `JNZ` at 0x007E65DB) `AttachToObject` (0x007E64D0) lists no one: the owner's regions
    /// are untouched by the attach, and the apply's join scan lists the owner standing inside and queues its ENTER.
    #[test]
    fn attach_to_object_0x007e64d0_lists_no_one_outside_the_loading_mode() {
        let mut w = World::default();
        let (_, c, aoe) = unattached(&mut w);
        attach_to_object(&mut w, aoe, c);
        assert!(regions(&w, c).is_empty());

        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        let mut e = aoe_effect(1);
        apply_handler(&mut w, c, &mut e);
        let aoe = e.script.objects[0];
        assert!(listed(&w, c, aoe));
        assert_eq!(crossings(&mut w), [(aoe, ENTER)]);
    }

    /// The apply's second branch (0x007A0360) attaches an area of effect a load left without an owner (+0x118 -1) to the
    /// holder whose effect names it in object 0 (`AttachToObject` 0x007E64D0, CALL at 0x007A0370), at its update.
    #[test]
    fn attach_to_object_0x007e64d0_attaches_one_a_load_left_to_its_holder() {
        let mut w = World::default();
        let (_, c, aoe) = unattached(&mut w);
        w.get_mut(c).unwrap().effects.push(EffectData {
            kind: crate::game::effects::TYPE_AOE,
            script: crate::game::effects::Arguments {
                objects: vec![aoe],
                ..crate::game::effects::Arguments::default()
            },
            ..Default::default()
        });
        assert_eq!(owner_of(&w, aoe), OBJECT_INVALID);
        update_area_of_effect(&mut Functions::new(&mut w), aoe, 0.0);
        assert_eq!(owner_of(&w, aoe), c);
        assert_eq!(owned_areas_of_effect(&w, c), [aoe]);
    }

    /// The join (slot 62, CALL at 0x007A0472) lists a creature already inside and queues its ENTER; one outside is not.
    #[test]
    fn apply_area_of_effect_0x007a0230_sends_enter_to_one_already_inside() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let inside = w.add(ObjectType::Creature, "in", "in", area, Vec3::new(1.0, 0.0, 0.0));
        let outside = w.add(ObjectType::Creature, "out", "out", area, Vec3::new(9.0, 0.0, 0.0));
        for c in [inside, outside] {
            w.set_dead_for_test(c, false);
        }
        let mut e = aoe_effect(1);
        e.script.vectors = vec![Vec3::ZERO, Vec3::ZERO];
        apply_handler(&mut w, area, &mut e);
        let aoe = e.script.objects[0];
        assert!(listed(&w, inside, aoe) && !listed(&w, outside, aoe));
        assert_eq!(crossings(&mut w), [(aoe, ENTER)]);
    }

    /// `SetObject(0, id)` at 0x007A049A: the effect's object 0 names the area of effect made.
    #[test]
    fn apply_area_of_effect_0x007a0230_names_it_in_the_effects_object_0() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        apply_handler(&mut w, area, &mut e);
        assert_eq!(e.script.objects, [the_aoe(&w).unwrap()]);
    }

    /// +0x78 not -1 (0x007A0334): one made already makes no second, the answer 3 (0x007A0375).
    #[test]
    fn apply_area_of_effect_0x007a0230_makes_one_only_once_per_effect() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        assert_eq!(apply_handler(&mut w, area, &mut e), AreaOfEffectApplied::Made);
        let first = e.script.objects.clone();
        assert_eq!(apply_handler(&mut w, area, &mut e), AreaOfEffectApplied::MadeAlready);
        assert_eq!(areas_of_effect(&w), 1);
        assert_eq!(e.script.objects, first);
    }

    /// `ApplyAreaOfEffect` (0x007A0230) on `holder`, the holder's events byte clear (a bulk apply, 0x007A17D0): its answer.
    fn apply_handler_quiet(w: &mut World, holder: u32, e: &mut EffectData) -> AreaOfEffectApplied {
        let mut f = Functions::new(w);
        f.data = Some(&PERSISTENT);
        f.apply_area_of_effect(holder, e, Notify::Quiet)
    }

    /// No area and the holder's events byte clear: `SETZ AL; LEA EAX,[EAX+EAX+1]` (0x007A04EC) answers 3, nothing made.
    #[test]
    fn apply_area_of_effect_0x007a0230_in_no_area_with_the_scripts_not_told_leaves_the_effect_standing() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let mut e = aoe_effect(1);
        assert_eq!(
            apply_handler_quiet(&mut w, c, &mut e),
            AreaOfEffectApplied::NoArea(Notify::Quiet)
        );
        assert!(e.script.objects.is_empty());
        assert_eq!(areas_of_effect(&w), 0);
    }

    /// `SetEventEnabled(8, holder +4)` at 0x007A044B before the join: with the byte clear a creature already inside is
    /// listed and sent no ENTER.
    #[test]
    fn apply_area_of_effect_0x007a0230_with_the_events_off_lists_one_inside_and_sends_no_enter() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let inside = w.add(ObjectType::Creature, "in", "in", area, Vec3::new(1.0, 0.0, 0.0));
        w.set_dead_for_test(inside, false);
        let mut e = aoe_effect(1);
        e.script.vectors = vec![Vec3::ZERO, Vec3::ZERO];
        assert_eq!(apply_handler_quiet(&mut w, area, &mut e), AreaOfEffectApplied::Made);
        assert!(listed(&w, inside, e.script.objects[0]));
        assert!(crossings(&mut w).is_empty());
    }

    /// `SetEventEnabled(8, was)` at 0x007A047D after the join: the ENTER of one made with the events off is on again.
    #[test]
    fn apply_area_of_effect_0x007a0230_puts_the_enter_setting_back_after_the_join() {
        for notify in [Notify::Quiet, Notify::Told] {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let mut e = aoe_effect(1);
            let answer = if notify == Notify::Told {
                apply_handler(&mut w, area, &mut e)
            } else {
                apply_handler_quiet(&mut w, area, &mut e)
            };
            assert_eq!(answer, AreaOfEffectApplied::Made);
            assert!(
                !w.get(e.script.objects[0]).unwrap().disabled_events.contains(&ENTER),
                "{notify:?}"
            );
        }
    }

    /// One made already, the holder in an area: `StartEffectVisual` again (CALL at 0x007A0348), the answer 3.
    #[test]
    fn apply_area_of_effect_0x007a0230_starts_the_visual_again_for_one_made_already() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        assert_eq!(apply_handler(&mut w, area, &mut e), AreaOfEffectApplied::Made);
        e.visual = crate::game::effects::Visual::None;
        assert_eq!(apply_handler(&mut w, area, &mut e), AreaOfEffectApplied::MadeAlready);
        assert!(e.visual.is_made());
    }

    /// One made already, the holder now in no area (`JZ 0x007A0375` at 0x007A033B): no `StartEffectVisual`, the answer 3.
    #[test]
    fn apply_area_of_effect_0x007a0230_starts_no_visual_for_one_made_already_in_no_area() {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut e = aoe_effect(1);
        assert_eq!(apply_handler(&mut w, c, &mut e), AreaOfEffectApplied::Made);
        w.put_in_area(c, module);
        e.visual = crate::game::effects::Visual::None;
        assert_eq!(apply_handler(&mut w, c, &mut e), AreaOfEffectApplied::MadeAlready);
        assert!(!e.visual.is_made());
        assert_eq!(areas_of_effect(&w), 1);
    }

    /// A holder id no object has (`GetGameObjectById` null, `JZ` at 0x007A029F): the answer 1 (0x007A028E), nothing made.
    #[test]
    fn apply_area_of_effect_0x007a0230_refuses_the_effect_for_a_holder_not_there() {
        let mut w = World::default();
        let mut e = aoe_effect(1);
        assert_eq!(apply_handler(&mut w, 0xBEEF, &mut e), AreaOfEffectApplied::NoHolder);
        assert!(e.script.objects.is_empty());
        assert_eq!(areas_of_effect(&w), 0);
    }

    /// `RemoveAreaOfEffect` (0x007A0520) on `e`.
    fn remove_handler(w: &mut World, e: &mut EffectData) {
        Functions::new(w).remove_area_of_effect(e);
    }

    /// An area holding an area of effect made by `aoe_effect(1)`: (world, area, the effect, the area of effect).
    fn made_at_area() -> (World, u32, EffectData, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut e = aoe_effect(1);
        assert_eq!(apply_handler(&mut w, area, &mut e), AreaOfEffectApplied::Made);
        let aoe = e.script.objects[0];
        (w, area, e, aoe)
    }

    /// 0x007A056C: the area of effect's +0x49C is -1.
    #[test]
    fn remove_area_of_effect_0x007a0520_clears_the_area_of_effects_effect_id() {
        let (mut w, _, mut e, aoe) = made_at_area();
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().effect, 41);
        remove_handler(&mut w, &mut e);
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().effect, -1);
    }

    /// Slot 0x198 (`DestroyObject(0)`, 0x007A0580): asked, not done; the area of effect goes with its next update.
    #[test]
    fn remove_area_of_effect_0x007a0520_asks_the_area_of_effects_destroy() {
        let (mut w, _, mut e, aoe) = made_at_area();
        remove_handler(&mut w, &mut e);
        assert!(w.get(aoe).is_some(), "only asked");
        frame(&mut w, 16);
        assert!(w.get(aoe).is_none());
    }

    /// Slot 0xC null (0x007A0568): an object 0 naming a creature, or no object, destroys and changes nothing.
    #[test]
    fn remove_area_of_effect_0x007a0520_leaves_an_object_that_is_not_an_area_of_effect() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        for named in [c, 0xBEEF] {
            let mut e = aoe_effect(1);
            e.script.objects = vec![named];
            remove_handler(&mut w, &mut e);
        }
        frame(&mut w, 16);
        frame(&mut w, 16);
        let o = w.get(c).expect("the creature is not destroyed");
        assert_eq!(o.kind, ObjectType::Creature);
    }

    /// `SetObject(0, -1)` at 0x007A058F: object 0 is -1 afterwards, whatever it named.
    #[test]
    fn remove_area_of_effect_0x007a0520_puts_object_0_back_to_none() {
        let (mut w, area, mut e, _) = made_at_area();
        remove_handler(&mut w, &mut e);
        assert_eq!(e.script.objects, [OBJECT_INVALID]);
        let mut other = aoe_effect(1);
        other.script.objects = vec![area];
        remove_handler(&mut w, &mut other);
        assert_eq!(other.script.objects, [OBJECT_INVALID]);
    }

    /// `SetObject(0, -1)` (0x00A5B950) grows the array (0x00A5B9CF): an effect that never made an area of effect, with no
    /// object, has an object 0 of -1 afterwards.
    #[test]
    fn remove_area_of_effect_0x007a0520_gives_an_effect_with_no_object_its_object_0() {
        let mut w = World::default();
        let mut e = aoe_effect(1);
        e.script.objects.clear();
        remove_handler(&mut w, &mut e);
        assert_eq!(e.script.objects, [OBJECT_INVALID]);
    }

    /// `RemoveAllEffects` (0x007A1710, `RemoveEffectKeep`): the effect stays listed with object 0 -1, so its next apply
    /// (+0x78 -1 at 0x007A0334) makes a new area of effect.
    #[test]
    fn remove_area_of_effect_0x007a0520_lets_a_kept_effect_make_a_new_one() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 1);
        apply_on(&mut w, plate, plate, 1, 2, 30.0);
        let first = the_aoe(&w).unwrap();
        Functions::new(&mut w).remove_all_effects_keep(plate);
        let mut kept = w.get(plate).unwrap().effects[0].clone();
        assert_eq!(kept.script.objects, [OBJECT_INVALID]);
        frame(&mut w, 16);
        assert!(w.get(first).is_none());
        assert_eq!(apply_handler(&mut w, plate, &mut kept), AreaOfEffectApplied::Made);
        let second = the_aoe(&w).unwrap();
        assert_ne!(second, first);
        assert_eq!(kept.script.objects, [second]);
    }

    /// `EndEffect` (0x007A0A90) through `RemoveEffect`'s handler table (type 5, 0x007A0520): the effect off its holder, its area
    /// of effect gone with its next update.
    #[test]
    fn remove_area_of_effect_0x007a0520_ends_the_area_of_effect_of_a_removed_effect() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 1);
        apply_on(&mut w, plate, plate, 1, 2, 30.0);
        let aoe = the_aoe(&w).unwrap();
        let id = w.get(plate).unwrap().effects[0].id;
        Functions::new(&mut w).remove_effect(plate, id);
        assert!(w.get(plate).unwrap().effects.iter().all(|e| e.invalid));
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().effect, -1);
        frame(&mut w, 16);
        assert!(w.get(aoe).is_none());
    }

    /// `RemoveEffectById` (0x007A1740, the area of effect's destroy event's CALL at 0x007E4A91) on an EFFECT_TYPE_AOE effect: its
    /// native remove handler (0x007A0520) runs, so the effect is off its holder and its area of effect gone with its next update.
    #[test]
    fn remove_effect_by_id_0x007a1740_ends_the_area_of_effect_of_its_effect() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 1);
        apply_on(&mut w, plate, plate, 1, 2, 30.0);
        let aoe = the_aoe(&w).unwrap();
        let id = w.get(plate).unwrap().effects[0].id;
        crate::game::effects::life::remove_effect_by_id(&mut Functions::new(&mut w), plate, id);
        assert!(w.get(plate).unwrap().effects.iter().all(|e| e.invalid));
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().effect, -1);
        frame(&mut w, 16);
        assert!(w.get(aoe).is_none());
    }

    /// The answer 0 where it is made (0x007A04E3): the effect stays valid on its holder's list.
    #[test]
    fn apply_area_of_effect_0x007a0230_leaves_the_effect_valid_where_it_makes_one() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 1);
        apply_on(&mut w, plate, plate, 1, 2, 30.0);
        assert_eq!(areas_of_effect(&w), 1);
        let held = &w.get(plate).unwrap().effects;
        assert_eq!(held.len(), 1);
        assert!(!held[0].invalid);
    }

    /// A floor plate's area of effect with a creature standing on it, its ENTER run: (plate, creature, area of effect).
    fn plate_stood_on(w: &mut World) -> (u32, u32, u32) {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(10.0, 10.0, 0.0));
        w.get_mut(plate).unwrap().state.insert("health", 1);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        apply_on(w, plate, plate, 10, 2, 30.0);
        let aoe = the_aoe(w).expect("an area of effect made");
        frame(w, 16);
        walk(w, c, Vec3::new(10.5, 10.6, 0.1));
        assert_eq!(frame(w, 16), printed(ENTER, plate, c, 0, aoe, true));
        (plate, c, aoe)
    }

    /// The plate's areas of effect taken out of their area (`RemoveFromArea` 0x007E5670 through
    /// [`leave_areas_of_effect`]): what ran at once.
    fn leave(w: &mut World, plate: u32) -> Vec<String> {
        let mut scripts = Table;
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        f.data = Some(&PERSISTENT);
        leave_areas_of_effect(&mut f, plate);
        f.log
    }

    /// `CCObject::Area` (0x00695180) finds the area of effect's area (its area id names an area that is there), so
    /// `RemoveFromArea` (0x007E5670, past its `JZ` at 0x007E567E) sends EXIT at once to the creature listed and inside.
    #[test]
    fn area_0x00695180_found_lets_remove_from_area_send_exit() {
        let mut w = World::default();
        let (plate, c, aoe) = plate_stood_on(&mut w);
        let log = leave(&mut w, plate);
        assert_eq!(log.first(), Some(&EXIT.to_string()), "EXIT ran at once: {log:?}");
        assert_eq!(call(&mut w, c, IS_IN_AOE, &[O(c), O(aoe)]), [I(0)]);
    }

    /// `CCObject::Area` (0x00695180) answers none where the area id names nothing (`JZ` 0x0069518C to the `XOR EAX`), so
    /// `RemoveFromArea` (0x007E5670, `JZ` at 0x007E567E) raises no EXIT and leaves the creature listed.
    #[test]
    fn area_0x00695180_none_makes_remove_from_area_raise_nothing() {
        let mut w = World::default();
        let (plate, c, aoe) = plate_stood_on(&mut w);
        w.put_in_area(aoe, OBJECT_INVALID);
        assert!(leave(&mut w, plate).is_empty());
        assert!(w.get(c).unwrap().creature.regions.contains(&aoe));
    }

    /// `CCObject::Area` (0x00695180) answers none where the area id names an object that is not an area (GetArea
    /// 0x00695CD0 asks that object's slot 8 at 0x00695D05, `Stub::ReturnZero` 0x004137B0), so `RemoveFromArea`
    /// (0x007E5670, `JZ` at 0x007E567E) raises no EXIT and leaves the creature listed, as for an id naming nothing.
    #[test]
    fn area_0x00695180_naming_no_area_makes_remove_from_area_raise_nothing() {
        let mut w = World::default();
        let (plate, c, aoe) = plate_stood_on(&mut w);
        w.put_in_area(aoe, plate);
        assert!(leave(&mut w, plate).is_empty());
        assert!(w.get(c).unwrap().creature.regions.contains(&aoe));
    }

    /// `RemoveFromArea` (0x007E5670) leaves the area of effect in no area: off the area's lists (`CCArea::RemoveObject`
    /// 0x0068B050 at 0x007E569B, +0x1C0 at 0x007E56B6) and its area id -1 (0x007E5742 and its two siblings), whether
    /// `CCObject::Area` found an area or not.
    #[test]
    fn remove_from_area_0x007e5670_leaves_it_in_no_area() {
        let mut w = World::default();
        let (plate, _, aoe) = plate_stood_on(&mut w);
        leave(&mut w, plate);
        assert_eq!(w.get(aoe).unwrap().area, OBJECT_INVALID);
        let mut w = World::default();
        let (plate, _, aoe) = plate_stood_on(&mut w);
        w.put_in_area(aoe, 0x7fff_0001);
        leave(&mut w, plate);
        assert_eq!(w.get(aoe).unwrap().area, OBJECT_INVALID);
    }

    /// Taken off its area's lists, a held area of effect is joined again when its creature is put back in the same area
    /// (slot 62, 0x007E60D0, finds it no longer among the area's objects at 0x007E6100): the join lays a rectangle's
    /// corners again at the creature's new place.
    #[test]
    fn remove_from_area_0x007e5670_lets_the_same_area_join_it_again() {
        let mut w = World::default();
        let (owner, _, aoe) = linked(&mut w, true);
        let area = w.get(owner).unwrap().area;
        {
            let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
            a.shape = b'R';
            a.width = 2.0;
            a.length = 4.0;
            a.place_corners(Vec3::ZERO, 0.0);
        }
        let mut scripts = Table;
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        leave_areas_of_effect(&mut f, owner);
        let at = Vec3::new(5.0, 0.0, 0.0);
        f.world.get_mut(owner).unwrap().position = at;
        f.carry_attached(owner);
        let o = w.get(aoe).unwrap();
        assert_eq!(o.area, area);
        let mut expected = o.aoe.clone().unwrap();
        expected.place_corners(at, o.facing());
        assert_eq!(o.aoe.as_ref().unwrap().corners, expected.corners);
        assert_ne!(expected.corners, {
            let mut old = expected.clone();
            old.place_corners(Vec3::ZERO, 0.0);
            old.corners
        });
    }

    /// One whose holder is not put back stays in no area: a creature walking onto its place is not entered into it.
    #[test]
    fn remove_from_area_0x007e5670_one_not_put_back_enters_no_one() {
        let mut w = World::default();
        let (owner, near, aoe) = linked(&mut w, true);
        let mut scripts = Table;
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        leave_areas_of_effect(&mut f, owner);
        w.get_mut(near).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
        creatures_moved(&mut w);
        assert!(!listed(&w, near, aoe));
    }

    /// An area with an owner creature at the origin, another at (11, 0, 0), and a round area of effect (radius 3) at the
    /// origin, owned by the owner where `owned` and by none else, its first scan's events run: (owner, near, area of
    /// effect).
    fn linked(w: &mut World, owned: bool) -> (u32, u32, u32) {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let owner = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(11.0, 0.0, 0.0));
        for c in [owner, near] {
            w.set_dead_for_test(c, false);
        }
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().script = "plate".into();
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner: if owned { owner } else { OBJECT_INVALID },
            ..AoeData::default()
        });
        scan_area_of_effect(w, aoe, None, None);
        crate::scripting::events::dispatch(w, &mut Table, Some(&PERSISTENT));
        (owner, near, aoe)
    }

    /// `MoveLinkedObjects` (0x006969F0): each object attached to the mover is set to its position (`SetPosition(linked,
    /// owner + 0x120, false)`, 0x00696A4C), whose scan enters a creature now inside.
    #[test]
    fn move_linked_objects_0x006969f0_takes_the_attached_to_the_owners_place() {
        let mut w = World::default();
        let (owner, near, aoe) = linked(&mut w, true);
        w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        move_linked_objects(&mut w, owner);
        assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        assert!(listed(&w, near, aoe));
        let log = crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT)).log;
        assert_eq!(log, printed(ENTER, OBJECT_INVALID, near, 0, aoe, true));
    }

    /// `MoveLinkedObjects` (0x006969F0) sets the place with force 0 (`PUSH 0` at 0x00696A41): `SetPosition` (0x00695540)
    /// does nothing for an attached object at that place already, so an owner that has not moved raises nothing.
    #[test]
    fn move_linked_objects_0x006969f0_leaves_one_already_there() {
        let mut w = World::default();
        let (owner, _, aoe) = linked(&mut w, true);
        let waiting = w.waiting();
        move_linked_objects(&mut w, owner);
        assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO);
        assert_eq!(w.waiting(), waiting, "no scan, no event");
    }

    /// `MoveLinkedObjects` (0x006969F0) walks only the mover's own attached list (+0x10C): an area of effect owned by
    /// none stays where it is when the creature moves.
    #[test]
    fn move_linked_objects_0x006969f0_moves_only_the_movers_own() {
        let mut w = World::default();
        let (owner, near, aoe) = linked(&mut w, false);
        w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        move_linked_objects(&mut w, owner);
        assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO);
        assert!(!listed(&w, near, aoe));
    }

    /// Whether the events dispatched printed `want` as one of them.
    fn has_event(log: &[String], want: &[String]) -> bool {
        log.chunks(want.len()).any(|e| e == want)
    }

    /// `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0), run by `SetPosition` (0x00695540) of an area of effect in
    /// an area: its scan (`ScanCreatures` 0x007E5950, CALL at 0x007E64C6) runs inside the call, so a creature now inside
    /// is a member and its ENTER is queued when SetPosition returns.
    #[test]
    fn on_position_changed_0x007e64a0_enters_a_creature_now_inside_at_once() {
        let mut w = World::default();
        let (_, near, aoe) = linked(&mut w, false);
        Functions::new(&mut w).set_position(aoe, Vec3::new(10.0, 0.0, 0.0), false);
        assert!(listed(&w, near, aoe), "a member straight after the call");
        let log = crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT)).log;
        assert!(
            has_event(&log, &printed(ENTER, OBJECT_INVALID, near, 0, aoe, true)),
            "{log:?}"
        );
    }

    /// `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0) scans from the current centre (+0x120, 0x007E64C3) with the
    /// place it left as the override (pos, 0x007E64BC): a creature inside at the old place and not at the new one exits.
    #[test]
    fn on_position_changed_0x007e64a0_exits_a_creature_left_behind() {
        let mut w = World::default();
        let (owner, _, aoe) = linked(&mut w, false);
        assert!(listed(&w, owner, aoe), "inside at the origin");
        Functions::new(&mut w).set_position(aoe, Vec3::new(10.0, 0.0, 0.0), false);
        assert!(!listed(&w, owner, aoe));
        let log = crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT)).log;
        assert!(
            has_event(&log, &printed(EXIT, OBJECT_INVALID, owner, 0, aoe, false)),
            "{log:?}"
        );
    }

    /// `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0) runs the base (0x00697AE0, CALL at 0x007E64AE) first, whose
    /// `ResortObjectByX` (0x0067F660) puts the area of effect at its new x in the area's list before the scan walks it.
    #[test]
    fn on_position_changed_0x007e64a0_resorts_the_list_before_its_scan() {
        let mut w = World::default();
        let (owner, near, aoe) = linked(&mut w, false);
        let area = w.get(aoe).unwrap().area;
        Functions::new(&mut w).set_position(aoe, Vec3::new(12.0, 0.0, 0.0), false);
        let order: Vec<u32> = w
            .objects_by_x(area)
            .into_iter()
            .filter(|&id| [owner, near, aoe].contains(&id))
            .collect();
        assert_eq!(order, [owner, near, aoe]);
        assert!(listed(&w, near, aoe) && !listed(&w, owner, aoe));
    }

    /// `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0) scans only an area of effect whose area id (+0x254) is not -1
    /// (`JZ` at 0x007E64BA): one in no area queues nothing and lists no one.
    #[test]
    fn on_position_changed_0x007e64a0_scans_nothing_in_no_area() {
        let mut w = World::default();
        let (_, near, aoe) = linked(&mut w, false);
        w.put_in_area(aoe, OBJECT_INVALID);
        let waiting = w.waiting();
        Functions::new(&mut w).set_position(aoe, Vec3::new(10.0, 0.0, 0.0), false);
        assert!(!listed(&w, near, aoe));
        assert_eq!(w.waiting(), waiting, "no scan, no event");
    }

    /// `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0): a creature inside both at the place left and at the new one
    /// stays a member, with no second ENTER and no EXIT.
    #[test]
    fn on_position_changed_0x007e64a0_keeps_a_creature_inside_both() {
        let mut w = World::default();
        let (_, near, aoe) = linked(&mut w, false);
        Functions::new(&mut w).set_position(aoe, Vec3::new(10.0, 0.0, 0.0), false);
        crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT));
        Functions::new(&mut w).set_position(aoe, Vec3::new(10.5, 0.0, 0.0), false);
        assert!(listed(&w, near, aoe));
        let log = crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT)).log;
        assert!(log.is_empty(), "{log:?}");
    }

    /// An area with a placeable at the origin owning a round area of effect (radius 3) there and a creature at (11, 0, 0),
    /// the first scan's events run: (area, placeable, creature, area of effect).
    fn placeable_with_aoe(w: &mut World) -> (u32, u32, u32, u32) {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(11.0, 0.0, 0.0));
        w.set_dead_for_test(near, false);
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().script = "plate".into();
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner: plate,
            ..AoeData::default()
        });
        scan_area_of_effect(w, aoe, None, None);
        crate::scripting::events::dispatch(w, &mut Table, Some(&PERSISTENT));
        (area, plate, near, aoe)
    }

    /// `AttachToObject` (0x007E64D0) puts the area of effect on the owner's attached list only through its creature cast
    /// (slot 0x10, the `JZ` at 0x007E6585): a placeable owner's list is empty, so `MoveLinkedObjects` (0x006969F0, run by
    /// the placeable's `OnPositionChanged` 0x0074BB70) moves nothing, and the area of effect stays where it was, entering no one.
    #[test]
    fn attach_to_object_0x007e64d0_leaves_a_placeables_area_of_effect_behind() {
        let mut w = World::default();
        let (_, plate, near, aoe) = placeable_with_aoe(&mut w);
        Functions::new(&mut w).set_position(plate, Vec3::new(10.0, 0.0, 0.0), false);
        assert_eq!(w.get(plate).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO);
        assert!(!listed(&w, near, aoe));
        let log = crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT)).log;
        assert!(log.is_empty(), "{log:?}");
    }

    /// `OnPositionChanged` (0x00697AE0) re-sorts the area's list by x for the moved object (`ResortObjectByX` 0x0067F660, the
    /// CALL at 0x00697B0C, the object being in an area): a placeable moved from before the creature to past it comes after it.
    #[test]
    fn on_position_changed_0x00697ae0_resorts_the_areas_list_by_x() {
        let mut w = World::default();
        let (area, plate, near, _) = placeable_with_aoe(&mut w);
        let order = |w: &World| {
            w.objects_by_x(area)
                .into_iter()
                .filter(|&id| id == plate || id == near)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&w), [plate, near]);
        Functions::new(&mut w).set_position(plate, Vec3::new(20.0, 0.0, 0.0), false);
        assert_eq!(order(&w), [near, plate]);
    }

    /// `OnPositionChanged` (0x00697AE0) writes the new x and y to the object's attributes (+0x120 into +0x88 at 0x00697B2A,
    /// +0x124 into +0x98 at 0x00697B45): the object reads the place it was set to.
    #[test]
    fn on_position_changed_0x00697ae0_leaves_the_object_reading_its_new_place() {
        let mut w = World::default();
        let (_, plate, _, _) = placeable_with_aoe(&mut w);
        Functions::new(&mut w).set_position(plate, Vec3::new(4.0, 5.0, 0.0), false);
        let at = w.get(plate).unwrap().position;
        assert_eq!((at.x, at.y), (4.0, 5.0));
    }

    /// `RemoveAttachedObject` (0x006983D0), as `AttachToObject` (0x007E64D0) runs it on the old owner before attaching to a
    /// new one: the id is off the old owner's list, so the old owner's move leaves it, and the new owner's takes it.
    #[test]
    fn remove_attached_object_0x006983d0_leaves_it_off_the_old_owner() {
        let mut w = World::default();
        let (owner, _, aoe) = linked(&mut w, true);
        let area = w.get(owner).unwrap().area;
        let other = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(-5.0, 0.0, 0.0));
        w.get_mut(aoe).unwrap().aoe.as_mut().unwrap().owner = other;
        assert!(owned_areas_of_effect(&w, owner).is_empty());
        assert_eq!(owned_areas_of_effect(&w, other), [aoe]);
        w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        move_linked_objects(&mut w, owner);
        assert_eq!(
            w.get(aoe).unwrap().position,
            Vec3::ZERO,
            "the old owner's move leaves it"
        );
        move_linked_objects(&mut w, other);
        assert_eq!(
            w.get(aoe).unwrap().position,
            Vec3::new(-5.0, 0.0, 0.0),
            "the new owner's takes it"
        );
    }

    /// `RemoveAttachedObject` (0x006983D0) takes off only the id given (`VectorRemoveValue` 0x004E9640): the owner's other
    /// area of effect stays attached and follows it.
    #[test]
    fn remove_attached_object_0x006983d0_keeps_the_others_attached() {
        let mut w = World::default();
        let (owner, _, first) = linked(&mut w, true);
        let area = w.get(owner).unwrap().area;
        let second = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(second).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner,
            ..AoeData::default()
        });
        w.get_mut(first).unwrap().aoe.as_mut().unwrap().owner = OBJECT_INVALID;
        assert_eq!(owned_areas_of_effect(&w, owner), [second]);
        w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        move_linked_objects(&mut w, owner);
        assert_eq!(w.get(second).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(w.get(first).unwrap().position, Vec3::ZERO);
    }

    fn walk(world: &mut World, creature: u32, to: Vec3) {
        world.get_mut(creature).unwrap().position = to;
    }

    /// The Dwarf Noble's floor plate (bdn200ip_floor_pad: EffectAreaOfEffect(10) on itself at its spawn): the area of
    /// effect is made on the plate, its first update runs its heartbeat, a creature walking onto it is listed and its
    /// ENTER goes to the plate's script (creator the plate, target the creature, object 0 the area of effect), walking
    /// off sends EXIT, and the effect's end (here a TEMPORARY one) sends EXIT at once to one still on it and ends the
    /// area of effect.
    #[test]
    fn a_floor_plate_enters_exits_beats_and_ends_with_its_effect() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(10.0, 10.0, 0.0));
        w.get_mut(plate).unwrap().state.insert("health", 1);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(0.0, 0.0, 0.0));
        w.set_dead_for_test(c, false);

        assert!(apply_on(&mut w, plate, plate, 10, 2, 30.0).is_empty());
        let aoe = the_aoe(&w).expect("an area of effect made");
        let o = w.get(aoe).unwrap();
        let a = o.aoe.as_ref().unwrap();
        assert_eq!(
            (o.area, o.position, o.script.as_str(), o.tag.as_str()),
            (area, Vec3::new(10.0, 10.0, 0.0), "plate", "AOE_PRESSURE_PLATE_SQR_DWF")
        );
        assert_eq!(
            (a.shape, a.width, a.length, a.creator, a.owner),
            (b'R', 1.5, 1.5, plate, plate)
        );
        assert!(!a.stationary);
        let held = &w.get(plate).unwrap().effects[0];
        assert_eq!((held.script.objects.first(), a.effect), (Some(&aoe), held.id));
        assert_eq!(
            call(&mut w, c, GET_CREATURES_IN_AOE, &[O(aoe)]),
            [Value::array(OBJECTS, Vec::new())]
        );

        // The first update: the heartbeat at once; nobody on the plate.
        assert_eq!(frame(&mut w, 16), printed(HEARTBEAT, plate, aoe, 0, aoe, false));
        assert!(frame(&mut w, 16).is_empty());

        // Onto the plate: listed, then ENTER.
        walk(&mut w, c, Vec3::new(10.5, 10.6, 0.1));
        assert_eq!(frame(&mut w, 16), printed(ENTER, plate, c, 0, aoe, true));
        assert_eq!(call(&mut w, c, IS_IN_AOE, &[O(c), O(aoe)]), [I(1)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURES_IN_AOE, &[O(aoe)]),
            [Value::array(OBJECTS, vec![O(c)])]
        );
        // Standing on it: nothing more.
        assert!(frame(&mut w, 16).is_empty());

        // Off it, past its edge though within its radius: EXIT.
        walk(&mut w, c, Vec3::new(10.8, 10.0, 0.0));
        assert_eq!(frame(&mut w, 16), printed(EXIT, plate, c, 0, aoe, false));
        assert_eq!(call(&mut w, c, IS_IN_AOE, &[O(c), O(aoe)]), [I(0)]);

        // Back on, then the effect runs out: the effect goes first, then the destroy's EXIT at once, the area of
        // effect gone.
        walk(&mut w, c, Vec3::new(9.5, 9.5, 0.0));
        assert_eq!(frame(&mut w, 16), printed(ENTER, plate, c, 0, aoe, true));
        // The plate's update before the time passes: its timer's step counts from here.
        assert!(expire(&mut w).is_empty());
        w.now = 31.0;
        assert!(expire(&mut w).is_empty());
        assert!(w.get(plate).unwrap().effects.is_empty() && w.get(aoe).is_some());
        assert_eq!(frame(&mut w, 16), printed(EXIT, plate, c, 0, aoe, false));
        assert!(w.get(aoe).is_none());
        assert!(w.get(c).unwrap().creature.regions.is_empty());
        assert!(frame(&mut w, 16).is_empty());
    }

    /// A holder destroyed ends its effects with the script events off (0x007A16F0): the area of effect its
    /// EFFECT_TYPE_AOE effect made is asked to be destroyed (the remove handler 0x007A0520) and goes with its next update.
    #[test]
    fn a_destroyed_holder_ends_its_area_of_effect() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(10.0, 10.0, 0.0));
        w.get_mut(plate).unwrap().state.insert("health", 1);
        assert!(apply_on(&mut w, plate, plate, 10, 3, 0.0).is_empty());
        let aoe = the_aoe(&w).expect("an area of effect made");
        w.destroy(plate);
        assert!(w.get(plate).is_none() && w.get(aoe).is_some());
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().effect, -1);
        frame(&mut w, 16);
        assert!(w.get(aoe).is_none());
    }

    /// `CCAreaOfEffectObject::EventHandler` (0x007E4A50): its destroy event with the effect still on and an owner that is
    /// neither an area nor an object (both lookups 0, `JZ` at 0x007E4AAA) goes on to `CCObject::EventHandler`, which
    /// destroys a destroyable area of effect; the pending destroy is cleared first.
    #[test]
    fn area_of_effect_event_handler_with_an_owner_gone_destroys_it() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(10.0, 10.0, 0.0));
        assert!(apply_on(&mut w, plate, plate, 10, 3, 0.0).is_empty());
        let aoe = the_aoe(&w).expect("an area of effect made");
        let gone = 0x7fff_0000;
        assert!(w.get(gone).is_none());
        {
            let o = w.get_mut(aoe).unwrap();
            let a = o.aoe.as_mut().unwrap();
            a.owner = gone;
            a.effect = 5;
        }
        crate::world::destroy::queue(&mut w, aoe, 0.0);
        frame(&mut w, 16);
        assert!(w.get(aoe).is_none());
    }

    /// A floor plate holding an area of effect it made: (world, plate, area of effect).
    fn plate_with_aoe() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(10.0, 10.0, 0.0));
        w.get_mut(plate).unwrap().state.insert("health", 1);
        apply_on(&mut w, plate, plate, 1, 2, 30.0);
        let aoe = the_aoe(&w).expect("an area of effect made");
        (w, plate, aoe)
    }

    /// `CCAreaOfEffectObject::EventHandler` (0x007E4A50): with its effect still on, the destroy event clears the pending
    /// destroy (+0x2BD, 0x007E4A7B) before it asks the owner; an owner there that holds no effect of that id removes
    /// nothing, and the area of effect is not destroyed.
    #[test]
    fn area_of_effect_event_handler_0x007e4a50_clears_the_pending_destroy_and_keeps_it_where_the_owner_lacks_the_effect()
     {
        let (mut w, plate, aoe) = plate_with_aoe();
        let held = w.get(plate).unwrap().effects[0].id;
        w.get_mut(aoe).unwrap().aoe.as_mut().unwrap().effect = held + 100;
        crate::world::destroy::queue(&mut w, aoe, 0.0);
        assert!(w.get(aoe).unwrap().destroy_pending);
        frame(&mut w, 16);
        frame(&mut w, 16);
        let o = w.get(aoe).expect("not destroyed");
        assert!(!o.destroy_pending);
        assert_eq!(w.get(plate).unwrap().effects.len(), 1, "the owner's effect stays");
    }

    /// `CCAreaOfEffectObject::EventHandler` (0x007E4A50): with its effect still on and its owner an object holding it,
    /// the destroy event removes that effect from the owner (`RemoveEffectById`, 0x007E4AB6) rather than destroying the
    /// area of effect; the effect's removal (0x007A0520) asks for the destroy again, which then ends it.
    #[test]
    fn area_of_effect_event_handler_0x007e4a50_removes_its_effect_from_an_object_owner() {
        let (mut w, plate, aoe) = plate_with_aoe();
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().owner, plate);
        crate::world::destroy::queue(&mut w, aoe, 0.0);
        frame(&mut w, 16);
        assert!(
            w.get(plate).unwrap().effects.iter().all(|e| e.invalid),
            "the effect removed from its owner"
        );
        frame(&mut w, 16);
        assert!(w.get(aoe).is_none());
    }

    /// `CCAreaOfEffectObject::EventHandler` (0x007E4A50): with no effect linked (+0x49C -1, `JL` at 0x007E4A65) the
    /// destroy event is `CCObject::EventHandler`'s: a destroyable area of effect is destroyed; one not destroyable stays,
    /// its destroy pending.
    #[test]
    fn area_of_effect_event_handler_0x007e4a50_without_an_effect_is_the_objects_destroy() {
        for destroyable in [true, false] {
            let (mut w, plate, aoe) = plate_with_aoe();
            {
                let o = w.get_mut(aoe).unwrap();
                o.aoe.as_mut().unwrap().effect = -1;
                if !destroyable {
                    o.state.insert("destroyable", 0);
                }
            }
            crate::world::destroy::queue(&mut w, aoe, 0.0);
            frame(&mut w, 16);
            assert_eq!(w.get(plate).unwrap().effects.len(), 1, "no effect removed");
            match w.get(aoe) {
                None => assert!(destroyable),
                Some(o) => assert!(!destroyable && o.destroy_pending),
            }
        }
    }

    /// `CCAreaOfEffectObject::RemoveFromArea` (0x007E5670): where `CCObject::Area` finds no area (`JZ` at 0x007E567E) the
    /// EXIT to a creature listed and inside is not raised, though the area of effect is destroyed.
    #[test]
    fn area_of_effect_remove_from_area_without_an_area_raises_no_exit() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let plate = w.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(10.0, 10.0, 0.0));
        w.get_mut(plate).unwrap().state.insert("health", 1);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(10.0, 10.0, 0.0));
        w.set_dead_for_test(c, false);
        assert!(apply_on(&mut w, plate, plate, 10, 2, 30.0).is_empty());
        let aoe = the_aoe(&w).expect("an area of effect made");
        frame(&mut w, 16);
        assert_eq!(call(&mut w, c, IS_IN_AOE, &[O(c), O(aoe)]), [I(1)]);
        w.put_in_area(aoe, 0x7fff_0001);
        // The plate's update before the time passes: its timer's step counts from here.
        assert!(expire(&mut w).is_empty());
        w.now = 31.0;
        assert!(expire(&mut w).is_empty());
        assert!(frame(&mut w, 16).is_empty());
        assert!(w.get(aoe).is_none());
    }

    /// A sphere at a location (ApplyEffectAtLocation): its join sends ENTER to a creature already inside, not to one
    /// outside, a dead one or an inactive one; it is stationary, its creator none for the area; DestroyObject on it
    /// takes its effect off the area, which ends it with EXIT at once. GetAOEFlags and SetAOEFlags keep its word.
    #[test]
    fn a_sphere_at_a_location_and_its_destroy() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let inside = w.add(ObjectType::Creature, "in", "in", area, Vec3::new(1.0, 1.0, 1.0));
        let outside = w.add(ObjectType::Creature, "out", "out", area, Vec3::new(3.0, 1.0, 0.0));
        let dead = w.add(ObjectType::Creature, "dead", "dead", area, Vec3::new(0.0, 0.0, 0.0));
        let asleep = w.add(
            ObjectType::Creature,
            "inactive",
            "inactive",
            area,
            Vec3::new(0.5, 0.0, 0.0),
        );
        for c in [inside, outside, asleep] {
            w.set_dead_for_test(c, false);
        }
        w.set_dead_for_test(dead, true);
        w.get_mut(asleep).unwrap().active = false;
        let l = Functions::new(&mut w).keep_location(crate::game::commands::Location {
            area,
            position: Vec3::ZERO,
            facing: 0.0,
            orientation: None,
        });
        let log = run(
            &mut w,
            inside,
            vec![
                Op::Const(I(7)),
                Op::Const(O(OBJECT_INVALID)),
                Op::Const(Value::Float(0.0)),
                Op::Const(l),
                Op::Const(I(0)),
                Op::Const(Value::Resource(Arc::from("plate"))),
                Op::Const(I(1)),
                Op::Action {
                    command: EFFECT_AREA_OF_EFFECT,
                    args: 3,
                },
                Op::Const(I(3)),
                Op::Action {
                    command: ENGINE_APPLY_EFFECT_AT_LOCATION,
                    args: 6,
                },
                Op::Retn,
            ],
        );
        assert!(log.is_empty());
        let aoe = the_aoe(&w).unwrap();
        let a = w.get(aoe).unwrap().aoe.clone().unwrap();
        assert_eq!(
            (a.shape, a.radius, a.creator, a.owner, a.ability),
            (b'S', 3.0, OBJECT_INVALID, area, 7)
        );
        assert!(a.stationary);
        assert_eq!(w.get(area).unwrap().effects[0].script.objects, [aoe]);
        let listed_now = |w: &World| [inside, outside, dead, asleep].map(|c| listed(w, c, aoe));
        assert_eq!(listed_now(&w), [true, false, false, false]);
        let entered = crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT)).log;
        assert_eq!(entered, printed(ENTER, OBJECT_INVALID, inside, 7, aoe, true));

        assert_eq!(call(&mut w, inside, GET_AOE_FLAGS, &[O(aoe)]), [I(0)]);
        call(&mut w, inside, SET_AOE_FLAGS, &[O(aoe), I(1)]);
        assert_eq!(call(&mut w, inside, GET_AOE_FLAGS, &[O(aoe)]), [I(1)]);

        assert_eq!(
            frame(&mut w, 16),
            printed(HEARTBEAT, OBJECT_INVALID, aoe, 7, aoe, false)
        );
        // DestroyObject: its destroy event removes its effect from the area, whose removal asks for the destroy again,
        // whose event, due at once and so delivered by the same drain (`AIMaster::UpdateState` 0x0064AE30 goes on while an
        // event is pending), sends the EXIT at once.
        call(&mut w, inside, DESTROY_OBJECT, &[O(aoe), I(0)]);
        let log = frame(&mut w, 16);
        assert_eq!(log, printed(EXIT, OBJECT_INVALID, inside, 7, aoe, false));
        // The area's ended effect leaves its list at the area's own update, which is not part of this frame.
        assert!(w.get(aoe).is_none() && w.get(area).unwrap().effects.iter().all(|e| e.invalid));
        assert_eq!(listed_now(&w), [false; 4]);
    }

    /// A rectangle laid where it is added (0x007E60D0, 0x007E4730): its length across the facing, to its right, its
    /// width along it; its radius the half diagonal; its corners where they were laid, whatever moves it after.
    #[test]
    fn a_rectangle_is_laid_with_its_length_across_its_facing() {
        let mut a = AoeData {
            shape: b'R',
            width: 1.0,
            length: 4.0,
            ..AoeData::default()
        };
        a.set_shape();
        assert_eq!(a.radius, 4.25f32.sqrt());
        let at = |x, y| Vec3::new(x, y, 0.0);
        let laid = |facing| {
            let mut a = a.clone();
            a.place_corners(Vec3::ZERO, facing);
            a
        };
        // Facing 0 looks along +y: the width (1) along it, the length (4) along +x.
        let f0 = laid(0.0);
        assert!(f0.contains(at(0.0, 0.0), at(1.9, 0.0)));
        assert!(f0.contains(at(0.0, 0.0), at(0.0, 0.4)));
        assert!(!f0.contains(at(0.0, 0.0), at(0.0, 0.6)));
        // Facing 90 looks along -x: the length along +y.
        let f90 = laid(90.0);
        assert!(f90.contains(at(0.0, 0.0), at(0.0, 1.9)));
        assert!(f90.contains(at(0.0, 0.0), at(-0.4, 0.0)));
        assert!(!f90.contains(at(0.0, 0.0), at(-0.6, 0.0)));
        // Above the radius: out.
        assert!(!f0.contains(at(0.0, 0.0), Vec3::new(0.0, 0.0, 3.0)));
        // Moved, the corners stay where they were laid: the centre's radius moves, the edges do not.
        assert!(!f0.contains(at(5.0, 0.0), at(5.0, 0.0)));
        assert!(f0.contains(at(1.0, 0.0), at(1.5, 0.0)));
    }

    /// `ContainsPoint` (0x007E4810): the radius is measured in 3D from the centre, and a point exactly on it is not out
    /// (out only when r² < d², 0x007E486D).
    #[test]
    fn contains_point_0x007e4810_gates_on_the_3d_radius_inclusive() {
        let a = AoeData {
            shape: b'S',
            radius: 5.0,
            ..AoeData::default()
        };
        let c = Vec3::new(1.0, 1.0, 1.0);
        assert!(a.contains(c, Vec3::new(4.0, 5.0, 1.0)), "on the radius");
        assert!(!a.contains(c, Vec3::new(4.0, 5.0, 1.5)), "the height counts");
        assert!(!a.contains(c, Vec3::new(6.5, 1.0, 1.0)), "beyond it");
        // A rectangle is gated the same way: a point above its centre, inside its edges, is out past the half diagonal.
        let mut r = AoeData {
            shape: b'R',
            width: 2.0,
            length: 4.0,
            ..AoeData::default()
        };
        r.set_shape();
        r.place_corners(Vec3::ZERO, 0.0);
        assert!(r.contains(Vec3::ZERO, Vec3::new(0.0, 0.0, 2.0)));
        assert!(!r.contains(Vec3::ZERO, Vec3::new(0.0, 0.0, 2.5)));
    }

    /// `ContainsPoint` (0x007E4810): a sphere holds every point within its radius.
    #[test]
    fn contains_point_0x007e4810_a_sphere_holds_all_within_its_radius() {
        let a = AoeData {
            shape: b'S',
            radius: 2.0,
            ..AoeData::default()
        };
        for at in [
            Vec3::ZERO,
            Vec3::new(1.9, 0.0, 0.0),
            Vec3::new(-1.0, 1.0, -1.0),
            Vec3::new(0.0, -2.0, 0.0),
        ] {
            assert!(a.contains(Vec3::ZERO, at), "{at:?}");
        }
    }

    /// `ContainsPoint` (0x007E4810): a rectangle holds a point within its radius only on the inner side of all four
    /// laid edges, the cross product of each corner to the next with the point not above 0; one on an edge is in.
    #[test]
    fn contains_point_0x007e4810_a_rectangle_holds_points_inside_its_edges_and_on_them() {
        let mut a = AoeData {
            shape: b'R',
            width: 2.0,
            length: 4.0,
            ..AoeData::default()
        };
        a.set_shape();
        // Facing 0: corners (2, 1), (2, -1), (-2, -1), (-2, 1).
        a.place_corners(Vec3::ZERO, 0.0);
        let at = |x, y| Vec3::new(x, y, 0.0);
        assert!(a.contains(Vec3::ZERO, at(0.0, 0.0)));
        // On each edge: in.
        for p in [at(2.0, 0.0), at(-2.0, 0.0), at(0.0, 1.0), at(0.0, -1.0)] {
            assert!(a.contains(Vec3::ZERO, p), "on an edge {p:?}");
        }
        // Just past each edge though within the radius (its half diagonal, 5^0.5): out.
        for p in [at(2.1, 0.0), at(-2.1, 0.0), at(0.0, 1.1), at(0.0, -1.1)] {
            assert!(!a.contains(Vec3::ZERO, p), "past an edge {p:?}");
        }
    }

    /// `ContainsPoint` (0x007E4810): an area of effect with no shape holds nothing, even at its centre.
    #[test]
    fn contains_point_0x007e4810_no_shape_holds_nothing() {
        let a = AoeData {
            shape: 0,
            radius: 5.0,
            ..AoeData::default()
        };
        assert!(!a.contains(Vec3::ZERO, Vec3::ZERO));
        assert!(!a.contains(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)));
    }

    /// `CornerFromLocal` (0x007E4730): each corner is the centre plus the local (x, y, 0) turned by the facing, the
    /// rotation taking +y to (-sin a, cos a); SetLocation (0x007E60D0) lays (l/2, w/2), (l/2, -w/2), (-l/2, -w/2) and
    /// (-l/2, w/2) in that order.
    #[test]
    fn corner_from_local_0x007e4730_is_the_centre_plus_the_turned_local_corner() {
        let a = AoeData {
            shape: b'R',
            width: 2.0,
            length: 4.0,
            ..AoeData::default()
        };
        let laid = |facing| {
            let mut a = a.clone();
            a.place_corners(Vec3::new(10.0, 20.0, 5.0), facing);
            a.corners
        };
        let near = |got: [Vec2; 4], want: [(f32, f32); 4]| {
            for (g, w) in got.iter().zip(want) {
                assert!((g.x - w.0).abs() < 1e-4 && (g.y - w.1).abs() < 1e-4, "{g:?} != {w:?}");
            }
        };
        // Facing 0 looks along +y: the local x along +x, the local y along +y.
        near(laid(0.0), [(12.0, 21.0), (12.0, 19.0), (8.0, 19.0), (8.0, 21.0)]);
        // Facing 90 looks along -x: the local x along +y, the local y along -x.
        near(laid(90.0), [(9.0, 22.0), (11.0, 22.0), (11.0, 18.0), (9.0, 18.0)]);
        // Facing 180 looks along -y: both turned half round.
        near(laid(180.0), [(8.0, 19.0), (8.0, 21.0), (12.0, 21.0), (12.0, 19.0)]);
    }

    /// A sphere moved (slot 31's scan with the centre it left) enters and exits a creature it passed over, and enters
    /// one at its new centre.
    #[test]
    fn a_moved_sphere_sweeps() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let passed = w.add(ObjectType::Creature, "p", "p", area, Vec3::new(5.0, 0.0, 0.0));
        let there = w.add(ObjectType::Creature, "t", "t", area, Vec3::new(10.0, 0.0, 0.0));
        for c in [passed, there] {
            w.set_dead_for_test(c, false);
        }
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(aoe).unwrap().script = "plate".into();
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 1.0,
            ..AoeData::default()
        });
        let now = w.get(aoe).unwrap().position;
        scan_area_of_effect(&mut w, aoe, Some(now), Some(Vec3::new(0.0, 0.0, 0.0)));
        let log = crate::scripting::events::dispatch(&mut w, &mut Table, None).log;
        let mut want = printed(ENTER, OBJECT_INVALID, passed, 0, aoe, false);
        want.extend(printed(EXIT, OBJECT_INVALID, passed, 0, aoe, false));
        want.extend(printed(ENTER, OBJECT_INVALID, there, 0, aoe, true));
        assert_eq!(log, want);
    }

    /// A sphere moved from far from the origin: the point its segment is measured to is the creature's position plus the
    /// centre it left (0x007E5B29), so what it passed over is not entered; one at its new centre is.
    #[test]
    fn a_sphere_moved_far_from_the_origin_misses_what_it_passed() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let passed = w.add(ObjectType::Creature, "p", "p", area, Vec3::new(105.0, 0.0, 0.0));
        let there = w.add(ObjectType::Creature, "t", "t", area, Vec3::new(110.0, 0.0, 0.0));
        for c in [passed, there] {
            w.set_dead_for_test(c, false);
        }
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::new(110.0, 0.0, 0.0));
        w.get_mut(aoe).unwrap().script = "plate".into();
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 1.0,
            ..AoeData::default()
        });
        let (now, left) = (w.get(aoe).unwrap().position, w.get(passed).unwrap().position);
        scan_area_of_effect(&mut w, aoe, Some(now), Some(left));
        let log = crate::scripting::events::dispatch(&mut w, &mut Table, None).log;
        assert_eq!(log, printed(ENTER, OBJECT_INVALID, there, 0, aoe, true));
    }

    /// An area of effect attached to a creature follows it when the creature walks (`MoveLinkedObjects` 0x006969F0, from
    /// every position change) and when its location is set (a jump, a SetLocation to another area: `carry_attached`), is listed on the
    /// owner again and enters those at the new place; a loaded one without an owner is attached by the effect that
    /// names it, and one whose placing is pending is put in the owner's area.
    #[test]
    fn an_area_of_effect_follows_its_owner_when_the_owner_walks_and_is_placed() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let owner = w.add(ObjectType::Creature, "o", "o", area, Vec3::new(0.0, 0.0, 0.0));
        let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(11.0, 0.0, 0.0));
        for c in [owner, near] {
            w.set_dead_for_test(c, false);
        }
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::new(0.0, 0.0, 0.0));
        w.get_mut(aoe).unwrap().script = "plate".into();
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner,
            ..AoeData::default()
        });
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(listed(&w, owner, aoe) && !listed(&w, near, aoe));
        crate::scripting::events::dispatch(&mut w, &mut Table, None);

        // Walking: it follows (`MoveLinkedObjects` 0x006969F0, from `OnPositionChanged` for every position change),
        // entering the one near.
        walk(&mut w, owner, Vec3::new(10.0, 0.0, 0.0));
        let walked = frame(&mut w, 16);
        assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(walked, printed(ENTER, OBJECT_INVALID, near, 0, aoe, true));

        // Placed there as well (a jump): it is where the owner is already, listed on it, the owner's own listing
        // taken off and put back, and what stood inside leaves and enters again.
        {
            let mut scripts = Table;
            let mut f = Functions::new(&mut w);
            f.scripts = Some(&mut scripts);
            f.data = Some(&PERSISTENT);
            f.carry_attached(owner);
            // The jump's re-attaching (0x007E5D80) sends EXIT at once to those inside, the one near.
            assert_eq!(f.log, printed(EXIT, OBJECT_INVALID, near, 0, aoe, false));
        }
        assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        assert!(listed(&w, owner, aoe) && listed(&w, near, aoe));
        let entered = crate::scripting::events::dispatch(&mut w, &mut Table, Some(&PERSISTENT)).log;
        let mut got: Vec<Vec<String>> = entered.chunks(6).map(<[String]>::to_vec).collect();
        got.sort();
        // The owner is listed on it again with no second ENTER; the one near enters again.
        assert_eq!(got, vec![printed(ENTER, OBJECT_INVALID, near, 0, aoe, true)]);

        // Another area: the area of effect goes with it.
        w.put_in_area(owner, elsewhere);
        {
            let mut scripts = Table;
            let mut f = Functions::new(&mut w);
            f.scripts = Some(&mut scripts);
            f.data = Some(&PERSISTENT);
            f.carry_attached(owner);
        }
        assert_eq!(w.get(aoe).unwrap().area, elsewhere);

        // A loaded one: no owner, held by an effect of the creature, its placing pending in an area the owner left.
        {
            let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
            a.owner = OBJECT_INVALID;
            a.linked = true;
        }
        w.get_mut(owner)
            .unwrap()
            .effects
            .push(crate::game::effects::EffectData {
                kind: crate::game::effects::TYPE_AOE,
                script: crate::game::effects::Arguments {
                    objects: vec![aoe],
                    ..crate::game::effects::Arguments::default()
                },
                ..Default::default()
            });
        w.put_in_area(owner, area);
        frame(&mut w, 16);
        let o = w.get(aoe).unwrap();
        assert_eq!(
            (o.aoe.as_ref().unwrap().owner, o.aoe.as_ref().unwrap().linked, o.area),
            (owner, false, area)
        );
    }

    /// A world with one area: (world, area).
    fn scan_world() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        (w, area)
    }

    /// An object of `kind` put in `area` at `at` (joining its list now, `AddToObjectLists` 0x00682450), alive.
    fn joined_at(w: &mut World, kind: ObjectType, area: u32, at: Vec3) -> u32 {
        let id = w.add(kind, "o", "o", OBJECT_INVALID, at);
        w.put_in_area(id, area);
        w.set_dead_for_test(id, false);
        id
    }

    fn creature_at(w: &mut World, area: u32, x: f32) -> u32 {
        joined_at(w, ObjectType::Creature, area, Vec3::new(x, 0.0, 0.0))
    }

    /// A sphere area of effect of `radius` at (`x`, 0, 0) in `area`.
    fn sphere_at(w: &mut World, area: u32, x: f32, radius: f32) -> u32 {
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::new(x, 0.0, 0.0));
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius,
            ..AoeData::default()
        });
        aoe
    }

    /// A rectangle 2 by 2 of radius 5 at (`x`, 0, 0), facing 0, its corners laid.
    fn rectangle_at(w: &mut World, area: u32, x: f32) -> u32 {
        let at = Vec3::new(x, 0.0, 0.0);
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, at);
        let mut a = AoeData {
            shape: b'R',
            radius: 5.0,
            width: 2.0,
            length: 2.0,
            ..AoeData::default()
        };
        a.place_corners(at, 0.0);
        w.get_mut(aoe).unwrap().aoe = Some(a);
        aoe
    }

    fn list_on(w: &mut World, c: u32, aoe: u32) {
        w.get_mut(c).unwrap().creature.regions.push(aoe);
    }

    /// The ENTER and EXIT events queued, in order: (kind, the creature sent it).
    fn scanned(w: &mut World) -> Vec<(i32, u32)> {
        queued(w)
            .into_iter()
            .filter(|(_, e)| e.kind == ENTER || e.kind == EXIT)
            .map(|(_, e)| (e.kind, e.target))
            .collect()
    }

    /// 0x007E5977: `GetArea` null returns at once, so an area of effect in no area enters nothing, even a creature at its
    /// centre that is in no area either.
    #[test]
    fn scan_creatures_0x007e5950_in_no_area_scans_nothing() {
        let (mut w, _) = scan_world();
        let c = joined_at(&mut w, ObjectType::Creature, OBJECT_INVALID, Vec3::ZERO);
        w.put_in_area(c, OBJECT_INVALID);
        let aoe = sphere_at(&mut w, OBJECT_INVALID, 0.0, 1.0);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(!listed(&w, c, aoe));
        assert!(scanned(&mut w).is_empty());
    }

    /// 0x007E5CBE then 0x007E5D04: with no `from`, a sphere lists and enters a creature within its radius in 3D of its
    /// centre (its own position, or the override given), not one past it.
    #[test]
    fn scan_creatures_0x007e5950_enters_a_creature_within_the_radius_of_the_centre() {
        let (mut w, area) = scan_world();
        let near = creature_at(&mut w, area, 0.5);
        let far = creature_at(&mut w, area, 1.5);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(listed(&w, near, aoe) && !listed(&w, far, aoe));
        assert_eq!(scanned(&mut w), [(ENTER, near)]);
        // The override centre (param_3) stands in for its own position.
        let (mut w, area) = scan_world();
        let there = creature_at(&mut w, area, 5.0);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        scan_area_of_effect(&mut w, aoe, None, Some(Vec3::new(5.0, 0.0, 0.0)));
        assert_eq!(scanned(&mut w), [(ENTER, there)]);
    }

    /// 0x007E5C49: a listed creature now outside is taken off its list and sent EXIT.
    #[test]
    fn scan_creatures_0x007e5950_exits_a_listed_creature_outside() {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 1.2);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        list_on(&mut w, c, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(!listed(&w, c, aoe));
        assert_eq!(scanned(&mut w), [(EXIT, c)]);
    }

    /// 0x007E5D09: one already listed and still inside is sent nothing and stays listed.
    #[test]
    fn scan_creatures_0x007e5950_leaves_a_listed_creature_inside_alone() {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 0.5);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        list_on(&mut w, c, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert_eq!(regions(&w, c), [aoe]);
        assert!(scanned(&mut w).is_empty());
    }

    /// `IsInConversation` (0x006A2960, at 0x007E5D28): a creature of the running conversation is listed with no ENTER.
    #[test]
    fn scan_creatures_0x007e5950_lists_a_creature_in_conversation_without_enter() {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 0.5);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        w.frozen.insert(c);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(listed(&w, c, aoe));
        assert!(scanned(&mut w).is_empty());
    }

    /// 0x007E5B3B-0x007E5C88: a sphere moved from the origin to (10, 0, 0) measures inside against `from`, its current
    /// centre. The creature it passed over, within the radius of the segment's nearest point but not of `from`, gets ENTER
    /// then EXIT and ends unlisted. That ENTER is sent even in a conversation (no `IsInConversation` on that path); the
    /// one at the new centre is listed, its ENTER withheld.
    #[test]
    fn scan_creatures_0x007e5950_a_move_enters_and_exits_what_it_passed() {
        let (mut w, area) = scan_world();
        let passed = creature_at(&mut w, area, 5.0);
        let there = creature_at(&mut w, area, 10.0);
        let aoe = sphere_at(&mut w, area, 10.0, 1.0);
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        w.frozen.extend([passed, there]);
        scan_area_of_effect(&mut w, aoe, Some(Vec3::new(10.0, 0.0, 0.0)), Some(Vec3::ZERO));
        assert!(!listed(&w, passed, aoe) && listed(&w, there, aoe));
        assert_eq!(scanned(&mut w), [(ENTER, passed), (EXIT, passed)]);
    }

    /// 0x007E5CE8: an area of effect that is not a sphere asks its own containment (slot 0x180, 0x007E4810) at its own
    /// position, whatever centre is passed; a sphere given the same centre measures from it.
    #[test]
    fn scan_creatures_0x007e5950_a_non_sphere_tests_its_own_containment() {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 10.0);
        let aoe = rectangle_at(&mut w, area, 10.0);
        scan_area_of_effect(&mut w, aoe, None, Some(Vec3::ZERO));
        assert_eq!(scanned(&mut w), [(ENTER, c)]);
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 10.0);
        let aoe = sphere_at(&mut w, area, 10.0, 5.0);
        scan_area_of_effect(&mut w, aoe, None, Some(Vec3::ZERO));
        assert!(!listed(&w, c, aoe));
        assert!(scanned(&mut w).is_empty());
    }

    /// 0x007E5AB8 and 0x007E5AD4: a creature not active or dead is passed over, neither listed nor taken off, and its x
    /// does not end the walk. The dead one past the stop distance is skipped and the listed one after it still gets
    /// its EXIT.
    #[test]
    fn scan_creatures_0x007e5950_passes_over_the_dead_and_inactive() {
        let (mut w, area) = scan_world();
        let idle = creature_at(&mut w, area, 0.5);
        w.get_mut(idle).unwrap().active = false;
        let dead = creature_at(&mut w, area, 5.0);
        w.set_dead_for_test(dead, true);
        let after = creature_at(&mut w, area, 6.0);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        list_on(&mut w, dead, aoe);
        list_on(&mut w, after, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(!listed(&w, idle, aoe));
        assert!(listed(&w, dead, aoe));
        assert_eq!(scanned(&mut w), [(EXIT, after)]);
    }

    /// `IsInConversation` (0x006A2960) asks `GameModeDialog::IsParticipant` (0x0068CC30), which answers false while the
    /// dialogue mode is being left (+0x308, over `Leave` 0x006910D0): a scan inside the leave (a conversation's end action)
    /// gives a participant its ENTER.
    #[test]
    fn scan_creatures_0x007e5950_enters_a_participant_while_the_dialogue_is_left() {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 0.5);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.frozen.insert(c);
        let mut got = Vec::new();
        w.leave_dialogue_with(|w| {
            scan_area_of_effect(w, aoe, None, None);
            got = scanned(w);
        });
        assert_eq!(got, [(ENTER, c)]);
    }

    /// `FindObjectIndexByX` (0x0067CD00, the call at 0x007E5A34): the walk starts at the first object whose x is not below
    /// the least centre's x less the radius and [`SCAN_MARGIN`]. A listed creature exactly there gets its EXIT; one below
    /// it is never reached.
    #[test]
    fn scan_creatures_0x007e5950_starts_at_the_radius_and_margin_below_the_least_x() {
        let (mut w, area) = scan_world();
        let below = creature_at(&mut w, area, -2.0);
        let edge = creature_at(&mut w, area, -(1.0 + SCAN_MARGIN));
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        list_on(&mut w, below, aoe);
        list_on(&mut w, edge, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(listed(&w, below, aoe) && !listed(&w, edge, aoe));
        assert_eq!(scanned(&mut w), [(EXIT, edge)]);
    }

    /// The area's list (+0x690) puts the later joiner before an equal x (0x0067CD00 at `AddToObjectLists` 0x006824AB), and
    /// the scan walks it in that order: of two at one place, the one that joined last is entered first.
    #[test]
    fn scan_creatures_0x007e5950_walks_the_later_joiner_first_at_one_x() {
        let (mut w, area) = scan_world();
        let first = creature_at(&mut w, area, 0.5);
        let second = creature_at(&mut w, area, 0.5);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert_eq!(scanned(&mut w), [(ENTER, second), (ENTER, first)]);
    }

    /// The area of effect is on its own area's list (+0x690) at its own x, which is never below the start x, so the search
    /// always finds an index: a listed creature far below is not reached and keeps its listing.
    #[test]
    fn scan_creatures_0x007e5950_never_reaches_a_creature_far_below() {
        let (mut w, area) = scan_world();
        let far = creature_at(&mut w, area, 0.0);
        let aoe = sphere_at(&mut w, area, 100.0, 1.0);
        list_on(&mut w, far, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(listed(&w, far, aoe));
        assert!(scanned(&mut w).is_empty());
    }

    /// 0x007E5C9C-0x007E5CB3: the walk ends after an object, here a waypoint (its slot +0x120 answers 1, so it is never
    /// dead; a placeable with no health set is, and would be stepped past at 0x007E5AD4), whose x is more than the radius
    /// past the greatest centre's x. A listed creature after it keeps its listing and gets no EXIT.
    #[test]
    fn scan_creatures_0x007e5950_stops_past_the_radius_beyond_the_greatest_x() {
        let (mut w, area) = scan_world();
        joined_at(&mut w, ObjectType::Waypoint, area, Vec3::new(5.0, 0.0, 0.0));
        let after = creature_at(&mut w, area, 6.0);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        list_on(&mut w, after, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(listed(&w, after, aoe));
        assert!(scanned(&mut w).is_empty());
        // A creature found outside ends it the same way (0x007E5C8D into 0x007E5C95).
        let (mut w, area) = scan_world();
        creature_at(&mut w, area, 5.0);
        let after = creature_at(&mut w, area, 6.0);
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        list_on(&mut w, after, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(listed(&w, after, aoe));
        assert!(scanned(&mut w).is_empty());
        // One outside but not past the radius beyond the greatest x (2 - 0 is not more than 2) does not end it.
        let (mut w, area) = scan_world();
        joined_at(&mut w, ObjectType::Creature, area, Vec3::new(2.0, 3.0, 0.0));
        let after = joined_at(&mut w, ObjectType::Creature, area, Vec3::new(2.5, 3.0, 0.0));
        let aoe = sphere_at(&mut w, area, 0.0, 2.0);
        list_on(&mut w, after, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert_eq!(scanned(&mut w), [(EXIT, after)]);
    }

    /// 0x007E5ADE: only a creature (type byte 6) is listed or sent an event. A waypoint (never dead: its slot +0x120
    /// answers 1), at the centre of the sphere or outside with the area of effect on its list, is sent nothing and keeps
    /// what it had.
    #[test]
    fn scan_creatures_0x007e5950_only_lists_creatures() {
        let (mut w, area) = scan_world();
        let bare = joined_at(&mut w, ObjectType::Waypoint, area, Vec3::ZERO);
        let held = joined_at(&mut w, ObjectType::Waypoint, area, Vec3::new(3.0, 0.0, 0.0));
        let aoe = sphere_at(&mut w, area, 0.0, 1.0);
        list_on(&mut w, held, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert!(regions(&w, bare).is_empty());
        assert_eq!(regions(&w, held), [aoe]);
        assert!(scanned(&mut w).is_empty());
    }

    /// 0x007E5D04 to 0x007E5D57: a creature found inside goes to the next index with no stop test. A rectangle at x 10
    /// scanned with the centre 0 holds one at its own x, far past the radius beyond 0; the listed one after it, outside the
    /// rectangle, is still reached and sent EXIT.
    #[test]
    fn scan_creatures_0x007e5950_an_inside_creature_never_ends_the_walk() {
        let (mut w, area) = scan_world();
        let inside = creature_at(&mut w, area, 10.0);
        let after = joined_at(&mut w, ObjectType::Creature, area, Vec3::new(10.5, 3.0, 0.0));
        let aoe = rectangle_at(&mut w, area, 10.0);
        list_on(&mut w, after, aoe);
        scan_area_of_effect(&mut w, aoe, None, Some(Vec3::ZERO));
        assert!(listed(&w, inside, aoe) && !listed(&w, after, aoe));
        assert_eq!(scanned(&mut w), [(ENTER, inside), (EXIT, after)]);
    }

    /// 0x007E5FB0-0x007E5FC8 and 0x007E5FB6: a new area of effect has no shape and a radius, width and length of 0.
    #[test]
    fn cc_area_of_effect_object_0x007e5f10_starts_with_no_shape_or_size() {
        let a = AoeData::default();
        assert_eq!(a.shape, 0);
        assert_eq!((a.radius, a.width, a.length), (0.0, 0.0, 0.0));
    }

    /// 0x007E605E: its creator (+0x4AC) is the invalid object.
    #[test]
    fn cc_area_of_effect_object_0x007e5f10_has_no_creator() {
        assert_eq!(AoeData::default().creator, OBJECT_INVALID);
    }

    /// 0x007E606A and 0x007E6070: 0 milliseconds left, duration type 3 (PERMANENT), so the update never counts it down.
    #[test]
    fn cc_area_of_effect_object_0x007e5f10_is_permanent_with_no_time() {
        let a = AoeData::default();
        assert_eq!((a.duration_ms, a.duration_type), (0, PERMANENT));
        assert_ne!(a.duration_type, crate::game::effects::DURATION_TEMPORARY);
    }

    /// 0x007E60A5, 0x007E609F and 0x007E60AF: effect -1, ability 0, flags 0.
    #[test]
    fn cc_area_of_effect_object_0x007e5f10_has_no_effect_ability_or_flags() {
        let a = AoeData::default();
        assert_eq!((a.effect, a.ability, a.flags), (-1, 0, 0));
    }

    /// 0x007E5F7D and 0x007E6099: not stationary (+0x4A4) and no placing at its owner pending (+0x4C4).
    #[test]
    fn cc_area_of_effect_object_0x007e5f10_is_neither_stationary_nor_pending() {
        let a = AoeData::default();
        assert!(!a.stationary && !a.linked);
    }

    /// 0x007E5F83: its first heartbeat (+0x4D8) is pending.
    #[test]
    fn cc_area_of_effect_object_0x007e5f10_has_its_first_heartbeat_pending() {
        assert!(AoeData::default().heartbeat_pending);
    }

    /// 0x007E6064: its rectangle's corners (+0x4C8) start at zero.
    #[test]
    fn cc_area_of_effect_object_0x007e5f10_lays_no_corners() {
        assert_eq!(AoeData::default().corners, [Vec2::ZERO; 4]);
    }

    /// `RestoreState` (0x007E6410, `JZ` at 0x007E641D): a loaded area of effect with no owner (+0x118 -1, which a load
    /// in the current format leaves) is attached to nothing. A creature standing in it does not own it and is not
    /// listed in it, the placing (+0x4C4) is not set pending, and its update leaves it ownerless where no effect names it.
    #[test]
    fn restore_state_0x007e6410_leaves_an_ownerless_area_of_effect_alone() {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 0.0);
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "", area, Vec3::ZERO);
        {
            let mut f = Functions::new(&mut w);
            read_fields(
                &mut f,
                aoe,
                AoeData {
                    shape: b'S',
                    radius: 1.0,
                    ..AoeData::default()
                },
            );
        }
        place(&mut w, aoe);
        let a = w.get(aoe).unwrap().aoe.clone().unwrap();
        assert_eq!((a.owner, a.linked), (OBJECT_INVALID, false));
        assert!(owned_areas_of_effect(&w, c).is_empty());
        assert!(!listed(&w, c, aoe));
        assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO);
    }

    /// An owner creature at (4, 0, 0) in one area and a sphere of radius 1 at the origin it owns, its placing at the owner
    /// pending, in the same area or another: (world, owner's area, the area of effect's area, owner, area of effect).
    fn placing(same_area: bool) -> (World, u32, u32, u32, u32) {
        let (mut w, area) = scan_world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let owner = creature_at(&mut w, area, 4.0);
        let held = if same_area { area } else { other };
        let aoe = sphere_at(&mut w, held, 0.0, 1.0);
        w.get_mut(aoe).unwrap().script = "plate".into();
        let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
        a.owner = owner;
        a.linked = true;
        a.heartbeat_pending = false;
        (w, area, held, owner, aoe)
    }

    /// The area of effect's update (`update_area_of_effect`), whose placing at its owner is slot 62 (0x007E60D0): what its
    /// script ran at once.
    fn place(w: &mut World, aoe: u32) -> Vec<String> {
        let mut scripts = Table;
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        f.data = Some(&PERSISTENT);
        update_area_of_effect(&mut f, aoe, 0.0);
        std::mem::take(&mut f.log)
    }

    /// `VectorContains` on the area's +0x690 (`JNZ` at 0x007E6107): one already in the area is not moved, scanned or
    /// sent anything.
    #[test]
    fn set_location_0x007e60d0_leaves_one_already_in_the_area() {
        let (mut w, area, _, owner, aoe) = placing(true);
        let log = place(&mut w, aoe);
        let o = w.get(aoe).unwrap();
        assert_eq!((o.area, o.position), (area, Vec3::ZERO));
        assert!(log.is_empty());
        assert!(!listed(&w, owner, aoe));
        assert!(scanned(&mut w).is_empty());
    }

    /// `CCObject::SetLocation` (0x00696F90 at 0x007E6118): one in another area leaves it first, its listed creature inside
    /// sent EXIT at once, and takes the new area and position.
    #[test]
    fn set_location_0x007e60d0_leaves_the_old_area_then_takes_the_new_place() {
        let (mut w, area, other, _, aoe) = placing(false);
        let there = creature_at(&mut w, other, 0.0);
        list_on(&mut w, there, aoe);
        let log = place(&mut w, aoe);
        assert_eq!(log, printed(EXIT, OBJECT_INVALID, there, 0, aoe, false));
        assert!(!listed(&w, there, aoe));
        let o = w.get(aoe).unwrap();
        assert_eq!((o.area, o.position), (area, Vec3::new(4.0, 0.0, 0.0)));
    }

    /// 0x007E611D-0x007E6283: a rectangle's corners are laid again at the new centre and facing; a sphere's are not laid.
    #[test]
    fn set_location_0x007e60d0_lays_a_rectangles_corners_at_the_new_place() {
        let (mut w, _, other, owner, sphere) = placing(false);
        let rect = rectangle_at(&mut w, other, 0.0);
        {
            let a = w.get_mut(rect).unwrap().aoe.as_mut().unwrap();
            a.owner = owner;
            a.linked = true;
            a.heartbeat_pending = false;
        }
        let mut want = w.get(rect).unwrap().aoe.clone().unwrap();
        want.place_corners(Vec3::new(4.0, 0.0, 0.0), w.get(rect).unwrap().facing());
        place(&mut w, rect);
        place(&mut w, sphere);
        assert_eq!(w.get(rect).unwrap().aoe.as_ref().unwrap().corners, want.corners);
        assert_eq!(w.get(sphere).unwrap().aoe.as_ref().unwrap().corners, [Vec2::ZERO; 4]);
    }

    /// `ScanCreatures(0, 0)` (0x007E63F9): the join's scan lists and enters the creature inside at the new place.
    #[test]
    fn set_location_0x007e60d0_scans_at_the_new_place() {
        let (mut w, _, _, owner, aoe) = placing(false);
        place(&mut w, aoe);
        assert!(listed(&w, owner, aoe));
        assert_eq!(scanned(&mut w), [(ENTER, owner)]);
    }

    /// `CCArea::AddObject` (0x0068BF90 at 0x00697001, in `CCObject::SetLocation`): it joins the area's lists as the latest,
    /// so in the area's x list it comes before an object of the same x that joined after it was made.
    #[test]
    fn set_location_0x007e60d0_joins_the_areas_lists_as_the_latest() {
        let (mut w, area, _, _, aoe) = placing(false);
        let later = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(4.0, 0.0, 0.0));
        place(&mut w, aoe);
        let by_x: Vec<u32> = w
            .objects_by_x(area)
            .into_iter()
            .filter(|id| [aoe, later].contains(id))
            .collect();
        assert_eq!(by_x, [aoe, later]);
    }

    /// An open walk grid of 20 by 20 cells of 0.5 m (padding 0.25, base at the origin): cell (r, c)'s position is
    /// (c * 0.5 + 0.25, r * 0.5 + 0.25, 0).
    /// The world's grid of `area`, made `g` the first time (the areas of effect already there counted into it), read back
    /// into `g`: the placements and removals since have counted and given back their cells.
    fn synced(w: &mut World, area: u32, g: &mut WalkGrid) {
        if w.walk_grid(area).is_none() {
            w.set_walk_grid(
                area,
                g.clone(),
                std::sync::Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
            );
        }
        *g = w.walk_grid(area).expect("the area's grid").clone();
    }

    fn open_grid() -> WalkGrid {
        WalkGrid::test_grid(vec![0; 400], 20)
    }

    /// A sphere at a location (+0x4A4) of `radius` at `at` in `area`.
    fn at_location(w: &mut World, area: u32, at: Vec3, radius: f32) -> u32 {
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, at);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius,
            stationary: true,
            ..AoeData::default()
        });
        aoe
    }

    /// The middle of cell (10, 10) of [`open_grid`].
    const CELL_10: Vec3 = Vec3::new(5.25, 5.25, 0.0);

    /// 0x007E62D7-0x007E63B5: the cells within radius + [`crate::ai::pathfinding::area_effect_marks::AOE_MARK_PAD`], truncated, and one
    /// more of the centre's cell, each whose position the area of effect holds, get one on their counter. With cells of
    /// 0.1 m the reach, not the radius, bounds them: radius 1 reaches 3 cells, and all 7 by 7 lie within 1 m.
    #[test]
    fn set_location_0x007e60d0_counts_the_cells_within_its_reach() {
        let (mut w, area) = scan_world();
        let mut g = open_grid();
        g.cell = 0.1;
        let aoe = at_location(&mut w, area, Vec3::new(1.25, 1.25, 0.0), 1.0);
        synced(&mut w, area, &mut g);
        let reach = (1.0 + crate::ai::pathfinding::area_effect_marks::AOE_MARK_PAD) as i32 + 1;
        let mut want = Vec::new();
        for c in 10 - reach..=10 + reach {
            for r in 10 - reach..=10 + reach {
                want.push((r, c));
            }
        }
        assert_eq!(
            g.area_of_effect_cells(aoe),
            want.as_slice(),
            "column by column, row by row within"
        );
        assert!(want.iter().all(|&(r, c)| g.placeable_count(r, c) == 1));
        assert_eq!(
            g.placeable_count(10, 10 + reach + 1),
            0,
            "within the radius, past the reach"
        );
    }

    /// 0x007E636D: a cell whose position the area of effect does not hold (slot 0x180) is neither counted nor kept. Radius 1
    /// on 0.5 m cells holds the 13 cells of offsets (dr, dc) with dr² + dc² ≤ 4.
    #[test]
    fn set_location_0x007e60d0_counts_only_the_cells_it_holds() {
        let (mut w, area) = scan_world();
        let mut g = open_grid();
        let aoe = at_location(&mut w, area, CELL_10, 1.0);
        synced(&mut w, area, &mut g);
        let mut want = Vec::new();
        for dc in -3i32..=3 {
            for dr in -3i32..=3 {
                if dr * dr + dc * dc <= 4 {
                    want.push((10 + dr, 10 + dc));
                }
            }
        }
        assert_eq!(want.len(), 13);
        assert_eq!(g.area_of_effect_cells(aoe), want.as_slice());
        assert_eq!(g.placeable_count(11, 12), 0);
        assert_eq!(g.placeable_count(10, 13), 0);
        assert_eq!(g.placeable_count(10, 12), 1);
    }

    /// `JZ` at 0x007E628D: an area of effect on an object (+0x4A4 clear) counts no cell.
    #[test]
    fn set_location_0x007e60d0_on_an_object_counts_nothing() {
        let (mut w, area) = scan_world();
        let mut g = open_grid();
        let aoe = at_location(&mut w, area, CELL_10, 1.0);
        w.get_mut(aoe).unwrap().aoe.as_mut().unwrap().stationary = false;
        synced(&mut w, area, &mut g);
        assert!(!g.area_of_effect_marked(aoe));
        assert_eq!(g.placeable_count(10, 10), 0);
    }

    /// `RemoveFromArea` (0x007E5670, 0x007E56BB-0x007E573D): removed from its area (its destroy event), it gives back each
    /// cell it counted.
    #[test]
    fn set_location_0x007e60d0_gives_its_cells_back_when_it_leaves() {
        let (mut w, area) = scan_world();
        let mut g = open_grid();
        let aoe = at_location(&mut w, area, CELL_10, 1.0);
        synced(&mut w, area, &mut g);
        assert_eq!(g.placeable_count(10, 10), 1);
        Functions::new(&mut w).area_of_effect_destroy_event(aoe);
        synced(&mut w, area, &mut g);
        assert!(!g.area_of_effect_marked(aoe));
        assert_eq!(g.placeable_count(10, 10), 0);
        assert_eq!(g.placeable_count(10, 12), 0);
    }

    /// `AddPlaceableCounter` (0x00A490B0) and `RemovePlaceableCounter` (0x00A49110): a cell four areas of effect hold counts
    /// to 3 and no further, and their four removals take it to 0 and no lower.
    #[test]
    fn set_location_0x007e60d0_counts_each_one_to_three_and_back_to_zero() {
        let (mut w, area) = scan_world();
        let mut g = open_grid();
        let ids: Vec<u32> = (0..4).map(|_| at_location(&mut w, area, CELL_10, 1.0)).collect();
        synced(&mut w, area, &mut g);
        assert_eq!(g.placeable_count(10, 10), 3);
        for &id in &ids[..1] {
            Functions::new(&mut w).area_of_effect_destroy_event(id);
        }
        synced(&mut w, area, &mut g);
        assert_eq!(g.placeable_count(10, 10), 2, "one off the capped 3");
        for &id in &ids[1..] {
            Functions::new(&mut w).area_of_effect_destroy_event(id);
        }
        synced(&mut w, area, &mut g);
        assert_eq!(g.placeable_count(10, 10), 0);
    }

    /// An owner creature at the origin of one area and a sphere of radius 3 there that it owns, with the plate's script:
    /// (world, area, owner, area of effect).
    fn owned_sphere() -> (World, u32, u32, u32) {
        let (mut w, area) = scan_world();
        let owner = creature_at(&mut w, area, 0.0);
        let aoe = sphere_at(&mut w, area, 0.0, 3.0);
        w.get_mut(aoe).unwrap().script = "plate".into();
        let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
        a.owner = owner;
        a.heartbeat_pending = false;
        (w, area, owner, aoe)
    }

    /// The owner's location set (`carry_attached`, whose `ReattachAreasOfEffect` 0x006B3070 calls 0x007E5D80): what the
    /// areas of effect's scripts ran at once.
    fn reattach(w: &mut World, owner: u32) -> Vec<String> {
        let mut scripts = Table;
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        f.data = Some(&PERSISTENT);
        f.carry_attached(owner);
        std::mem::take(&mut f.log)
    }

    /// `ExitListedCreatures(0)` (0x007E5E16): a creature listed and inside is sent EXIT at once; one listed but outside
    /// gets nothing then.
    #[test]
    fn reattach_to_owner_0x007e5d80_exits_those_listed_inside_at_once() {
        let (mut w, area, owner, aoe) = owned_sphere();
        let inside = creature_at(&mut w, area, 1.0);
        let outside = creature_at(&mut w, area, 5.0);
        for c in [owner, inside, outside] {
            list_on(&mut w, c, aoe);
        }
        let log = reattach(&mut w, owner);
        assert_eq!(log, printed(EXIT, OBJECT_INVALID, inside, 0, aoe, false));
    }

    /// `SetPosition(.., false)` (0x007E5E24): the area of effect goes to the owner's new place, and its move's scan
    /// enters what it now covers, the owner (its listing just taken off) and the one beside it, by x.
    #[test]
    fn reattach_to_owner_0x007e5d80_moves_to_the_position_and_scans_the_move() {
        let (mut w, area, owner, aoe) = owned_sphere();
        let near = creature_at(&mut w, area, 11.0);
        list_on(&mut w, owner, aoe);
        w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        reattach(&mut w, owner);
        assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        assert!(listed(&w, near, aoe));
        assert_eq!(scanned(&mut w), [(ENTER, owner), (ENTER, near)]);
    }

    /// `VectorRemoveValue` (0x007E5E0D) then `FindOrAppend` (0x007E5E3B): the owner ends listed exactly once, listed
    /// before or not.
    #[test]
    fn reattach_to_owner_0x007e5d80_lists_the_owner_once() {
        for before in [false, true] {
            let (mut w, _, owner, aoe) = owned_sphere();
            if before {
                list_on(&mut w, owner, aoe);
            }
            reattach(&mut w, owner);
            assert_eq!(regions(&w, owner), [aoe], "listed before: {before}");
        }
    }

    /// `FindOrAppend` (0x007E5E3B) lists the owner with no event, and the last scan finds it listed: an owner not listed
    /// at the area of effect's own place gets no ENTER.
    #[test]
    fn reattach_to_owner_0x007e5d80_lists_the_owner_without_enter() {
        let (mut w, _, owner, aoe) = owned_sphere();
        let log = reattach(&mut w, owner);
        assert!(listed(&w, owner, aoe));
        assert!(log.is_empty());
        assert!(scanned(&mut w).iter().all(|&(_, c)| c != owner));
    }

    /// `ScanCreatures(0, 0)` (0x007E5E46): a creature inside that the EXIT took off is listed again and its ENTER queued.
    #[test]
    fn reattach_to_owner_0x007e5d80_scans_again_after_the_exit() {
        let (mut w, area, owner, aoe) = owned_sphere();
        let inside = creature_at(&mut w, area, 1.0);
        list_on(&mut w, owner, aoe);
        list_on(&mut w, inside, aoe);
        reattach(&mut w, owner);
        assert!(listed(&w, inside, aoe));
        assert_eq!(scanned(&mut w), [(ENTER, inside)]);
    }

    /// Two areas, an owner creature at (4, 0, 0) in the first and an area of effect at the origin in the second, owned
    /// by the owner, its placing pending (+0x4C4), its heartbeat done: (world, owner's area, other area, owner, area of effect).
    fn pending_placing() -> (World, u32, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let owner = w.add(ObjectType::Creature, "o", "o", area, Vec3::new(4.0, 0.0, 0.0));
        w.set_dead_for_test(owner, false);
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", other, Vec3::ZERO);
        w.get_mut(aoe).unwrap().script = "plate".into();
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 1.0,
            heartbeat_pending: false,
            linked: true,
            owner,
            ..AoeData::default()
        });
        (w, area, other, owner, aoe)
    }

    /// One `CCAreaOfEffectObject::Update` (0x007E4AF0) of `aoe`, `ms` since its last: whether it went on, and what its
    /// scripts printed.
    fn update(w: &mut World, aoe: u32, ms: f32) -> (bool, Vec<String>) {
        let mut scripts = Table;
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        f.data = Some(&PERSISTENT);
        let on = update_area_of_effect(&mut f, aoe, ms);
        (on, f.log)
    }

    fn aoe_data(w: &World, aoe: u32) -> &AoeData {
        w.get(aoe).unwrap().aoe.as_ref().unwrap()
    }

    /// 0x007E4B18-0x007E4B59: the placing pending and the owner there, the area of effect is set in the owner's area at
    /// the owner's position (+0x120, slot 62 0x007E60D0) and the flag cleared.
    #[test]
    fn update_0x007e4af0_places_a_pending_one_in_its_owners_area_at_its_position() {
        let (mut w, area, _, _, aoe) = pending_placing();
        assert!(update(&mut w, aoe, 16.0).0);
        let o = w.get(aoe).unwrap();
        assert_eq!((o.area, o.position), (area, Vec3::new(4.0, 0.0, 0.0)));
        assert!(!aoe_data(&w, aoe).linked);
    }

    /// An owner of -1 (`CMP EAX, -0x1; JZ` at 0x007E4B2A) or one `GetObjectById` does not find (`JZ` at 0x007E4B3A) jumps
    /// past the clear: the area of effect stays where it is, its placing still pending for a later update.
    #[test]
    fn update_0x007e4af0_leaves_the_placing_pending_without_an_owner_there() {
        for owner in [OBJECT_INVALID, 0x7777] {
            let (mut w, _, other, _, aoe) = pending_placing();
            w.get_mut(aoe).unwrap().aoe.as_mut().unwrap().owner = owner;
            update(&mut w, aoe, 16.0);
            let o = w.get(aoe).unwrap();
            assert_eq!((o.area, o.position), (other, Vec3::ZERO));
            assert!(aoe_data(&w, aoe).linked, "owner {owner:x}: still pending");
        }
    }

    /// Slot 62 (0x007E60D0) does nothing for an area of effect in that area already: it keeps its place and raises no
    /// scan, while the update still clears the flag (0x007E4B59).
    #[test]
    fn update_0x007e4af0_clears_the_placing_of_one_in_its_owners_area_already() {
        let (mut w, area, _, _, aoe) = pending_placing();
        w.put_in_area(aoe, area);
        let waiting = w.waiting();
        update(&mut w, aoe, 16.0);
        assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO);
        assert!(!aoe_data(&w, aoe).linked);
        assert_eq!(w.waiting(), waiting, "no scan, no event");
    }

    /// 0x007E4B63-0x007E4BE5: the first update clears +0x4D8 and runs AOE_HEARTBEAT at once on the area of effect's script,
    /// its creator +0x4AC, object 0 the area of effect, int 0 its ability (+0x4D4); the next update runs none.
    #[test]
    fn update_0x007e4af0_runs_the_heartbeat_once_at_its_first_update() {
        let (mut w, area, _, owner, aoe) = pending_placing();
        w.put_in_area(aoe, area);
        {
            let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
            a.heartbeat_pending = true;
            a.creator = owner;
            a.ability = 7;
        }
        let (_, log) = update(&mut w, aoe, 16.0);
        assert_eq!(log, printed(HEARTBEAT, owner, aoe, 7, aoe, false));
        assert!(!aoe_data(&w, aoe).heartbeat_pending);
        assert!(update(&mut w, aoe, 16.0).1.is_empty());
    }

    /// 0x007E4C10-0x007E4C3D: a TEMPORARY area of effect with more time left than the update's milliseconds has them taken
    /// off and goes on, no destroy asked.
    #[test]
    fn update_0x007e4af0_counts_a_temporary_ones_time_down() {
        let (mut w, _, _, _, aoe) = pending_placing();
        {
            let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
            a.duration_type = crate::game::effects::DURATION_TEMPORARY;
            a.duration_ms = 100;
        }
        assert!(update(&mut w, aoe, 30.0).0);
        assert_eq!(aoe_data(&w, aoe).duration_ms, 70);
        assert!(!w.get(aoe).unwrap().destroy_pending);
    }

    /// `CMP EAX, ECX; JA` at 0x007E4C16: time left equal to the update's milliseconds is used up: slot 0x198
    /// (`DestroyObject(0)`, due now) and the return at 0x007E4C3A, the update not going on.
    #[test]
    fn update_0x007e4af0_destroys_a_temporary_one_whose_time_is_used_up() {
        for left in [30, 10] {
            let (mut w, _, _, _, aoe) = pending_placing();
            w.now = 5.0;
            {
                let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
                a.duration_type = crate::game::effects::DURATION_TEMPORARY;
                a.duration_ms = left;
            }
            assert!(!update(&mut w, aoe, 30.0).0, "{left} ms left: returns");
            assert!(w.get(aoe).unwrap().destroy_pending);
            assert_eq!(crate::world::destroy::due_at(&w, aoe), Some(5.0));
        }
    }

    /// `CMP byte [ESI+0x4BC], 0x2; JNZ` at 0x007E4BFE: an area of effect of any other duration type is not counted down
    /// nor destroyed, whatever its time left.
    #[test]
    fn update_0x007e4af0_leaves_the_time_of_one_not_temporary() {
        for kind in [
            crate::game::effects::DURATION_INSTANT,
            crate::game::effects::DURATION_INNATE,
            0,
        ] {
            let (mut w, _, _, _, aoe) = pending_placing();
            {
                let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
                a.duration_type = kind;
                a.duration_ms = 10;
            }
            assert!(update(&mut w, aoe, 30.0).0);
            assert_eq!(aoe_data(&w, aoe).duration_ms, 10);
            assert!(!w.get(aoe).unwrap().destroy_pending);
        }
    }

    /// The placing (0x007E4B18) and the heartbeat (0x007E4B63) come before the countdown (0x007E4BFE): on the update whose
    /// duration is used up, the area of effect is still put at its owner and its first heartbeat still runs.
    #[test]
    fn update_0x007e4af0_places_and_beats_before_a_used_up_duration_ends_it() {
        let (mut w, area, _, owner, aoe) = pending_placing();
        {
            let a = w.get_mut(aoe).unwrap().aoe.as_mut().unwrap();
            a.heartbeat_pending = true;
            a.creator = owner;
            a.duration_type = crate::game::effects::DURATION_TEMPORARY;
            a.duration_ms = 0;
        }
        let (on, log) = update(&mut w, aoe, 16.0);
        assert!(!on);
        assert_eq!(log, printed(HEARTBEAT, owner, aoe, 0, aoe, false));
        let o = w.get(aoe).unwrap();
        assert_eq!((o.area, o.position), (area, Vec3::new(4.0, 0.0, 0.0)));
        assert!(o.destroy_pending);
    }

    /// A trigger crossed (0x006AE100 over the host's outline test): ENTER and EXIT to the trigger's script, the creature
    /// its creator and target, the trigger object 0, int 0 0; whether the trigger is active is not asked; a creature
    /// destroyed inside sends EXIT; an area of effect's ENTER is withheld from a creature in the running conversation,
    /// and, nothing else changing, the set is not stored (0x006B302D), so the ENTER comes once the conversation is over,
    /// while a trigger's is not withheld.
    #[test]
    fn triggers_and_the_one_record() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.get_mut(trigger).unwrap().active = false;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(5.0, 0.0, 0.0));
        w.set_dead_for_test(c, false);
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let step = |w: &mut World| {
            creatures_moved(w);
            crate::scripting::events::dispatch(w, &mut Table, None).log
        };
        assert!(step(&mut w).is_empty());
        walk(&mut w, c, Vec3::new(0.5, 0.0, 0.0));
        assert_eq!(step(&mut w), printed(ENTER, c, c, 0, trigger, true));
        walk(&mut w, c, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(step(&mut w), printed(EXIT, c, c, 0, trigger, false));
        walk(&mut w, c, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(step(&mut w), printed(ENTER, c, c, 0, trigger, true));
        // In the running conversation, onto an area of effect as well: no ENTER, and not listed until it has had one.
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().script = "plate".into();
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            shape: b'S',
            radius: 1.0,
            ..AoeData::default()
        });
        let mode = w.game_mode_controller.mode();
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        w.frozen.insert(c);
        assert!(step(&mut w).is_empty());
        assert!(!listed(&w, c, aoe) && listed(&w, c, trigger));
        w.game_mode_controller.set_mode_for_test(mode);
        w.frozen.remove(&c);
        assert_eq!(step(&mut w), printed(ENTER, OBJECT_INVALID, c, 0, aoe, true));
        assert!(listed(&w, c, aoe));
        // Destroyed where it stands: EXIT to both.
        w.destroy(c);
        let mut want = printed(EXIT, c, c, 0, trigger, false);
        want.extend(printed(EXIT, OBJECT_INVALID, c, 0, aoe, false));
        assert_eq!(crate::scripting::events::dispatch(&mut w, &mut Table, None).log, want);
    }
}

/// A creature's triggers (its +0xBA8, the set `IsInTrigger` reads) as `CCCreature::SetActive` (0x006B5D90) and the moves
/// refresh them inside the call (DAOLib dev/PARTY.md, "A creature's triggers are refreshed in the call").
#[cfg(test)]
mod trigger_membership_tests {
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{IS_IN_TRIGGER, SET_CREATURE_PROPERTY, SET_OBJECT_ACTIVE, SET_POSITION};
    use crate::scripting::value::Value;
    use crate::test_support::{call, call_counted, creature, events, set_health, world};
    use crate::world::state::object::ObjectType;

    /// script.ldf's `EVENT_TYPE_ENTER` and `EVENT_TYPE_EXIT`.
    const ENTER: i32 = 8;
    const EXIT: i32 = 9;

    /// `CCCreature::SetActive` calls `RefreshTriggerMembership` (0x006B2F70) at 0x006B5E84, after the base SetActive wrote
    /// +0x2C5: activated where it stands in a trigger, the creature is in it before any frame passes, its ENTER queued
    /// (`AddEventNow`, drained by `AIMaster::Update`); deactivated, it is in none at once, its EXIT queued.
    #[test]
    fn set_active_refreshes_the_trigger_set_inside_the_call() {
        let (mut w, area) = world();
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let c = creature(&mut w, area, 0, Vec3::new(0.5, 0.0, 0.0));
        w.get_mut(c).unwrap().active = false;
        let inside = |w: &mut crate::world::World| {
            call(w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]) == [Value::Int(1)]
        };
        assert!(!inside(&mut w));
        let set_active = |w: &mut crate::world::World, on: i32| {
            call(
                w,
                c,
                SET_OBJECT_ACTIVE,
                &[Value::Object(c), Value::Int(on), Value::Int(0), Value::Int(0)],
            );
        };
        set_active(&mut w, 1);
        assert!(inside(&mut w), "in the trigger before the next frame");
        let kinds = |w: &mut crate::world::World| -> Vec<i32> {
            events(w).into_iter().filter(|e| e.0 == trigger).map(|e| e.1).collect()
        };
        assert_eq!(kinds(&mut w), [ENTER]);
        set_active(&mut w, 0);
        assert!(!inside(&mut w), "out of it at once");
        assert_eq!(kinds(&mut w), [EXIT]);
    }

    /// A property's current value (`PROPERTY_VALUE_CURRENT`).
    const CURRENT: crate::world::properties::PropertyValue = crate::world::properties::CURRENT;

    /// A world with a plate trigger over (-1..1, -1..1) and a living, active creature at `at`, its trigger set not yet refreshed.
    fn plate(at: Vec3) -> (crate::world::World, u32, u32) {
        let (mut w, area) = world();
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let c = creature(&mut w, area, 0, at);
        set_health(&mut w, c, 10.0);
        (w, trigger, c)
    }

    /// `SetPosition(c, (x, 0, 0), 0)`: the vector is three cells (popped z first) and one argument.
    fn set_position(w: &mut crate::world::World, c: u32, x: f32) {
        let cells = [
            Value::Object(c),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(x),
            Value::Int(0),
        ];
        call_counted(w, c, SET_POSITION, &cells, 3);
    }

    fn is_in(w: &mut crate::world::World, c: u32, trigger: u32) -> bool {
        call(w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]) == [Value::Int(1)]
    }

    fn kinds(w: &mut crate::world::World, trigger: u32) -> Vec<i32> {
        events(w).into_iter().filter(|e| e.0 == trigger).map(|e| e.1).collect()
    }

    /// `SetPosition(p, 0)` of a creature: `OnPositionChanged` calls `RefreshTriggerMembership` at 0x006B610A inside the call, so
    /// the set is read at once and the ENTER and EXIT are queued, where a move undone before the frame would have raised none.
    #[test]
    fn set_position_refreshes_the_trigger_set_inside_the_call_0x006b610a() {
        // `RefreshTriggerMembership` 0x006B2F70, called in place from the position set, a health change and a death.
        let (mut w, trigger, c) = plate(Vec3::new(5.0, 0.0, 0.0));
        // Away from it (the old set empty and nothing found, 0x006B301F): nothing raised.
        set_position(&mut w, c, 6.0);
        assert!(kinds(&mut w, trigger).is_empty());
        set_position(&mut w, c, 0.5);
        assert!(is_in(&mut w, c, trigger), "in the set before the next frame");
        assert_eq!(kinds(&mut w, trigger), [ENTER]);
        set_position(&mut w, c, 5.0);
        assert!(!is_in(&mut w, c, trigger));
        assert_eq!(kinds(&mut w, trigger), [EXIT]);
    }

    /// The script's SetPosition (0x006554B0) calls `CCObject::SetPosition(p, 0)` (CALL 0x0065567F): a place equal to the creature's
    /// own returns at 0x0069555E before OnPositionChanged, so a stale trigger set is not refreshed and nothing is queued.
    #[test]
    fn script_set_position_to_its_own_place_refreshes_nothing_0x0069555e() {
        let (mut w, trigger, c) = plate(Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(c).unwrap().creature.regions.push(trigger);
        set_position(&mut w, c, 5.0);
        assert_eq!(w.get(c).unwrap().creature.regions, [trigger], "the set left as it was");
        assert!(kinds(&mut w, trigger).is_empty());
        // A place other than its own: the handler runs, the stale set emptied, its EXIT queued.
        set_position(&mut w, c, 6.0);
        assert!(w.get(c).unwrap().creature.regions.is_empty());
        assert_eq!(kinds(&mut w, trigger), [EXIT]);
    }

    /// A creature whose health reaches 0 is dead (`CCCreature::IsDead` 0x006A3660), so the query is skipped (0x006B3002) and the
    /// old set, not empty (0x006B2FCF, 0x006B301B), is left: `OnDeath` (slot 0x78, `RefreshTriggerMembership` at 0x006B367D)
    /// queues its EXIT inside the health write; the revive (0x006BC5E4) finds the set again, its ENTER queued, in the call.
    #[test]
    fn a_death_and_a_revive_refresh_the_trigger_set_in_the_call_0x006b367d() {
        let (mut w, trigger, c) = plate(Vec3::new(0.5, 0.0, 0.0));
        w.get_mut(c).unwrap().active = false;
        // Active where it stands: the set is found (0x006B2FF2 not taken, 0x006B302F: an event was raised, the set stored).
        call(
            &mut w,
            c,
            SET_OBJECT_ACTIVE,
            &[Value::Object(c), Value::Int(1), Value::Int(0), Value::Int(0)],
        );
        assert!(is_in(&mut w, c, trigger));
        assert_eq!(kinds(&mut w, trigger), [ENTER]);
        let health = |w: &mut crate::world::World, value: f32| {
            call(
                w,
                c,
                SET_CREATURE_PROPERTY,
                &[
                    Value::Object(c),
                    Value::Int(7),
                    Value::Float(value),
                    Value::Int(CURRENT.number()),
                ],
            );
        };
        health(&mut w, 0.0);
        assert!(!is_in(&mut w, c, trigger), "dead: in no region at once");
        assert_eq!(kinds(&mut w, trigger), [EXIT]);
        health(&mut w, 5.0);
        assert!(is_in(&mut w, c, trigger), "revived: in the region again at once");
        assert_eq!(kinds(&mut w, trigger), [ENTER]);
        // Not active (slot 0x6C, `CCObject::IsActive`: 0x006B2FF2 taken): the query is skipped, the set emptied, the EXIT queued.
        call(
            &mut w,
            c,
            SET_OBJECT_ACTIVE,
            &[Value::Object(c), Value::Int(0), Value::Int(0), Value::Int(0)],
        );
        assert!(!is_in(&mut w, c, trigger));
        assert_eq!(kinds(&mut w, trigger), [EXIT]);
    }

    /// `RefreshTriggerMembership` returns at once for a creature with no area (0x006B2FA6): nothing is raised and no set kept.
    #[test]
    fn refresh_trigger_membership_does_nothing_without_an_area_0x006b2fa6() {
        let (mut w, trigger, c) = plate(Vec3::new(0.5, 0.0, 0.0));
        w.put_in_area(c, crate::scripting::value::OBJECT_INVALID);
        set_position(&mut w, c, 0.4);
        assert!(kinds(&mut w, trigger).is_empty());
        assert!(!is_in(&mut w, c, trigger));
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

    /// `Commands::DeathblowEnd` 0x00747403 to 0x00747459: the creature is put on the safe place by `CCObject::SetPosition(found, 0)`
    /// (0x00695540), whose handler `CCCreature::OnPositionChanged` (0x006B5EF0) ends with `RefreshTriggerMembership` (0x006B610A): the
    /// triggers it now stands in are its set at once, its ENTER queued.
    #[test]
    fn deathblow_end_0x00747403_refreshes_the_triggers_as_set_position_does() {
        let (mut w, trigger, c) = plate(OUTSIDE);
        w.deathblow_ends.push(c);
        let place = safe_place();
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.data = Some(&place);
        f.deathblow_safe_places();
        assert_eq!(w.get(c).unwrap().position, SAFE);
        assert_eq!(
            call(&mut w, c, IS_IN_TRIGGER, &[Value::Object(c), Value::Object(trigger)]),
            [Value::Int(1)]
        );
        assert!(events(&mut w).iter().any(|e| e.0 == trigger && e.1 == ENTER));
    }

    /// `Commands::DeathblowEnd`'s `SetPosition(found, 0)` (0x00695540) with the found place equal to the creature's own: nothing
    /// (0x0069555E), its stale set kept and nothing queued. Exact equality, not a tolerance.
    #[test]
    fn deathblow_end_at_its_own_place_refreshes_nothing_0x0069555e() {
        let (mut w, trigger, c) = plate(SAFE);
        w.get_mut(c).unwrap().creature.regions.clear();
        w.deathblow_ends.push(c);
        let place = safe_place();
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.data = Some(&place);
        f.deathblow_safe_places();
        assert_eq!(w.get(c).unwrap().position, SAFE);
        assert!(w.get(c).unwrap().creature.regions.is_empty(), "no refresh");
        assert!(!events(&mut w).iter().any(|e| e.0 == trigger));
    }
}
