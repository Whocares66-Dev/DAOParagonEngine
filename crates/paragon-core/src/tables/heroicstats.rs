//! heroicstats (m2da_base 269, HeroicStats): one row a creature heroic property (ids 1000..1999,
//! `CreatureProperties::LoadHeroicDefinitions` 0x007966D0 at 0x007B9E56) and its character-record label (0x007B9E7B).

macro_rules! heroic_table {
    ($file:ident, $id:literal) => {
        $crate::tables::table! { $file = $id {
            /// The statistic's label in the character record. A missing cell keeps the previous label.
            stat: Text "Stat" 0x1F872A59 via hash, absent by reader;
            /// The property's kind string (`DEPLETABLE`, `ATTRIBUTE`, `DERIVED`, else simple); empty where absent
            /// (`CreatureProperty::Create` 0x00796230).
            type_: Text "Type" 0x12A02374, absent "";
            /// The least a property may be; `f32::MIN` where absent (`SetLimitsFromRow` 0x0079C390).
            min: Float "Min" 0xB8F84387, absent f32::MIN;
            /// The most a property may be; `f32::MAX` where absent (`SetLimitsFromRow` 0x0079C390).
            max: Float "Max" 0x61D4DEBF, absent f32::MAX;
            /// Which engine formula adds to the property's total; 0 where absent, none (`CreatureProperty::Create`
            /// 0x00796230).
            engine_link: Int "EngineLink" 0x106CCDD5, absent 0;
        } }

        /// The row ids in order from index 1. A missing id keeps the preceding row's id in the character record.
        pub fn stat_ids(tables: &dyn $crate::world::game::Data) -> impl Iterator<Item = i32> + '_ {
            $crate::tables::heroic_stat_ids(tables, ID)
        }

        /// Row ids from index 0. A missing id uses its index and a missing table yields no rows.
        pub fn row_ids_or_index(tables: &dyn $crate::world::game::Data) -> Vec<i32> {
            $crate::tables::row_ids_or_index(tables, ID)
        }
    };
}
pub(super) use heroic_table;

heroic_table!(heroicstats, 269);
