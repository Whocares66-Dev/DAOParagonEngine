//! The contracts of the sweep-2 batch s2c: `ScriptCommand::REMOVEEFFECTSBYPARAMETERS` 0x00673940,
//! `CCObject::OnAnimEventVFXInstant` 0x00696DE0, `CCCreature::HandleMessage_AcquireAllItemsMessage` 0x006A1FD0 and
//! `CCCreature::CountItemsByTag` 0x006A2EA0.

mod common;

use common::{call, creature, world};
use paragon_core::Value::{Int as I, Object as O, String as S};
use paragon_core::script_commands::{COUNT_ITEMS_BY_TAG, REMOVE_EFFECTS_BY_PARAMETERS};
use paragon_core::{
    AoeData, EffectData, Functions, ItemData, ItemTemplate, OBJECT_INVALID, ObjectType, acquire_all_items,
};

/// The command's creator argument of -1 (`CMP EAX,-1` at 0x00673A5C) is the only one that adds no `CreatorIs`.
const NO_CREATOR: u32 = u32::MAX;

fn effect(id: i32, creator: u32) -> EffectData {
    EffectData {
        id,
        kind: 1013,
        duration_type: 3,
        creator,
        ..EffectData::default()
    }
}

fn ids(w: &paragon_core::World, o: u32) -> Vec<i32> {
    w.get(o).unwrap().effects.iter().map(|e| e.id).collect()
}

/// 0x00673A5C: a creator of -1 matches any effect, and OBJECT_INVALID is -1 (0x00A301B0 case 4: CONST 1 pushes -1), which the
/// game's scripts pass 38 times to mean any creator; another creator is a `CreatorIs`.
#[test]
fn remove_effects_by_parameters_0x00673940_skips_the_creator_filter_only_for_minus_one() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    /// Fixture: the id of the effect the creature made.
    const BY_C: i32 = 1;
    /// Fixture: the id of the effect with no creator.
    const BY_NONE: i32 = 2;
    w.get_mut(c).unwrap().effects = vec![effect(BY_C, c), effect(BY_NONE, OBJECT_INVALID)];
    call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(0), I(0), O(c)]);
    assert_eq!(
        ids(&w, c),
        [BY_NONE],
        "only the effect whose creator is the one given goes"
    );
    assert_eq!(OBJECT_INVALID, NO_CREATOR);
    w.get_mut(c).unwrap().effects = vec![effect(BY_C, c), effect(BY_NONE, OBJECT_INVALID)];
    call(
        &mut w,
        c,
        REMOVE_EFFECTS_BY_PARAMETERS,
        &[O(c), I(0), I(0), O(NO_CREATOR)],
    );
    assert!(ids(&w, c).is_empty());
}

/// 0x00696E9D: an instant visual raised on an area of effect has that area's creator for its creator.
#[test]
fn on_anim_event_vfx_instant_0x00696de0_gives_an_area_of_effect_its_creator() {
    let (mut w, area) = world();
    let owner = creature(&mut w, area, 0, [0.0; 3]);
    let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, [0.0; 3]);
    w.get_mut(aoe).unwrap().aoe = Some(AoeData {
        creator: owner,
        ..AoeData::default()
    });
    Functions::new(&mut w).anim_event_vfx_instant(aoe, "7", true);
    assert_eq!(w.instant_visuals.len(), 1);
    assert_eq!(w.instant_visuals[0].1.creator, owner);
}

/// 0x006A205B: a container or receiver that holds no items is a failed move, so the overlay flashes.
#[test]
fn acquire_all_items_0x006a1fd0_flashes_for_a_missing_possessor() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let waypoint = w.add(ObjectType::Waypoint, "d", "d", area, [0.0; 3]);
    let loot = acquire_all_items(&mut Functions::new(&mut w), c, waypoint);
    assert!(loot.failed);
    assert!(loot.moved.is_empty());
}

/// 0x006A2EB7: the tag is matched exactly, by `std::operator==`.
#[test]
fn count_items_by_tag_0x006a2ea0_matches_the_tag_exactly() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let item = w.add(ObjectType::Item, "Foo", "foo", c, [0.0; 3]);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.owner = c;
    w.get_mut(item).unwrap().item = Some(data);
    let pack = w.pack_of(c);
    w.get_mut(pack).unwrap().inventory.push(item);
    assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("Foo".into())]), [I(1)]);
    assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("foo".into())]), [I(0)]);
}
