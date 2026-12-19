//! Store records adapted to core's store loader.

use super::item_of_in;
use paragon_core::scripting::commands::Functions;
use paragon_formats::save::SavedStore;

/// A store the save kept, loaded over its template: the record handed to core's store load (`Store::LoadFromAreaStruct`
/// 0x007EB7F0, the save's branch), which has the rule. False where the store has no template.
pub fn apply_store(
    f: &mut Functions<'_>,
    id: u32,
    template: Option<&paragon_core::game::store::StoreTemplate>,
    s: &SavedStore,
) -> bool {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedStore {
        event_script,
        markup,
        markdown,
        gold,
        max_buy_price,
        will_not_buy,
        will_only_buy,
        items,
        id: _,       // the caller keys the object
        template: _, // the caller makes the object from it
        tag: _,      // the caller names the object
        position: _, // the store object is placed by its area
        max_items,
    } = s;
    if template.is_none() || f.game.world.store(id).is_none() {
        return false;
    }
    let items: Vec<_> = items.iter().map(|i| item_of_in(&f.game, i)).collect();
    let rows = |list: &[u32]| list.iter().map(|r| *r as i32).collect();
    let saved = paragon_core::game::store::load::SavedStore {
        event_script: event_script.as_deref().unwrap_or(""),
        fields: paragon_core::game::store::StoreFields {
            markup: *markup,
            markdown: *markdown,
            money: *gold,
            max_buy_price: *max_buy_price,
            will_not_buy: rows(will_not_buy),
            will_only_buy: rows(will_only_buy),
        },
        max_items: *max_items,
        items: &items,
    };
    paragon_core::game::store::load::load(
        &mut f.game,
        id,
        template,
        paragon_core::game::store::load::Source::Save(&saved),
    )
}
