//! The remote control's items: gifts, stores, equipment, the quick bars, the level-up, the loot panel.

use crate::conversation::dialogue::talks::Talks;
use crate::remote::{bad, object_of, param};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use serde_json::{Value, json};

/// Gives the item `item` (an id from the party's backpack) to the follower `tag` (or `id`), as the gift screen does
/// (GiftItemMessage: EVENT_TYPE_GIFT_ITEM to the follower; the scripts reckon the approval, move the item and destroy it).
/// The answer: the follower's approval before, and the pending approval notices; read the approval after a frame.
pub(super) fn gift(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let follower = match (
        param(&params, "id").and_then(Value::as_u64),
        param(&params, "tag").and_then(Value::as_str),
    ) {
        (Some(id), _) => id as u32,
        (None, Some(tag)) => object_of(world, tag)?,
        (None, None) => return Err(bad("gift wants a follower tag or id")),
    };
    let item = param(&params, "item")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("gift wants an item id"))? as u32;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            if script.0.get(item).is_none() {
                return Err(bad("no such item"));
            }
            let before = paragon_core::game::party::approval::for_script_get_follower_approval(&script.0, follower); // 0x006341C0
            // GiftItemMessage's handler (0x00718210), as the screen's message runs it; its DeliverNow CALL is 0x007182A6.
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::gui::gift::gift_item(f, follower, item) // the handler's work, 0x007182A6
            });
            Ok(json!({ "follower": follower, "item": item, "approval_before": before }))
        })
    })
}

/// Makes `count` items of the template `item` in the inventory of `tag`, for a loot panel to show.
pub(super) fn give(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("give wants a tag"))?;
    let item = param(&params, "item")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("give wants an item template"))?
        .to_owned();
    let count = param(&params, "count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let object = object_of(world, tag)?;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let made = crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::game::items::loot::create_items_in(&mut f.game, object, &item, count)
            });
            Ok(json!({ "object": object, "item": made }))
        })
    })
}

/// A store (`tag`, as `store_camp_bodahn`) as the trade sees it, after what is asked of it, in this order: `markup` and
/// `markdown` set (SetStoreMarkUp, SetStoreMarkDown), `sell` (an item id the party holds) sold to it, `buy` (an item id
/// of its stock) bought from it, `count` of each (1), as the store screen's SellItemMessage and BuyItemMessage (store.rs): a sale
/// is `Store::SellItem` as `HandleMessage_SellItemMessage` calls it (CALL 0x007EC839).
/// The answer: the store's values, its stock (id, template, stack, infinite), the party's purse and each trade's price
/// or why it was refused.
pub(super) fn store(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("store wants a tag"))?;
    let store = object_of(world, tag)?;
    let id = |name: &str| param(&params, name).and_then(Value::as_u64).map(|v| v as u32);
    let (sell, buy) = (id("sell"), id("buy"));
    let count = param(&params, "count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let mark = |name: &str| param(&params, name).and_then(Value::as_i64).map(|v| v as i32);
    let (markup, markdown) = (mark("markup"), mark("markdown"));
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let trades = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                if let Some(s) = paragon_core::game::store::get_mut(f.game.world, store) {
                    if let Some(percent) = markup {
                        s.set_markup(percent);
                    }
                    if let Some(percent) = markdown {
                        s.set_markdown(percent);
                    }
                }
                let buyer = paragon_core::game::party::selection::controlled(f.game.world);
                let sold = sell.map(|i| {
                    format!(
                        "{:?}",
                        paragon_core::game::store::trade::sell(&mut f.game, store, buyer, i, count)
                    )
                });
                let bought = buy.map(|i| {
                    format!(
                        "{:?}",
                        paragon_core::game::store::trade::buy(&mut f.game, store, buyer, i, count)
                    )
                });
                (sold, bought)
            })
        })
    });
    let script = &world.resource::<ScriptWorld>().0;
    let o = script.get(store).ok_or_else(|| bad("no such store"))?;
    let stock: Vec<Value> = o
        .inventory
        .iter()
        .filter_map(|i| {
            let item = script.get(*i)?;
            let data = item.item.as_ref()?;
            Some(json!([i, item.resref, data.stack, data.props.infinite]))
        })
        .collect();
    let d = o
        .store
        .as_ref()
        .map(paragon_core::game::store::Store::fields)
        .unwrap_or_default();
    Ok(json!({
        "store": store, "tag": o.tag, "template": o.resref,
        "markup": d.markup, "markdown": d.markdown, "gold": d.money, "maxBuyPrice": d.max_buy_price,
        "willNotBuy": d.will_not_buy, "willOnlyBuy": d.will_only_buy,
        "items": stock.len(), "stock": stock,
        "purse": script.money(script.hero()),
        "sold": trades.0, "bought": trades.1,
    }))
}

/// Equips `item` (an object id held by the creature or its party) on the creature of `tag`, in `slot` (script.ldf's
/// INVENTORY_SLOT_*, the main hand's 0 by default), as the inventory screen does (`equip_item_gui`: EQUIP events and all).
pub(super) fn equip(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("equip wants a tag"))?;
    let item = param(&params, "item")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("equip wants an item id"))? as u32;
    let slot = param(&params, "slot").and_then(Value::as_i64).unwrap_or(0) as i32;
    let object = object_of(world, tag)?;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let equipped = crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::game::items::equip_item_gui(&mut f.game, object, item, slot).done
            });
            Ok(json!({ "object": object, "item": item, "slot": slot, "equipped": equipped }))
        })
    })
}

/// Uses an item as the quickbar's click does (`spending::use_item`): `tag` the user, `item` the item's object id, `target`
/// a tag (the user itself by default), `ability` in place of the item's own. Answers the ability ordered, or why it was
/// refused (not an item, not carried, no ability, no stack, on cooldown, disabled, a target it may not take).
pub(super) fn use_item(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("use_item wants a tag"))?;
    let item = param(&params, "item")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("use_item wants an item id"))? as u32;
    let caster = object_of(world, tag)?;
    let target = match param(&params, "target").and_then(Value::as_str) {
        Some(t) => Some(object_of(world, t)?),
        None => None,
    };
    let ability = param(&params, "ability").and_then(Value::as_i64).map(|a| a as i32);
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, talks: Mut<Talks>| {
        let mut cache = std::mem::take(&mut *world.resource_mut::<crate::scripting::ScriptCache>());
        let mut script = world.resource_mut::<ScriptWorld>();
        let used = crate::scripting::spending::use_item(
            &mut script,
            &install,
            &mut cache,
            Some(&talks),
            caster,
            item,
            target,
            ability,
            None,
        );
        *world.resource_mut::<crate::scripting::ScriptCache>() = cache;
        used.map(|ability| json!({ "object": caster, "item": item, "ability": ability }))
            .map_err(bad)
    })
}

/// A creature's quick bars (`tag`, else the controlled creature): the bar shown, the lock, and each slot's bar, number,
/// ability, item id (whether it still exists), its copies (tag and template), and on the bar shown whether it may be used
/// now with CanUseAbility's reason and its text (`paragon_core::gui::quickbar::quickslot_usable`). `set` {slot, ability, tag, learn} first puts
/// a slot as SetQuickslot does (`paragon_core::gui::quickbar::set_quickslot`, on the bar shown).
pub(super) fn quickbar(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let o = match param(&params, "tag").and_then(Value::as_str) {
        Some(t) => object_of(world, t)?,
        None => paragon_core::game::party::selection::controlled(&world.resource::<ScriptWorld>().0),
    };
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, talks: Mut<Talks>| {
        let mut cache = std::mem::take(&mut *world.resource_mut::<crate::scripting::ScriptCache>());
        let mut script = world.resource_mut::<ScriptWorld>();
        if let Some(set) = param(&params, "set") {
            let int = |k: &str| set.get(k).and_then(Value::as_i64).map(|v| v as i32);
            let tag = set.get("tag").and_then(Value::as_str).unwrap_or("");
            // `learn`: the creature is given the ability first, through AddAbility (a test's spell, #340).
            let learn = int("ability").filter(|_| set.get("learn").and_then(Value::as_bool) == Some(true));
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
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
                    f,
                    o,
                    int("slot").unwrap_or(-1),
                    int("ability").unwrap_or(0),
                    tag,
                    set.get("template").and_then(Value::as_str).unwrap_or(""),
                );
            });
        }
        // CanUseAbility for each slot of the bar shown (it may run an item's restriction scripts).
        let shown: Vec<i32> = script.0.interface.quickbars.get(&o).map_or(Vec::new(), |bar| {
            bar.slots
                .keys()
                .filter(|(b, _)| *b == bar.current)
                .map(|&(_, n)| n)
                .collect()
        });
        let usable: std::collections::HashMap<i32, Result<(), Option<i32>>> =
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                shown
                    .into_iter()
                    .map(|n| (n, paragon_core::gui::quickbar::quickslot_usable(f, o, n)))
                    .collect()
            });
        *world.resource_mut::<crate::scripting::ScriptCache>() = cache;
        let script = world.resource::<ScriptWorld>();
        let w = &script.0;
        let Some(bar) = w.interface.quickbars.get(&o) else {
            return Ok(json!({ "object": o, "bars": null }));
        };
        let mut keys: Vec<_> = bar.slots.keys().copied().collect();
        keys.sort_unstable();
        let slots: Vec<Value> = keys
            .into_iter()
            .map(|(b, n)| {
                let s = &bar.slots[&(b, n)];
                let copies = s.is_item().then_some(s);
                let mut v = json!({
                    "bar": b,
                    "slot": n,
                    "ability": s.ability,
                    "item": s.item,
                    "item_exists": w.get(s.item).is_some(),
                    "item_tag": copies.map(|c| c.tag.clone()),
                    "template": copies.map(|c| c.template.clone()),
                });
                if b == bar.current {
                    let usable = usable.get(&n).cloned().unwrap_or(Err(None));
                    let reason = usable.err().flatten();
                    v["usable"] = json!(usable.is_ok());
                    v["reason"] = json!(reason);
                    v["reason_text"] = json!(reason.and_then(|r| talks.string(r as u32)));
                }
                v
            })
            .collect();
        Ok(json!({ "object": o, "current": bar.current, "locked": bar.locked, "slots": slots }))
    })
}

/// Spends a creature's level-up points as the level-up screen's confirm does (`spending::level_up`): `tag`,
/// `attributes` [[attribute 1 to 6, points], ...], `abilities` [ids], `specializations` [ids]. With nothing to spend it
/// answers the points left. Refused whole, with the reason, where any pick is not allowed.
pub(super) fn levelup(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("levelup wants a tag"))?;
    let creature = object_of(world, tag)?;
    let ids = |name: &str| -> Vec<i32> {
        param(&params, name)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).map(|v| v as i32).collect())
            .unwrap_or_default()
    };
    let attributes: Vec<(i32, i32)> = param(&params, "attributes")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|pair| {
                    let pair = pair.as_array()?;
                    Some((pair.first()?.as_i64()? as i32, pair.get(1)?.as_i64()? as i32))
                })
                .collect()
        })
        .unwrap_or_default();
    let spend = paragon_core::gui::levelup::Spending {
        attributes,
        abilities: ids("abilities"),
        specializations: ids("specializations"),
    };
    let points = |p: paragon_core::gui::levelup::Points| json!({ "attribute": p.attribute, "skill": p.skill, "talent": p.talent, "specialization": p.specialization });
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            if spend.attributes.is_empty() && spend.abilities.is_empty() && spend.specializations.is_empty() {
                let left = crate::scripting::spending::level_up_points(
                    &mut script,
                    &install,
                    &mut cache,
                    Some(&talks),
                    creature,
                );
                return Ok(json!({ "object": creature, "points": points(left) }));
            }
            crate::scripting::spending::level_up(&mut script, &install, &mut cache, Some(&talks), creature, &spend)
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
        })
    })
}

/// The loot panel's buttons (`paragon_core::game::items::loot::acquire_all_items`, `acquire_item`, `container_acquire_item`):
/// `{container, item?, into?}`, the container and the receiver `into` ("selected", the controlled creature, by
/// default, or a tag or id) as a tag or an id. With no `item`: Take All from the container into the receiver.
/// With one: that item (which the container, when given, must hold) taken into the receiver, or, where `into`
/// is a placeable, put into it (`Container.AcquireItem`). Answers the items moved and whether any failed (the
/// panel's `Inventory.FlashFullOverlay`).
pub(super) fn loot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let who = |world: &World, v: &Value| -> Result<u32, BrpError> {
        match v {
            Value::Number(n) => n.as_u64().map(|n| n as u32).ok_or_else(|| bad("an id")),
            Value::String(t) => object_of(world, t),
            _ => Err(bad("a tag or an id")),
        }
    };
    let container = param(&params, "container").map(|v| who(world, v)).transpose()?;
    let item = param(&params, "item").map(|v| who(world, v)).transpose()?;
    let selected = param(&params, "into").and_then(Value::as_str) == Some("selected");
    let into = match param(&params, "into") {
        Some(v) if !selected => Some(who(world, v)?),
        _ => None,
    };
    let to_default = paragon_core::game::party::selection::controlled(&world.resource::<ScriptWorld>().0);
    if into.is_none() && to_default == paragon_core::scripting::value::OBJECT_INVALID {
        return Err(bad("nobody is controlled, give `into`"));
    }
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let to = into.unwrap_or(to_default);
            let placeable = script
                .0
                .get(to)
                .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Placeable);
            // The tags before the take: a merged item is gone after it.
            let tags: std::collections::HashMap<u32, String> = container
                .into_iter()
                .filter_map(|c| script.0.get(c))
                .flat_map(|c| script.0.backpack(c.id).iter().copied())
                .chain(item)
                .filter_map(|i| Some((i, script.0.get(i)?.tag.clone())))
                .collect();
            let taken =
                crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                    match (container, item) {
                        (Some(c), None) => Ok(paragon_core::game::items::loot::acquire_all_items(&mut f.game, to, c)),
                        (c, Some(i)) => {
                            if let Some(c) = c
                                && !f.game.world.backpack(c).contains(&i)
                            {
                                return Err(bad("the container does not hold that item"));
                            }
                            Ok(if placeable {
                                paragon_core::game::items::loot::container_acquire_item(&mut f.game, to, i)
                            } else {
                                paragon_core::game::items::loot::acquire_item(&mut f.game, to, i)
                            })
                        }
                        (None, None) => Err(bad("loot wants a container or an item")),
                    }
                })?;
            let moved: Vec<Value> = taken
                .moved
                .iter()
                .map(|&i| json!({ "id": i, "tag": tags.get(&i) }))
                .collect();
            Ok(json!({ "receiver": to, "moved": moved, "failed": taken.failed }))
        })
    })
}
