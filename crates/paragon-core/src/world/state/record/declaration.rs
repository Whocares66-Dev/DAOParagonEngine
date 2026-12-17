use super::{Sink, Source, Value, Width};

/// How a field is read and stored, by its kind: a getter and a store, each a plain function of the record.
pub enum Kind<R: 'static> {
    Flag(fn(&R) -> bool, fn(&mut R, bool)),
    Int(fn(&R) -> i32, fn(&mut R, i32)),
    Float(fn(&R) -> f32, fn(&mut R, f32)),
    Object(fn(&R) -> Option<u32>, fn(&mut R, Option<u32>)),
    MaybeInt(fn(&R) -> Option<i32>, fn(&mut R, Option<i32>)),
    MaybeFlag(fn(&R) -> Option<bool>, fn(&mut R, Option<bool>)),
    Text(fn(&R) -> String, fn(&mut R, String)),
    /// A talk-table string: its value, a store of one part by its name, and a store of it whole.
    Tlk(
        fn(&R) -> crate::world::state::object::TlkString,
        fn(&mut R, &str, Value) -> bool,
        fn(&mut R, crate::world::state::object::TlkString),
    ),
    /// A held record: the walkers over it.
    Record(Nested<R>),
}

/// The walkers over a record held inside another, each through the held record's own declaration.
pub struct Nested<R: 'static> {
    pub view: fn(&R) -> Vec<(&'static str, Value)>,
    pub set: fn(&mut R, &str, Value) -> bool,
    pub read_template: fn(&mut R, &dyn Source),
    pub read_save: fn(&mut R, &dyn Source),
    pub write_save: fn(&R, &mut dyn Sink),
}

/// One field of a record: its name (the struct's own), its kind, its labels and widths, and whether the class's load
/// hands it to a setter.
pub struct Field<R: 'static> {
    pub name: &'static str,
    pub kind: Kind<R>,
    pub template: Option<(&'static str, Width)>,
    pub save: Option<(u32, Width)>,
    pub setter: bool,
}

/// A record: a struct whose fields its [`record!`](crate::record) block declares.
pub trait Record: Sized + 'static {
    /// The record's fields, in the order of its declaration.
    const FIELDS: &'static [Field<Self>];
}

/// A record's declaration: `record! { Name { field: Kind, template "Label" Width, save LABEL Width, setter HANDLE; ...
/// } }`, a line a field, each part after the kind left out where the field has none. The kind is one of `Flag`, `Int`,
/// `Float`, `Object`, `MaybeInt`, `MaybeFlag`, `Text`, `Tlk` (a talk-table string) or `Record` (a held record that has
/// its own block); a `save` label is a constant of [`crate::save::labels`] by its name; a width is a
/// [`Width`](crate::world::state::record::Width). It makes the record's [`Record::FIELDS`] and a
/// [`Handle`](crate::world::state::record::Handle) constant for each `setter`. `record! { foreign Name { field: Kind;
/// ... } }` declares a struct of another crate, with no labels and no setters.
#[macro_export]
macro_rules! record {
    (foreign $name:ident { $($field:ident : $kind:ident;)* }) => {
        impl $crate::world::state::record::Record for $name {
            const FIELDS: &'static [$crate::world::state::record::Field<Self>] = &[
                $($crate::world::state::record::Field {
                    name: stringify!($field),
                    kind: $crate::record!(@kind $name, $field, $kind),
                    template: None,
                    save: None,
                    setter: false,
                },)*
            ];
        }
    };
    ($name:ident { $(
        $field:ident : $kind:ident
        $(, template $tl:literal $tw:ident)?
        $(, save $sl:ident $sw:ident)?
        $(, setter $h:ident)?
    ;)* }) => {
        impl $crate::world::state::record::Record for $name {
            const FIELDS: &'static [$crate::world::state::record::Field<Self>] = &[
                $($crate::world::state::record::Field {
                    name: stringify!($field),
                    kind: $crate::record!(@kind $name, $field, $kind),
                    template: $crate::record!(@template $($tl $tw)?),
                    save: $crate::record!(@save $($sl $sw)?),
                    setter: $crate::record!(@setter $($h)?),
                },)*
            ];
        }
        impl $name {
            $($crate::record!(@handle [$($h)?] $kind [$($tl $tw)?] [$($sl $sw)?]);)*
        }
    };
    (@template) => { None };
    (@template $tl:literal $tw:ident) => { Some(($tl, $crate::world::state::record::Width::$tw)) };
    (@save) => { None };
    (@save $sl:ident $sw:ident) => {
        Some(($crate::save::labels::$sl, $crate::world::state::record::Width::$sw))
    };
    (@setter) => { false };
    (@setter $h:ident) => { true };
    (@handle [] $kind:ident [$($t:tt)*] [$($s:tt)*]) => {};
    (@handle [$h:ident] $kind:ident [$($t:tt)*] [$($s:tt)*]) => {
        /// The field's handle, for the class's code that reads it alone.
        pub const $h: $crate::world::state::record::Handle<$crate::record!(@type $kind)> =
            $crate::world::state::record::Handle::new($crate::record!(@template $($t)*), $crate::record!(@save $($s)*));
    };
    (@type Flag) => { bool };
    (@type Int) => { i32 };
    (@type Float) => { f32 };
    (@type Object) => { Option<u32> };
    (@type Text) => { String };
    (@type Tlk) => { $crate::world::state::object::TlkString };
    (@kind $name:ident, $field:ident, Flag) => {
        $crate::world::state::record::Kind::Flag(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Int) => {
        $crate::world::state::record::Kind::Int(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Float) => {
        $crate::world::state::record::Kind::Float(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Object) => {
        $crate::world::state::record::Kind::Object(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, MaybeInt) => {
        $crate::world::state::record::Kind::MaybeInt(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, MaybeFlag) => {
        $crate::world::state::record::Kind::MaybeFlag(|r: &$name| r.$field, |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Text) => {
        $crate::world::state::record::Kind::Text(|r: &$name| r.$field.clone(), |r: &mut $name, v| r.$field = v)
    };
    (@kind $name:ident, $field:ident, Tlk) => {
        $crate::world::state::record::Kind::Tlk(
            |r: &$name| r.$field.clone(),
            |r: &mut $name, part, v| r.$field.set(part, v),
            |r: &mut $name, v| r.$field = v,
        )
    };
    (@kind $name:ident, $field:ident, Record) => {
        $crate::world::state::record::Kind::Record($crate::world::state::record::Nested {
            view: |r: &$name| $crate::world::state::record::view(&r.$field),
            set: |r: &mut $name, path, v| $crate::world::state::record::set(&mut r.$field, path, v),
            read_template: |r: &mut $name, s| $crate::world::state::record::read_template(&mut r.$field, s),
            read_save: |r: &mut $name, s| $crate::world::state::record::read_save(&mut r.$field, s),
            write_save: |r: &$name, s| $crate::world::state::record::write_save(&r.$field, s),
        })
    };
}
