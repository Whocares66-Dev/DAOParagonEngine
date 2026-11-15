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
//!   list; Paragon's one model of an ended effect takes it off at once (effects/manager.rs), nothing reads the difference.
//!
//! The item's virtual slot +0x64 that `ApplyProperty`, `ApplyProperties` and the removals end with is a bare `RET` for a `CCItem`
//! (its vftable 0x00B1C61C holds `Stub::NoOp`, 0x005BDCF0, at +0x64): nothing is left to do here.

use super::manager::{EffectFilter, Test};
use super::{DURATION_EQUIPPED, NO_PROPERTY_VFX, TYPE_VISUAL_EFFECT};
use crate::vm::functions::Functions;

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
        let mut e = self.new_effect(TYPE_VISUAL_EFFECT, crate::effects::creator_of(self.world, outer));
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
        if stealthed && crate::creature_update::party_byte(self.world, wearer) {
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
            .and_then(|d| d.m2da_int(crate::items::BITM_BASE, COLUMN_SUPPRESS, base, ""))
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

    /// `CCItem::RemovePropertyEffects` (0x00757CF0)'s part for the visual: the effect kept for the property at an index off the
    /// item's own holder, its id forgotten, and the shown property let go where it is this one.
    pub(crate) fn remove_property_effect_vfx(&mut self, item: u32, index: usize) {
        let id = self.property_vfx_id(item, index);
        let filter = EffectFilter::default().require(Test::Id(id));
        self.remove_matching_effects(item, filter, true);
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
    use crate::world::game::Data;
    use crate::world::{ObjectType, World};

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
        let mut data = crate::items::ItemData::of(&Default::default());
        data.base_item = base;
        data.owner = creature;
        data.props.properties = props.iter().map(|p| p.0).collect();
        data.props.powers = props.iter().map(|p| p.1).collect();
        data.props.property_effects = vec![-1; props.len()];
        w.get_mut(id).unwrap().item = Some(data);
        w.get_mut(creature).unwrap().equipped.insert(0, id);
        (creature, id)
    }

    fn shown(w: &World, item: u32) -> Vec<i32> {
        w.get(item).unwrap().effects.iter().map(|e| e.ability).collect()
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
        crate::creature_update::refresh_party_byte(&mut w, hero);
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
        let (_, item) = worn(&mut w, 2, &[(10, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_property_vfx(item, item, 0, 10, 3);
        assert!(f.is_current_vfx_property(item, 10));
        f.remove_property_effect_vfx(item, 0);
        assert!(!f.is_current_vfx_property(item, 10));
        assert!(f.is_current_vfx_property(item, NO_PROPERTY_VFX));
    }
}
