use crate::math::Vec3;
use crate::scripting::commands::names::GET_MELEE_RING_POSITION;
use crate::scripting::commands::world::locations::tests::{BENEATH, run_over};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// A host whose appearance table gives every row the `MeleeRingOffset` `.0` and lacks every other column and table.
struct RingOffset(f32);

impl Data for RingOffset {
    fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        (column == "MeleeRingOffset").then_some(self.0)
    }
}

/// GetMeleeRingPosition (0x0066CAC0) of `o` and `ring`, the object then the index as the script gives them
/// (StackPopObject at 0x0066CADC, StackPopInteger at 0x0066CB03), over `host`: the stack it leaves, one vector
/// (StackPushVector at 0x0066CB7D on both paths) above [`BENEATH`].
fn ring_position(w: &mut World, o: u32, ring: i32, host: Option<&dyn Data>) -> Vec<Value> {
    let ran = run_over(w, GET_MELEE_RING_POSITION, 2, &[O(o), I(ring)], host);
    assert!(ran.ok(), "{:?}", ran.result);
    ran.stack
}

fn floats(v: Vec3) -> Vec<Value> {
    vec![I(BENEATH), F(v.x), F(v.y), F(v.z)]
}

/// 0x0066CADC then 0x0066CB03: the object is the cell on top, the index under it; the creature's ring 0 is
/// answered.
#[test]
fn get_melee_ring_position_0x0066cac0_pops_the_object_then_the_index() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
    // The rings its load builds (`CreateMeleeRings` 0x006AC2A0): the read builds none.
    crate::game::combat::melee_ring::create_melee_rings(&mut w, &crate::game::NoTables, c);
    assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(1.0, 2.0, 3.0)));
}

/// `MeleeRings::At` (0x007CCC30, at 0x0066CB4F): ring 0's centre, its position plus its offset (the clamped
/// `MeleeRingOffset` times the share at 0x00B0F500) along its orientation.
#[test]
fn get_melee_ring_position_0x0066cac0_answers_the_rings_centre() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
    w.place_mut(c).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    let host = RingOffset(0.5);
    // The rings its load builds (`CreateMeleeRings` 0x006AC2A0) over the appearance's offset: the read builds none.
    crate::game::combat::melee_ring::create_melee_rings(&mut w, &host, c);
    let offset = 0.5 * crate::game::combat::melee_ring::OFFSET_SHARE;
    assert_eq!(
        ring_position(&mut w, c, 0, Some(&host)),
        floats(Vec3::new(1.0, 2.0 + offset, 3.0))
    );
}

/// 0x0066CB54..0x0066CB61 read the ring's stored centre (its +0..+8), which only `UpdateMeleeRingCentre`
/// (0x006A3060) writes: a creature moved since keeps the centre last made, until it is made again.
#[test]
fn get_melee_ring_position_0x0066cac0_answers_the_centre_last_made() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
    crate::game::combat::melee_ring::create_melee_rings(&mut w, &crate::game::NoTables, c);
    w.place_mut(c).unwrap().position = Vec3::new(7.0, 8.0, 9.0);
    assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(1.0, 2.0, 3.0)));
    crate::game::combat::melee_ring::update_melee_ring_centre(&mut w, c);
    assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(7.0, 8.0, 9.0)));
}

/// The `JNC` at 0x0066CB4C: an index not below the ring count, compared unsigned, gives (0, 0, 0); -1 too.
#[test]
fn get_melee_ring_position_0x0066cac0_an_index_past_the_rings_is_zero() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
    for ring in [1, 2, 5, -1, i32::MIN] {
        assert_eq!(ring_position(&mut w, c, ring, None), floats(Vec3::ZERO), "{ring}");
    }
}

/// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066CB2C: a placeable, an area, the module, the party and an
/// id of nothing give (0, 0, 0).
#[test]
fn get_melee_ring_position_0x0066cac0_anything_not_a_creature_is_zero() {
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(4.0, 5.0, 6.0));
    for o in [p, area, w.module(), w.party(), 0x7FFF_0000, OBJECT_INVALID] {
        assert_eq!(ring_position(&mut w, o, 0, None), floats(Vec3::ZERO), "{o}");
    }
}
