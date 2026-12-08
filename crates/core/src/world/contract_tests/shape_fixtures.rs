//! Shape searches and their target filters.

use super::creation_fixtures::{CREATURE_BIT, PLACEABLE_BIT};
use super::{call, creature, object_of, text};
use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::world::World;

/// script.ldf's `SHAPE_SPHERE` and `SHAPE_CONE`, the shapes `FilterOrGetObjectsInShape` (0x00670EB0) measures.
pub(super) const SHAPE_SPHERE: i32 = 1;

pub(super) const SHAPE_CONE: i32 = 2;

/// script.ldf's `OBJECT_TYPE_ITEM` bit ([`ObjectType::bit`]).
pub(super) const ITEM_BIT: i32 = 64;

/// The arguments of GetObjectsInShape (and of FilterObjectsInShape after its array): the type mask (`OBJECT_TYPE_*`
/// bits), the shape (`SHAPE_*`), the location, fA, fB, fC and bExcludeDead.
pub(super) struct Shape {
    pub(super) mask: i32,
    pub(super) shape: i32,
    pub(super) at: Location,
    pub(super) a: f32,
    pub(super) b: f32,
    pub(super) c: f32,
    pub(super) exclude_dead: bool,
}

/// Which way a location's cone bears: along the vector of a location made from a facing (`Vector3::FromAngle`
/// 0x004EAE30), or along an orientation vector it holds as given.
#[derive(Clone, Copy, Debug)]
pub(super) enum Along {
    Facing(f32),
    Vector(Vec3),
}

/// A sphere of radius `radius` about `centre` in `area`, of placeables, creatures and items, fC 0, the dead kept.
pub(super) fn sphere(area: u32, centre: Vec3, radius: f32) -> Shape {
    Shape {
        mask: PLACEABLE_BIT | CREATURE_BIT | ITEM_BIT,
        shape: SHAPE_SPHERE,
        at: Location {
            area,
            position: centre,
            facing: 0.0,
            orientation: None,
        },
        a: radius,
        b: 0.0,
        c: 0.0,
        exclude_dead: false,
    }
}

/// A cone `width` degrees wide and `length` long from `apex` in `area`, bearing `along`, of placeables and creatures,
/// fC 0, the dead kept.
pub(super) fn cone(area: u32, apex: Vec3, along: Along, width: f32, length: f32) -> Shape {
    let (facing, orientation) = match along {
        Along::Facing(f) => (f, None),
        Along::Vector(v) => (0.0, Some(v)),
    };
    Shape {
        mask: PLACEABLE_BIT | CREATURE_BIT,
        shape: SHAPE_CONE,
        at: Location {
            area,
            position: apex,
            facing,
            orientation,
        },
        a: width,
        b: length,
        c: 0.0,
        exclude_dead: false,
    }
}

/// apr_base's PerSpace by appearance row, as a test's tables give it (`CCCreature::PersonalSpace` 0x006A21A0 reads it):
/// the personal spaces [`spaced`] creatures take.
pub(super) static SPACES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[],
    floats: &[
        (crate::TABLE_APPEARANCE, "PerSpace", 1, 0.1),
        (crate::TABLE_APPEARANCE, "PerSpace", 2, 0.2),
        (crate::TABLE_APPEARANCE, "PerSpace", 3, 0.35),
        (crate::TABLE_APPEARANCE, "PerSpace", 4, 0.5),
        (crate::TABLE_APPEARANCE, "PerSpace", 5, 1.0),
        (crate::TABLE_APPEARANCE, "PerSpace", 6, f32::NAN),
    ],
    strings: &[],
};

/// An active creature at `at` in `area` whose appearance's PerSpace in [`SPACES`] is `space` (a NaN for the NaN row).
pub(super) fn spaced(w: &mut World, area: u32, at: Vec3, space: f32) -> u32 {
    let row = SPACES
        .floats
        .iter()
        .find(|cell| cell.3 == space || (cell.3.is_nan() && space.is_nan()))
        .map(|cell| cell.2)
        .expect("a PerSpace row of that space");
    let c = creature(w, area, "spaced", at);
    w.model_state_mut(c).expect("the creature just made").appearance = row;
    c
}

/// A placeable's health as SetPlaceableHealth (command 234) leaves it.
pub(super) fn placeable_health(w: &mut World, p: u32, health: i32) {
    let module = w.module();
    call(
        w,
        module,
        crate::scripting::commands::names::SET_PLACEABLE_HEALTH,
        &[O(p), I(health)],
    );
}

/// GetObjectsInShape (command 673), or FilterObjectsInShape (197) over `among`, run by the module with [`SPACES`] read:
/// the ids of the object array it answers (any other answer fails the test).
pub(super) fn in_shape_asked(w: &mut World, among: Option<&[u32]>, shape: &Shape) -> Vec<u32> {
    use crate::scripting::commands::names::{FILTER_OBJECTS_IN_SHAPE, GET_OBJECTS_IN_SHAPE};
    let location = crate::game::commands::script_commands::location_value(shape.at);
    let mut cells: Vec<Value> = Vec::new();
    if let Some(ids) = among {
        cells.push(Value::array(
            crate::scripting::value::OBJECTS,
            ids.iter().map(|&i| O(i)).collect(),
        ));
    }
    cells.extend([
        I(shape.mask),
        I(shape.shape),
        location,
        F(shape.a),
        F(shape.b),
        F(shape.c),
        I(i32::from(shape.exclude_dead)),
    ]);
    let command = if among.is_some() {
        FILTER_OBJECTS_IN_SHAPE
    } else {
        GET_OBJECTS_IN_SHAPE
    };
    let module = w.module();
    let (ran, stack) =
        crate::test_support::call_with_data(w, Some(&SPACES), module, command, &cells, cells.len() as u8);
    ran.expect("the shape's command runs");
    match stack.as_slice() {
        [Value::Array(kind, ids)] if *kind == crate::scripting::value::OBJECTS => {
            ids.to_vec().iter().filter_map(Value::object).collect()
        }
        other => panic!("not an object array: {other:?}"),
    }
}

/// The script's UT_GetNearestObjectByTag(reference, tag, include_self) (command 360) run by the hero, `include_self`
/// the int a script passes: the object it answers.
pub(super) fn nearest_by_tag_from(w: &mut World, reference: u32, tag: &str, include_self: i32) -> u32 {
    let hero = w.hero();
    let args = [O(reference), text(tag), I(include_self)];
    object_of(
        &call(
            w,
            hero,
            crate::scripting::commands::names::UT_GET_NEAREST_OBJECT_BY_TAG,
            &args,
        )[0],
    )
}
