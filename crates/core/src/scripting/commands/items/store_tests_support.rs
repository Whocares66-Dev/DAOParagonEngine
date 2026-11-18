//! Test helpers the store command tests of several files share.

pub(crate) mod tests {
    use crate::game::items::ItemTemplate;
    use crate::game::store::load::{Source, load};
    use crate::game::store::{StoreFields, StoreStock, StoreTemplate, get};
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// bitm_base StackSize: row 27 arrows 99, the rest 1.
    pub(crate) struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 6 && column.eq_ignore_ascii_case("StackSize")).then_some(if row == 27 { 99 } else { 1 })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
            let (base, value) = match resref {
                "sword" => (2, 7),
                "arrows" => (27, 11),
                "potion" => (30, 100),
                _ => return None,
            };
            Some(ItemTemplate {
                base_item: base,
                stack: 1,
                cost: value,
                tag: resref.into(),
                ability: -1,
                ..Default::default()
            })
        }
    }

    pub(crate) struct Scene {
        pub(crate) world: World,
        pub(crate) hero: u32,
        pub(crate) store: u32,
    }

    pub(crate) fn scene(template: StoreTemplate) -> Scene {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        let store = world.add(ObjectType::Store, "store", "store", area, Vec3::ZERO);
        world.get_mut(hero).unwrap().state.insert("money", 1000);
        let mut s = Scene { world, hero, store };
        s.with(|f| load(f, store, Some(&template), Source::Area(&StoreFields::default())));
        s
    }

    impl Scene {
        pub(crate) fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
            let mut f = crate::scripting::delivery::functions(&mut self.world);
            f.game.tables = Some(&Tables);
            call(&mut f)
        }

        pub(crate) fn purse(&self) -> i32 {
            self.world.money(self.hero)
        }

        pub(crate) fn held(&self, who: u32) -> Vec<(String, i32)> {
            self.world
                .backpack(who)
                .iter()
                .map(|i| {
                    let o = self.world.get(*i).unwrap();
                    (o.resref.clone(), o.item.as_ref().map_or(1, |d| d.stack.max(1)))
                })
                .collect()
        }

        pub(crate) fn world_first(&self, who: u32) -> u32 {
            self.world.backpack(who)[0]
        }

        pub(crate) fn gold(&self) -> i32 {
            get(&self.world, self.store).unwrap().money()
        }
    }

    /// A template of the given stock (template, stack, endless) selling at 150 percent and buying at 25, `tweak` over it.
    pub(crate) fn stock_of(items: &[(&str, i32, bool)], tweak: impl FnOnce(&mut StoreFields)) -> StoreTemplate {
        let mut fields = StoreFields {
            markup: Some(150),
            markdown: Some(25),
            ..Default::default()
        };
        tweak(&mut fields);
        StoreTemplate {
            fields,
            items: items
                .iter()
                .map(|(r, s, i)| StoreStock {
                    resref: (*r).into(),
                    stack: Some(*s),
                    infinite: *i,
                })
                .collect(),
        }
    }

    impl Scene {
        pub(crate) fn item_infinite(&self, item: u32) -> bool {
            self.world.get(item).unwrap().item.as_ref().unwrap().props.infinite
        }
    }
}
