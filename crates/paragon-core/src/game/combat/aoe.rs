//! Areas of effect (#322): `CCAreaOfEffectObject`, made by an EFFECT_TYPE_AOE's apply, its shape from `persistent.gda`,
//! its scan listing the creatures inside (their +0xBA8) and sending ENTER and EXIT to its own script, its first
//! heartbeat and its end. Read in the GOG exe with Ghidra's decompiler (DAOLib dev/script_commands/aoe.md has the
//! layout and the first reading; the addresses below are GOG's). Each rule cites its address; the eight #322
//! left were read on 2026-10-30 (DAOParagonEngine #169).

mod lifecycle;
pub(crate) use lifecycle::{
    apply_area_of_effect, area_of_effect_destroy_event, area_of_effect_effect_ended,
    count_areas_of_effect_on_walk_grid, join_area, leave_areas_of_effect, remove_area_of_effect,
};
pub use lifecycle::{carry_attached, read_fields, update_area_of_effect};
mod regions;
pub(crate) use regions::{
    creatures_in, listed, move_linked_objects, owned_areas_of_effect, resume_enters, trigger_entered_or_exited,
};
pub use regions::{
    creatures_moved, creatures_moved_subset, enter_regions, refresh_trigger_membership, regions_at, regions_found_again,
};
mod scan;
pub(crate) use scan::scan_area_of_effect;

use crate::game::effects::life::Notify;
use crate::game::party::follow;
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::persistent;
use crate::world::{World, game::Data};
#[cfg(test)]
pub(crate) use lifecycle::update_areas_of_effect;

/// events_h's `EVENT_TYPE_ENTER`, `EVENT_TYPE_EXIT`, `EVENT_TYPE_AOE_HEARTBEAT`.
pub(crate) const ENTER: i32 = crate::scripting::event_types::region::ENTER;
pub(crate) const EXIT: i32 = crate::scripting::event_types::region::EXIT;
pub(crate) const HEARTBEAT: i32 = crate::scripting::event_types::heartbeat::KIND;

/// script.ldf's `EFFECT_DURATION_TYPE_PERMANENT` (the timed one is `crate::game::effects::DURATION_TEMPORARY`).
const PERMANENT: i32 = 3;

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
    /// Its place in its owner's attached lists (+0xB98, +0x10C): the attach that put it there, counted over the
    /// world's areas of effect (`AttachToObject` 0x007E64D0 appends it, `AddAttachedObject` 0x00698C70, after taking
    /// it off the old owner's, `RemoveAttachedObject` 0x006983D0), 0 for one never attached so.
    pub attached: u64,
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
            attached: 0,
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
        match persistent::shape(data, row).as_deref() {
            Some("C") => {
                a.shape = b'S';
                a.radius = persistent::radius(data, row);
            }
            Some("R") => {
                a.shape = b'R';
                a.width = persistent::width(data, row);
                a.length = persistent::length(data, row);
            }
            _ => {}
        }
        a.set_shape();
        let tag = persistent::label(data, row);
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

/// `CCAreaOfEffectObject::AttachToObject` (0x007E64D0, CCAreaOfEffectObject.cpp:785-813): the area of effect attached
/// to `owner`, as the effect's apply does on making it (0x007A0430) and on finding one a load left without an owner
/// (0x007A0370). It leaves the old owner's lists (`VectorRemoveValue` on +0xB98 at 0x007E6533, `RemoveAttachedObject`
/// 0x006983D0) and is appended to the new one's where absent (+0xB98 at 0x007E65B8, `AddAttachedObject` 0x00698C70):
/// its [`AoeData::attached`], in attach order ([`owned_areas_of_effect`], [`move_linked_objects`]); its link (+0x118)
/// written whatever the owner is (0x007E65FD, 0x007E6610, 0x007E661F). Both lists are reached through the object's
/// creature cast (slot 0x10, 0x007E6512 and 0x007E657F), so only a creature holds it on them. In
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
    // Off the old owner's lists and at the end of the new one's: the latest attach.
    let ecs = world.ecs_mut();
    let latest = ecs.query::<&AoeData>().iter(ecs).map(|a| a.attached).max().unwrap_or(0);
    if let Some(a) = world.aoe_mut(aoe) {
        a.owner = owner; // 0x007E65FD, 0x007E6610, 0x007E661F
        a.attached = latest + 1;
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

#[cfg(test)]
mod query_tests;
/// position set (`Commands::DeathblowEnd` 0x00747360): the commands' rule, kept here beside its fixture. The region
/// diff itself is the ground's requirements' (`ground_contract_tests/aoe/regions.rs`).
#[cfg(test)]
mod trigger_membership_tests;
