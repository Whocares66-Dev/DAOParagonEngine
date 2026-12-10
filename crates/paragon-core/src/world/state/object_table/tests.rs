use super::*;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;

/// An item as the template path makes it (`CreateFromTemplate`, items/inventory.rs): of type item, with its values,
/// held by `owner` (OBJECT_INVALID for none).
fn cc_item(w: &mut World, tag: &str, owner: u32) -> u32 {
    let id = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
    data.owner = owner;
    w.insert_part(id, data);
    id
}

/// `~CCItem` 0x00755F60: `AIMaster::ClearAILevel` (CALL 0x0075607A) takes an item a script gave a level off that
/// level's list, the others keeping their order.
#[test]
fn cc_item_destructor_0x00755f60_takes_the_item_off_its_ai_level_list() {
    let mut w = World::default();
    let ids: Vec<u32> = (0..3)
        .map(|i| cc_item(&mut w, &format!("i{i}"), OBJECT_INVALID))
        .collect();
    for &id in &ids {
        crate::ai::ai_level::set_ai_level(&mut w, id, 2);
    }
    assert_eq!(w.slice().list(2), ids.as_slice(), "fixture: listed");
    w.destroy(ids[1]);
    assert_eq!(w.slice().list(2), &[ids[0], ids[2]]);
}

/// `~CCItem` 0x00755F60: an item holding no level (-1) changes no list (`ClearAILevel` 0x0064B240 does nothing for
/// a level outside 0 to 4, 0x0064B24D).
#[test]
fn cc_item_destructor_0x00755f60_an_unlevelled_item_changes_no_list() {
    let mut w = World::default();
    let listed = cc_item(&mut w, "listed", OBJECT_INVALID);
    crate::ai::ai_level::set_ai_level(&mut w, listed, 0);
    let lists: Vec<Vec<u32>> = (0..5).map(|l| w.slice().list(l).to_vec()).collect();
    let plain = cc_item(&mut w, "plain", OBJECT_INVALID);
    w.destroy(plain);
    let after: Vec<Vec<u32>> = (0..5).map(|l| w.slice().list(l).to_vec()).collect();
    assert_eq!(after, lists);
}

/// `~CCItem` 0x00755F60: each rune in the item's slots (+0x4BC) is destroyed with it, in slot order (the loop
/// 0x00756016 to 0x00756059).
#[test]
fn cc_item_destructor_0x00755f60_destroys_its_runes_in_slot_order() {
    let mut w = World::default();
    let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
    let (a, b) = (
        cc_item(&mut w, "a", OBJECT_INVALID),
        cc_item(&mut w, "b", OBJECT_INVALID),
    );
    w.item_mut(sword).unwrap().runes = vec![b, a];
    w.forget_despawned();
    w.destroy(sword);
    assert!(w.get(a).is_none() && w.get(b).is_none());
    let despawned = w.despawned();
    let at = |id: u32| despawned.iter().position(|&d| d == id).unwrap();
    assert!(at(b) < at(a));
}

/// `~CCItem` 0x00755F60: a rune slot holding -1 is skipped (`CMP EAX,-1 / JZ` at 0x00756035), the runes after it
/// still destroyed.
#[test]
fn cc_item_destructor_0x00755f60_skips_an_empty_rune_slot() {
    let mut w = World::default();
    let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
    let rune = cc_item(&mut w, "rune", OBJECT_INVALID);
    let other = cc_item(&mut w, "other", OBJECT_INVALID);
    w.item_mut(sword).unwrap().runes = vec![OBJECT_INVALID, rune];
    w.forget_despawned();
    w.destroy(sword);
    assert!(w.get(rune).is_none());
    assert!(w.get(other).is_some());
    let mut gone = w.despawned();
    gone.sort_unstable();
    let mut want = vec![sword, rune];
    want.sort_unstable();
    assert_eq!(gone, want);
}

/// `~CCItem` 0x00755F60: a rune id naming no object is skipped (`GetItemById` null, `TEST EAX,EAX / JZ` at
/// 0x00756046).
#[test]
fn cc_item_destructor_0x00755f60_skips_a_rune_id_naming_nothing() {
    let mut w = World::default();
    let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
    let gone = cc_item(&mut w, "gone", OBJECT_INVALID);
    let rune = cc_item(&mut w, "rune", OBJECT_INVALID);
    w.destroy(gone);
    w.item_mut(sword).unwrap().runes = vec![gone, rune];
    w.forget_despawned();
    assert!(w.destroy(sword).is_some());
    assert!(w.get(rune).is_none());
    assert!(!w.despawned().contains(&gone));
}

/// `~CCItem` 0x00755F60: the item leaves the module's tag index (0x00600270, CALL 0x00755FEB): its tag finds
/// nothing.
#[test]
fn cc_item_destructor_0x00755f60_the_item_is_no_longer_found_by_tag() {
    let mut w = World::default();
    let item = cc_item(&mut w, "lonely_tag", OBJECT_INVALID);
    assert_eq!(w.by_tag("lonely_tag", 0), Some(item), "fixture: found");
    w.destroy(item);
    assert_eq!(w.by_tag("lonely_tag", 0), None);
}

/// `~CCItem` 0x00755F60: 0x00600270 removes the entry matching the item's id (0x00600332): the others of its tag
/// stay found, in their order.
#[test]
fn cc_item_destructor_0x00755f60_other_objects_of_its_tag_stay_found() {
    let mut w = World::default();
    let ids: Vec<u32> = (0..3).map(|_| cc_item(&mut w, "same", OBJECT_INVALID)).collect();
    let before = w.tagged("same");
    w.destroy(ids[1]);
    let want: Vec<u32> = before.into_iter().filter(|&i| i != ids[1]).collect();
    assert_eq!(w.tagged("same"), want);
}

/// `~CCItem` 0x00755F60 ends in `~CCObject` (0x0069A140, CALL 0x00756251): the item is gone and reported destroyed.
#[test]
fn cc_item_destructor_0x00755f60_the_item_is_gone_and_reported() {
    let mut w = World::default();
    let item = cc_item(&mut w, "x", OBJECT_INVALID);
    w.forget_despawned();
    assert!(w.destroy(item).is_some());
    assert!(w.get(item).is_none());
    assert_eq!(w.despawned(), [item]);
}

/// `~CCItem` 0x00755F60: a held item destroyed leaves its holder (the possessor link +0x4E8 `CCItem::GetArea`
/// 0x00753030 reads): out of the inventory and out of its slot.
#[test]
fn cc_item_destructor_0x00755f60_a_held_item_leaves_its_holder() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
    let packed = cc_item(&mut w, "packed", c);
    let worn = cc_item(&mut w, "worn", c);
    let kept = cc_item(&mut w, "kept", c);
    let o = w.holdings_mut(c).unwrap();
    o.inventory = vec![packed, kept];
    o.equipped.insert(crate::game::items::SLOT_MAIN, worn);
    w.destroy(packed);
    w.destroy(worn);
    let o = w.holdings(c).unwrap();
    assert_eq!(o.inventory, [kept]);
    assert!(!o.equipped.values().any(|&i| i == worn));
}

/// A caller: UseAbility's given object 1 is fetched with `GetItemById` alone (0x0074413A): any item that exists,
/// whoever holds it, is the one used; a creature's id gives none, with no fall back to the caster's backpack.
#[test]
fn get_item_by_id_0x005d5870_feeds_the_item_an_ability_is_used_from() {
    let mut w = World::default();
    let caster = w.add(ObjectType::Creature, "caster", "caster", OBJECT_INVALID, Vec3::ZERO);
    let other = w.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
    let held_elsewhere = cc_item(&mut w, "gen_im_potion", other);
    assert_eq!(
        crate::game::combat::ability::item_for_use(&w, caster, 1, "gen_im_potion", held_elsewhere),
        Some(held_elsewhere)
    );
    assert_eq!(
        crate::game::combat::ability::item_for_use(&w, caster, 1, "gen_im_potion", other),
        None
    );
}

/// The O(1) lookup index and ascending-order mirror stay in exact lockstep across pool 0/1/2 IDs, rekeys, and destroys.
#[test]
fn objects_dual_index_preserves_lookup_and_ascending_order_across_pools_and_rekey() {
    let mut w = World::default();
    let p2 = w.add_as(
        Some(0x8000_0010),
        ObjectType::Item,
        "p2",
        "",
        OBJECT_INVALID,
        Vec3::ZERO,
    );
    let p1 = w.add_as(
        Some(0x4000_0005),
        ObjectType::Item,
        "p1",
        "",
        OBJECT_INVALID,
        Vec3::ZERO,
    );
    let p0 = w.add_as(Some(42), ObjectType::Item, "p0", "", OBJECT_INVALID, Vec3::ZERO);

    assert_eq!(w.get(p0).map(|o| o.tag.as_str()), Some("p0"));
    assert_eq!(w.get(p1).map(|o| o.tag.as_str()), Some("p1"));
    assert_eq!(w.get(p2).map(|o| o.tag.as_str()), Some("p2"));

    let ordered = w.ids();
    assert!(ordered.windows(2).all(|pair| pair[0] < pair[1]));
    let from_iter: Vec<u32> = w.ecs().resource::<Objects>().iter().map(|(id, _)| id).collect();
    assert_eq!(from_iter, ordered);

    // Rekey pool-0 object to a higher pool-1 id and verify both old removal and new ascending order.
    let rekeyed = 0x4000_0099;
    w.rekey(p0, rekeyed);
    assert!(w.entity_of(p0).is_none());
    assert_eq!(w.get(rekeyed).map(|o| o.tag.as_str()), Some("p0"));
    let after_rekey = w.ids();
    assert!(!after_rekey.contains(&p0));
    assert!(after_rekey.contains(&rekeyed));
    assert!(after_rekey.windows(2).all(|pair| pair[0] < pair[1]));

    // Destroying removes from both fast lookup and ordered iteration.
    assert!(w.destroy(p1).is_some());
    assert!(w.entity_of(p1).is_none());
    assert!(!w.ids().contains(&p1));
    assert!(w.destroy(p1).is_none());
}

/// An object a load gives the save's id ([`World::rekey`], the hero and the party's pool) keeps its place on
/// `ClientAIMaster`'s list under the new id, in the list's order: its scene stays listed, so nothing lists it again, and
/// the client pass hands animation events only to the objects on the list (`ClientAIMaster::Update` 0x0064A2D0). Under
/// the old id, a hero made under another id than the save's raised no melee impact after the load (#595).
#[test]
fn rekey_keeps_the_object_on_the_client_masters_list_under_its_new_id() {
    let mut w = World::default();
    let before = w.add(ObjectType::Creature, "before", "before", OBJECT_INVALID, Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "hero", OBJECT_INVALID, Vec3::ZERO);
    let after = w.add(ObjectType::Creature, "after", "after", OBJECT_INVALID, Vec3::ZERO);
    assert!(
        w.visible_order().ends_with(&[before, hero, after]),
        "fixture: each listed as made"
    );
    let saved = after + 100;
    w.rekey(hero, saved);
    assert!(
        w.visible_order().ends_with(&[before, saved, after]),
        "{:?}",
        w.visible_order()
    );
    assert!(!w.visible_order().contains(&hero));
    assert!(w.model_state(saved).is_some_and(|m| m.scene.listed()));
}

/// A hero rekeyed to a save's id still receives animation clip events through `hand_out_clip_events` instead of having
/// them dropped untaken because `visible_order()` kept the stale pre-load id (#595).
#[test]
fn rekeyed_hero_receives_clip_events_in_client_pass() {
    use crate::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, ClipEvents, hand_out_clip_events};
    use crate::game::Game;
    use crate::scripting::commands::Functions;
    use std::sync::Arc;

    #[derive(Default)]
    struct SeenBlend(Vec<(u32, String)>);
    impl ClipEventBody for SeenBlend {
        fn show_node(&mut self, _: u32, _: &str, _: bool) {}
        fn set_head_node(&mut self, _: u32, _: &str, _: bool) -> bool {
            false
        }
        fn evade(&mut self, _: u32, _: u32) {}
        fn movement_animation_hears(&mut self, _: &ClipEvent) {}
        fn blend_start(&mut self, object: u32, clip: &str) {
            self.0.push((object, clip.to_owned()));
        }
        fn say(&mut self, _: String) {}
    }

    let mut w = World::default();
    let old_hero = w.hero();
    let saved_hero = old_hero + 130;
    w.rekey(old_hero, saved_hero);
    w.ecs_mut().resource_mut::<ClipEvents>().raise(ClipEvent {
        owner: saved_hero,
        kind: ClipEventKind::BlendStart,
        clip: Arc::from("mh_c.ua_atk_v1.ani"),
        text: Arc::from(""),
    });
    let mut seen = SeenBlend::default();
    let mut f = Functions::new(Game::new(&mut w, None, None));
    hand_out_clip_events(&mut f, &mut seen);
    assert_eq!(seen.0, vec![(saved_hero, "mh_c.ua_atk_v1.ani".to_owned())]);
}

/// Every object-id index kept on `World` follows `World::rekey`: `SceneCreatures` (both area key and sorted creature
/// lists), `Area` waiting lists and creature tree, `Selection::input_group_refreshes`, `PartyData` maps/records, and
/// `ModuleLists::stage_area`.
#[test]
fn rekey_updates_scene_creatures_area_waiting_and_party_state() {
    use crate::game::party::approval::ApprovalRecord;
    use crate::game::party::selection::take_input_group_refreshes;
    use crate::game::party::stored_items::StoredItem;
    use crate::world::area::creature_tree::{CreatureTree, rebuild_creature_trees};
    use crate::world::rooms::RoomMask;

    fn tree_has(tree: &CreatureTree, target: u32) -> bool {
        match tree {
            CreatureTree::Leaf { creature, .. } => *creature == Some(target),
            CreatureTree::Branch { left, right, .. } => tree_has(left, target) || tree_has(right, target),
        }
    }

    let mut w = World::default();
    let old_hero = w.hero();
    // `World::install` queued `old_hero` into `input_group_refreshes` and `SceneCreatures`.
    let saved_hero = old_hero + 200;
    w.party_state_mut().approval.push(ApprovalRecord {
        follower: old_hero,
        approval: 25,
        description: None,
    });
    w.party_state_mut().on_screen.insert(old_hero);
    w.party_state_mut().money_changed.insert(old_hero);
    w.party_state_mut().stored_items.insert(
        999,
        StoredItem {
            owner: old_hero,
            slot: 1,
            weapon_set: 0,
        },
    );
    w.rekey(old_hero, saved_hero);
    assert_eq!(take_input_group_refreshes(&mut w), vec![saved_hero]);
    assert!(w.scene_creatures().of(OBJECT_INVALID).contains(&saved_hero));
    assert!(!w.scene_creatures().of(OBJECT_INVALID).contains(&old_hero));
    assert_eq!(w.party_state().approval[0].follower, saved_hero);
    assert!(w.party_state().on_screen.contains(&saved_hero));
    assert!(w.party_state().money_changed.contains(&saved_hero));
    assert_eq!(w.party_state().stored_items[&999].owner, saved_hero);

    // Area + creature in an area: SceneCreatures sorted order, waiting list, creature tree, and stage_area.
    let area = w.add(ObjectType::Area, "ar", "ar", OBJECT_INVALID, Vec3::ZERO);
    let c_low = w.add(ObjectType::Creature, "c1", "c1", area, Vec3::new(1.0, 0.0, 0.0));
    let c_high = w.add(ObjectType::Creature, "c2", "c2", area, Vec3::new(5.0, 0.0, 0.0));
    w.put_in_area(saved_hero, area);
    rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
    let waiting = w.add_waiting(None, ObjectType::Creature, "wait", "wait", area, Vec3::ZERO);
    w.module_lists_mut().stage_area = Some(area);

    // Rekey `c_high` to an id below `c_low` (2) is invalid, so rekey `c_low` above `c_high` to test re-sorting.
    let c_rekeyed = c_high + 50;
    w.rekey(c_low, c_rekeyed);
    let scene_list = w.scene_creatures().of(area);
    assert!(scene_list.windows(2).all(|p| p[0] < p[1]), "{scene_list:?}");
    assert!(scene_list.contains(&c_rekeyed));
    assert!(!scene_list.contains(&c_low));
    let tree = w.area_lists(area).and_then(|a| a.tree.as_ref()).expect("tree built");
    assert!(tree_has(tree, c_rekeyed));
    assert!(!tree_has(tree, c_low));

    let waiting_rekeyed = c_rekeyed + 1;
    w.rekey(waiting, waiting_rekeyed);
    assert!(w.is_waiting(waiting_rekeyed));
    assert!(!w.is_waiting(waiting));

    let area_rekeyed = waiting_rekeyed + 1;
    w.rekey(area, area_rekeyed);
    assert_eq!(w.module_lists().stage_area, Some(area_rekeyed));
    assert!(w.scene_creatures().of(area).is_empty());
    assert!(w.scene_creatures().of(area_rekeyed).contains(&c_rekeyed));
}
