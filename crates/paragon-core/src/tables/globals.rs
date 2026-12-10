//! globals (m2da_base 105): shared numeric settings.

use super::table;

table! { globals = 105 {
    /// `CRules::GetGlobalFloat` reports a missing cell. Look-at settings use 0.0 when it is absent.
    value: Float "Value" 0x3FC13DE1, absent by reader;
} }
