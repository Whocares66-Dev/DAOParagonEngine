//! The remote control's items: gifts, stores, equipment, the quick bars, the level-up, the loot panel.

use crate::remote::game_control::{param_attributes, param_ints};
use crate::remote::inspection::{locked, object_component};
use crate::remote::{
    bad, game, named_object, object_named, object_of, param, param_i64, param_str, param_u64, scripts, tagged,
};
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::game::{
    Game,
    items::{ItemData, list_item_location::Holdings, loot},
    party::{PartyData, selection::controlled},
    store::{Store, trade},
};
use paragon_core::world::state::object::Object;
use serde_json::{Value, json};

/// Gives the item `item` (an id from the party's backpack) to the follower `tag` (or `id`), as the gift screen does
/// (GiftItemMessage: EVENT_TYPE_GIFT_ITEM to the follower; the scripts reckon the approval, move the item and destroy
/// it). The answer: the follower's approval before, and the pending approval notices; read the approval after a frame.
pub(super) fn gift(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let follower = named_object(world, params.as_ref())?.ok_or_else(|| bad("gift wants a follower tag or id"))?;
    let item = param_u64(params.as_ref(), "item").ok_or_else(|| bad("gift wants an item id"))? as u32;
    if object_component::<Object>(world, item).is_none() {
        return Err(bad("no such item"));
    }
    // GiftItemMessage's handler (0x00718210), as the screen's message runs it; its DeliverNow CALL is 0x007182A6.
    let before = game(world, |f| {
        let before = paragon_core::game::party::approval::for_script_get_follower_approval(f.game.world, follower);
        paragon_core::gui::gift::gift_item(&mut f.game, follower, item); // the handler's work, 0x007182A6
        before
    })?;
    Ok(json!({ "follower": follower, "item": item, "approval_before": before }))
}

/// Makes `count` items of the template `item` in the inventory of `tag`, for a loot panel to show.
pub(super) fn give(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param_str(params.as_ref(), "tag").ok_or_else(|| bad("give wants a tag"))?;
    let item = param_str(params.as_ref(), "item").ok_or_else(|| bad("give wants an item template"))?;
    let count = param_i64(params.as_ref(), "count").unwrap_or(1) as i32;
    let object = object_of(world, tag)?;
    let made = game(world, |f| {
        paragon_core::game::items::inventory::create_items(&mut f.game, item, object, count, "", true)
    })?;
    Ok(json!({ "object": object, "item": made }))
}

/// A store (`tag`, as `store_camp_bodahn`) as the trade sees it, after what is asked of it, in this order: `markup` and
/// `markdown` set (SetStoreMarkUp, SetStoreMarkDown), `sell` (an item id the party holds) sold to it, `buy` (an item id
/// of its stock) bought from it, `count` of each (default 1, capped separately to each finite stack), as the store screen's SellItemMessage and BuyItemMessage
/// (store.rs): a sale is `Store::SellItem` as `HandleMessage_SellItemMessage` calls it (CALL 0x007EC839).
/// The answer: the store's values, its stock (id, template, stack, infinite), the party's purse and each trade's price
/// or why it was refused.
pub(super) fn store(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let store = tagged(world, params.as_ref(), "store")?;
    let id = |name: &str| param_u64(params.as_ref(), name).map(|v| v as u32);
    let (sell, buy) = (id("sell"), id("buy"));
    let count = match param(params.as_ref(), "count") {
        None => 1,
        Some(value) => value
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|&n| n > 0)
            .ok_or_else(|| bad("store count must be a positive 32-bit integer"))?,
    };
    let mark = |name: &str| param_i64(params.as_ref(), name).map(|v| v as i32);
    let (markup, markdown) = (mark("markup"), mark("markdown"));
    let (sold, bought, purse) = game(world, |f| {
        if let Some(s) = f.game.world.store_mut(store) {
            if let Some(percent) = markup {
                s.set_markup(percent);
            }
            if let Some(percent) = markdown {
                s.set_markdown(percent);
            }
        }
        let buyer = paragon_core::game::party::selection::controlled(f.game.world.party_state());
        let sold = sell.map(|i| format!("{:?}", trade::sell_selected(&mut f.game, store, buyer, i, count)));
        let bought = buy.map(|i| format!("{:?}", trade::buy_selected(&mut f.game, store, buyer, i, count)));
        let purse = f.game.world.money(f.game.world.hero());
        (sold, bought, purse)
    })?;
    let o = object_component::<Object>(world, store).ok_or_else(|| bad("no such store"))?;
    let stock: Vec<Value> = object_component::<Holdings>(world, store)
        .ok_or_else(|| bad("no such store"))?
        .inventory
        .iter()
        .filter_map(|i| {
            let item = object_component::<Object>(world, *i)?;
            let data = object_component::<ItemData>(world, *i)?;
            Some(json!([i, item.resref, data.stack, data.props.infinite]))
        })
        .collect();
    let d = object_component::<Store>(world, store).map_or_else(Default::default, Store::fields);
    Ok(json!({
        "store": store, "tag": o.tag, "template": o.resref,
        "markup": d.markup, "markdown": d.markdown, "gold": d.money, "maxBuyPrice": d.max_buy_price,
        "willNotBuy": d.will_not_buy, "willOnlyBuy": d.will_only_buy,
        "items": stock.len(), "stock": stock,
        "purse": purse,
        "sold": sold, "bought": bought,
    }))
}

/// Equips `item` (an object id held by the creature or its party) on the creature of `tag`, in `slot` (script.ldf's
/// INVENTORY_SLOT_*, the main hand's 0 by default), as the inventory screen does (`equip_item_gui`: EQUIP events and
/// all).
pub(super) fn equip(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param_str(params.as_ref(), "tag").ok_or_else(|| bad("equip wants a tag"))?;
    let item = param_u64(params.as_ref(), "item").ok_or_else(|| bad("equip wants an item id"))? as u32;
    let slot = param_i64(params.as_ref(), "slot").unwrap_or(0) as i32;
    let object = object_of(world, tag)?;
    let equipped = game(world, |f| {
        paragon_core::game::items::equip_item_gui(&mut f.game, object, item, slot).done
    })?;
    Ok(json!({ "object": object, "item": item, "slot": slot, "equipped": equipped }))
}

/// Uses an item as the quickbar's click does (`spending::use_item`): `tag` the user, `item` the item's object id,
/// `target` a tag (the user itself by default), `ability` in place of the item's own. Answers the ability ordered, or
/// why it was refused (not an item, not carried, no ability, no stack, on cooldown, disabled, a target it may not
/// take).
pub(super) fn use_item(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param_str(params.as_ref(), "tag").ok_or_else(|| bad("use_item wants a tag"))?;
    let item = param_u64(params.as_ref(), "item").ok_or_else(|| bad("use_item wants an item id"))? as u32;
    let caster = object_of(world, tag)?;
    let target = match param_str(params.as_ref(), "target") {
        Some(t) => Some(object_of(world, t)?),
        None => None,
    };
    let ability = param_i64(params.as_ref(), "ability").map(|a| a as i32);
    let used = scripts(world, |rules, install, cache, talks| {
        crate::scripting::spending::use_item(rules, install, cache, talks, caster, item, target, ability, None)
    })?;
    used.map(|ability| json!({ "object": caster, "item": item, "ability": ability }))
        .map_err(bad)
}

/// A creature's quick bars (`tag`, else the controlled creature): the bar shown, the lock, and each slot's bar, number,
/// ability, item id (whether it still exists), its copies (tag and template), and on the bar shown whether it may be
/// used now with CanUseAbility's reason and its text (`paragon_core::gui::quickbar::quickslot_usable`). `set` {slot,
/// ability, tag, learn} first puts a slot as SetQuickslot does (`paragon_core::gui::quickbar::set_quickslot`, on the
/// bar shown).
pub(super) fn quickbar(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let o = match param_str(params.as_ref(), "tag") {
        Some(t) => object_of(world, t)?,
        None => controlled(world.resource::<PartyData>()),
    };
    scripts(world, |script, install, cache, talks| {
        if let Some(set) = param(params.as_ref(), "set") {
            let int = |k: &str| set.get(k).and_then(Value::as_i64).map(|v| v as i32);
            let tag = set.get("tag").and_then(Value::as_str).unwrap_or("");
            // `learn`: the creature is given the ability first, through AddAbility (a test's spell, #340).
            let learn = int("ability").filter(|_| set.get("learn").and_then(Value::as_bool) == Some(true));
            crate::scripting::with_world_functions(script, install, cache, talks, |f| {
                if let Some(ability) = learn {
                    paragon_core::game::abilities::giving::add_ability(
                        &mut f.game,
                        o,
                        ability,
                        None,
                        paragon_core::game::abilities::giving::Acquisition::Live,
                    );
                }
                paragon_core::gui::quickbar::set_quickslot(
                    &mut f.game,
                    o,
                    int("slot").unwrap_or(-1),
                    int("ability").unwrap_or(0),
                    tag,
                    set.get("template").and_then(Value::as_str).unwrap_or(""),
                );
            });
        }
        // CanUseAbility for each slot of the bar shown (it may run an item's restriction scripts).
        let shown: Vec<i32> = script.interface().quickbars.get(&o).map_or(Vec::new(), |bar| {
            bar.slots
                .keys()
                .filter(|(b, _)| *b == bar.current)
                .map(|&(_, n)| n)
                .collect()
        });
        let usable: std::collections::HashMap<i32, Result<(), Option<i32>>> =
            crate::scripting::with_world_functions(script, install, cache, talks, |f| {
                shown
                    .into_iter()
                    .map(|n| (n, paragon_core::gui::quickbar::quickslot_usable(&mut f.game, o, n)))
                    .collect()
            });
        let data = crate::scripting::install_data::InstallData::new(install, talks);
        let w = &*script;
        let Some(bar) = w.interface().quickbars.get(&o) else {
            return Ok(json!({ "object": o, "bars": null }));
        };
        let mut keys: Vec<_> = bar.slots.keys().copied().collect();
        keys.sort_unstable();
        let slots: Vec<Value> = keys
            .into_iter()
            .map(|(b, n)| {
                let s = &bar.slots[&(b, n)];
                let copies = s.is_item().then_some(s);
                let item = s.item(w, o);
                let mut v = json!({
                    "bar": b,
                    "slot": n,
                    "ability": s.ability,
                    "hostile": paragon_core::tables::abi_base::target_type(&data,s.ability)
                        .is_some_and(|mask|mask & paragon_core::game::combat::ability::TARGET_HOSTILE != 0),
                    "item": item,
                    "item_exists": w.get(item).is_some(),
                    "item_tag": copies.map(|c| &c.tag),
                    "template": copies.map(|c| &c.template),
                });
                if b == bar.current {
                    let usable = usable.get(&n).copied().unwrap_or(Err(None));
                    let reason = usable.err().flatten();
                    v["usable"] = json!(usable.is_ok());
                    v["reason"] = json!(reason);
                    v["reason_text"] = json!(reason.and_then(|r| talks?.string(r as u32)));
                }
                v
            })
            .collect();
        Ok(json!({ "object": o, "current": bar.current, "locked": bar.locked, "slots": slots }))
    })?
}

/// Spends a creature's level-up points as the level-up screen's confirm does (`spending::level_up`): `tag`,
/// `attributes` [[attribute 1 to 6, points], ...], `abilities` [ids], `specializations` [ids]. With nothing to spend it
/// answers the points left. With `options` it also lists learnable chains and unlocked specializations.
/// Refused whole, with the reason, where any pick is not allowed.
pub(super) fn levelup(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let creature = tagged(world, params.as_ref(), "levelup")?;
    let spend = paragon_core::gui::levelup::Spending {
        attributes: param_attributes(params.as_ref()),
        abilities: param_ints(params.as_ref(), "abilities"),
        specializations: param_ints(params.as_ref(), "specializations"),
    };
    let points = |p: paragon_core::gui::levelup::Points| json!({ "attribute": p.attribute, "skill": p.skill, "talent": p.talent, "specialization": p.specialization });
    scripts(world, |rules, install, cache, talks| {
        if spend.attributes.is_empty() && spend.abilities.is_empty() && spend.specializations.is_empty() {
            let left = crate::scripting::spending::level_up_points(rules, install, cache, talks, creature);
            let mut report = json!({"object":creature,"points":points(left)});
            if crate::remote::param_bool(params.as_ref(), "options") == Some(true) {
                crate::scripting::with_world_functions(rules, install, cache, talks, |f| {
                    let game = &mut f.game;
                    let mut choices = Vec::new();
                    for kind in 1..=3 {
                        let entries = paragon_core::gui::chains::handle_message_find_ability_chains_message(
                            game, creature, kind, 2,
                        );
                        for e in entries.into_iter().flatten().filter(|e| e.state == 2) {
                            choices.push(json!({"id":e.id,"kind":kind,"prereq":e.prereq,"depth":e.column}));
                        }
                    }
                    report["abilities"] = Value::Array(choices);
                    let offered: Vec<_> =
                        paragon_core::world::properties::open_specialisations(game.world, game.tables, creature)
                            .collect();
                    let available: Vec<_> = offered
                        .into_iter()
                        .filter(|&ability| {
                            let spend = paragon_core::gui::levelup::Spending {
                                specializations: vec![ability],
                                ..default()
                            };
                            paragon_core::gui::levelup::plan(game, creature, &spend).is_ok()
                        })
                        .collect();
                    report["specializations"] = json!(available);
                });
            }
            return Ok(report);
        }
        crate::scripting::spending::level_up(rules, install, cache, talks, creature, &spend)
            .map(|r| {
                json!({
                    "object": creature,
                    "before": points(r.before),
                    "after": points(r.after),
                    "attributes": r.attributes,
                    "events": r.events,
                })
            })
            .map_err(bad)
    })?
}

/// The loot panel's buttons (`loot::acquire_all_items`, `acquire_item`,
/// `container_acquire_item`): `{container, item?, into?}`, the container and the receiver `into` ("selected", the
/// controlled creature, by default, or a tag or id) as a tag or an id. With no `item`: Take All from the container into
/// the receiver. For a dead creature the take uses its body bag. With one: that item (which the container, when given, must hold) taken into the receiver, or, where
/// `into` is a placeable, put into it (`Container.AcquireItem`). Answers the items moved and whether any failed (the
/// panel's `Inventory.FlashFullOverlay`). A locked container cannot be used in either direction.
pub(super) fn loot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let container = param(params.as_ref(), "container")
        .map(|v| object_named(world, v))
        .transpose()?;
    let item = param(params.as_ref(), "item")
        .map(|v| object_named(world, v))
        .transpose()?;
    let selected = param_str(params.as_ref(), "into") == Some("selected");
    let into = match param(params.as_ref(), "into") {
        Some(v) if !selected => Some(object_named(world, v)?),
        _ => None,
    };
    let to_default = controlled(world.resource::<PartyData>());
    if into.is_none() && to_default == paragon_core::scripting::value::OBJECT_INVALID {
        return Err(bad("nobody is controlled, give `into`"));
    }
    let to = into.unwrap_or(to_default);
    game(world, |f| loot_items(&mut f.game, container, item, to))?
}

fn loot_items(game: &mut Game<'_>, container: Option<u32>, item: Option<u32>, to: u32) -> BrpResult {
    // The remote can skip opening the panel. Enforce the controller's unlock action
    // before any move, even if the client supplied just the item id.
    let owner = item.and_then(|id| game.world.item(id)).map(|data| data.owner);
    for id in container.into_iter().chain(owner).chain([to]) {
        if game.world.placeable(id).is_some() && locked(game.world, game.tables, id) {
            return Err(bad("container is locked"));
        }
    }
    let placeable = game.world.placeable(to).is_some();
    // Use the same fill and close operations as the body bag panel for a corpse's Take All.
    let bag = if let (Some(id), None) = (container, item)
        && game.world.creature(id).is_some()
    {
        let bag = loot::lootable_body_bag(game.world, game.tables, id)
            .ok_or_else(|| bad("creature has no lootable body bag"))?;
        loot::fill_body_bag(game, bag);
        Some(bag)
    } else {
        None
    };
    let container = bag.or(container);
    // A merged item is gone after the take, so read its tag first.
    let world = &*game.world;
    let tags: std::collections::HashMap<u32, String> = container
        .into_iter()
        .filter_map(|c| world.get(c))
        .flat_map(|c| world.backpack(c.id).iter().copied())
        .chain(item)
        .filter_map(|i| Some((i, world.get(i)?.tag.clone())))
        .collect();
    let taken = match (container, item) {
        (Some(c), None) => loot::acquire_all_items(game, to, c),
        (c, Some(i)) => {
            if let Some(c) = c
                && !game.world.backpack(c).contains(&i)
            {
                return Err(bad("the container does not hold that item"));
            }
            if placeable {
                loot::container_acquire_item(game, to, i)
            } else {
                loot::acquire_item(game, to, i)
            }
        }
        (None, None) => return Err(bad("loot wants a container or an item")),
    };
    if let Some(bag) = bag {
        loot::close_container(game, bag);
    }
    let moved: Vec<Value> = taken
        .moved
        .iter()
        .map(|&i| json!({ "id": i, "tag": tags.get(&i) }))
        .collect();
    Ok(json!({ "receiver": to, "moved": moved, "failed": taken.failed }))
}

#[test]
fn remote_loot_checks_locks_before_moving_items() {
    use paragon_core::world::state::object::ObjectType;

    struct Chest;
    impl paragon_core::world::game::Data for Chest {
        fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
            // The first action changes from Unlock to Open Inventory.
            Some([if state == 0 { 3 } else { 11 }, 0, 0, 0, 0, 0, 0])
        }
    }

    let mut world = paragon_core::world::World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", hero, default());
    let item = world.add(ObjectType::Item, "sword", "", chest, default());
    let mut data = ItemData::of(&default());
    data.owner = chest;
    world.insert_part(item, data);
    world.holdings_mut(chest).unwrap().inventory.push(item);
    let mut game = Game::bare(&mut world);
    game.tables = &Chest;
    for (container, one) in [(Some(chest), None), (Some(chest), Some(item)), (None, Some(item))] {
        assert!(loot_items(&mut game, container, one, hero).is_err());
        assert_eq!(game.world.backpack(chest), [item]);
        assert_eq!(game.world.item(item).unwrap().owner, chest);
    }
    game.world.placeable_mut(chest).unwrap().load(1);
    let answer = loot_items(&mut game, Some(chest), None, hero).unwrap();
    assert_eq!(answer["moved"][0]["id"], item);
    assert!(game.world.backpack(chest).is_empty());
    game.world.placeable_mut(chest).unwrap().load(0);
    assert!(loot_items(&mut game, None, Some(item), chest).is_err());
    assert!(game.world.backpack(hero).contains(&item));
}
