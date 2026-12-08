use super::text;

use crate::math::Vec3;
use crate::scripting::commands::names::{GET_NAME, SET_NAME};
use crate::scripting::value::Value;
use crate::scripting::value::Value::Object as O;
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::objects::script_commands::DOG_TAG;
use crate::world::state::object::ObjectType;

/// SetName (0x0066BA00): its call, the object then the name as the script gives them (StackPopObject at 0x0066BA53,
/// StackPopString at 0x0066BA7A).
fn set_name(w: &mut World, o: u32, name: &str) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, SET_NAME, &[O(o), text(name)])
}

/// The object's name as SetName left it (`LocString::SetText` 0x004D1BB0, its plain text).
fn name_of(w: &World, o: u32) -> Option<&str> {
    w.get(o).and_then(|o| o.name.text.as_deref())
}

/// 0x0066BA53 then 0x0066BA7A: the object first, the name second; the name becomes the object's plain text
/// (`LocString::SetText` at 0x0066BAF4), which GetName answers. The handler answers 0 with nothing pushed
/// (0x0066BB0F).
#[test]
fn set_name_0x0066ba00_pops_the_object_then_the_name_and_names_it() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(set_name(&mut w, c, "Alistair"), []);
    assert_eq!(name_of(&w, c), Some("Alistair"));
    let hero = w.hero();
    assert_eq!(call(&mut w, hero, GET_NAME, &[O(c)]), [text("Alistair")]);
    set_name(&mut w, c, "Loghain");
    assert_eq!(name_of(&w, c), Some("Loghain"));
}

/// `GetObjectById` (0x005D5BE0, at 0x0066BAA2) answers null for an area, the module, the party and an id of
/// nothing: the `JZ` at 0x0066BAAB names none of them, an area tagged as the dog not giving the party its dog's
/// name either.
#[test]
fn set_name_0x0066ba00_names_no_area_module_party_or_missing_id() {
    let (mut w, _) = world();
    let tagged_area = w.add(ObjectType::Area, DOG_TAG, DOG_TAG, w.module(), Vec3::ZERO);
    for o in [tagged_area, w.module(), w.party()] {
        set_name(&mut w, o, "Barkspawn");
        assert_eq!(name_of(&w, o), None, "{o}");
    }
    set_name(&mut w, 0x7FFF_0000, "Barkspawn");
    assert_eq!(w.party_state().names.dog, "");
}

/// 0x0066BAB8: the tag compared, with case, against "gen00fl_dog" (0x00B05EF8); equal, the party's dog name
/// (+0x48C) is the name too (0x0066BADB), and the object is named all the same (0x0066BAF4).
#[test]
fn set_name_0x0066ba00_the_dog_names_the_party_dog_and_itself() {
    let (mut w, area) = world();
    let dog = w.add(ObjectType::Creature, DOG_TAG, "c", area, Vec3::ZERO);
    set_name(&mut w, dog, "Barkspawn");
    assert_eq!(w.party_state().names.dog, "Barkspawn");
    assert_eq!(name_of(&w, dog), Some("Barkspawn"));
}

/// 0x0066BABF: any other tag, one differing only in case too, skips the party: its dog name is kept, the object
/// named.
#[test]
fn set_name_0x0066ba00_another_tag_leaves_the_party_dog_name() {
    let (mut w, area) = world();
    w.party_state_mut().names.dog = "Hound".into();
    let other = creature(&mut w, area, 0, Vec3::ZERO);
    let upper = w.add(ObjectType::Creature, "GEN00FL_DOG", "c", area, Vec3::ZERO);
    for o in [other, upper] {
        set_name(&mut w, o, "Rex");
        assert_eq!(name_of(&w, o), Some("Rex"));
    }
    assert_eq!(w.party_state().names.dog, "Hound");
}
