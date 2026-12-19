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

/// CCObject::CCObject (0x00699670) sets the initial state used by AI, rendering and interaction.
/// The template reader supplies ItemData later.
#[test]
fn a_new_item_has_the_object_defaults_before_its_template_is_read() {
    use crate::math::Quat;

    let mut w = World::default();
    let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "", area, Vec3::ZERO);
    let place = w.place(item).unwrap();
    assert_eq!((place.area, place.position), (area, Vec3::ZERO));
    assert_eq!(place.orientation, Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(place.rotation, Quat::IDENTITY);
    assert!(!place.placement.manual);
    assert_eq!(place.interaction_radius, 0.0);

    let model = w.model_state(item).unwrap();
    assert_eq!(
        (model.lod_class, model.saved_model_level, model.fade_scale),
        (2, -1, 1.0)
    );
    assert!(model.shown_automatic && !model.shown_in_room && !model.highlighted);
    assert_eq!((model.unavailable_levels, model.saved_unavailable_levels), (0, 0));

    let activity = w.activity(item).unwrap();
    assert!(activity.is_active() && !activity.destroy_pending);
    assert_eq!((activity.ai_level.level, activity.ai_level.lock), (-1, false));
    assert_eq!(activity.timer.step_ms(), 0);
    let standing = w.standing(item).unwrap();
    assert_eq!(
        (
            standing.allegiance.group,
            standing.allegiance.team,
            standing.allegiance.original_team
        ),
        (-1, -1, -1)
    );
    assert!(standing.removal.destroyable && standing.interaction.interactive);
    assert!(!standing.map_marker.map_note_visible && !standing.map_marker.plot_giver);
    assert!(!standing.protection.plot && standing.protection.immortal == 0);
    assert!(w.effects(item).unwrap().with_invalid().is_empty());
    assert!(w.item(item).is_none());
}

/// The host installs a campaign built in a separate world. Drawing and script queries must find
/// the loaded values on the item's new entity, and lose them all when the item is destroyed.
#[test]
fn an_item_brings_its_loaded_state_into_the_host_and_loses_it_on_destruction() {
    use crate::game::effects::EffectData;

    let mut made = World::default();
    let hero = made.hero();
    let item = cc_item(&mut made, "item", hero);
    let at = Vec3::new(3.0, -4.0, 5.0);
    made.move_place(item, Some(at), None);
    made.model_state_mut(item).unwrap().appearance = 7;
    crate::ai::ai_level::set_ai_level(&mut made, item, 2);
    made.activity_mut(item).unwrap().active = false;
    let standing = made.standing_mut(item).unwrap();
    standing.protection.plot = true;
    standing.allegiance.team = 4;
    made.effects_mut(item).unwrap().with_invalid_mut().push(EffectData {
        id: 7,
        ..Default::default()
    });
    let mut ecs = bevy_ecs::world::World::new();
    World::install(&mut ecs);
    let w = made.move_into(&mut ecs);
    let entity = w.entity_of(item).unwrap();
    assert_eq!(w.item(item).unwrap().owner, w.hero());
    assert_eq!(w.place(item).unwrap().position, at);
    assert_eq!(w.model_state(item).unwrap().appearance, 7);
    let a = w.activity(item).unwrap();
    assert_eq!((a.is_active(), a.ai_level.level), (false, 2));
    let s = w.standing(item).unwrap();
    assert_eq!((s.protection.plot, s.allegiance.team), (true, 4));
    assert_eq!(
        w.effects(item)
            .unwrap()
            .with_invalid()
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        [7]
    );

    w.destroy(item).unwrap();
    assert!(w.ecs().get_entity(entity).is_err());
    assert!(w.item(item).is_none() && w.effects(item).is_none());
    assert!(w.activity(item).is_none() && w.standing(item).is_none());
    assert!(w.place(item).is_none() && w.model_state(item).is_none());
}

/// ~CCItem (0x00755F60) calls ClearAILevel (0x0064B240). The surviving entries keep their order,
/// and destroying an unlevelled item leaves every list unchanged.
#[test]
fn item_destruction_removes_only_the_destroyed_items_ai_entry() {
    for level in [None, Some(2)] {
        let mut w = World::default();
        let [a, b, c] = ["a", "b", "c"].map(|tag| cc_item(&mut w, tag, OBJECT_INVALID));
        crate::ai::ai_level::set_ai_level(&mut w, a, 2);
        if let Some(level) = level {
            crate::ai::ai_level::set_ai_level(&mut w, b, level);
        }
        crate::ai::ai_level::set_ai_level(&mut w, c, 2);
        let listed = cc_item(&mut w, "listed", OBJECT_INVALID);
        crate::ai::ai_level::set_ai_level(&mut w, listed, 0);
        let mut expected: Vec<_> = (0..5).map(|l| w.slice().list(l).to_vec()).collect();
        assert_eq!(expected[2], if level.is_some() { vec![a, b, c] } else { vec![a, c] });
        expected[2] = vec![a, c];
        w.destroy(b).unwrap();
        for (i, list) in expected.iter().enumerate() {
            assert_eq!(w.slice().list(i), list.as_slice(), "level {level:?}, list {i}");
        }
    }
}

/// ~CCItem (0x00755F60) deletes runes in slot order, skipping -1 and failed lookups.
#[test]
fn item_destruction_visits_only_live_runes_in_slot_order() {
    for first in ["live", "empty", "missing"] {
        let mut w = World::default();
        let [sword, a, b, other] = ["sword", "a", "b", "other"].map(|tag| cc_item(&mut w, tag, OBJECT_INVALID));
        if first == "missing" {
            w.destroy(b).unwrap();
        }
        let slot = if first == "empty" { OBJECT_INVALID } else { b };
        w.item_mut(sword).unwrap().runes = vec![slot, a];
        w.forget_despawned();
        w.destroy(sword).unwrap();
        assert!(w.get(a).is_none() && w.get(other).is_some(), "{first}");
        assert_eq!(w.get(b).is_some(), first == "empty");
        let mut gone = w.despawned();
        assert_eq!(gone.iter().filter(|&&id| id == sword).count(), 1);
        gone.retain(|&id| id != sword);
        let expected = if first == "live" { vec![b, a] } else { vec![a] };
        assert_eq!(gone, expected, "{first}");
    }
}

/// ~CCItem (0x00755F60) removes the matching id from the tag index (0x00600270).
/// The host sees just one despawn, even if other items share the tag.
#[test]
fn item_destruction_unlists_and_reports_only_the_matching_id() {
    for shared in [false, true] {
        let mut w = World::default();
        let tag = if shared { "same" } else { "different" };
        let [a, item, b] = [tag, "same", tag].map(|name| cc_item(&mut w, name, OBJECT_INVALID));
        w.forget_despawned();
        w.destroy(item).unwrap();
        assert!(w.get(item).is_none());
        assert_eq!(w.despawned(), [item]);
        let expected = if shared { vec![b, a] } else { vec![] };
        assert_eq!(w.tagged("same"), expected);
        assert_eq!(w.by_tag("same", 0), expected.first().copied());
    }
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

/// The host iterates objects by ascending id, including after a save rekeys an object across pools.
#[test]
fn object_lookup_and_iteration_follow_cross_pool_rekeys_and_destruction() {
    let mut w = World::default();
    let initial = w.ids();
    let p0 = 42;
    let p1 = 0x4000_0005;
    let p2 = 0x8000_0010;
    for (id, tag) in [(p2, "p2"), (p1, "p1"), (p0, "p0")] {
        w.add_as(Some(id), ObjectType::Item, tag, "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(w.get(id).map(|o| o.tag.as_str()), Some(tag));
    }
    let check_order = |w: &World, added: &[u32]| {
        let expected = [initial.as_slice(), added].concat();
        assert_eq!(w.ids(), expected);
        let iterated: Vec<_> = w.ecs().resource::<Objects>().iter().map(|(id, _)| id).collect();
        assert_eq!(iterated, expected);
    };
    check_order(&w, &[p0, p1, p2]);
    let rekeyed = 0x4000_0099;
    w.rekey(p0, rekeyed);
    assert!(w.entity_of(p0).is_none());
    assert_eq!(w.get(rekeyed).map(|o| o.tag.as_str()), Some("p0"));
    check_order(&w, &[p1, rekeyed, p2]);
    w.destroy(p1).unwrap();
    assert!(w.entity_of(p1).is_none());
    check_order(&w, &[rekeyed, p2]);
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
        fn current_ability_clip(&self, _: &crate::world::World, _: u32, _: &str) -> bool {
            true
        }
        fn show_node(&mut self, _: u32, _: &str, _: bool) {}
        fn set_head_node(&mut self, _: u32, _: &str, _: bool) -> bool {
            false
        }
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
    let mut f = Functions::new(Game::bare(&mut w));
    hand_out_clip_events(&mut f.game, &mut seen);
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
    w.creature_data_mut(old_hero).catch_up = 1.5;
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
    assert_eq!(w.creature_data(saved_hero).catch_up, 1.5);
    assert!(w.party_state().money_changed.contains(&saved_hero));
    assert_eq!(w.party_state().stored_items[&999].owner, saved_hero);

    // Area + creature in an area: SceneCreatures sorted order, waiting list, creature tree, and stage_area.
    let area = w.add(ObjectType::Area, "ar", "ar", OBJECT_INVALID, Vec3::ZERO);
    let c_low = w.add(ObjectType::Creature, "c1", "c1", area, Vec3::new(1.0, 0.0, 0.0));
    let c_high = w.add(ObjectType::Creature, "c2", "c2", area, Vec3::new(5.0, 0.0, 0.0));
    w.put_in_area(saved_hero, area);
    rebuild_creature_trees(&mut w, &|_, _| Some(RoomMask::ALL));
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

/// `World::unload_module` (`CClientExoApp::UnloadModule` 0x005D6A50) moves each object's `RuntimeParts` into the live
/// world via `World::replace_objects`, preserving `PortraitSettings` (`CCCreature::LoadFromStruct` 0x006BE980),
/// `MinimizedHeaders` (`0x006BF309`), and `ModuleHistory` (`CreatureAbilities::LoadQuickbars` 0x0062C3D0).
#[test]
fn unload_module_preserves_hero_portrait_minimized_headers_and_module_history() {
    use crate::game_modes::chargen::gui_paperdoll::PortraitRecord;
    use crate::world::creature::{
        minimized_headers::{MinimizedHeaders, load_minimized_headers},
        module_history::{ModuleHistory, load_module_history},
        portrait::PortraitSettings,
    };

    let mut live = World::default();
    let mut made = World::default();
    let hero = made.hero();

    let portrait = PortraitRecord {
        pitch: -3.5,
        yaw: 15.0,
        distance: 0.65,
        move_h: 0.01,
        move_v: 0.04,
        background: 2.0,
        expression: 0.25,
    };
    assert!(made.set_portrait_record(hero, portrait));
    load_minimized_headers(&mut made, hero, Some(&[6, 7]), Some(&[9, 24]));
    load_module_history(&mut made, hero, Some("single player;DAO_PRC_EP_1;"), Some("SP;EP1;"));

    live.unload_module(made);

    assert_eq!(live.hero(), hero);
    assert_eq!(
        live.portrait_settings(hero),
        Some(&PortraitSettings {
            pitch: portrait.pitch,
            yaw: portrait.yaw,
            distance: portrait.distance,
            move_h: portrait.move_h,
            move_v: portrait.move_v,
            expression: portrait.expression,
        })
    );
    assert_eq!(live.portrait_record(hero), Some(portrait));
    assert_eq!(
        live.minimized_headers(hero),
        Some(&MinimizedHeaders {
            skills: vec![6, 7],
            talents: vec![9, 24],
        })
    );
    assert_eq!(
        live.module_history(hero),
        Some(&ModuleHistory {
            names: "single player;DAO_PRC_EP_1;".into(),
            overrides: "SP;EP1;".into(),
        })
    );
}
