//! Where a `CCObject` is: its area, its position, its orientation vector and the quaternion it was placed with, how it
//! is set down, and how far a user stands to use it; the [`Place`] component of the object's entity, found by the
//! object's id ([`World::place`], [`World::place_mut`]).

use crate::math::Quat;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;
use crate::world::state::object::Placement;
use crate::world::state::record;

/// Where an object is (`CCObject`'s area id +0x254, position, orientation vector +0x130, placement quaternion +0x140,
/// manual placement byte +0x420 and interaction radius +0x3CC), a component of the object's entity beside its
/// [`Object`] (#532, the objects' plan, step B5). Every object is made with one ([`World::add_as`]), as every object
/// held these fields while they were `Object`'s.
///
/// The rules reach it by the object's id ([`World::place`], [`World::place_mut`]); a host through `Query<&Place>` on
/// the object's entity, which a drawing's `Draws` names. A write marks this component changed, not the object.
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
pub struct Place {
    /// The area it is in; the module's own id for an area, none for the module.
    pub area: u32,
    /// Where it is, in the game's axes (z up).
    pub position: Vec3,
    /// Its orientation vector, `CCObject` +0x130, in the game's axes: the one stored truth of where it faces, written raw by
    /// `CCObject::SetOrientation` (0x00694CE0), neither normalized nor flattened. The constructor's is (0, 1, 0) (0x006999E8).
    /// Movement, root motion and `SetFacingAngle` write it horizontal and unit ([`Place::set_facing`]); `SetLocation`,
    /// `CreateObject`, `JumpToLocation` and the party picker copy a location's or a marker's as it is, (0, 0, 0) for one
    /// never set; `SetOrientation`, `SetFacing` on an inactive object and the loaders leave it unit but possibly tilted
    /// (DAOLib dev/script_commands/posorient.md, "Who can leave a creature's +0x130 tilted or not unit"). The model takes its
    /// yaw alone ([`Place::facing`]); the melee ring and `GetAngleBetweenObjects` read it in 3-D.
    pub orientation: Vec3,
    /// The quaternion its placement was read with, `CCObject` +0x140 (x, y, z, w): field 5 of the struct it was loaded from
    /// (`CCObject::LoadPlacementFromStruct` 0x00697B50, which then gives +0x130 its Y axis), the constructor's identity
    /// (0x006997E3 to 0x006997F7) for one never loaded. A placeable's model is turned by it when it is made
    /// (`CCPlaceable::OnModelReady` 0x00751FB0, its `AnimBase::SetOrientation` at 0x00752015), so its pitch and roll are
    /// what the save writes ([`Place::saved_rotation`]).
    pub rotation: Quat,
    /// How it is set down.
    pub placement: Placement,
    /// How far from its edge a user stands to use it, metres: `CCObject` +0x3CC, `GetInteractionRadius` 0x006953D0 (the
    /// constructor's 0, `ReadFields` 0x0069AAD0 over the instance's or the template's `InteractRadius`, saved as
    /// `SavegameInteractionRadius` 16262). A placeable's approach adds it to the user's PersonalSpace
    /// ([`crate::ai::pathfinding::grid::WalkGrid::melee_ring_spot`]).
    pub interaction_radius: f32,
}

impl Place {
    /// Where `CCObject`'s constructor (0x00699670) leaves an object made in `area` at `position`: facing along +y
    /// (0x006999E8), the identity quaternion (0x006997E3 to 0x006997F7), not placed by hand (0x00699E8F) and an
    /// interaction radius of 0.
    pub fn new(area: u32, position: Vec3) -> Self {
        Self {
            area,
            position,
            orientation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            placement: Placement::default(),
            interaction_radius: 0.0,
        }
    }

    /// Its records, each by its name and as its fields' view ([`record::view`]): what the remote control prints beside
    /// the object's own ([`Object::records`]).
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        vec![("placement", record::Value::Record(record::view(&self.placement)))]
    }

    /// One field of its records stored by its path, `record.field` ([`record::set`]), as [`Object::set_field`] stores
    /// the object's own. False, with nothing stored, for a path none of its records has.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        match path.split_once('.') {
            Some(("placement", rest)) => record::set(&mut self.placement, rest, value),
            _ => false,
        }
    }

    /// Its facing, the engine angle in degrees (-180 to 180, 0 along +y, counter-clockwise): the orientation's yaw alone,
    /// `Vector::ToAngle` (0x004EE570) atan2(-x, y), which ignores z and length, as the model's turn takes it (slot +0x80,
    /// 0x00A5CBE0) and `GetFacing` (0x00655090) reads it.
    pub fn facing(&self) -> f32 {
        self.orientation.to_angle()
    }

    /// Faced along the engine angle `facing` (degrees) on the ground: `CCObject::SetFacing(float)` (0x00699EB0) writes
    /// (-sin a, cos a, 0) (`Vector::FromAngle` 0x004EAE30), horizontal and unit, as the movement, the root motion and a
    /// placeable's turn do.
    pub fn set_facing(&mut self, facing: f32) {
        self.orientation = Vec3::from_angle(facing);
    }

    /// Placed as a loader places it (`CCObject::LoadPlacementFromStruct` 0x00697B50, `ReadFields` 0x0069AC75, `LoadFromStruct`
    /// 0x00698F84): the file's quaternion kept (+0x140) and its Y axis the orientation vector (`Quaternion::GetYAxis`
    /// 0x004CBD30 into `SetOrientation`).
    pub fn load_rotation(&mut self, q: Quat) {
        self.rotation = q;
        self.orientation = q.y_axis();
    }

    /// The engine angle, in degrees, of a creature a save holds with the quaternion `q`: the loader takes the quaternion
    /// as it is, with no normalizing, and makes its Y axis the orientation vector (`CCObject::LoadFromStruct` 0x00698ED0:
    /// `Quaternion::GetYAxis` at 0x00698F7C into `SetOrientation` at 0x00698F84), and a creature's model is made level and
    /// turned to that vector's `ToAngle` (`CCCreature::OnModelLoaded` 0x006C04C0 at 0x006C0531).
    pub fn loaded_facing(q: Quat) -> f32 {
        q.y_axis().to_angle()
    }

    /// The quaternion a save writes for `object`, placed here, field 5 (`CCObject::SaveToStruct` 0x00697EE0, 0x00697F34 to
    /// 0x00697FAD): its model's (`AnimBase::GetOrientation` 0x00A5CD00) where it has one, else
    /// `FromYawPitchRoll(ToAngle(+0x130), Elevation(+0x130), 0)` (0x00697F5E to 0x00697F81), so a trigger's or a waypoint's
    /// tilt is kept and its roll lost.
    ///
    /// A model takes only the yaw of +0x130, keeping its own pitch and roll (each `SetOrientation`'s slot +0x80, a creature's
    /// 0x006A0190 reaching `CCObject::OnOrientationChanged` 0x006955C0, `AnimBase::SetFacingFromDirection` 0x00A5CBE0 with its elevation flag
    /// off, the flag being the type byte +0x14 equal to 0x12, a visual effect's, at 0x006955D4; then the WorldOrientationY
    /// attribute, +0xA8's slot 0x54, is given `ToAngle(+0x130)`): a creature's model is made level and given the vector so (`CCCreature::OnModelLoaded` 0x006C04C0 at 0x006C0531,
    /// `BuildModel` 0x006BDC70 at 0x006BDD1F), so it writes the yaw alone and a tilted +0x130 loses its tilt; a placeable's model is made with +0x140
    /// (`OnModelReady` 0x00751FB0 at 0x00752015), so it writes the file's quaternion until it is turned, then that pitch and roll under the
    /// new yaw. The model is not kept here: a placeable whose vector is still its loaded quaternion's Y axis has not been
    /// turned since, which is what the save can see (a turn to the very same vector gives back the same quaternion to a
    /// rounding). Whether the holder answers an object (the `CALL EAX` of slot 0x60 at 0x00697F4A, `CCObject::GetAnimation` 0x0069A000, the pointer the model's load stores) is the model's being made: a placeable whose appearance has no model (an empty ModelName, a body bag) never has one, which the host marks on the placeable
    /// ([`Placeable::no_model`](crate::world::objects::placeable::Placeable::no_model)) and which is saved as any object without a model; one that has is saved after its area's load, in the explore mode, with its model (the orientation enters at 0x00752015, when `OnModelReady`'s callback says it loaded).
    /// `placeable` is the object's placeable part ([`World::placeable`]), none for another kind.
    pub fn saved_rotation(
        &self,
        object: &Object,
        placeable: Option<&crate::world::objects::placeable::Placeable>,
    ) -> Quat {
        let v = self.orientation;
        let yaw = v.to_angle();
        match object.kind {
            ObjectType::Creature => Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
            ObjectType::Placeable if placeable.is_some_and(|p| p.no_model) => {
                Quat::from_yaw_pitch_roll(yaw, v.elevation(), 0.0)
            }
            ObjectType::Placeable if self.rotation.y_axis() == v => self.rotation,
            ObjectType::Placeable => {
                let model = self.rotation;
                Quat::from_yaw_pitch_roll(yaw, model.pitch(), model.roll())
            }
            _ => Quat::from_yaw_pitch_roll(yaw, v.elevation(), 0.0),
        }
    }
}

impl World {
    /// Where the object of id `id` is, whatever its kind; none for an id naming no object.
    pub fn place(&self, id: u32) -> Option<&Place> {
        let entity = self.entity_of(id)?;
        self.0.get::<Place>(entity)
    }

    /// [`World::place`], to change it. The place is marked changed whether or not it is written.
    pub fn place_mut(&mut self, id: u32) -> Option<&mut Place> {
        let entity = self.entity_of(id)?;
        self.0
            .get_mut::<Place>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }

    /// The object of id `id` moved by its movement: put at `position` and turned to `orientation`, each where given and
    /// where it differs from the object's own, as a movement controller's update leaves a creature
    /// (`CCCreature::UpdateMovement` 0x006BB890 reads +0x120 and +0x130 into the controller's frame, then
    /// `UpdateController` 0x006B6880 sets +0x120 and `CCObject::SetOrientation` 0x00694CE0 sets +0x130 at 0x006BBA45) and a
    /// clip's root motion places it (`ApplyRootMotion` 0x006A3150). The place is marked changed only where a value changed,
    /// so a host that draws it from `Changed<Place>` leaves one that stood still alone. Nothing for an id naming no object.
    pub fn move_place(&mut self, id: u32, position: Option<Vec3>, orientation: Option<Vec3>) {
        let Some(entity) = self.entity_of(id) else { return };
        let Some(mut place) = self.0.get_mut::<Place>(entity) else {
            return;
        };
        if let Some(position) = position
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

    /// An object's place or facing set by a script, or by a move that ends where `CCObject::SetLocation` (0x00696F90)
    /// would: told to the host as a teleport ([`World::mark_placed`]), and its AI level updated, as SetLocation runs
    /// UpdateAILevel.
    pub(crate) fn after_set_location(&mut self, object: u32) {
        self.mark_placed(object);
        // CCObject::SetLocation (0x00696F90) runs UpdateAILevel.
        crate::ai::ai_level::update_ai_level(self, object);
        crate::world::objects::placeables::update_ai_level(self, object); // slot 0x154, 0x00697042
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::value::OBJECT_INVALID;

    /// Fixture: where the object is put.
    const PUT: Vec3 = Vec3::new(3.0, -4.0, 5.0);

    /// When an object is made it shall stand where it was made, in the area it was made in, facing along +y; a move
    /// shall be found by the object's id, on the object's own entity; once the object is destroyed its id shall find no
    /// place.
    #[test]
    fn an_objects_place_is_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "", OBJECT_INVALID, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "", area, Vec3::ZERO);
        let made = w.place(item).cloned();
        assert_eq!(made, Some(Place::new(area, Vec3::ZERO)), "made where it was made");
        assert_eq!(
            made.map(|p| p.orientation),
            Some(Vec3::new(0.0, 1.0, 0.0)),
            "facing along +y"
        );
        w.place_mut(item).unwrap().position = PUT;
        assert_eq!(w.place(item).map(|p| p.position), Some(PUT));
        let entity = w.entity_of(item).unwrap();
        assert_eq!(
            w.ecs().get::<Place>(entity).map(|p| p.position),
            Some(PUT),
            "on its entity"
        );
        w.destroy(item);
        assert_eq!(w.place(item), None, "gone with the object");
    }

    /// When an object's movement leaves it where it stood, facing as it faced, its place shall not be marked changed (a
    /// host drawing it from `Changed<Place>` leaves it alone); a step shall be marked, and be its place, its facing kept.
    #[test]
    fn a_move_to_where_it_stands_leaves_its_place_unchanged() {
        let mut w = World::default();
        let item = w.add(ObjectType::Item, "i", "", OBJECT_INVALID, Vec3::ZERO);
        let entity = w.entity_of(item).unwrap();
        let changed = |w: &World| {
            w.ecs()
                .entity(entity)
                .get_change_ticks::<Place>()
                .map(|t| t.changed)
        };
        let made = changed(&w);
        let facing = w.place(item).unwrap().orientation;
        w.ecs_mut().increment_change_tick();
        w.move_place(item, Some(Vec3::ZERO), Some(facing));
        assert_eq!(changed(&w), made, "where and as it was: not marked");
        w.move_place(item, Some(PUT), None);
        assert_ne!(changed(&w), made, "stepped: marked");
        assert_eq!(
            w.place(item).map(|p| (p.position, p.orientation)),
            Some((PUT, facing)),
            "its step, its facing kept"
        );
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring its
    /// place.
    #[test]
    fn a_world_moved_in_brings_each_objects_place() {
        let mut made = World::default();
        let item = made.add(ObjectType::Item, "i", "", OBJECT_INVALID, Vec3::ZERO);
        made.place_mut(item).unwrap().position = PUT;
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.place(item).map(|p| p.position), Some(PUT));
    }
}
