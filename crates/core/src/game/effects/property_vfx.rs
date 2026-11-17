//! An item's property visuals (#353): the visual effect an `itemprps` row's `VFX` puts on the item that has the property (the
//! glow of a weapon or armour), as `CCItem` keeps and drives them. Read in the GOG exe (CCItem::ApplyProperty 0x00759190,
//! `ApplyPropertyVfx` 0x00758FD0, `ApplyLastOnHitPropertyVfx` 0x00759880, `RemovePropertyVfx` 0x007579F0, `RemovePropertyEffects`
//! 0x00757CF0, `RemoveCreatedEffects` 0x00757B90, `SetPropertyVfxId` 0x007536C0, `IsCurrentVfxProperty` 0x00752D60,
//! `ForScript_RemoveItemProperty` 0x006B3540); the table's columns in DAOLib dev/gda_schema.csv (itemprps `IPType`, `VFX`;
//! bitm_base `SuppressPropertyVFX`).
//!
//! - **A passive property (IPType 1)** puts its `VFX` row, when it has one, on the item as a visual effect (type 4, duration type
//!   4, ability the property's id, creator the outer item) in the holder of the item whose list it is (a rune's own, for a rune
//!   of the outer item), and the effect's id is kept in that item's list at the property's index (0x00759190, at 0x007594EB).
//! - **An on-hit property (IPType 2)** has one shown at a time, by `ApplyPropertyVfx`: none where the outer item's wearer is
//!   missing, or a party member in stealth (the stealth visual takes the place: `ApplyHandItemStealth` takes this one off, and
//!   `ClearHandItemStealth` puts it back by `ApplyLastOnHitPropertyVfx`); none where the property is the one already shown;
//!   and where the base item suppresses them (`SuppressPropertyVFX`) or the power is below the shown one's, the property is
//!   given no visual (id -1). Otherwise, for a row with a `VFX`, the shown one is taken off and this one put on the outer item.
//!   `ApplyLastOnHitPropertyVfx` shows the LAST on-hit property of the list, then, if none, the first rune's that has one.
//! - The exe sets the holder's keep byte (+0x75) while it removes an item's own effects here, which leaves an ended effect on the
//!   list; Paragon's one model of an ended effect takes it off at once (effects/manager.rs). What the byte still decides is the
//!   picture's stop, at once with no cessation played (`RemoveVisualEffect` 0x007A0150): `RemovePropertyEffects` sets it.
//!
//! The item's virtual slot +0x64 that `ApplyProperty`, `ApplyProperties` and the removals end with is a bare `RET` for a `CCItem`
//! (its vftable 0x00B1C61C holds `Stub::NoOp`, 0x005BDCF0, at +0x64): nothing is left to do here.

use super::manager::{EffectFilter, Test};
use super::{DURATION_EQUIPPED, NO_PROPERTY_VFX, TYPE_VISUAL_EFFECT};
use crate::scripting::functions::Functions;

/// itemprps: the type of a property (1 passive, 2 on hit) and its visual's row.
const IP_ON_HIT: i32 = 2;
const COLUMN_VFX: &str = "VFX";
/// bitm_base's `SuppressPropertyVFX` (0x6E6F65B3), the base item's.
const COLUMN_SUPPRESS: &str = "SuppressPropertyVFX";

impl Functions<'_> {
    /// `CCItem::SetPropertyVfxId` (0x007536C0): the id of a property's visual effect at its index; an index past the list
    /// writes the exe's shared default and changes nothing.
    pub(crate) fn set_property_vfx_id(&mut self, item: u32, index: usize, id: i32) {
        let Some(i) = self.item_mut(item) else {
            return;
        };
        let n = i.props.properties.len();
        if i.property_vfx.effects.len() < n {
            i.property_vfx.effects.resize(n, -1);
        }
        if let Some(slot) = i.property_vfx.effects.get_mut(index) {
            *slot = id;
        }
    }

    /// The id of the visual effect kept for the property at an index (-1 for none).
    pub(crate) fn property_vfx_id(&self, item: u32, index: usize) -> i32 {
        self.item(item)
            .and_then(|i| i.property_vfx.effects.get(index).copied())
            .unwrap_or(-1)
    }

    /// `CCItem::IsCurrentVfxProperty` (0x00752D60).
    pub(crate) fn is_current_vfx_property(&self, item: u32, property: i32) -> bool {
        self.item(item).is_some_and(|i| i.property_vfx.current == property)
    }

    /// A visual effect (type 4, duration type 4) of a row, by a property, put in a holder: `CGameEffect(4)`, its integer 0 the
    /// row, its ability the property, its creator the outer item (0x00759135 `SetCreatorFromObjectId`), `AddEffect`. The
    /// effect's id.
    fn add_property_vfx_effect(&mut self, holder: u32, outer: u32, row: i32, property: i32) -> i32 {
        // 0x007594F0 `SetCreatorFromObjectId` (0x0079F410; the call at 0x0075954F): an area of effect stands for its own creator (never an item).
        let mut e = self.new_effect(TYPE_VISUAL_EFFECT, crate::game::effects::creator_of(self.world, outer));
        e.duration_type = DURATION_EQUIPPED;
        e.ints = vec![row];
        e.ability = property;
        let id = e.id;
        self.hold_effect(holder, e);
        id
    }

    /// The passive property's visual (`ApplyProperty` 0x00759190 at 0x007594EB): its row's `VFX`, when it has one, put on the
    /// item whose list it is, and its id kept at the index (-1 where there is none: the exe stores it either way).
    pub(crate) fn apply_passive_property_vfx(&mut self, item: u32, outer: u32, index: usize, property: i32) {
        let row = self.property_int(property, COLUMN_VFX);
        let id = if row != 0 {
            self.add_property_vfx_effect(item, outer, row, property)
        } else {
            -1
        };
        self.set_property_vfx_id(item, index, id);
    }

    /// `CCItem::ApplyPropertyVfx` (0x00758FD0): `item` is the item whose list the property is in, `outer` the item that
    /// is worn (the same, but for a rune), whose wearer decides and whose holder gets the effect.
    pub(crate) fn apply_property_vfx(&mut self, item: u32, outer: u32, index: usize, property: i32, power: i32) {
        // The wearer, found by the outer item's +0x4A8; a party member in stealth shows the stealth visual instead (the
        // stealth flag +0x7F0 and `InPartyByte` 0x0069F140).
        let Some(wearer) = self.wearer(outer) else {
            return;
        };
        let stealthed = self
            .world
            .get(wearer)
            .is_some_and(|o| o.state.get("stealth").copied().unwrap_or(0) != 0);
        if stealthed && crate::game::creature_update::party_byte(self.world, wearer) {
            return;
        }
        let Some(o) = self.item(outer) else {
            return;
        };
        if property == o.property_vfx.current {
            return;
        }
        let (base, shown_power) = (o.base_item, o.property_vfx.power);
        let suppressed = self
            .data
            .and_then(|d| d.m2da_int(crate::game::items::BITM_BASE, COLUMN_SUPPRESS, base, ""))
            .unwrap_or(0)
            != 0;
        if power < shown_power || suppressed {
            self.set_property_vfx_id(item, index, -1);
            return;
        }
        let row = self.property_int(property, COLUMN_VFX);
        if row == 0 {
            return;
        }
        self.remove_property_vfx(item, outer);
        let id = self.add_property_vfx_effect(outer, outer, row, property);
        if let Some(o) = self.item_mut(outer) {
            o.property_vfx.current = property;
            o.property_vfx.power = power;
        }
        self.set_property_vfx_id(item, index, id);
    }

    /// `CCItem::ApplyLastOnHitPropertyVfx` (0x00759880): shows the last IPType-2 property of the item's list, and failing
    /// that the first of its runes' lists that has one. Whether one was shown.
    pub(crate) fn apply_last_on_hit_property_vfx(&mut self, item: u32, outer: u32) -> bool {
        let list = self.item_properties(item);
        for (index, (property, power)) in list.iter().enumerate().rev() {
            if self.property_int(*property, "IPType") == IP_ON_HIT {
                self.apply_property_vfx(item, outer, index, *property, *power);
                return true;
            }
        }
        for rune in self.runes_of(item) {
            if self.item(rune).is_some() && self.apply_last_on_hit_property_vfx(rune, outer) {
                return true;
            }
        }
        false
    }

    /// `CCItem::RemovePropertyVfx` (0x007579F0): the shown property's effect off the outer item (the effects of its creator, of
    /// duration type 4 and the property's ability, the protected ones too), its id forgotten where `item`'s list has the
    /// property, and nothing shown.
    pub(crate) fn remove_property_vfx(&mut self, item: u32, outer: u32) {
        let Some(shown) = self.item(outer).map(|i| i.property_vfx.current) else {
            return;
        };
        if shown == NO_PROPERTY_VFX {
            return;
        }
        let mine = move |e: &super::EffectData| e.creator == outer && e.ability == shown;
        let filter = EffectFilter::default()
            .require(Test::DurationType(DURATION_EQUIPPED))
            .require(Test::When(&mine));
        self.remove_matching_effects(outer, filter, true);
        // The index is looked up with `item`'s own shown property (this+0x6D8), as the exe does: a rune's is its own.
        let own = self.item(item).map_or(NO_PROPERTY_VFX, |i| i.property_vfx.current);
        if let Some(at) = self.item_properties(item).iter().position(|p| p.0 == own) {
            self.set_property_vfx_id(item, at, -1);
        }
        if let Some(o) = self.item_mut(outer) {
            o.property_vfx.current = NO_PROPERTY_VFX;
            o.property_vfx.power = 0;
        }
    }

    /// `CCItem::RemovePropertyEffects` (0x00757CF0): the effect kept for the property at an index (+0x6BC) off the creature
    /// (`RemoveMatchingEffects` by `IdIs`, the protected ones too, 0x00757D81) and its id forgotten (-1, 0x00757DAE); then
    /// the property's visual (+0x6CC) off the item's own holder with its keep byte (+0x75) on, so the visual goes at once
    /// (0x00757E04..0x00757E0D), its id forgotten (0x00757E3B); and the shown property (+0x6D8) let go where it is this one
    /// (0x00757E6E). The item's slot +0x64 after (0x00757E8D) is `Stub::NoOp` for a `CCItem`.
    pub(crate) fn remove_property_effects(&mut self, item: u32, creature: u32, index: usize) {
        let effect = self
            .item(item)
            .and_then(|i| i.props.property_effects.get(index).copied())
            .unwrap_or(-1);
        let filter = EffectFilter::default().require(Test::Id(effect));
        self.remove_matching_effects(creature, filter, true);
        if let Some(slot) = self
            .item_mut(item)
            .and_then(|i| i.props.property_effects.get_mut(index))
        {
            *slot = -1;
        }
        let id = self.property_vfx_id(item, index);
        super::apply::keeping(self, item, |f| {
            let filter = EffectFilter::default().require(Test::Id(id));
            f.remove_matching_effects(item, filter, true);
        });
        self.set_property_vfx_id(item, index, -1);
        let property = self.item_properties(item).get(index).map(|p| p.0);
        if let (Some(property), Some(i)) = (property, self.item_mut(item))
            && property == i.property_vfx.current
        {
            i.property_vfx.current = NO_PROPERTY_VFX;
            i.property_vfx.power = 0;
        }
    }

    /// `CCItem::RemoveCreatedEffects` (0x00757B90)'s part for the item's own holder, run when it is taken off: the effects its
    /// creator made there (duration type 4: its own visuals, the stealth and ghost ones too) come off, the shown property is
    /// let go, and the ids of its properties' visuals are forgotten (`ClearPropertyEffectIds` 0x00753BE0).
    pub(crate) fn remove_created_item_vfx(&mut self, item: u32, creator: u32) {
        let made = move |e: &super::EffectData| e.creator == creator;
        let filter = EffectFilter::default()
            .require(Test::DurationType(DURATION_EQUIPPED))
            .require(Test::When(&made));
        self.remove_matching_effects(item, filter, true);
        self.remove_property_vfx(item, item);
        if let Some(i) = self.item_mut(item) {
            i.property_vfx.effects.iter_mut().for_each(|e| *e = -1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// Property 10 is an on-hit property with a visual, 11 another (power compared), 12 a passive one with a visual, 13 an
    /// on-hit one with none; base item 1 suppresses property visuals.
    struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (107, "IPType", 10 | 11 | 13) => Some(2),
                (107, "IPType", 12) => Some(1),
                (107, "VFX", 10) => Some(5000),
                (107, "VFX", 11) => Some(5001),
                (107, "VFX", 12) => Some(5002),
                (6, "SuppressPropertyVFX", 1) => Some(1),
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

    /// A worn weapon of a base item with the given properties (ids with powers).
    fn worn(w: &mut World, base: i32, props: &[(i32, i32)]) -> (u32, u32) {
        let creature = w.hero();
        let area = w.get(creature).unwrap().area;
        let id = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.base_item = base;
        data.owner = creature;
        data.props.properties = props.iter().map(|p| p.0).collect();
        data.props.powers = props.iter().map(|p| p.1).collect();
        data.props.property_effects = vec![-1; props.len()];
        w.get_mut(id).unwrap().item = Some(data);
        w.get_mut(creature).unwrap().equipped.insert(0, id);
        (creature, id)
    }

    /// The abilities of the item's valid effects (an ended one stays listed, invalid, until the item's update).
    fn shown(w: &World, item: u32) -> Vec<i32> {
        let listed = &w.get(item).unwrap().effects;
        listed.iter().filter(|e| !e.invalid).map(|e| e.ability).collect()
    }

    /// Only one on-hit property is shown at a time, the stronger one, and a weaker one is not shown after it (0x00758FD0); the
    /// engine shows the last of the list (0x00759880).
    #[test]
    fn the_strongest_on_hit_property_is_the_one_shown() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (11, 2)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        assert_eq!(shown(f.world, item), vec![10]);
        f.apply_property_vfx(item, item, 1, 11, 2);
        assert_eq!(shown(f.world, item), vec![10], "a weaker property does not replace it");
        assert_eq!(f.property_vfx_id(item, 1), -1);
        f.apply_property_vfx(item, item, 1, 11, 4);
        assert_eq!(
            shown(f.world, item),
            vec![11],
            "a stronger one does, the old one taken off"
        );
        assert!(f.is_current_vfx_property(item, 11));
    }

    /// A base item that suppresses property visuals shows none; a party member in stealth shows none either, until the stealth
    /// is cleared and the last on-hit property is put back (ClearHandItemStealth 0x006BC340).
    #[test]
    fn suppressed_or_stealthed_nothing_is_shown_and_clearing_restores_it() {
        let mut w = World::default();
        let (_, plain) = worn(&mut w, 1, &[(10, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.apply_last_on_hit_property_vfx(plain, plain));
        assert!(shown(f.world, plain).is_empty());

        let mut w = World::default();
        let (hero, item) = worn(&mut w, 2, &[(13, 1), (10, 3)]);
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        // Its party byte (+0xC95), as its update makes it.
        crate::game::creature_update::refresh_party_byte(&mut w, hero);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.apply_last_on_hit_property_vfx(item, item));
        assert!(
            shown(f.world, item).is_empty(),
            "the hero is in the party and in stealth"
        );
        f.world.get_mut(hero).unwrap().state.insert("stealth", 0);
        f.apply_last_on_hit_property_vfx(item, item);
        assert_eq!(shown(f.world, item), vec![10]);
    }

    /// Taking a property visual off lets the shown one go, so a later property can be shown (0x007579F0), and an unequipped
    /// item loses all it made on itself (0x00757B90).
    #[test]
    fn taking_the_item_off_takes_its_visuals_off() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(12, 1), (10, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_passive_property_vfx(item, item, 0, 12);
        f.apply_property_vfx(item, item, 1, 10, 3);
        assert_eq!(shown(f.world, item), vec![12, 10]);
        f.remove_created_item_vfx(item, item);
        assert!(shown(f.world, item).is_empty());
        assert!(!f.is_current_vfx_property(item, 10));
        assert_eq!(f.property_vfx_id(item, 0), -1);
    }

    /// `IsCurrentVfxProperty` (0x00752D60): true for the id the item holds as shown (+0x6D8, CMP and SETZ at 0x00752D66),
    /// false for any other, another property of the same item included.
    #[test]
    fn is_current_vfx_property_is_true_for_the_shown_id_only() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (11, 2)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        assert!(f.is_current_vfx_property(item, 10));
        assert!(!f.is_current_vfx_property(item, 11));
        assert!(!f.is_current_vfx_property(item, 12));
    }

    /// An item showing nothing holds NO_PROPERTY_VFX (`InitDefaults` 0x00752E90): no real id is current, the placeholder is.
    #[test]
    fn is_current_vfx_property_of_an_item_showing_nothing_is_false() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3)]);
        let f = Functions::new(&mut w);
        assert!(!f.is_current_vfx_property(item, 10));
        assert!(f.is_current_vfx_property(item, NO_PROPERTY_VFX));
    }

    /// The shown visual taken off sets +0x6D8 back to NO_PROPERTY_VFX (`RemovePropertyEffects` at 0x00757E76): the property
    /// it held is no longer current.
    #[test]
    fn is_current_vfx_property_is_false_once_the_shown_visual_is_taken_off() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, 2, &[(10, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        assert!(f.is_current_vfx_property(item, 10));
        f.remove_property_effects(item, hero, 0);
        assert!(!f.is_current_vfx_property(item, 10));
        assert!(f.is_current_vfx_property(item, NO_PROPERTY_VFX));
    }

    /// Functions over a world with the test tables.
    fn with_tables<'a>(w: &'a mut World, data: &'a Tables) -> Functions<'a> {
        let mut f = Functions::new(w);
        f.data = Some(data);
        f
    }

    /// An item nobody wears (+0x4A8 -1) shows nothing and keeps no id (JZ at 0x00759006).
    #[test]
    fn apply_property_vfx_without_a_wearer_does_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, 2, &[(10, 3)]);
        w.get_mut(hero).unwrap().equipped.clear();
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.set_property_vfx_id(item, 0, 77);
        f.apply_property_vfx(item, item, 0, 10, 3);
        assert!(shown(f.world, item).is_empty());
        assert_eq!(f.property_vfx_id(item, 0), 77);
        assert!(f.is_current_vfx_property(item, NO_PROPERTY_VFX));
    }

    /// A wearer in stealth (+0x7F0) with its party byte (+0xC95) set shows nothing (0x00759020..0x00759032).
    #[test]
    fn apply_property_vfx_of_a_stealthed_party_wearer_does_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, 2, &[(10, 3)]);
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        w.get_mut(hero).unwrap().creature.timers.party_byte = true;
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.set_property_vfx_id(item, 0, 77);
        f.apply_property_vfx(item, item, 0, 10, 3);
        assert!(shown(f.world, item).is_empty());
        assert_eq!(f.property_vfx_id(item, 0), 77);
    }

    /// Stealth alone, or the party byte alone, does not stop the visual: both are needed.
    #[test]
    fn apply_property_vfx_needs_both_stealth_and_the_party_byte_to_stop() {
        for (stealth, party) in [(1, false), (0, true)] {
            let mut w = World::default();
            let (hero, item) = worn(&mut w, 2, &[(10, 3)]);
            w.get_mut(hero).unwrap().state.insert("stealth", stealth);
            w.get_mut(hero).unwrap().creature.timers.party_byte = party;
            let data = Tables;
            let mut f = with_tables(&mut w, &data);
            f.apply_property_vfx(item, item, 0, 10, 3);
            assert_eq!(shown(f.world, item), vec![10], "stealth {stealth}, party byte {party}");
        }
    }

    /// The property already shown (+0x6D8) is left as it is: its effect stays and the index's id is untouched (0x0075903C).
    #[test]
    fn apply_property_vfx_of_the_shown_property_changes_nothing() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (10, 9)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        let before = ids(f.world, item);
        f.set_property_vfx_id(item, 1, 77);
        f.apply_property_vfx(item, item, 1, 10, 9);
        assert_eq!(ids(f.world, item), before);
        assert_eq!(f.property_vfx_id(item, 1), 77);
        assert_eq!(f.item(item).unwrap().property_vfx.power, 3);
    }

    /// A base item with SuppressPropertyVFX gives the property id -1 and adds nothing (0x0075907F, 0x00759163).
    #[test]
    fn apply_property_vfx_of_a_suppressing_base_item_stores_minus_one() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 1, &[(10, 3)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.set_property_vfx_id(item, 0, 77);
        f.apply_property_vfx(item, item, 0, 10, 3);
        assert!(shown(f.world, item).is_empty());
        assert_eq!(f.property_vfx_id(item, 0), -1);
        let v = &f.item(item).unwrap().property_vfx;
        assert_eq!((v.current, v.power), (NO_PROPERTY_VFX, 0));
    }

    /// A power below the shown one's gives -1 and leaves the shown visual, property and power (JC at 0x00759079).
    #[test]
    fn apply_property_vfx_of_a_weaker_power_stores_minus_one_and_keeps_the_shown() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (11, 2)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        let first = f.property_vfx_id(item, 0);
        f.set_property_vfx_id(item, 1, 77);
        f.apply_property_vfx(item, item, 1, 11, 2);
        assert_eq!(f.property_vfx_id(item, 1), -1);
        assert_eq!(ids(f.world, item), vec![first]);
        assert_eq!(f.property_vfx_id(item, 0), first);
        let v = &f.item(item).unwrap().property_vfx;
        assert_eq!((v.current, v.power), (10, 3));
    }

    /// An equal power is not below the shown one's: the other property replaces it.
    #[test]
    fn apply_property_vfx_of_an_equal_power_replaces_the_shown() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (11, 3)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        f.apply_property_vfx(item, item, 1, 11, 3);
        assert_eq!(shown(f.world, item), vec![11]);
        assert_eq!(f.property_vfx_id(item, 0), -1);
    }

    /// A property whose VFX row is 0 changes nothing: the shown visual stays and no id is stored (0x007590DA).
    #[test]
    fn apply_property_vfx_of_a_property_without_a_visual_changes_nothing() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (13, 5)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        let first = f.property_vfx_id(item, 0);
        f.set_property_vfx_id(item, 1, 77);
        f.apply_property_vfx(item, item, 1, 13, 5);
        assert_eq!(ids(f.world, item), vec![first]);
        assert_eq!(f.property_vfx_id(item, 0), first);
        assert_eq!(f.property_vfx_id(item, 1), 77);
        let v = &f.item(item).unwrap().property_vfx;
        assert_eq!((v.current, v.power), (10, 3));
    }

    /// The effect put on: a visual effect, duration type 4, int 0 the VFX row, ability the property, creator the outer item,
    /// in the outer item's holder; the old one taken off first (0x00759110..0x00759143).
    #[test]
    fn apply_property_vfx_puts_a_visual_effect_of_the_row_on_the_outer_item() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, 2, &[(10, 3), (11, 4)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        f.apply_property_vfx(item, item, 1, 11, 4);
        let listed = &f.world.get(item).unwrap().effects;
        let effects: Vec<_> = listed.iter().filter(|e| !e.invalid).collect();
        assert_eq!(effects.len(), 1, "the old visual is taken off");
        let e = effects[0];
        assert_eq!(e.kind, TYPE_VISUAL_EFFECT);
        assert_eq!(e.duration_type, DURATION_EQUIPPED);
        assert_eq!(e.ints, vec![5001]);
        assert_eq!(e.ability, 11);
        assert_eq!(e.creator, item);
        assert!(f.world.get(hero).unwrap().effects.is_empty());
    }

    /// Shown, the outer item holds the property and power (0x00759154, 0x0075915A), and the effect's id is kept at the
    /// index of the list the property is in: a rune's own, the effect on the outer item (0x0075916C, ECX this).
    #[test]
    fn apply_property_vfx_of_a_rune_keeps_the_id_in_the_runes_list() {
        let mut w = World::default();
        let (_, outer) = worn(&mut w, 2, &[]);
        let area = w.get(outer).unwrap().area;
        let rune = w.add(ObjectType::Item, "r", "r", area, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.props.properties = vec![12, 10];
        data.props.powers = vec![1, 3];
        w.get_mut(rune).unwrap().item = Some(data);
        let tables = Tables;
        let mut f = with_tables(&mut w, &tables);
        f.apply_property_vfx(rune, outer, 1, 10, 3);
        let id = ids(f.world, outer);
        assert_eq!(id.len(), 1);
        assert_eq!(f.property_vfx_id(rune, 1), id[0]);
        assert_eq!(f.property_vfx_id(outer, 1), -1);
        assert!(f.world.get(rune).unwrap().effects.is_empty());
        let v = &f.item(outer).unwrap().property_vfx;
        assert_eq!((v.current, v.power), (10, 3));
    }

    /// A worn item with an on-hit (10) and a passive (12) property, whose kept effects on the hero are 900 (an equipped
    /// one) and 901, and an effect 902 on the hero that no property keeps.
    fn kept(w: &mut World) -> (u32, u32) {
        let (hero, item) = worn(w, 2, &[(10, 3), (12, 1)]);
        let effect = |id, duration_type| super::super::EffectData {
            id,
            kind: TYPE_VISUAL_EFFECT,
            duration_type,
            ..Default::default()
        };
        w.get_mut(hero).unwrap().effects = vec![
            effect(900, DURATION_EQUIPPED),
            effect(901, DURATION_EQUIPPED),
            effect(902, 0),
        ]
        .into();
        w.get_mut(item).unwrap().item.as_mut().unwrap().props.property_effects = vec![900, 901];
        (hero, item)
    }

    /// The ids of the holder's valid effects (an ended one stays listed, invalid, until the holder's update).
    fn ids(w: &World, holder: u32) -> Vec<i32> {
        let listed = &w.get(holder).unwrap().effects;
        listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect()
    }

    /// The effect kept at the index (+0x6BC) comes off the creature by its id (`IdIs`, 0x00757D6E), the protected ones
    /// too (PUSH 1 at 0x00757D77): the equipped effect 900 goes.
    #[test]
    fn remove_property_effects_takes_the_kept_effect_off_the_creature_protected_too() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let mut f = Functions::new(&mut w);
        f.remove_property_effects(item, hero, 0);
        assert!(!ids(f.world, hero).contains(&900));
    }

    /// Only the effect of the kept id comes off the creature: the other property's (901) and one no property keeps (902) stay.
    #[test]
    fn remove_property_effects_leaves_the_creatures_other_effects() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let mut f = Functions::new(&mut w);
        f.remove_property_effects(item, hero, 0);
        assert_eq!(ids(f.world, hero), [901, 902]);
    }

    /// The kept effect's id at the index is -1 after (0x00757DAE); the other index keeps its own.
    #[test]
    fn remove_property_effects_forgets_the_kept_effect_id() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let mut f = Functions::new(&mut w);
        f.remove_property_effects(item, hero, 0);
        assert_eq!(f.item(item).unwrap().props.property_effects, [-1, 901]);
    }

    /// The item's two property visuals, their pictures made (engine int 2 the row, as `ApplyVisualEffect` 0x007A00A0 writes).
    fn shown_both(f: &mut Functions<'_>, item: u32) -> (i32, i32) {
        f.apply_property_vfx(item, item, 0, 10, 3);
        f.apply_passive_property_vfx(item, item, 1, 12);
        let (on_hit, passive) = (f.property_vfx_id(item, 0), f.property_vfx_id(item, 1));
        for e in f.world.get_mut(item).unwrap().effects.iter_mut() {
            e.engine.ints = vec![0, 0, 5000];
            e.visual_stopped = false;
        }
        f.world.pictures.stops.clear();
        (on_hit, passive)
    }

    /// The visual kept at the index (+0x6CC) comes off the item's own holder with its keep byte (+0x75) on
    /// (0x00757E04..0x00757E0D): its picture is stopped at once, no cessation played.
    #[test]
    fn remove_property_effects_takes_the_visual_off_the_item_at_once() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        let (on_hit, _) = shown_both(&mut f, item);
        f.remove_property_effects(item, hero, 0);
        assert!(!ids(f.world, item).contains(&on_hit));
        assert_eq!(f.world.pictures.stops, [(item, on_hit, true)]);
    }

    /// The visual kept at the index (+0x6CC) comes off the item's own holder by its id, the protected ones too (PUSH 1 at
    /// 0x00757DFA): the passive property's visual is of duration type 4 and goes.
    #[test]
    fn remove_property_effects_takes_the_visual_off_the_item_protected_too() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_passive_property_vfx(item, item, 1, 12);
        let passive = f.property_vfx_id(item, 1);
        assert_eq!(f.world.get(item).unwrap().effects[0].duration_type, DURATION_EQUIPPED);
        f.remove_property_effects(item, hero, 1);
        assert!(!ids(f.world, item).contains(&passive));
    }

    /// The keep byte (+0x75) is 0 again after (0x00757E0D): a visual taken off the item later plays its cessation.
    #[test]
    fn remove_property_effects_leaves_the_keep_byte_off() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        let (_, passive) = shown_both(&mut f, item);
        f.remove_property_effects(item, hero, 0);
        f.world.pictures.stops.clear();
        f.remove_effect(item, passive);
        assert_eq!(f.world.pictures.stops, [(item, passive, false)]);
    }

    /// The item's other visual, another property's, stays on it.
    #[test]
    fn remove_property_effects_leaves_the_items_other_visuals() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        let (_, passive) = shown_both(&mut f, item);
        f.remove_property_effects(item, hero, 0);
        assert_eq!(ids(f.world, item), [passive]);
    }

    /// The visual's id at the index is -1 after (0x00757E3B); the other index keeps its own.
    #[test]
    fn remove_property_effects_forgets_the_visual_id() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        let (_, passive) = shown_both(&mut f, item);
        f.remove_property_effects(item, hero, 0);
        assert_eq!(f.property_vfx_id(item, 0), -1);
        assert_eq!(f.property_vfx_id(item, 1), passive);
    }

    /// The property at the index being the shown one (+0x6D8), the shown property becomes NO_PROPERTY_VFX and its power
    /// (+0x6DC) 0 (0x00757E6E..0x00757E80).
    #[test]
    fn remove_property_effects_lets_the_shown_property_go_when_it_is_this_one() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        f.remove_property_effects(item, hero, 0);
        let shown = &f.item(item).unwrap().property_vfx;
        assert_eq!((shown.current, shown.power), (NO_PROPERTY_VFX, 0));
    }

    /// Another property's removal (JNZ at 0x00757E74) leaves the shown property and its power as they were.
    #[test]
    fn remove_property_effects_keeps_the_shown_property_when_it_is_another() {
        let mut w = World::default();
        let (hero, item) = kept(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        f.remove_property_effects(item, hero, 1);
        let shown = &f.item(item).unwrap().property_vfx;
        assert_eq!((shown.current, shown.power), (10, 3));
    }

    /// A rune (an item nobody wears) with the given properties and runes of its own.
    fn rune(w: &mut World, props: &[(i32, i32)], runes: &[u32]) -> u32 {
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let id = w.add(ObjectType::Item, "r", "r", area, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.props.properties = props.iter().map(|p| p.0).collect();
        data.props.powers = props.iter().map(|p| p.1).collect();
        data.runes = runes.to_vec();
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    fn set_runes(w: &mut World, item: u32, runes: &[u32]) {
        w.get_mut(item).unwrap().item.as_mut().unwrap().runes = runes.to_vec();
    }

    /// The list is walked from its end (0x007598C2): the last on-hit property is applied, at its index, with its own power
    /// (+0x69C at the same index, 0x00759965), and the call answers true.
    #[test]
    fn apply_last_on_hit_property_vfx_shows_the_last_on_hit_property_with_its_power() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (11, 2)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        assert!(f.apply_last_on_hit_property_vfx(item, item));
        assert_eq!(shown(f.world, item), vec![11]);
        let v = &f.item(item).unwrap().property_vfx;
        assert_eq!((v.current, v.power), (11, 2));
        assert_eq!(ids(f.world, item), vec![f.property_vfx_id(item, 1)]);
        assert_eq!(f.property_vfx_id(item, 0), -1);
    }

    /// Only the last on-hit property is tried: one without a visual still ends the walk with true, the earlier one unshown.
    #[test]
    fn apply_last_on_hit_property_vfx_tries_only_the_last_on_hit_property() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (13, 1)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        assert!(f.apply_last_on_hit_property_vfx(item, item));
        assert!(shown(f.world, item).is_empty());
        assert!(f.is_current_vfx_property(item, NO_PROPERTY_VFX));
    }

    /// A passive property (IPType 1) and one with no row (IPType read as 0) are passed over (only 2 passes, 0x00759935).
    #[test]
    fn apply_last_on_hit_property_vfx_passes_over_properties_not_on_hit() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3), (12, 1), (99, 1)]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        assert!(f.apply_last_on_hit_property_vfx(item, item));
        assert_eq!(shown(f.world, item), vec![10]);
        assert_eq!(f.property_vfx_id(item, 1), -1);
        assert_eq!(f.property_vfx_id(item, 2), -1);
    }

    /// An on-hit property in the item's own list keeps its runes from being searched (JNZ at 0x00759997).
    #[test]
    fn apply_last_on_hit_property_vfx_with_an_own_on_hit_property_leaves_the_runes() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(10, 3)]);
        let r = rune(&mut w, &[(11, 5)], &[]);
        set_runes(&mut w, item, &[r]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        assert!(f.apply_last_on_hit_property_vfx(item, item));
        assert_eq!(shown(f.world, item), vec![10]);
        assert_eq!(f.property_vfx_id(r, 0), -1);
    }

    /// Failing its own list, the runes are searched in order, each recursed into (its own runes too) with the same outer
    /// item, and the first that shows one ends the search: a later rune is not touched (0x007599C3..0x00759A11).
    #[test]
    fn apply_last_on_hit_property_vfx_searches_the_runes_in_order_recursing() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(12, 1)]);
        let inner = rune(&mut w, &[(11, 4)], &[]);
        let first = rune(&mut w, &[(12, 1)], &[inner]);
        let second = rune(&mut w, &[(10, 9)], &[]);
        set_runes(&mut w, item, &[first, second]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        assert!(f.apply_last_on_hit_property_vfx(item, item));
        assert_eq!(shown(f.world, item), vec![11], "the visual is on the outer item");
        let id = ids(f.world, item);
        assert_eq!(f.property_vfx_id(inner, 0), id[0], "kept in the inner rune's list");
        assert_eq!(f.property_vfx_id(second, 0), -1);
        let v = &f.item(item).unwrap().property_vfx;
        assert_eq!((v.current, v.power), (11, 4));
        assert!(f.world.get(inner).unwrap().effects.is_empty());
    }

    /// A rune id that names no item is skipped and the next rune searched (JZ at 0x007599F8).
    #[test]
    fn apply_last_on_hit_property_vfx_skips_a_missing_rune() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[]);
        let r = rune(&mut w, &[(10, 3)], &[]);
        set_runes(&mut w, item, &[9999, r]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        assert!(f.apply_last_on_hit_property_vfx(item, item));
        assert_eq!(shown(f.world, item), vec![10]);
    }

    /// No on-hit property in the list or the runes: false, and what was shown stays (the flag returned at 0x00759A1F).
    #[test]
    fn apply_last_on_hit_property_vfx_without_one_answers_false_and_changes_nothing() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, 2, &[(12, 1)]);
        let r = rune(&mut w, &[(12, 1)], &[]);
        set_runes(&mut w, item, &[r]);
        let data = Tables;
        let mut f = with_tables(&mut w, &data);
        assert!(!f.apply_last_on_hit_property_vfx(item, item));
        assert!(shown(f.world, item).is_empty());
        f.apply_property_vfx(item, item, 0, 10, 3);
        let before = ids(f.world, item);
        assert!(!f.apply_last_on_hit_property_vfx(item, item));
        assert_eq!(ids(f.world, item), before);
        let v = &f.item(item).unwrap().property_vfx;
        assert_eq!((v.current, v.power), (10, 3));
    }
}
