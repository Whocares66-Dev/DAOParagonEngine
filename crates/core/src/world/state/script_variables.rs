//! `ScriptVariableTable`: an object's local variables.

use crate::game::commands::CommandData;
use crate::game::commands::Location;
use crate::game::effects::EffectData;
use crate::scripting::events::EventData;
use std::borrow::Borrow;
use std::collections::HashMap;
use std::collections::HashSet;
use std::hash::Hash;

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
    /// Players and item properties by name, as the handles the scripts gave (objects.rs). `GetSaveLabelForType` (0x007024A0)
    /// and `WriteValueField` (0x00702BC0) handle only int, float, string, object and resource, so these are not saved.
    pub players: HashMap<String, crate::scripting::value::Value>,
    pub commands: HashMap<String, CommandData>,
    pub item_properties: HashMap<String, crate::scripting::value::Value>,
}

/// The kinds of variable a save keeps (`ScriptVarTable`'s SVI1, SVF1, SVS1, SVO1 and SVR1 elements): `GetSaveLabelForType`
/// (0x007024A0) and `WriteValueField` (0x00702BC0) handle only these five; the writer and the readers (0x00705E90, 0x007053D0)
/// skip the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalKind {
    Int,
    Float,
    Text,
    Object,
    Resource,
}

/// One type's variables of an object: a `ScriptVariableTable` bucket. Every write through it sets the variable's changed byte
/// (the record's +0x10), as the exe's table setters do, so no writer can leave an engine-set value out of a save;
/// `ScriptVariableTable::WriteToSave` (0x00705A70) writes only the changed ones. Only [`Vars::declare`], the template's
/// declaration of a variable, leaves the byte clear. Reads are the map's.
#[derive(Clone, Debug)]
pub struct Vars<T> {
    map: HashMap<String, T>,
    changed: HashSet<String>,
}

impl<T> Default for Vars<T> {
    fn default() -> Self {
        Vars {
            map: HashMap::new(),
            changed: std::collections::HashSet::new(),
        }
    }
}

impl<T> Vars<T> {
    pub fn get<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> Option<&T>
    where
        String: Borrow<Q>,
    {
        self.map.get(name)
    }
    pub fn contains_key<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.map.contains_key(name)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
        self.map.iter()
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    /// Whether the variable's changed byte is set.
    pub fn is_changed<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.changed.contains(name)
    }
    /// Every variable becomes the template's declaration: the changed bytes are cleared.
    pub fn mark_all_declared(&mut self) {
        self.changed.clear();
    }
    /// A setter's store: the value is kept and the changed byte set.
    pub fn insert(&mut self, name: String, value: T) -> Option<T> {
        self.changed.insert(name.clone());
        self.map.insert(name, value)
    }
    /// The template's declaration of a variable: the value is kept and the changed byte left as it is.
    pub fn declare(&mut self, name: String, value: T) -> Option<T> {
        self.map.insert(name, value)
    }
    /// A table setter's store with create 1 (`ScriptBackend::ForScript_SetLocalInt` 0x00703DB0 and its siblings, as the
    /// VarTable reader 0x00704240 calls them): the value is kept, and the changed byte is set where `changed` is true
    /// (`MOV byte [EAX + 0x10], 1` at 0x00703DD3) and left as it is where it is false (the `JZ` at 0x00703DD1).
    pub fn set_local(&mut self, name: String, value: T, changed: bool) -> Option<T> {
        if changed {
            self.insert(name, value)
        } else {
            self.declare(name, value)
        }
    }
    /// A variable edited in place: the changed byte is set.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut T> {
        let v = self.map.get_mut(name)?;
        self.changed.insert(name.to_owned());
        Some(v)
    }
    pub fn remove(&mut self, name: &str) -> Option<T> {
        self.changed.remove(name);
        self.map.remove(name)
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.changed.clear();
    }
}

impl<T> std::ops::Index<&str> for Vars<T> {
    type Output = T;
    fn index(&self, name: &str) -> &T {
        &self.map[name]
    }
}

impl<'a, T> IntoIterator for &'a Vars<T> {
    type Item = (&'a String, &'a T);
    type IntoIter = std::collections::hash_map::Iter<'a, String, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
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
    /// `GetSaveLabelForType` (0x007024A0) and `WriteValueField` (0x00702BC0) handle: int 1, float 2, string 3, object 4,
    /// resource 12. A player or item-property variable is not written. By name, the kinds of one name in that order.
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
        out.sort_by(|a, b| a.0.cmp(&b.0));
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

    /// An int set as a script's `SetLocalInt` (create 1) does: stored and marked changed.
    pub fn set_int(&mut self, name: &str, value: i32) {
        self.ints.insert(name.to_owned(), value);
    }
}
