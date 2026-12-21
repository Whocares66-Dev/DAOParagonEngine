//! The exe's `CDataArrays` (constructor 0x00A59E10, 0x20 bytes): seven lists read and written by index, the integers
//! (+4), floats (+8), flags (+0xC), objects (+0x10), strings (+0x14), vectors (+0x18) and quaternions (+0x1C). It is
//! one class with several holders: an event's base (`CScriptEvent` derives from it, its constructor 0x0069BAC0 calling
//! this one first), an effect's two blocks (`CGameEffect` derives from it for the script's arguments and holds a second
//! at +0x54 for the engine's), a command's parameters (`Command` +4) and a sub-action's data. Here it is
//! [`DataArrays`], one type for every holder, its lists private, so every write goes through the setters' one rule
//! below.
//!
//! **The setters' rule** (`SetInteger` 0x00A5B710, `SetFloat` 0x00A5B7D0, `SetFlag` 0x00A5B890, `SetObject` 0x00A5B950,
//! `SetString` 0x00A5BA10, `SetVector` 0x00A5A9B0): the index is unsigned; at or past the end the list grows to index +
//! 1, the new places zero (an object's too: `SetObject` resizes a `vector<unsigned int>`); -1 resizes the list to 0 and
//! the value goes to the list's static default, so it is lost. An index below -1 asks for four thousand million places,
//! more than the exe's process can hold; here such a write changes nothing.
//!
//! **The getters** answer a default past the end: 0, 0.0, flag 0, object -1 (`GetObject` 0x00A5A2B0), the empty string
//! (`GetString` 0x00A5A2E0), the zero vector (`GetVector` 0x00A59F10). A reader takes a list whole
//! ([`DataArrays::ints`] and its kin) and reads it with its own default, as the exe's callers each do.
//!
//! **Whole lists.** A save writes and reads the block list by list (`CDataArrays::WriteToSave` 0x00A5AA60,
//! `ReadFromSave` 0x00A5BAD0), and a few makers fill a list in one go; [`Lists`] is the block taken apart and put
//! together whole.

use crate::math::{Quat, Vec3};

/// The exe's `CDataArrays`: seven lists read and written by index, each empty until written; its [`Lists`] private, so
/// every write goes through the setters' rule.
#[derive(Clone, Debug, Default, PartialEq, bevy_reflect::Reflect)]
pub struct DataArrays(Lists);

/// The block as a save holds it, list by list: to build one whole (a load, a maker that fills a list in one go) and to
/// take one apart (the save).
#[derive(Clone, Debug, Default, PartialEq, bevy_reflect::Reflect)]
pub struct Lists {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    /// Each a 32-bit word (`SetFlag` resizes a `vector<unsigned int>`), saved as a byte (0x4103).
    pub flags: Vec<i32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    pub vectors: Vec<Vec3>,
    /// No `CDataArrays` setter writes this list: it is carried for the save alone.
    pub quaternions: Vec<Quat>,
}

impl From<Lists> for DataArrays {
    fn from(l: Lists) -> Self {
        Self(l)
    }
}

impl From<DataArrays> for Lists {
    fn from(d: DataArrays) -> Self {
        d.0
    }
}

/// The setters' rule for an index taken as given (`usize`): the list grown to the index with `zero`, then the value
/// put.
pub(crate) fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    match index.cmp(&list.len()) {
        std::cmp::Ordering::Less => list[index] = value,
        std::cmp::Ordering::Equal => list.push(value),
        std::cmp::Ordering::Greater => {
            list.reserve(index + 1 - list.len());
            list.resize(index, zero);
            list.push(value);
        }
    }
}

/// The setters' rule for an index a script gave (`i32`): -1 empties the list and loses the value; below -1 nothing.
pub(crate) fn put_at<T: Clone>(list: &mut Vec<T>, index: i32, zero: T, value: T) {
    match usize::try_from(index) {
        Ok(i) => put(list, i, zero, value),
        Err(_) if index == -1 => list.clear(),
        Err(_) => {}
    }
}

/// Two of `CDataArrays::Equals`' lists (0x00A5A3A0) equal: a list one side has and the other has not makes them
/// unequal; two of one length are equal element by element (a string's text exactly, `ECString::operator!=`; a vector's
/// x, y and z and a quaternion's four, each exactly, a NaN unequal); two of different lengths are passed over as equal
/// (the length test's `JNZ` goes to the next list, 0x00A5A402, 0x00A5A4CE). A list here is had once written, so had is
/// not empty.
pub(crate) fn script_lists_equal<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    a.is_empty() == b.is_empty() && (a.len() != b.len() || a == b)
}

impl DataArrays {
    /// Whether two blocks are equal as `CDataArrays::Equals` (0x00A5A3A0) finds them: list by list, the flags, floats,
    /// integers, objects, strings, vectors, then quaternions, each by [`script_lists_equal`].
    pub fn script_equals(&self, other: &Self) -> bool {
        script_lists_equal(&self.0.flags, &other.0.flags)
            && script_lists_equal(&self.0.floats, &other.0.floats)
            && script_lists_equal(&self.0.ints, &other.0.ints)
            && script_lists_equal(&self.0.objects, &other.0.objects)
            && script_lists_equal(&self.0.strings, &other.0.strings)
            && script_lists_equal(&self.0.vectors, &other.0.vectors)
            && script_lists_equal(&self.0.quaternions, &other.0.quaternions)
    }

    /// The block as a save holds it, list by list.
    pub fn to_lists(&self) -> Lists {
        self.0.clone()
    }

    /// The integers.
    pub fn ints(&self) -> &[i32] {
        &self.0.ints
    }
    /// The floats.
    pub fn floats(&self) -> &[f32] {
        &self.0.floats
    }
    /// The flags, each a word.
    pub fn flags(&self) -> &[i32] {
        &self.0.flags
    }
    /// The objects.
    pub fn objects(&self) -> &[u32] {
        &self.0.objects
    }
    /// The strings.
    pub fn strings(&self) -> &[String] {
        &self.0.strings
    }
    /// The vectors.
    pub fn vectors(&self) -> &[Vec3] {
        &self.0.vectors
    }
    /// Whether flag `index` is set: its word not 0, a flag past the end clear (`GetFlag` 0x00A5A280 answers 0 there).
    pub fn is_flag_set(&self, index: usize) -> bool {
        self.0.flags.get(index).is_some_and(|f| *f != 0)
    }

    /// `SetInteger` (0x00A5B710).
    pub fn set_int(&mut self, index: usize, value: i32) {
        put(&mut self.0.ints, index, 0, value);
    }
    /// `CDataArrays::SetFloat` (0x00A5B7D0). Commands share the indexed write via `put_at` and `put`.
    pub fn set_float(&mut self, index: usize, value: f32) {
        put(&mut self.0.floats, index, 0.0, value);
    }
    /// `SetFlag` (0x00A5B890).
    pub fn set_flag(&mut self, index: usize, value: i32) {
        put(&mut self.0.flags, index, 0, value);
    }
    /// `CDataArrays::SetObject` (0x00A5B950). Commands share the zero-filled resize via `put_at` and `put`.
    pub fn set_object(&mut self, index: usize, value: u32) {
        put(&mut self.0.objects, index, 0, value);
    }
    /// `SetVector` (0x00A5A9B0).
    pub fn set_vector(&mut self, index: usize, value: Vec3) {
        put(&mut self.0.vectors, index, Vec3::ZERO, value);
    }

    /// `SetInteger` at an index a script gave.
    pub fn set_int_at(&mut self, index: i32, value: i32) {
        put_at(&mut self.0.ints, index, 0, value);
    }
    /// `SetFloat` at an index a script gave.
    pub fn set_float_at(&mut self, index: i32, value: f32) {
        put_at(&mut self.0.floats, index, 0.0, value);
    }
    /// `SetObject` at an index a script gave.
    pub fn set_object_at(&mut self, index: i32, value: u32) {
        put_at(&mut self.0.objects, index, 0, value);
    }
    /// `SetString` at an index a script gave.
    pub fn set_string_at(&mut self, index: i32, value: String) {
        put_at(&mut self.0.strings, index, String::new(), value);
    }
    /// `SetVector` at an index a script gave.
    pub fn set_vector_at(&mut self, index: i32, value: Vec3) {
        put_at(&mut self.0.vectors, index, Vec3::ZERO, value);
    }

    /// The integers set from 0 up, in order, the list holding these alone: a maker's run of setters.
    pub fn set_ints(&mut self, values: Vec<i32>) {
        self.0.ints = values;
    }
    /// The floats set from 0 up.
    pub fn set_floats(&mut self, values: Vec<f32>) {
        self.0.floats = values;
    }
    /// The flags set from 0 up.
    pub fn set_flags(&mut self, values: Vec<i32>) {
        self.0.flags = values;
    }
    /// The objects set from 0 up.
    pub fn set_objects(&mut self, values: Vec<u32>) {
        self.0.objects = values;
    }
    /// The strings set from 0 up.
    pub fn set_strings(&mut self, values: Vec<String>) {
        self.0.strings = values;
    }
    /// The vectors set from 0 up.
    pub fn set_vectors(&mut self, values: Vec<Vec3>) {
        self.0.vectors = values;
    }

    /// The integer set at the list's end.
    pub fn push_int(&mut self, value: i32) {
        self.0.ints.push(value);
    }
    /// The float set at the list's end.
    pub fn push_float(&mut self, value: f32) {
        self.0.floats.push(value);
    }
    /// The object set at the list's end.
    pub fn push_object(&mut self, value: u32) {
        self.0.objects.push(value);
    }

    /// The vectors set at the list's end, in order.
    pub fn extend_vectors(&mut self, values: impl IntoIterator<Item = Vec3>) {
        self.0.vectors.extend(values);
    }
}

/// A place in one of a block's lists, declared once where the block's holder says what the place carries (an event
/// type's module under [`crate::scripting::event_types`]), with the value it holds: read with the getter's default past
/// the end, written with the setters' rule.
pub trait Slot: Copy {
    /// What the place holds.
    type Value;
    /// The value at the place (`CDataArrays::GetInteger` 0x00A5A220 and its kin).
    fn get(self, block: &DataArrays) -> Self::Value;
    /// The value put at the place (`CDataArrays::SetInteger` 0x00A5B710 and its kin).
    fn set(self, block: &mut DataArrays, value: Self::Value);
}

/// An integer's place: what `GetInteger` (0x00A5A220) reads, 0 past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Int(usize);
/// A float's place: what `GetFloat` (0x00A5A250) reads, 0.0 past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Float(usize);
/// A flag's place: what `GetFlag` (0x00A5A280) reads, the word itself, 0 past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flag(usize);
/// An object's place: what `GetObject` (0x00A5A2B0) reads, -1 past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Object(usize);
/// A string's place: what `GetString` (0x00A5A2E0) reads, the empty string past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text(usize);
/// A vector's place: what `GetVector` (0x00A59F10) reads, the zero vector past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vector(usize);
/// The objects from a place to the list's end, set one by one from it (an impact's ids struck).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectsFrom(usize);

impl Int {
    pub(crate) const fn at(index: usize) -> Self {
        Self(index)
    }
    /// Its index, for a test that builds a list whole around it.
    #[cfg(test)]
    pub(crate) const fn index(self) -> usize {
        self.0
    }
}
impl Float {
    pub(crate) const fn at(index: usize) -> Self {
        Self(index)
    }
}
impl Flag {
    pub(crate) const fn at(index: usize) -> Self {
        Self(index)
    }
    /// Its index, for a test that builds a list whole around it.
    #[cfg(test)]
    pub(crate) const fn index(self) -> usize {
        self.0
    }
}
impl Object {
    pub(crate) const fn at(index: usize) -> Self {
        Self(index)
    }
}
impl Text {
    pub(crate) const fn at(index: usize) -> Self {
        Self(index)
    }
}
impl Vector {
    pub(crate) const fn at(index: usize) -> Self {
        Self(index)
    }
}
impl ObjectsFrom {
    pub(crate) const fn at(index: usize) -> Self {
        Self(index)
    }
}

impl Slot for Int {
    type Value = i32;
    fn get(self, block: &DataArrays) -> i32 {
        block.0.ints.get(self.0).copied().unwrap_or(0)
    }
    fn set(self, block: &mut DataArrays, value: i32) {
        put(&mut block.0.ints, self.0, 0, value);
    }
}

impl Slot for Float {
    type Value = f32;
    fn get(self, block: &DataArrays) -> f32 {
        block.0.floats.get(self.0).copied().unwrap_or(0.0)
    }
    fn set(self, block: &mut DataArrays, value: f32) {
        block.set_float(self.0, value);
    }
}

impl Slot for Flag {
    type Value = i32;
    fn get(self, block: &DataArrays) -> i32 {
        block.0.flags.get(self.0).copied().unwrap_or(0)
    }
    fn set(self, block: &mut DataArrays, value: i32) {
        put(&mut block.0.flags, self.0, 0, value);
    }
}

/// `GetObject` (0x00A5A2B0) past the end of the list: -1.
const NO_OBJECT: u32 = u32::MAX;

impl Slot for Object {
    type Value = u32;
    fn get(self, block: &DataArrays) -> u32 {
        block.0.objects.get(self.0).copied().unwrap_or(NO_OBJECT)
    }
    fn set(self, block: &mut DataArrays, value: u32) {
        block.set_object(self.0, value);
    }
}

impl Slot for Text {
    type Value = String;
    fn get(self, block: &DataArrays) -> String {
        block.0.strings.get(self.0).cloned().unwrap_or_default()
    }
    fn set(self, block: &mut DataArrays, value: String) {
        put(&mut block.0.strings, self.0, String::new(), value);
    }
}

impl Slot for Vector {
    type Value = Vec3;
    fn get(self, block: &DataArrays) -> Vec3 {
        block.0.vectors.get(self.0).copied().unwrap_or(Vec3::ZERO)
    }
    fn set(self, block: &mut DataArrays, value: Vec3) {
        put(&mut block.0.vectors, self.0, Vec3::ZERO, value);
    }
}

impl Slot for ObjectsFrom {
    type Value = Vec<u32>;
    fn get(self, block: &DataArrays) -> Vec<u32> {
        block.0.objects.get(self.0..).map_or_default(<[u32]>::to_vec)
    }
    fn set(self, block: &mut DataArrays, value: Vec<u32>) {
        if value.is_empty() {
            return;
        }
        if self.0 == 0 && block.0.objects.len() <= value.len() {
            block.0.objects = value;
            return;
        }
        let end = self.0 + value.len();
        if block.0.objects.len() < end {
            block.0.objects.resize(end, 0);
        }
        block.0.objects[self.0..end].copy_from_slice(&value);
    }
}

impl DataArrays {
    /// The value at a declared place.
    pub fn get<S: Slot>(&self, slot: S) -> S::Value {
        slot.get(self)
    }
    /// The value put at a declared place, by the setters' rule.
    pub fn set<S: Slot>(&mut self, slot: S, value: S::Value) {
        slot.set(self, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_from_set_preserves_prefix_and_tail_and_grows_with_zeros() {
        let mut d = DataArrays::default();
        let slot0 = ObjectsFrom::at(0);
        d.set(slot0, vec![10, 20, 30]);
        assert_eq!(d.objects(), &[10, 20, 30]);

        // Overwriting a shorter prefix keeps trailing entries intact.
        d.set(slot0, vec![1, 2]);
        assert_eq!(d.objects(), &[1, 2, 30]);

        // Empty write leaves list unchanged.
        let slot5 = ObjectsFrom::at(5);
        d.set(slot5, Vec::new());
        assert_eq!(d.objects(), &[1, 2, 30]);

        // Write past end fills gap with 0.
        d.set(slot5, vec![50, 60]);
        assert_eq!(d.objects(), &[1, 2, 30, 0, 0, 50, 60]);
        assert_eq!(d.get(slot5), vec![50, 60]);
    }
}
