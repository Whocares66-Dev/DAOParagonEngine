//! passive_abilities (m2da_base 117, Passive Abilities): one row a passive, an ability's abi_base `Passive_ID` its row;
//! up to three pairs of a property and the amount added to its modifier.

use super::table;
use crate::world::game::Data;

table! { passive_abilities = 117 {
    /// The weapon styles the passive counts in, a mask of `GetWeaponStyleCondition` 0x0071A0C0's bits; 0 where absent,
    /// every style (`CCCreatureStats::ApplyPassive` 0x0071B600 stores 0 before the read).
    conditional: Int "Conditional" 0xCA5FBBE9, absent 0;
    /// The first pair's property; 0 where absent, which ends the pairs (0x0071B600 stores 0 before the read; the walk
    /// ends at 0x0071B8FB).
    prop1: Int "Prop1" 0xAF7661A2, absent 0;
    /// The second pair's property, as [`prop1`].
    prop2: Int "Prop2" 0x845B3261, absent 0;
    /// The third pair's property, as [`prop1`].
    prop3: Int "Prop3" 0x9D400320, absent 0;
    /// The first pair's amount. Its one exe reader branches where it is absent: the walk over the pairs ends there
    /// (0x0071B600, the getter's false answer to 0x0071B8FB), so it answers none and that reader's port ends its walk.
    modifier1: Float "Modifier1" 0xA8554A0B, absent by reader;
    /// The second pair's amount, as [`modifier1`].
    modifier2: Float "Modifier2" 0x837819C8, absent by reader;
    /// The third pair's amount, as [`modifier1`].
    modifier3: Float "Modifier3" 0x9A632889, absent by reader;
} }

/// The passive's pairs in the row's order, `Prop1`/`Modifier1` to `Prop3`/`Modifier3`, as `ApplyPassive` 0x0071B600
/// names them by their number (`Prop%d`, `Modifier%d`): each property with its amount, the amount none where the cell
/// is absent.
pub fn pairs(tables: &dyn Data, row: i32) -> [(i32, Option<f32>); 3] {
    [
        (prop1(tables, row), modifier1(tables, row)),
        (prop2(tables, row), modifier2(tables, row)),
        (prop3(tables, row), modifier3(tables, row)),
    ]
}
