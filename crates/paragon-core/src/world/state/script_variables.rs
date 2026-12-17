//! `ScriptVariableTable`: an object's local variables; and the object's script state they are part of, the
//! [`ScriptState`] component of its entity, found by the object's id ([`World::script_state`],
//! [`World::script_state_mut`]).

use crate::game::commands::CommandData;
use crate::game::commands::Location;
use crate::game::effects::EffectData;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

/// What an object's script works with (`CCObject`'s): the script its events go to, its local variables, the event types
/// switched off for it and the event it is handling now. A component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object is made with an
/// empty one ([`World::add_as`]), as every object held these fields while they were `Object`'s.
///
/// The rules reach it by the object's id ([`World::script_state`], [`World::script_state_mut`]); a host through
/// `Query<&ScriptState>` on the object's entity. A write marks this component changed, not the object.
#[derive(Clone, Debug, Default, bevy_ecs::component::Component)]
pub struct ScriptState {
    /// The script its events go to (`.ncs` without the extension); empty for none.
    pub script: String,
    /// Whether the script was set over its template's (`CCObject` +0x288, `eventScriptSet`): by SetEventScript (0x00658AA0)
    /// or a save's script that differs (`CCObject::LoadFromStruct` 0x00698ED0); a template's read leaves it clear
    /// (`CCObject::ReadFields` 0x0069AAD0). A save writes the script only where it is set (`SaveToStruct` 0x00697EE0).
    pub script_set: bool,
    pub locals: Locals,
    /// The event types its script is not sent (EnablevEvent): `CCObject` +0x28C ([`World::set_event_enabled`]).
    pub disabled_events: HashSet<i32>,
    /// Objects listening to this object's events, by event type in registration order (`CCObject` +0x298,
    /// `FindEventEntry` 0x00697350): registering twice keeps both entries so the listener hears twice.
    pub event_listeners: BTreeMap<i32, Vec<u32>>,
    /// The event its script is handling now (`CCObject +0x2A8`, `currentScriptEvent`, which `GetCurrentEvent`
    /// 0x00658210 reads for the object running the script; an area's is +0x3C4, the module's +0x390):
    /// `DeliverEventScript` (0x006985F0) sets it before the script runs (0x00698669) and puts back what it was after
    /// (0x00698828), so a script run on another object reads that object's own, none outside a delivery. Stored as a
    /// shared `Arc<EngineData>` so `GetCurrentEvent` clones only the handle while copy-on-write (`Arc::make_mut`)
    /// preserves value semantics on mutation. Set by [`run_event`](crate::scripting::events::run_event).
    pub current_event: Option<Arc<EngineData>>,
}

impl ScriptState {
    /// The event this object's script is currently handling, if any.
    pub fn current_event_ref(&self) -> Option<&EventData> {
        match self.current_event.as_deref() {
            Some(EngineData::Event(data)) => Some(data),
            _ => None,
        }
    }

    /// Mutable access to this object's current event via copy-on-write if shared with a VM handle.
    pub fn current_event_mut(&mut self) -> Option<&mut EventData> {
        match self.current_event.as_mut().map(Arc::make_mut) {
            Some(EngineData::Event(data)) => Some(data),
            _ => None,
        }
    }

    /// Replaces this object's current event, returning the previous handle to restore after the run.
    pub fn replace_current_event(&mut self, event: EventData) -> Option<Arc<EngineData>> {
        self.current_event.replace(Arc::new(EngineData::Event(event)))
    }
}

impl World {
    /// The script state of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn script_state(&self, id: u32) -> Option<&ScriptState> {
        self.part(id)
    }

    /// [`World::script_state`], to change it.
    pub fn script_state_mut(&mut self, id: u32) -> Option<&mut ScriptState> {
        self.part_mut(id)
    }

    /// [`World::script_state`] of an object whose class keeps one, as the script commands that read a variable table or
    /// the current event find it (`GetGameObjectById`, then an area's or the module's by its type byte, else the
    /// `CCObject` cast): none for the party, a world map or a pin
    /// ([`ObjectType::has_script_state`](crate::world::state::object::ObjectType::has_script_state)), nor for an id
    /// naming no object.
    pub fn kept_script_state(&self, id: u32) -> Option<&ScriptState> {
        self.get(id).filter(|o| o.kind.has_script_state())?;
        self.script_state(id)
    }

    /// [`World::kept_script_state`], to change it.
    pub fn kept_script_state_mut(&mut self, id: u32) -> Option<&mut ScriptState> {
        self.get(id).filter(|o| o.kind.has_script_state())?;
        self.script_state_mut(id)
    }
}

/// The variables an object was made with (the module's, from its campaign file; an area's, from its `.are`), before any
/// script ran: a save leaves out the one still at its declared value (an original's keeps none of the declared ones
/// that are untouched). A component of the module's and each area's entity, which their makers insert
/// ([`World::insert_declared_vars`]); it goes with the object (#532, the objects' plan, section 3: a side table keyed
/// by an object's id becomes a component of that object).
#[derive(Clone, Debug, Default, bevy_ecs::component::Component)]
pub struct DeclaredVars(pub Locals);

impl World {
    /// The variables the object of id `id` was made with ([`DeclaredVars`]); none for an object made with none declared
    /// and for an id naming no object.
    pub fn declared_vars(&self, id: u32) -> Option<&Locals> {
        self.part::<DeclaredVars>(id).map(|d| &d.0)
    }

    /// The variables the object of id `id` was made with set to `declared`, in place of any it had; nothing for an id
    /// naming no object.
    pub fn insert_declared_vars(&mut self, id: u32, declared: Locals) {
        if let Some(entity) = self.entity_of(id) {
            self.0.entity_mut(entity).insert(DeclaredVars(declared));
        }
    }
}

/// An object's local variables by name, as `GetLocal*` and `SetLocal*` keep them: its template's
/// VarTable's, then what scripts set. A variable never set reads as its type's zero.
#[derive(Clone, Debug, Default)]
pub struct Locals {
    pub ints: Vars<i32>,
    pub floats: Vars<f32>,
    pub strings: Vars<String>,
    pub objects: Vars<u32>,
    pub events: HashMap<String, EventData>,
    pub effects: HashMap<String, EffectData>,
    /// Resources by name (`GetLocalResource`), held as their names.
    pub resources: Vars<String>,
    pub locations: HashMap<String, Location>,
    /// Players and item properties by name, as the handles the scripts gave (objects.rs). `GetSaveLabelForType`
    /// (0x007024A0) and `WriteValueField` (0x00702BC0) handle only int, float, string, object and resource, so these
    /// are not saved.
    pub players: HashMap<String, crate::scripting::value::Value>,
    pub commands: HashMap<String, CommandData>,
    pub item_properties: HashMap<String, crate::scripting::value::Value>,
}

/// The kinds of variable a save keeps (`ScriptVarTable`'s SVI1, SVF1, SVS1, SVO1 and SVR1 elements):
/// `GetSaveLabelForType` (0x007024A0) and `WriteValueField` (0x00702BC0) handle only these five; the writer and the
/// readers (0x00705E90, 0x007053D0) skip the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalKind {
    Int,
    Float,
    Text,
    Object,
    Resource,
}

/// One type's variables of an object: a `ScriptVariableTable` bucket (`byType[type]`), in the order its variables were
/// made (`CreateVariable` 0x00703A00 appends to the bucket; nothing takes one out), which is the order
/// `ScriptVariableTable::WriteToSave` (0x00705A70) writes them in. Every write through it sets the variable's changed
/// byte (the record's +0x10), as the exe's table setters do, so no writer can leave an engine-set value out of a save;
/// `WriteToSave` writes only the changed ones. Only [`Vars::declare`], the template's declaration of a variable, leaves
/// the byte clear. Reads are by name.
#[derive(Clone, Debug)]
pub struct Vars<T> {
    /// Each variable's name, value and changed byte, in the order it was made.
    entries: Vec<(String, T, bool)>,
    /// Each name's place in `entries`.
    index: HashMap<String, usize>,
}

impl<T> Default for Vars<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<T> Vars<T> {
    pub fn get<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> Option<&T>
    where
        String: Borrow<Q>,
    {
        self.index.get(name).map(|&at| &self.entries[at].1)
    }
    pub fn contains_key<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.index.contains_key(name)
    }
    /// The variables in the order they were made.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
        self.into_iter()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Whether the variable's changed byte is set.
    pub fn is_changed<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.index.get(name).is_some_and(|&at| self.entries[at].2)
    }
    /// Every variable becomes the template's declaration: the changed bytes are cleared.
    pub fn mark_all_declared(&mut self) {
        self.entries.iter_mut().for_each(|e| e.2 = false);
    }
    /// The value stored under `name`, the variable made at the end where there is none (its changed byte clear), and
    /// its changed byte set where `changed`: the value it had, if any.
    fn store(&mut self, name: String, value: T, changed: bool) -> Option<T> {
        match self.index.entry(name) {
            std::collections::hash_map::Entry::Occupied(index) => {
                let entry = &mut self.entries[*index.get()];
                entry.2 |= changed;
                Some(std::mem::replace(&mut entry.1, value))
            }
            std::collections::hash_map::Entry::Vacant(index) => {
                let name = index.key().clone();
                index.insert(self.entries.len());
                self.entries.push((name, value, changed));
                None
            }
        }
    }
    /// A setter's store: the value is kept and the changed byte set.
    pub fn insert(&mut self, name: String, value: T) -> Option<T> {
        self.store(name, value, true)
    }
    /// The template's declaration of a variable: the value is kept and the changed byte left as it is.
    pub fn declare(&mut self, name: String, value: T) -> Option<T> {
        self.store(name, value, false)
    }
    /// A table setter's store with create 1 (`ScriptBackend::ForScript_SetLocalInt` 0x00703DB0 and its siblings, as the
    /// VarTable reader 0x00704240 calls them): the value is kept, and the changed byte is set where `changed` is true
    /// (`MOV byte [EAX + 0x10], 1` at 0x00703DD3) and left as it is where it is false (the `JZ` at 0x00703DD1).
    pub fn set_local(&mut self, name: String, value: T, changed: bool) -> Option<T> {
        self.store(name, value, changed)
    }
    /// A variable edited in place: the changed byte is set.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut T> {
        let entry = &mut self.entries[*self.index.get(name)?];
        entry.2 = true;
        Some(&mut entry.1)
    }
    /// The variable taken out, those made after it keeping their order.
    pub fn remove(&mut self, name: &str) -> Option<T> {
        let at = self.index.remove(name)?;
        let (_, value, _) = self.entries.remove(at);
        self.index.values_mut().filter(|i| **i > at).for_each(|i| *i -= 1);
        Some(value)
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }
}

impl<T> std::ops::Index<&str> for Vars<T> {
    type Output = T;
    fn index(&self, name: &str) -> &T {
        &self.entries[self.index[name]].1
    }
}

/// A variable's name and value of its entry in [`Vars`].
type Pair<'a, T> = fn(&'a (String, T, bool)) -> (&'a String, &'a T);

impl<'a, T> IntoIterator for &'a Vars<T> {
    type Item = (&'a String, &'a T);
    type IntoIter = std::iter::Map<std::slice::Iter<'a, (String, T, bool)>, Pair<'a, T>>;
    fn into_iter(self) -> Self::IntoIter {
        let pair: Pair<'a, T> = |e| (&e.0, &e.1);
        self.entries.iter().map(pair)
    }
}

/// A variable's value as a save holds it: one of the five kinds [`LocalKind`] names.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedVar {
    Int(i32),
    Float(f32),
    Text(String),
    Object(u32),
    Resource(String),
}

impl Locals {
    /// The variables as `ScriptVariableTable::WriteToSave` (0x00705A70) writes them, for every object (creature,
    /// placeable, item, area, module): only a record whose changed byte (+0x10) is set, and only the five types
    /// `GetSaveLabelForType` (0x007024A0) and `WriteValueField` (0x00702BC0) handle: int 1, float 2, string 3, object
    /// 4, resource 12. A player or item-property variable is not written. In the writer's order: the buckets by type
    /// (`byType[0..13]`), each in the order its variables were made. The writer puts a variable the save's list already
    /// holds in its place there and appends the others in this order (`missing`); the save's writer does the same with
    /// this list.
    pub fn write_to_save(&self) -> Vec<(String, SavedVar)> {
        let mut out = Vec::new();
        for (name, v) in &self.ints {
            if self.ints.is_changed(name) {
                out.push((name.clone(), SavedVar::Int(*v)));
            }
        }
        for (name, v) in &self.floats {
            if self.floats.is_changed(name) {
                out.push((name.clone(), SavedVar::Float(*v)));
            }
        }
        for (name, v) in &self.strings {
            if self.strings.is_changed(name) {
                out.push((name.clone(), SavedVar::Text(v.clone())));
            }
        }
        for (name, v) in &self.objects {
            if self.objects.is_changed(name) {
                out.push((name.clone(), SavedVar::Object(*v)));
            }
        }
        for (name, v) in &self.resources {
            if self.resources.is_changed(name) {
                out.push((name.clone(), SavedVar::Resource(v.clone())));
            }
        }
        out
    }

    /// A saved variable stored over what the object has (its template's, an area's): the loaders (0x00705E90,
    /// 0x007053D0) store each as a setter does, the changed byte set, so the next save writes it again.
    pub fn read_from_save(&mut self, name: &str, value: SavedVar) {
        let name = name.to_owned();
        match value {
            SavedVar::Int(i) => _ = self.ints.insert(name, i),
            SavedVar::Float(f) => _ = self.floats.insert(name, f),
            SavedVar::Text(t) => _ = self.strings.insert(name, t),
            SavedVar::Object(o) => _ = self.objects.insert(name, o),
            SavedVar::Resource(r) => _ = self.resources.insert(name, r),
        }
    }

    /// The variables held now are the declaration (a campaign's, a template's): no changed byte is set.
    pub fn mark_all_declared(&mut self) {
        self.ints.mark_all_declared();
        self.floats.mark_all_declared();
        self.strings.mark_all_declared();
        self.objects.mark_all_declared();
        self.resources.mark_all_declared();
    }

    /// Whether the variable's changed byte is set.
    pub fn is_changed(&self, kind: LocalKind, name: &str) -> bool {
        match kind {
            LocalKind::Int => self.ints.is_changed(name),
            LocalKind::Float => self.floats.is_changed(name),
            LocalKind::Text => self.strings.is_changed(name),
            LocalKind::Object => self.objects.is_changed(name),
            LocalKind::Resource => self.resources.is_changed(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// Fixture: the script an object is given.
    const SCRIPT: &str = "plate";
    /// Fixture: the local int an object is given, and its value.
    const VAR: &str = "COUNTER";
    const VALUE: i32 = 5;
    /// Fixture: an event type switched off.
    const OFF: i32 = 7;

    /// Replacing a variable retains its insertion position and never clears a setter's changed flag.
    #[test]
    fn replacing_variables_keeps_order_and_changed_flags() {
        let mut vars = Vars::default();
        assert_eq!(vars.declare("first".into(), 1), None);
        vars.declare("second".into(), 2);
        assert_eq!(vars.insert("first".into(), 3), Some(1));
        assert_eq!(vars.declare("first".into(), 4), Some(3));
        assert!(vars.is_changed("first"));
        assert!(!vars.is_changed("second"));
        assert_eq!(
            vars.iter()
                .map(|(name, value)| (name.as_str(), *value))
                .collect::<Vec<_>>(),
            [("first", 4), ("second", 2)]
        );
        assert_eq!(vars.remove("first"), Some(4));
        assert_eq!(vars.set_local("second".into(), 5, false), Some(2));
        assert!(!vars.is_changed("second"));
        assert_eq!(vars.get("second"), Some(&5));
    }

    /// A placeable made, given [`SCRIPT`], [`VAR`] at [`VALUE`] and [`OFF`] switched off.
    fn scripted(w: &mut World) -> u32 {
        let p = w.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, Vec3::ZERO);
        let s = w.script_state_mut(p).unwrap();
        s.script = SCRIPT.into();
        s.locals.ints.insert(VAR.into(), VALUE);
        s.disabled_events.insert(OFF);
        p
    }

    /// What the object of id `id` holds of its script state: its script, [`VAR`] and whether [`OFF`] is switched off;
    /// none for an id naming no object.
    fn held(w: &World, id: u32) -> Option<(String, Option<i32>, bool)> {
        w.script_state(id).map(|s| {
            (
                s.script.clone(),
                s.locals.ints.get(VAR).copied(),
                s.disabled_events.contains(&OFF),
            )
        })
    }

    /// When an object is made it shall have no script, no local and no event switched off; what it is given shall be
    /// found by the object's id, on the object's own entity; once the object is destroyed its id shall find none.
    ///
    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring its
    /// script state.
    #[test]
    fn an_objects_script_state_is_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let made = w.add(ObjectType::Placeable, "made", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(held(&w, made), Some((String::new(), None, false)), "made with none");
        let p = scripted(&mut w);
        assert_eq!(held(&w, p), Some((SCRIPT.into(), Some(VALUE), true)));
        let entity = w.entity_of(p).unwrap();
        assert_eq!(
            w.ecs().get::<ScriptState>(entity).map(|s| s.script.as_str()),
            Some(SCRIPT),
            "on its entity"
        );
        w.destroy(p);
        assert_eq!(held(&w, p), None, "gone with the object");
        let mut made = World::default();
        let p = scripted(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(held(world, p), Some((SCRIPT.into(), Some(VALUE), true)));
    }

    /// An area made with [`VAR`] declared at [`VALUE`].
    fn declaring(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut declared = Locals::default();
        declared.ints.insert(VAR.to_owned(), VALUE);
        w.insert_declared_vars(area, declared);
        area
    }

    /// The value of [`VAR`] the object of id `id` was declared with, none where it has no declaration.
    fn declared(w: &World, id: u32) -> Option<i32> {
        w.declared_vars(id)
            .map(|d| d.ints.get(VAR).copied().unwrap_or_default())
    }

    /// When an area is made with variables declared, they shall be found by the area's id, on its own entity, and an
    /// object made with none shall have none; once the area is gone its id shall find none.
    ///
    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring the
    /// variables it was declared with.
    #[test]
    fn an_objects_declared_variables_are_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let plain = w.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, Vec3::ZERO);
        let area = declaring(&mut w);
        assert_eq!(declared(&w, plain), None, "made with none");
        assert_eq!(declared(&w, area), Some(VALUE));
        let entity = w.entity_of(area).unwrap();
        assert!(w.ecs().get::<DeclaredVars>(entity).is_some(), "on its entity");
        w.despawn_object(area);
        assert_eq!(declared(&w, area), None, "gone with the object");
        let mut made = World::default();
        let area = declaring(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(declared(world, area), Some(VALUE));
    }

    /// When a table is written to a save, the changed variables shall be written bucket by bucket (ints, floats,
    /// strings, objects, resources), each bucket in the order its variables were made, a declared one in its place
    /// once set, whatever their names. [`ScriptVariableTable::WriteToSave` 0x00705A70: `for (slot = 0; slot < 13;
    /// ++slot) for (idx = 0; idx < byType[slot].GetSize(); ++idx)`; `CreateVariable` 0x00703A00 appends]
    #[test]
    fn write_to_save_0x00705a70_writes_by_type_in_the_order_made() {
        let mut l = Locals::default();
        l.ints.declare("ZULU".into(), 0);
        l.objects.declare("PARTY_LEADER_STORE".into(), OBJECT_INVALID);
        l.ints.declare("UNTOUCHED".into(), 0);
        l.resources.insert("R".into(), "res".into());
        l.ints.insert("ALPHA".into(), 1);
        l.strings.insert("S".into(), "s".into());
        l.objects.insert("PARTY_LEADER_STORE".into(), 7);
        l.ints.insert("ZULU".into(), 2);
        l.floats.insert("F".into(), 0.5);
        let written: Vec<(String, SavedVar)> = l.write_to_save();
        assert_eq!(
            written,
            [
                ("ZULU".to_owned(), SavedVar::Int(2)),
                ("ALPHA".to_owned(), SavedVar::Int(1)),
                ("F".to_owned(), SavedVar::Float(0.5)),
                ("S".to_owned(), SavedVar::Text("s".into())),
                ("PARTY_LEADER_STORE".to_owned(), SavedVar::Object(7)),
                ("R".to_owned(), SavedVar::Resource("res".into())),
            ]
        );
    }
}
