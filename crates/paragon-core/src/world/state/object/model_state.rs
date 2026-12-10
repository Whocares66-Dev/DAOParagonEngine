//! How a `CCObject`'s model is shown: its appearance row, its LOD class and the levels its model passes over, whether
//! it is in the scene and in a shown room, its highlight, its gore, its alpha scale, and its model as the app last
//! posed it; the [`ModelState`] component of the object's entity, found by the object's id ([`World::model_state`],
//! [`World::model_state_mut`]).

use crate::rendering::model_lod_level::LEVEL_1_UNAVAILABLE;
use crate::rendering::model_lod_level::LOD_CLASS_CONSTRUCTED;
use crate::rendering::model_lod_level::NO_MODEL_LEVEL;
use crate::rendering::model_lod_level::forced_unavailable_levels;
use crate::world::World;
use crate::world::objects::scene::Scene;
use crate::world::state::object::ObjectType;
use crate::world::state::posed::Posed;
use crate::world::state::record;

/// An object's model as the rules keep it (`CCObject`'s appearance, LOD class +0x240, kept LOD state +0x424 and +0x428,
/// visible byte and fade, shown-in-room bytes +0x23C and +0x23D, highlighted byte +0x42D, the effects holder's alpha
/// scale +0x104, its appearance's gore, and the model holder's unavailable levels, `AnimBase` +0x15C), a component of
/// the object's entity beside its [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5).
/// Every object is made with one ([`World::add_as`]), as every object held these fields while they were `Object`'s.
///
/// The rules reach it by the object's id ([`World::model_state`], [`World::model_state_mut`]); a host through
/// `Query<&ModelState>` on the object's entity, which a drawing's `Draws` names. A write marks this component changed,
/// not the object: a reader that redraws on an appearance changed waits on `Changed<ModelState>`.
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
pub struct ModelState {
    /// Its row of apr_base (a creature's appearance), 0 for none.
    pub appearance: i32,
    /// Its LOD class (`CCObject` +0x240, which `LodManager::UpdateObjectBand` 0x00618A90 files its distances under): 2
    /// as constructed (0x00699AB2,
    /// [`LOD_CLASS_CONSTRUCTED`](crate::rendering::model_lod_level::LOD_CLASS_CONSTRUCTED)), 0 once in the party or the
    /// non-party followers (`CCParty::Add` 0x00637760, `AddNonPartyFollower` 0x00634352), 1 once removed from either
    /// (`CCParty::Remove` 0x0063791A, `RemoveNonPartyFollower` 0x00631E80) or given an appearance
    /// (`CCCreature::SetAppearance` 0x006C1551).
    pub lod_class: i32,
    /// Its model holder's unavailable levels (`AnimBase` +0x15C, written by `AnimBase::SetUnavailableLevels`
    /// 0x00A5CAE0): the levels the band's choice passes over (0x00A5D5D0). 0 as made; [`forced_unavailable_levels`]
    /// while a cut holds it (`ForceModelLevel` 0x007CD160), restored to its pre-cut state by `RestoreLodState`
    /// (0x006952C0) on release (#467); 0 again where it leaves the party or the non-party followers (`CCParty::Remove`
    /// 0x00637913, `RemoveNonPartyFollower` 0x00631E79). Not saved: a load makes the holder anew.
    pub unavailable_levels: u8,
    /// The unavailable levels `CCObject::SaveLodState` (0x006952A0) kept at +0x424 for `RestoreLodState` (0x006952C0):
    /// what `GetUnavailableLevels` answered, level 1 set.
    pub saved_unavailable_levels: u8,
    /// The model level `CCObject::SaveLodState` (0x006952A0) kept at +0x428 for `RestoreLodState` (0x006952C0): what
    /// `GetModelLodLevel` (0x00695DE0) answered. [`NO_MODEL_LEVEL`] as constructed (0x006999A5) and once restored
    /// (0x006952EC).
    pub saved_model_level: i32,
    /// Whether its model is in the scene, and the fade between (the band pass's show and hide, `party::set_shown`): a
    /// creature's and a placeable's alike (`CCObject::SetVisible` 0x0069A950 is the one body, 0x00695A90 the fade).
    pub scene: Scene,
    /// How bloodied it is (`SetCreatureGoreLevel`), 0 to 1.
    pub gore: f32,
    /// The alpha scale its alpha effects make (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94): 1.0 until one
    /// applies. Neither `SEffectsHolder::SEffectsHolder` (0x0079F460) nor `CCObject::CCObject` (0x00699670) writes
    /// +0x94, so the exe starts it as the allocation leaves it (the field is the effects holder's +0x94, the object's
    /// +0x104); 1.0 is what an alpha effect's removal stores (`RemoveAlpha` 0x0079FA30, the product from 1.0) and what
    /// a door's state update stores while it blocks (`UpdateDoorCollision` 0x0074E850: its slot 0x5C call on +0x70 is
    /// `SetFadeScale`, vtable 0x00B1BF5C).
    pub fade_scale: f32,
    /// `CCObject` +0x23C, the object's shown-in-room flag (`SetShownInRoom` 0x0069B640, read by `GetShownInRoom`
    /// 0x006951C0 and `GETISVISIBLE`): the constructor's 0 (0x006998B3) until a creature's client update sets it from
    /// its room ([`crate::world::creature::room_visibility::refresh_shown_in_room`]), or a placeable's from its rooms'
    /// state ([`crate::world::objects::placeables::placeable_ai_update`]).
    pub shown_in_room: bool,
    /// `CCObject` +0x23D: whether the client update keeps +0x23C from the room (the constructor's 1; a cut's suspension
    /// clears it for the party and the release sets it again, `CCArea::SuspendForCutscene` 0x0067C980,
    /// `ResumeAfterCutscene` 0x0067CAD0).
    pub shown_automatic: bool,
    /// `CCObject` +0x42D, the highlighted byte (`CCObject::SetHighlighted` 0x00694E10, slot 0x1AC): set on the explore
    /// mode's cursor object and a creature's body bag with it ([`crate::input::pick::update_highlighted_object`]),
    /// which the interaction markers read (0x006A52D3, 0x0074CA80 to 0x0074CA91). Clear as made.
    pub highlighted: bool,
    /// Its model as the app's performer last posed it, for every object posed: what the presentation reports back for
    /// the rules to read (where a hook is, how the model is turned; [`crate::world::state::posed`]).
    pub posed: Posed,
}

impl Default for ModelState {
    /// As `CCObject`'s constructor (0x00699670) leaves an object: no appearance, the LOD class constructed
    /// (0x00699AB2), no level unavailable, nothing kept but no model level (0x006999A5), in the scene as a new
    /// [`Scene`] is, out of a shown room (0x006998B3) and kept from the room by the client update (+0x23D's 1), not
    /// highlighted, no gore, the alpha scale 1.0 (see [`Self::fade_scale`]) and not posed.
    fn default() -> Self {
        Self {
            appearance: 0,
            lod_class: LOD_CLASS_CONSTRUCTED,
            unavailable_levels: 0,
            saved_unavailable_levels: 0,
            saved_model_level: NO_MODEL_LEVEL,
            scene: Scene::default(),
            gore: 0.0,
            fade_scale: 1.0,
            shown_in_room: false,
            shown_automatic: true,
            highlighted: false,
            posed: Posed::default(),
        }
    }
}

impl ModelState {
    /// Its records, each by its name and as its fields' view ([`record::view`]): what the remote control prints beside
    /// the object's own ([`Object::records`](crate::world::state::object::Object::records)).
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        vec![("scene", record::Value::Record(record::view(&self.scene)))]
    }

    /// One field of its records stored by its path, `record.field` ([`record::set`]), as
    /// [`Object::set_field`](crate::world::state::object::Object::set_field) stores the object's own. False, with
    /// nothing stored, for a path none of its records has.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        match path.split_once('.') {
            Some(("scene", rest)) => record::set(&mut self.scene, rest, value),
            _ => false,
        }
    }

    /// The value of a field of its records by its path, as [`Self::set_field`] names it; none for a path none of its
    /// records has.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        match path.split_once('.')? {
            ("scene", rest) => record::get(&self.scene, rest),
            _ => None,
        }
    }

    /// `CCObject::GetUnavailableLevels` (0x00695240): its model's unavailable levels (the holder's slot 0x60,
    /// `CCObject::GetAnimation` 0x0069A000, answering the model, 0x00695250) as `AnimBase::UnavailableLevels`
    /// (0x00A5CB10) answers them, level 1 always set.
    ///
    /// Left: the 0 it answers an object with no model (0x0069525A). Its one caller is `SaveLodState` (0x006952A0),
    /// whose one caller is `Conversation::BindLookAt` (0x007F2460), and that cannot bind a placeable with no model
    /// ([`Placeable::no_model`](crate::world::objects::placeable::Placeable::no_model)): for the object its slot 0x24
    /// (`AsPlaceable`) answers it reads through `CCObject::GetModelObject` (0x006958D0), null without a model, with no
    /// test (0x007F26A5..0x007F26AC). Any other kind without a model has no levels that anything reads, and
    /// `SetUnavailableLevels` (0x00695220) stores none for it.
    pub fn get_unavailable_levels(&self) -> u8 {
        self.unavailable_levels | LEVEL_1_UNAVAILABLE
    }

    /// `CCObject::SaveLodState` (0x006952A0), called by `Conversation::BindLookAt` (0x007F24C9): the unavailable levels
    /// as [`ModelState::get_unavailable_levels`] answers them (CALL 0x00695240 at 0x006952A3), kept at +0x424
    /// (0x006952AB), and `model_level`, what its slot 0x64 answers (`GetModelLodLevel` 0x00695DE0 at 0x006952B6,
    /// [`World::get_model_lod_level`]), kept at +0x428 (0x006952B8).
    pub fn save_lod_state(&mut self, model_level: i32) {
        self.saved_unavailable_levels = self.get_unavailable_levels();
        self.saved_model_level = model_level;
    }

    /// The object's own part of `CCObject::RestoreLodState` (0x006952C0, whole in [`World::restore_lod_state`]): the
    /// kept levels set back (`SetUnavailableLevels` at 0x006952CA), +0x424 cleared to 0 (0x006952E2) and +0x428 to
    /// [`NO_MODEL_LEVEL`] (0x006952EC). Answers the model level that was kept (+0x428, read at 0x006952D1), which the
    /// function hands to slot 0x144.
    pub fn restore_lod_state(&mut self) -> i32 {
        let model_level = self.saved_model_level;
        self.unavailable_levels = self.saved_unavailable_levels;
        self.saved_unavailable_levels = 0;
        self.saved_model_level = NO_MODEL_LEVEL;
        model_level
    }

    /// `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160) on the model `GetEntity` (0x007CF410) gives, here the bound
    /// creature's: every level but the actor's `lod` made unavailable (`SetUnavailableLevels`, 0x00A5CAE0). Its slot
    /// 0x44 call with the lod (the band's choice, 0x00A5D5D0, given the lod as a band) is the next band pass's choice
    /// in Paragon.
    pub fn force_model_level(&mut self, lod: i32) {
        self.unavailable_levels = forced_unavailable_levels(lod);
    }
}

impl World {
    /// The model state of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn model_state(&self, id: u32) -> Option<&ModelState> {
        let entity = self.entity_of(id)?;
        self.0.get::<ModelState>(entity)
    }

    /// [`World::model_state`], to change it.
    pub fn model_state_mut(&mut self, id: u32) -> Option<&mut ModelState> {
        let entity = self.entity_of(id)?;
        self.0
            .get_mut::<ModelState>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }

    /// `CAppearance::SetGore` (0x00747C40) on the object of id `id`: a creature's gore, within 0 and 1, a NaN stored as
    /// 1.0 (its compare is unordered, 0x0065D6AD). The script's `SetCreatureGoreLevel` and a cut's SetGore action and
    /// its reset go through it; anything but a creature has no appearance to take it, nor an id naming no object.
    pub fn set_gore(&mut self, id: u32, gore: f32) {
        if self.get(id).is_none_or(|o| o.kind != ObjectType::Creature) {
            return;
        }
        if let Some(m) = self.model_state_mut(id) {
            m.gore = if gore.is_nan() { 1.0 } else { gore.clamp(0.0, 1.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;

    /// Fixture: the appearance row an object is given.
    const GIVEN: i32 = 7;

    /// When an object is made its model state shall be the constructor's (the LOD class constructed, no model level
    /// kept, the alpha scale 1, kept from its room by the client update); a change shall be found by the object's id,
    /// on the object's own entity; once the object is destroyed its id shall find no model state.
    ///
    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring its
    /// model state.
    #[test]
    fn an_objects_model_state_is_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "", OBJECT_INVALID, Vec3::ZERO);
        let c = w.add(ObjectType::Item, "i", "", area, Vec3::ZERO);
        let made = w.model_state(c).cloned();
        assert_eq!(made, Some(ModelState::default()), "made as the constructor leaves it");
        assert_eq!(
            made.map(|m| (m.lod_class, m.saved_model_level, m.fade_scale, m.shown_automatic)),
            Some((LOD_CLASS_CONSTRUCTED, NO_MODEL_LEVEL, 1.0, true))
        );
        w.model_state_mut(c).unwrap().appearance = GIVEN;
        assert_eq!(w.model_state(c).map(|m| m.appearance), Some(GIVEN));
        let entity = w.entity_of(c).unwrap();
        assert_eq!(
            w.ecs().get::<ModelState>(entity).map(|m| m.appearance),
            Some(GIVEN),
            "on its entity"
        );
        w.destroy(c);
        assert_eq!(w.model_state(c), None, "gone with the object");
        let mut made = World::default();
        let item = made.add(ObjectType::Item, "i", "", OBJECT_INVALID, Vec3::ZERO);
        made.model_state_mut(item).unwrap().appearance = GIVEN;
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.model_state(item).map(|m| m.appearance), Some(GIVEN));
    }
}
