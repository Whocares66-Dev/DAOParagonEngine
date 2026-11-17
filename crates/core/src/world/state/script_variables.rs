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
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.map.keys()
    }
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.map.values()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `ScriptBackend::ForScript_SetLocalInt` (0x00703DB0) with the flag set: the value is stored at +0xC (0x00703DCE) and
    /// the changed byte (+0x10) is set (0x00703DD3), so `WriteToSave` writes the variable. An existing value is overwritten.
    #[test]
    fn for_script_set_local_int_0x00703db0_flag_set_stores_and_marks_changed() {
        let mut l = Locals::default();
        l.ints.declare("N".to_owned(), 1);
        l.ints.set_local("N".to_owned(), 5, true);
        assert_eq!(l.ints.get("N"), Some(&5));
        assert!(l.ints.is_changed("N"));
        assert_eq!(l.write_to_save(), [("N".to_owned(), SavedVar::Int(5))]);
    }

    /// `ScriptBackend::ForScript_SetLocalInt` (0x00703DB0) with the flag clear: the value is stored (0x00703DCE), but the
    /// changed byte is left as it was (`JZ` at 0x00703DD1). An unmarked variable stays out of the save, and one already
    /// marked stays marked.
    #[test]
    fn for_script_set_local_int_0x00703db0_flag_clear_leaves_the_changed_byte() {
        let mut l = Locals::default();
        l.ints.set_local("FRESH".to_owned(), 2, false);
        assert_eq!(l.ints.get("FRESH"), Some(&2));
        assert!(!l.ints.is_changed("FRESH"));
        assert!(l.write_to_save().is_empty());
        l.ints.set_local("MARKED".to_owned(), 3, true);
        l.ints.set_local("MARKED".to_owned(), 4, false);
        assert_eq!(l.ints.get("MARKED"), Some(&4));
        assert!(l.ints.is_changed("MARKED"), "a set byte is not cleared");
        assert_eq!(l.write_to_save(), [("MARKED".to_owned(), SavedVar::Int(4))]);
    }

    /// `ScriptVariableKey::GetName` (0x00702930): the save writers (0x00705A70, 0x00704BA0) label each variable with the
    /// name its key gives back, the very name it was set under, whatever its type, case and spelling kept.
    #[test]
    fn get_name_0x00702930_a_saved_variable_is_labelled_with_the_name_it_was_set_under() {
        let mut l = Locals::default();
        l.ints.insert("PLOT_Done".to_owned(), 3);
        l.floats.insert("fSpeed".to_owned(), 1.5);
        l.strings.insert("sTag".to_owned(), "x".to_owned());
        l.objects.insert("oTarget".to_owned(), 7);
        l.resources.insert("rDialog".to_owned(), "d.dlg".to_owned());
        let mut names: Vec<String> = l.write_to_save().into_iter().map(|(n, _)| n).collect();
        names.sort();
        assert_eq!(names, ["PLOT_Done", "fSpeed", "oTarget", "rDialog", "sTag"]);
        let saved = l.write_to_save();
        assert!(saved.contains(&("PLOT_Done".to_owned(), SavedVar::Int(3))));
        assert!(saved.contains(&("rDialog".to_owned(), SavedVar::Resource("d.dlg".to_owned()))));
    }

    /// `ScriptVariableKey::ScriptVariableKey_wstring` (0x004E8960): the key is made from the name's characters, whether the
    /// wstring holds them in its own buffer (capacity under 8, 0x004E8964) or on the heap, so a variable set under a name
    /// is found again by that name at any length, case and spelling kept, and by no other.
    #[test]
    fn script_variable_key_wstring_0x004e8960_a_name_of_any_length_finds_its_own_variable() {
        let names = [
            "N",
            "SEVEN_7",
            "EIGHT__8",
            "A_MUCH_LONGER_VARIABLE_NAME_THAN_THE_BUFFER",
        ];
        let mut l = Locals::default();
        for (i, name) in names.iter().enumerate() {
            l.ints.insert((*name).to_owned(), i as i32 + 1);
        }
        for (i, name) in names.iter().enumerate() {
            assert_eq!(l.ints.get(*name), Some(&(i as i32 + 1)), "{name}");
        }
        assert_eq!(l.ints.get("n"), None);
        assert_eq!(l.ints.get("EIGHT__"), None);
        assert_eq!(l.ints.get("EIGHT__8_"), None);
    }

    /// The variable writer (0x00705A70) writes the variables whose changed byte is set, and every `SetLocal*` that stores sets it
    /// (the setters' flag argument 1, 0x0065685C): a variable set to the value it already had is changed, one never set is not.
    #[test]
    fn script_var_table_writer_0x00705a70_a_set_local_marks_the_variable_changed() {
        use crate::scripting::value::Value;
        use crate::world::state::script_variables::LocalKind;
        use std::sync::Arc;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().locals.ints.declare("DECLARED".into(), 5);
        w.get_mut(hero).unwrap().locals.ints.declare("UNTOUCHED".into(), 1);
        let args = |name: &str, v: i32| [Value::Object(hero), Value::String(Arc::from(name)), Value::Int(v)];
        // SetLocalInt (64) to the declared value itself.
        crate::test_support::call(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_LOCAL_INT,
            &args("DECLARED", 5),
        );
        let locals = &w.get(hero).unwrap().locals;
        assert!(locals.is_changed(LocalKind::Int, "DECLARED"));
        assert!(!locals.is_changed(LocalKind::Int, "UNTOUCHED"));
        assert!(!locals.is_changed(LocalKind::Float, "DECLARED"), "by kind");
    }

    /// `ScriptVariableTable::WriteToSave` (0x00705A70) writes a variable only when its changed byte (+0x10) is set: a
    /// variable a template declared and nothing set has it clear; the setters set it.
    #[test]
    fn a_declared_variable_nothing_set_is_not_changed() {
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 5);
        assert!(!l.is_changed(LocalKind::Int, "DECLARED"));
    }

    #[test]
    fn a_variable_a_setter_stored_is_changed() {
        let mut l = Locals::default();
        l.set_int("SET", 3);
        assert_eq!(l.ints["SET"], 3);
        assert!(l.is_changed(LocalKind::Int, "SET"));
    }

    #[test]
    fn the_changed_byte_belongs_to_the_type_and_name() {
        let mut l = Locals::default();
        l.set_int("X", 1);
        assert!(
            !l.is_changed(LocalKind::Float, "X"),
            "one name can be an int and a float apart"
        );
        assert!(!l.is_changed(LocalKind::Int, "Y"));
    }

    #[test]
    fn a_template_declaration_is_not_changed_but_every_other_write_is() {
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 1);
        l.ints.insert("STORED".into(), 2);
        *l.ints.get_mut("DECLARED").unwrap() += 1;
        assert!(
            l.is_changed(LocalKind::Int, "DECLARED"),
            "edited in place: a setter's write"
        );
        assert!(l.is_changed(LocalKind::Int, "STORED"));
        l.floats.declare("F".into(), 1.0);
        assert!(!l.is_changed(LocalKind::Float, "F"));
    }

    #[test]
    fn an_engine_write_sets_the_changed_byte() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        assert!(crate::conversation::restore_ambient(&mut world, c, 4));
        let l = &world.get(c).unwrap().locals;
        assert!(l.is_changed(LocalKind::Int, "AMBIENT_ANIM_PATTERN"));
        assert!(l.is_changed(LocalKind::Int, "AMBIENT_SYSTEM_STATE"));
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `ScriptVariableTable::WriteToSave` (0x00705A70) writes a variable only when its changed byte is set, and only the
    /// five types of `GetSaveLabelForType` (0x007024A0): a variable never set stays out, and a player or item-property
    /// variable is not written at all, however it was set.
    #[test]
    fn only_changed_variables_of_the_five_types_are_written() {
        use crate::scripting::value::Value;
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 5);
        l.floats.insert("F".into(), 1.5);
        l.strings.insert("S".into(), "x".into());
        l.objects.insert("O".into(), 7);
        l.resources.insert("R".into(), "res".into());
        l.players.insert("P".into(), Value::Int(1));
        l.item_properties.insert("IP".into(), Value::Int(2));
        l.set_int("SET", 3);
        let vars = l.write_to_save();
        let names: Vec<&str> = vars.iter().map(|v| v.0.as_str()).collect();
        assert_eq!(
            names,
            ["F", "O", "R", "S", "SET"],
            "DECLARED was never set; P and IP are not of the five types, so nothing writes them"
        );
        assert_eq!(vars[0].1, SavedVar::Float(1.5));
        assert_eq!(vars[4].1, SavedVar::Int(3));
    }

    /// The one variable `name` of these locals as the save writes it.
    fn written(l: &Locals, name: &str) -> Option<SavedVar> {
        l.write_to_save().into_iter().find(|v| v.0 == name).map(|v| v.1)
    }

    /// `WriteValueField` (0x00702BC0), type 1 (0x00702BDE-0x00702BF3): an int's 32 bits as a signed int, unchanged.
    #[test]
    fn write_value_field_0x00702bc0_an_int_is_written_as_its_signed_value() {
        let mut l = Locals::default();
        l.set_int("NEG", -7);
        l.set_int("MIN", i32::MIN);
        assert_eq!(written(&l, "NEG"), Some(SavedVar::Int(-7)));
        assert_eq!(written(&l, "MIN"), Some(SavedVar::Int(i32::MIN)));
    }

    /// `WriteValueField` (0x00702BC0), type 2 (0x00702BFB-0x00702C08): the float as it is held.
    #[test]
    fn write_value_field_0x00702bc0_a_float_is_written_as_its_value() {
        let mut l = Locals::default();
        l.floats.insert("F".into(), -0.25);
        assert_eq!(written(&l, "F"), Some(SavedVar::Float(-0.25)));
    }

    /// `WriteValueField` (0x00702BC0), type 3 (0x00702C2D-0x00702C3A): a string's text.
    #[test]
    fn write_value_field_0x00702bc0_a_string_is_written_as_its_text() {
        let mut l = Locals::default();
        l.strings.insert("S".into(), "some text".into());
        assert_eq!(written(&l, "S"), Some(SavedVar::Text("some text".into())));
    }

    /// `WriteValueField` (0x00702BC0), type 0xC: the jump table's slot of type 3, the string write, so a resource's name;
    /// it keeps its resource kind, not becoming a string variable.
    #[test]
    fn write_value_field_0x00702bc0_a_resource_is_written_as_its_name_of_kind_resource() {
        let mut l = Locals::default();
        l.resources.insert("R".into(), "some_res".into());
        assert_eq!(written(&l, "R"), Some(SavedVar::Resource("some_res".into())));
    }

    /// `WriteValueField` (0x00702BC0), type 4 (0x00702C10-0x00702C25): the object id as an unsigned 32-bit value, a high
    /// one (the invalid object) included.
    #[test]
    fn write_value_field_0x00702bc0_an_object_is_written_as_its_unsigned_id() {
        let mut l = Locals::default();
        l.objects.insert("O".into(), 42);
        l.objects.insert("NONE".into(), OBJECT_INVALID);
        assert_eq!(written(&l, "O"), Some(SavedVar::Object(42)));
        assert_eq!(written(&l, "NONE"), Some(SavedVar::Object(OBJECT_INVALID)));
    }

    /// `WriteValueField` (0x00702BC0): any type off the switch's five (0x00702BCE, the jump table's default 0x00702C3F)
    /// writes no value: a location, event, effect, command, player or item-property local is not written.
    #[test]
    fn write_value_field_0x00702bc0_other_types_write_nothing() {
        use crate::scripting::value::Value;
        let mut l = Locals::default();
        l.locations.insert("L".into(), Location::default());
        l.events.insert("E".into(), EventData::new(1));
        l.effects.insert("FX".into(), EffectData::default());
        l.commands.insert("C".into(), CommandData::default());
        l.players.insert("P".into(), Value::Int(1));
        l.item_properties.insert("IP".into(), Value::Int(2));
        assert!(l.write_to_save().is_empty());
    }

    /// In the exe the engine's own writes go through the same table setters as a script's, so an engine-set value (here the
    /// ambient pattern `restore_ambient` files) has its changed byte set and is saved.
    #[test]
    fn an_engine_written_variable_is_saved() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        assert!(crate::conversation::restore_ambient(&mut world, c, 4));
        let names: Vec<String> = world
            .get(c)
            .unwrap()
            .locals
            .write_to_save()
            .into_iter()
            .map(|v| v.0)
            .collect();
        assert_eq!(names, ["AMBIENT_ANIM_PATTERN", "AMBIENT_SYSTEM_STATE"]);
    }

    /// A variable a load stored has its changed byte set (0x00705E90, 0x007053D0), so the next save writes it again.
    #[test]
    fn a_loaded_variable_is_written_again() {
        let mut l = Locals::default();
        l.ints.declare("TEMPLATE".into(), 1);
        l.read_from_save("LOADED", SavedVar::Int(2));
        let names: Vec<String> = l.write_to_save().into_iter().map(|v| v.0).collect();
        assert_eq!(names, ["LOADED"]);
    }
}
