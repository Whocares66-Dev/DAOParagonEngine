//! Test helpers the item property command tests of several files share.

pub(crate) mod tests {

    use crate::game::effects::{DURATION_EQUIPPED, EffectData};
    use crate::game::items::ITEM_PROPERTIES;
    use crate::game::items::item_props::{IP_ON_HIT, IP_PASSIVE};
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::GET_ITEM_PROPERTY_POWER;
    use crate::scripting::machine::Host;
    use crate::scripting::machine::Machine;
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// Fixture: the effect type of property 14's row (`itemprps.Effect`, modify property).
    pub(crate) const MODIFY_PROPERTY: i32 = 1012;

    /// Properties 10 and 11 are on-hit with a visual each, 12 passive with a visual, 13 on-hit with none, 14 passive
    /// with an effect and no visual.
    pub(crate) struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (ITEM_PROPERTIES, "IPType", 10 | 11 | 13) => Some(IP_ON_HIT),
                (ITEM_PROPERTIES, "IPType", 12) => Some(IP_PASSIVE),
                (ITEM_PROPERTIES, "VFX", 10) => Some(5000),
                (ITEM_PROPERTIES, "VFX", 11) => Some(5001),
                (ITEM_PROPERTIES, "VFX", 12) => Some(5002),
                (ITEM_PROPERTIES, "IPType", 14) => Some(IP_PASSIVE),
                (ITEM_PROPERTIES, "Effect", 14) => Some(MODIFY_PROPERTY),
                (ITEM_PROPERTIES, "Int0", 14) => Some(3),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// An item worn by the hero with the properties (ids with powers), each with an effect of its own on the hero, made by
    /// the item, whose id the item keeps at the property's index.
    pub(crate) fn worn(w: &mut World, props: &[(i32, i32)]) -> (u32, u32) {
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.base_item = 2;
        data.owner = hero;
        data.props.properties = props.iter().map(|p| p.0).collect();
        data.props.powers = props.iter().map(|p| p.1).collect();
        data.props.property_effects = (0..props.len() as i32).map(|n| 100 + n).collect();
        w.get_mut(item).unwrap().item = Some(data);
        let o = w.get_mut(hero).unwrap();
        o.equipped.insert(0, item);
        for n in 0..props.len() as i32 {
            o.effects.push(EffectData {
                id: 100 + n,
                kind: 1012,
                creator: item,
                duration_type: DURATION_EQUIPPED,
                script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                    ints: vec![3, 0],
                    floats: vec![1.0, 0.0],
                    ..crate::game::data_arrays::Lists::default()
                }),
                ..Default::default()
            });
        }
        (hero, item)
    }

    /// The properties whose visuals are on the item: its valid effects (an ended one stays listed, invalid, until the item's
    /// update).
    pub(crate) fn shown(w: &World, item: u32) -> Vec<i32> {
        let listed = &w.get(item).unwrap().effects;
        listed.iter().filter(|e| !e.invalid).map(|e| e.ability).collect()
    }

    /// An item the hero holds but does not wear, with the properties (ids with powers).
    pub(crate) fn unworn(w: &mut World, props: &[(i32, i32)]) -> (u32, u32) {
        let (hero, item) = worn(w, props);
        let o = w.get_mut(hero).unwrap();
        o.equipped.clear();
        o.effects.clear();
        (hero, item)
    }

    /// The effects on the hero made by the item and kept while it is worn (duration type 4).
    pub(crate) fn made_by(w: &World, hero: u32, item: u32) -> Vec<i32> {
        w.get(hero)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.creator == item && e.duration_type == DURATION_EQUIPPED)
            .map(|e| e.id)
            .collect()
    }

    /// The script's `GetItemPropertyPower(oItem, nProperty, bIncludeSubItems)` (`GETITEMPROPERTYPOWER` 0x00665570 pops the
    /// object, the id, then the flag): the int pushed.
    pub(crate) fn power_of(f: &mut Functions<'_>, item: u32, id: i32, sub_items: i32) -> i32 {
        let mut m = Machine::default();
        m.push(Value::Int(sub_items));
        m.push(Value::Int(id));
        m.push(Value::Object(item));
        f.call(&mut m, GET_ITEM_PROPERTY_POWER, 0).unwrap();
        m.pop_int().unwrap()
    }

    /// A rune of `item`, with the properties, in its rune slots (+0x4BC) after the ones it has.
    pub(crate) fn rune(w: &mut World, item: u32, props: &[(i32, i32)]) -> u32 {
        let rune = w.add(
            ObjectType::Item,
            "r",
            "r",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.props.properties = props.iter().map(|p| p.0).collect();
        data.props.powers = props.iter().map(|p| p.1).collect();
        data.props.property_effects = vec![-1; props.len()];
        w.get_mut(rune).unwrap().item = Some(data);
        w.get_mut(item).unwrap().item.as_mut().unwrap().runes.push(rune);
        rune
    }
}
