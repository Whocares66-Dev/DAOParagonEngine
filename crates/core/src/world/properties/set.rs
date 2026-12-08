//! A creature's properties: its own (one per row of properties.gda, the id the index) and its heroic ones (ids 1000
//! up), with the routing of an id to its list and the engine link's share worked out from the same set.
//!
//! What happens, in order, on a read: the id picks a list ([`List::of`]: below 1000 the own, 1000 to 1999 the heroic,
//! 2000 and up the party-wide set, which is the world's); the property at its index answers (a creature whose
//! properties were never written answers the definitions' prototype, as `CreatureProperties::GetProperty` 0x00642E20
//! answers the shared default element); an id past its list, or a gap, answers 0 and a write to it does nothing. A
//! total adds the engine link's share, read from the same set's attributes ([`super::formulas`]). On a write the set
//! first takes its own copy of the prototypes (`CloneDefaultProperties` 0x00796170), then the property writes itself.
//!
//! The exe's `CreatureProperties` (0x24 bytes at `CCCreatureStats`+0x190): the routing getters `GetTotal` 0x006435C0,
//! `GetBase` 0x006436B0, `GetCurrent` 0x006437A0, `GetModifier` 0x00643890 and setters `SetBase` 0x0066C870,
//! `SetCurrent` 0x0066C960, `SetModifier` 0x0071A620, `AddCurrent` 0x0071A710, `AddModifier` 0x0071A800;
//! `ResetToDefaults` 0x00795C10, `ResetToDefaultsFromTemplate` 0x00795E20 (a call to it), `ClearAllModified`
//! 0x00795DA0, `RegenerateAll` 0x00795BA0, `DeleteHeroicStatList` 0x00796FF0. Its dirty byte (+0x20) is the interface
//! mirror's, which Paragon reads fresh.

use std::sync::Arc;

use crate::world::World;

use super::PropertyValue;
use super::definitions::Definitions;
use super::formulas;
use super::property::{Kind, Property, SavedProperty};

/// The three lists a property id is routed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum List {
    /// The creature's own, one per row of properties.gda (+0x00).
    Own,
    /// The creature's heroic statistics, HeroicStats' rows (+0x10), filled as it joins the pool.
    Heroic,
    /// The party-wide set, `s_partyProperties` (0x00C3896C): one for the whole game.
    Party,
}

/// The first party-wide id (`CMP EDI, 0x7D0` at 0x00643606 in each routing getter and setter).
pub(crate) const PARTY_FIRST: i32 = 2000;
/// The first heroic id.
pub(crate) const HEROIC_FIRST: i32 = 1000;

impl List {
    pub(crate) fn first_id(self) -> i32 {
        match self {
            Self::Own => 0,
            Self::Heroic => HEROIC_FIRST,
            Self::Party => PARTY_FIRST,
        }
    }

    pub(crate) fn holds_id(self, id: i32) -> bool {
        Self::of(id).is_some_and(|(list, _)| list == self)
    }

    /// The list an id goes to and its index there; none for a negative id (the routing compares the index unsigned
    /// against the list's size, so it is past every list).
    pub(crate) fn of(id: i32) -> Option<(Self, usize)> {
        let list = match id {
            0..HEROIC_FIRST => Self::Own,
            HEROIC_FIRST..PARTY_FIRST => Self::Heroic,
            PARTY_FIRST.. => Self::Party,
            _ => return None,
        };
        Some((list, (id - list.first_id()) as usize))
    }
}

/// A creature's own and heroic properties.
///
/// The set `CCCreatureStats` keeps at +0x190, a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object is made with one
/// over the world's definitions, nothing written ([`World::add_as`]), as every object held it while it was a field of
/// `Object`. The rules reach it by the object's id ([`World::properties`], [`World::properties_mut`]); a host through
/// `Query<&CreatureProperties>` on the object's entity, which a drawing's `Draws` names. A write marks this component
/// changed, not the object.
#[derive(Clone, bevy_ecs::component::Component)]
pub struct CreatureProperties {
    /// The prototypes this set copies and reads until it is written.
    definitions: Arc<Definitions>,
    /// Its own properties by id; empty until first written.
    own: Vec<Option<Property>>,
    /// Its heroic properties by id less 1000; empty until first written.
    heroic: Vec<Option<Property>>,
}

impl std::fmt::Debug for CreatureProperties {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let written = |list: &[Option<Property>], first: i32| -> Vec<(i32, Property)> {
            let held = list.iter().enumerate();
            held.filter_map(|(i, p)| p.map(|p| (first + i as i32, p))).collect()
        };
        f.debug_struct("CreatureProperties")
            .field("own", &written(&self.own, 0))
            .field("heroic", &written(&self.heroic, HEROIC_FIRST))
            .finish()
    }
}

impl CreatureProperties {
    /// The properties of a creature made with these definitions.
    pub(crate) fn new(definitions: Arc<Definitions>) -> Self {
        Self {
            definitions,
            own: Vec::new(),
            heroic: Vec::new(),
        }
    }

    /// A set holding these own properties, for making the prototypes.
    pub(super) fn over(own: Vec<Option<Property>>) -> Self {
        Self {
            definitions: Arc::new(Definitions::none()),
            own,
            heroic: Vec::new(),
        }
    }

    pub(super) fn into_own(self) -> Vec<Option<Property>> {
        self.own
    }

    /// The definitions installed later (the tables read after the creature was made): an unwritten list reads the new
    /// prototypes; a written one takes the new prototypes' copies with the values it held read into them, as a save's
    /// element is read, so each value keeps its id and takes its row's kind and limits.
    pub(crate) fn use_definitions(&mut self, definitions: Arc<Definitions>) {
        for (list, written) in [(List::Own, &mut self.own), (List::Heroic, &mut self.heroic)] {
            if written.is_empty() {
                continue;
            }
            let mut renewed = definitions.list(list).to_vec();
            for (index, (new, old)) in renewed.iter_mut().zip(written.iter()).enumerate() {
                if let (Some(new), Some(old)) = (new, old) {
                    // The values, not the regeneration ids: those are the new row's.
                    let values = SavedProperty {
                        regen: None,
                        combat_regen: None,
                        ..old.saved(index as i32)
                    };
                    new.read_saved(&values);
                }
            }
            *written = renewed;
        }
        self.definitions = definitions;
    }

    /// Whether nothing has written to the set (the creature's stats as the convention of a creature made by `set_hero`
    /// has them: none).
    pub fn is_empty(&self) -> bool {
        self.own.is_empty() && self.heroic.is_empty()
    }

    /// The ids of the properties the set holds a copy of.
    pub fn written_ids(&self) -> Vec<i32> {
        let own = self
            .own
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.is_some().then_some(i as i32));
        let heroic = self
            .heroic
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.is_some().then_some(HEROIC_FIRST + i as i32));
        own.chain(heroic).collect()
    }

    fn list(&self, list: List) -> &[Option<Property>] {
        let written = match list {
            List::Own => &self.own,
            List::Heroic => &self.heroic,
            List::Party => return &[],
        };
        if written.is_empty() {
            self.definitions.list(list)
        } else {
            written
        }
    }

    /// The property an id names; none for a party-wide id, an id past its list or a gap.
    pub(crate) fn property(&self, id: i32) -> Option<&Property> {
        let (list, index) = List::of(id)?;
        self.list(list).get(index)?.as_ref()
    }

    /// The property an id names, the set's own copy taken first.
    fn property_mut(&mut self, id: i32) -> Option<&mut Property> {
        let (list, index) = List::of(id)?;
        // An id with no property is no write: the list is not copied for it.
        self.list(list).get(index)?.as_ref()?;
        let written = match list {
            List::Own => &mut self.own,
            List::Heroic => &mut self.heroic,
            List::Party => return None,
        };
        if written.is_empty() {
            *written = self.definitions.list(list).to_vec();
        }
        written.get_mut(index)?.as_mut()
    }

    /// An attribute's total for the formulas: 0 for one the set lacks.
    fn total_of(&self, id: i32) -> f32 {
        self.property(id).map_or(0.0, |p| p.total(self.share(p.link)))
    }

    /// The engine link's share of a total, from this set's attributes.
    pub(super) fn share(&self, link: i32) -> f32 {
        if link == 0 {
            return 0.0;
        }
        formulas::share(link, |attribute| self.total_of(attribute))
    }

    /// A property's share, before its write changes anything (the formulas read other properties only).
    fn share_of(&self, id: i32) -> f32 {
        self.property(id).map_or(0.0, |p| self.share(p.link))
    }

    /// A depletable property's share before a write; non-depletables never read `share` on writes.
    fn write_share(&self, id: i32) -> Option<f32> {
        let p = self.property(id)?;
        let share = if p.kind() == Kind::Depletable && p.link != 0 {
            self.share(p.link)
        } else {
            0.0
        };
        Some(share)
    }

    /// One value of a property, as `GetCreatureProperty` answers it: 0 for an id the set holds no property for.
    pub(crate) fn value(&self, id: i32, value: PropertyValue) -> f32 {
        const MISSING: f32 = 0.0;
        let Some(p) = self.property(id) else { return MISSING };
        match value {
            PropertyValue::Total => p.total(self.share(p.link)),
            PropertyValue::Base => p.base(),
            PropertyValue::Current => p.current(),
            PropertyValue::Modifier => p.modifier(),
        }
    }

    pub(crate) fn total(&self, id: i32) -> f32 {
        self.value(id, PropertyValue::Total)
    }

    pub(crate) fn current(&self, id: i32) -> f32 {
        self.value(id, PropertyValue::Current)
    }

    /// The kind of the property an id names; none for an id the set holds no property for.
    pub(crate) fn kind(&self, id: i32) -> Option<Kind> {
        self.property(id).map(Property::kind)
    }

    /// The routing setters: a total or a base sets the base, a current a depletable's current, a modifier the modifier;
    /// nothing for an id the set holds no property for.
    pub(crate) fn set(&mut self, id: i32, value: PropertyValue, to: f32) {
        let Some(share) = self.write_share(id) else { return };
        let Some(p) = self.property_mut(id) else { return };
        match value {
            PropertyValue::Total | PropertyValue::Base => p.set_base(to, share),
            PropertyValue::Current => p.set_current(to, share),
            PropertyValue::Modifier => p.set_modifier(to, share),
        }
    }

    /// `AddCurrent` and `AddModifier`: the delta added to a current or a modifier; a total or a base is not added to.
    pub(crate) fn add(&mut self, id: i32, value: PropertyValue, delta: f32) {
        if matches!(value, PropertyValue::Total | PropertyValue::Base) {
            return;
        }
        let Some(share) = self.write_share(id) else { return };
        let Some(p) = self.property_mut(id) else { return };
        match value {
            PropertyValue::Current => p.add_current(delta, share),
            PropertyValue::Modifier => p.add_modifier(delta, share),
            PropertyValue::Total | PropertyValue::Base => {}
        }
    }

    /// A field of a property stored as given ([`Property::store`]).
    pub(crate) fn store(&mut self, id: i32, value: PropertyValue, to: f32) {
        if let Some(p) = self.property_mut(id) {
            p.store(value, to);
        }
    }

    /// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0) as the creature joins the party pool: its heroic
    /// properties made from HeroicStats' rows, where it has none.
    pub(crate) fn load_heroic_definitions(&mut self) {
        if self.heroic.is_empty() {
            self.heroic = self.definitions.list(List::Heroic).to_vec();
        }
    }

    /// `SetMinimumCurrent` on a property.
    pub(crate) fn set_minimum_current(&mut self, id: i32, minimum: f32) {
        if let Some(p) = self.property_mut(id) {
            p.set_minimum_current(minimum);
        }
    }

    /// The least a depletable's current may be.
    #[cfg(test)]
    pub(crate) fn minimum_current(&self, id: i32) -> f32 {
        self.property(id).map_or(0.0, Property::minimum_current)
    }

    /// Whether a depletable regenerates.
    pub(crate) fn set_regenerates(&mut self, id: i32, regenerates: bool) {
        if let Some(p) = self.property_mut(id) {
            p.set_regenerates(regenerates);
        }
    }

    /// `ResetToDefaults` (0x00795C10): each own property in index order given its default as its base, then as a
    /// depletable's current within its new total; the modifiers kept, the heroic properties untouched.
    pub(crate) fn reset_to_defaults(&mut self) {
        for id in 0..self.list(List::Own).len() as i32 {
            let share = self.share_of(id);
            if let Some(p) = self.property_mut(id) {
                p.reset_to_default(share);
            }
        }
    }

    /// `ClearAllModified` (0x00795DA0): every own property's fields taken as unmodified.
    pub(super) fn clear_all_modified(&mut self) {
        for p in self.own.iter_mut().flatten() {
            p.clear_modified();
        }
    }

    /// `RegenerateAll` (0x00795BA0): each own property's step in index order, a depletable gaining the total of its
    /// rate property for the combat state given, through `AddCurrent`.
    pub(crate) fn regenerate_all(&mut self, in_combat: bool) {
        let count = self.definitions.depletable_own_ids().len();
        if count == 0 && !self.own.is_empty() && self.definitions.list(List::Own).is_empty() {
            for id in 0..self.own.len() as i32 {
                self.regenerate_one_id(id, in_combat);
            }
            return;
        }
        for idx in 0..count {
            let id = self.definitions.depletable_own_ids()[idx];
            self.regenerate_one_id(id, in_combat);
        }
    }

    fn regenerate_one_id(&mut self, id: i32, in_combat: bool) {
        let Some(rate) = self.property(id).and_then(|p| p.regeneration_rate(in_combat)) else {
            return;
        };
        let gain = self.total(rate);
        self.add(id, PropertyValue::Current, gain);
    }

    /// `DeleteHeroicStatList` (0x00796FF0): the heroic properties dropped; a later join makes them anew.
    pub(crate) fn delete_heroic(&mut self) {
        self.heroic.clear();
    }

    /// `WriteToSaveList` (0x00796CD0) over one of the set's lists: an element for each property it holds a copy of that
    /// `IsModified` says has changed, in index order. An unwritten list is the prototypes, which are unmodified.
    pub(crate) fn saved(&self, list: List) -> Vec<SavedProperty> {
        let written = match list {
            List::Own => &self.own,
            List::Heroic => &self.heroic,
            List::Party => return Vec::new(),
        };
        saved_list(written)
    }

    /// `ReadFromSave` of the property at a list's index (`CreatureProperties::Load` 0x00795E30): an index past the list
    /// is skipped.
    pub(crate) fn read_saved(&mut self, list: List, saved: &SavedProperty) {
        let id = list.first_id().saturating_add(saved.index);
        if saved.index < 0 || !list.holds_id(id) {
            return;
        }
        if let Some(p) = self.property_mut(id) {
            p.read_saved(saved);
        }
    }
}

/// The elements a save gets for a list: each modified property, by index.
pub(crate) fn saved_list(list: &[Option<Property>]) -> Vec<SavedProperty> {
    let held = list.iter().enumerate();
    held.filter_map(|(index, p)| p.filter(Property::is_modified).map(|p| p.saved(index as i32)))
        .collect()
}

impl World {
    /// The properties of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn properties(&self, id: u32) -> Option<&CreatureProperties> {
        let entity = self.entity_of(id)?;
        self.ecs().get::<CreatureProperties>(entity)
    }

    /// [`World::properties`], to change them.
    pub fn properties_mut(&mut self, id: u32) -> Option<&mut CreatureProperties> {
        let entity = self.entity_of(id)?;
        self.ecs_mut()
            .get_mut::<CreatureProperties>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::properties::BASE;
    use crate::world::state::object::ObjectType;

    /// Fixture: the property written (an attribute's row of the definitions every world has) and its base.
    const WRITTEN: i32 = 1;
    const WRITTEN_BASE: f32 = 12.0;

    /// When an object is made no property of it shall have been written; one written shall be found by the object's id,
    /// on the object's own entity and in a world the object is moved into; once the object is destroyed its id shall
    /// find none.
    #[test]
    fn an_objects_properties_are_found_by_its_id_until_they_are_gone() {
        let mut made = World::default();
        let p = made.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, Vec3::ZERO);
        assert!(
            made.properties(p).is_some_and(CreatureProperties::is_empty),
            "made without it"
        );
        made.properties_mut(p).unwrap().store(WRITTEN, BASE, WRITTEN_BASE);
        let entity = made.entity_of(p).unwrap();
        assert!(
            made.ecs()
                .get::<CreatureProperties>(entity)
                .is_some_and(|x| x.value(WRITTEN, BASE) == WRITTEN_BASE),
            "on its entity"
        );
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let w = made.move_into(&mut ecs);
        assert!(
            w.properties(p).is_some_and(|x| x.value(WRITTEN, BASE) == WRITTEN_BASE),
            "moved in with the object"
        );
        w.destroy(p);
        assert!(w.properties(p).is_none(), "gone with the object");
    }
}
