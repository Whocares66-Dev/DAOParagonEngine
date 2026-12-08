//! itemprps (m2da_base 107): one row an item property, the ids an item's property list holds.

use super::table;
use crate::world::game::Data;

table! { itemprps = 107 {
    /// The property's kind (1 passive on the wearer, 2 on hit, 3 a restriction, 4 a flag); 0 where absent, none of them
    /// (`CCItem::ApplyProperty` 0x00759190, `CCCreature::ForScript_CanUseItem` 0x006AE8B0,
    /// `GuiFSCommand::GetItemRequirements` 0x00715440 at 0x00715937).
    ip_type: Int "IPType" 0x4FE5E973, absent 0;
    /// The talk table's string a restriction's line shows; 0 where absent, the line falls back to the label
    /// (`GetItemRequirements` 0x00715440 at 0x00715995).
    name_str_id: Int "NameStrID" 0xB133F6F9, absent 0;
    /// The property's label, a restriction's line where it has no name; empty where absent (0x007159EF).
    label: Text "Label" 0xB49CA166, absent "";
    /// The script a restriction runs on the creature; empty where absent, none (`MeetsItemPropertyCondition`
    /// 0x006ACF60).
    condition_script: Text "ConditionScript" 0x75784CDE, absent "";
    /// What the property adds to an item's cost at a power of 1; 0 where absent (`CCItem::RecalculateCost` 0x00755430).
    base_cost: Int "BaseCost" 0xB28DB889, absent 0;
    /// The effect type a passive property puts on its wearer; 0 where absent, none (`CCItem::ApplyProperty` 0x00759190,
    /// 0x007592C7).
    effect: Int "Effect" 0x3BA07A8A, absent 0;
    /// The effect's first int; 0 where absent (0x00759190).
    int0: Int "Int0" 0xA3630BEB, absent 0;
    /// The effect's second int; 0 where absent (0x00759190).
    int1: Int "Int1" 0xBA783AAA, absent 0;
    /// The effect's first float; 0.0 where absent (0x00759190).
    float0: Float "Float0" 0x861984A9, absent 0.0;
    /// The effect's second float; 0.0 where absent (0x00759190).
    float1: Float "Float1" 0x9F02B5E8, absent 0.0;
    /// Which float the property's power multiplies ("Float0" or "Float1"); empty where absent, neither (0x00759190).
    scaling_vector: Text "ScalingVector" 0x36001B03, absent "";
    /// The visual effect the property adds to the item; 0 where absent, none (effects/property_vfx.rs).
    vfx: Int "VFX" 0x9512145E, absent 0;
} }

/// Whether the table is there (`GdaStore::FindTable(0x6B)`): `GetItemRequirements` 0x00715440 lists no restriction
/// without it.
pub fn present(tables: &dyn Data) -> bool {
    super::present(tables, ID)
}
