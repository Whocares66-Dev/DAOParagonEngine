//! Bound object records and cutscene teardown placement (`CutscenePlayer::~CutscenePlayer`).

use super::{CutscenePlayer, Holder};
use crate::conversation::cutscene::actor::set_stage_place;
use crate::math::{Quat, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;

/// What the player keeps of a world object an actor drives (`CutscenePlayer::BindRecord`, 0x4C bytes, made by
/// `BindObjectToActor` 0x007E30B0), so the end can place it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BindRecord {
    /// The object's id (+0x0).
    pub object: u32,
    /// Its position (+0x4) and facing (+0x10, here its bearing in degrees) at binding.
    pub position: Vec3,
    pub facing: f32,
    /// The actor's `CutsceneActorFinalPos` (5221) and `CutsceneActorFinalOri` (5222), +0x1C and +0x28.
    pub final_position: Vec3,
    pub final_orientation: Quat,
    /// The end puts the object back where it was bound (+0x38, [`CutscenePlayer::puts_back`]).
    pub put_back: bool,
}

/// Where the end leaves a bound object (`CutscenePlayer::~CutscenePlayer` 0x007E10A0, 0x007E1381..0x007E1553).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndPlace {
    /// Where it was bound (0x007E1513..0x007E154E): an object the record puts back, and a placeable whatever the record
    /// says.
    Bound,
    /// Where it stands now (`SetPosition` with its own place, 0x007E1503): a creature something moved during the cut (a
    /// script's jump), its place or facing no longer exactly the record's.
    Current,
    /// Its actor's final place on the stage, facing that place's turn flattened (0x007E1402..0x007E14CA): a creature
    /// still exactly where it was bound. Only here are its attached areas of effect carried along (`CCCreature::
    /// ReattachAreasOfEffect` 0x006B3070, CALL at 0x007E14FC).
    Stage { position: Vec3, facing: f32 },
}

impl EndPlace {
    /// The position to set at teardown and the facing to write, if the object should turn.
    pub fn destination(self, record: &BindRecord, current: &Place) -> (Vec3, Option<f32>) {
        match self {
            Self::Bound => (record.position, Some(record.facing)),
            Self::Current => (current.position, None),
            Self::Stage { position, facing } => (position, Some(facing)),
        }
    }
}

impl CutscenePlayer {
    /// Whether the end puts `object` back where it was bound (`Actor::Bind` 0x007E36B0, 0x007E3815..0x007E3832): always
    /// in a script's cut; in a line's only the party leader, and only under stage-at-current-location.
    pub fn puts_back(&self, leader: u32, object: u32) -> bool {
        match self.holder {
            Holder::Script => true,
            Holder::Line { stage_at_speaker } => stage_at_speaker && leader == object,
        }
    }

    /// A world object bound to an actor (`BindObjectToActor` 0x007E30B0 appends the record to +0xEC).
    pub fn bind(&mut self, record: BindRecord) {
        self.binds.push(record);
    }

    /// The objects bound, in the order bound.
    pub fn binds(&self) -> &[BindRecord] {
        &self.binds
    }

    /// Where the end leaves a bound object, by its record (`CutscenePlayer::~CutscenePlayer` 0x007E10A0): none for an
    /// object that is gone or is neither a creature nor a placeable, which the end passes by (0x007E1359).
    pub fn end_place(&self, world: &World, record: &BindRecord) -> Option<EndPlace> {
        self.end_place_for(world.get(record.object)?.kind, world.place(record.object)?, record)
    }

    /// Resolve the teardown destination from the bound object's kind and current place.
    pub fn end_place_for(&self, kind: ObjectType, at: &Place, record: &BindRecord) -> Option<EndPlace> {
        match kind {
            ObjectType::Placeable => Some(EndPlace::Bound),
            ObjectType::Creature if record.put_back => Some(EndPlace::Bound),
            // `Vector3::Equals` (0x004D4EB0) of the place, then of the facing: exact.
            ObjectType::Creature if (at.position, at.facing()) != (record.position, record.facing) => {
                Some(EndPlace::Current)
            }
            ObjectType::Creature => {
                let (position, facing) = stage_end_place(self.stage, record.final_position, record.final_orientation);
                Some(EndPlace::Stage { position, facing })
            }
            _ => None,
        }
    }

    /// The bound object set at its end place ([`Self::end_place`]; `CutscenePlayer::~CutscenePlayer` 0x007E10A0,
    /// daodecomp CutscenePlayer.cpp:475-518): its place through `CCObject::SetPosition(p, true)` (0x00695540,
    /// [`crate::world::placement::set_position`]), then the facing the end gives it: the record's for an object put
    /// back, its stage end place's for a creature sent there, none for one left where it stands. So the only snap is
    /// SetPosition's own: a creature's `OnPositionChanged` (0x006B5EF0) snaps a place more than 0.05 squared from its
    /// controller, which the cut never moved (it moves the model's AnimBase: `Actor::GetPosition` and
    /// `SetOrientation`), so a creature sent to its stage end place is snapped and one put back or left where a script
    /// put it is not; a placeable's (`CCPlaceable::OnPositionChanged` 0x0074BB70) only updates its room, and it is put
    /// back exactly.
    pub fn place_at_end(&self, world: &mut World, tables: &dyn Data, record: &BindRecord) -> Option<EndPlace> {
        let at = world.place(record.object)?;
        let place = self.end_place_for(world.get(record.object)?.kind, at, record)?;
        let (position, facing) = place.destination(record, at);
        crate::world::placement::set_position(world, tables, record.object, position, true);
        if let Some(facing) = facing
            && let Some(o) = world.place_mut(record.object)
        {
            o.set_facing(facing);
        }
        Some(place)
    }
}

/// The world place and bearing of an actor's final place on the stage (0x007E1402..0x007E14CA): the stage's position
/// plus the final position turned by the stage's orientation; the forward axis (0, 1, 0) turned by stage x final
/// orientation, its z dropped, as a bearing (`Vector3::ToAngle` 0x004EE570).
pub(super) fn stage_end_place(stage: (Vec3, Quat), final_position: Vec3, final_orientation: Quat) -> (Vec3, f32) {
    let (stage_position, stage_orientation) = stage;
    let forward = (stage_orientation * final_orientation).rotate(Vec3::Y);
    (
        set_stage_place(final_position, stage_position, stage_orientation),
        Vec3::new(forward.x, forward.y, 0.0).to_angle(),
    )
}
