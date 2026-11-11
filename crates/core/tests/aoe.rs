//! An area of effect and the creatures in it: what a creature's placing does to the areas of effect attached to it
//! (`CCCreature::ReattachAreasOfEffect` 0x006B3070).

mod common;

use common::{creature, set_health, world};
use paragon_core::{AoeData, Functions, ObjectType, World};

/// An owner at the origin with a spherical area of effect of its own attached at `[0, 0, 0]`, the owner then standing at 10.
fn owner_with_area_of_effect() -> (World, u32, u32) {
    let (mut w, area) = world();
    let owner = creature(&mut w, area, 0, [0.0; 3]);
    set_health(&mut w, owner, 10.0);
    let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, [0.0; 3]);
    w.get_mut(aoe).unwrap().aoe = Some(AoeData {
        shape: b'S',
        radius: 3.0,
        owner,
        ..AoeData::default()
    });
    w.get_mut(owner).unwrap().position = [10.0, 0.0, 0.0];
    (w, owner, aoe)
}

/// 0x006B3070: the attached areas of effect are carried to the creature's place only for a creature that is active (slot 0x6C,
/// 0x006B3114) and alive (slot 0x1D0, 0x006B3131); an inactive or dead one's stay where they were.
#[test]
fn reattach_areas_of_effect_0x006b3070_carries_only_for_an_active_living_creature() {
    let (mut w, owner, aoe) = owner_with_area_of_effect();
    w.get_mut(owner).unwrap().active = false;
    Functions::new(&mut w).carry_attached(owner);
    assert_eq!(w.get(aoe).unwrap().position, [0.0; 3], "inactive");
    w.get_mut(owner).unwrap().active = true;
    set_health(&mut w, owner, 0.0);
    Functions::new(&mut w).carry_attached(owner);
    assert_eq!(w.get(aoe).unwrap().position, [0.0; 3], "dead");
    set_health(&mut w, owner, 10.0);
    Functions::new(&mut w).carry_attached(owner);
    assert_eq!(w.get(aoe).unwrap().position, [10.0, 0.0, 0.0]);
}
