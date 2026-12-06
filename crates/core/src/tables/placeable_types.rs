//! placeable_types (m2da_base 93, Placeables): one row a placeable's appearance.

use super::table;

table! { placeable_types = 93 {
    /// The placeable's base type, kept in a byte (+0x638). Where absent it shall answer 0: `CCPlaceable::ReadFields`
    /// 0x00750370 writes the byte only where the read answers, over the 0 `CCPlaceable::InitFields` 0x0074EA90 set
    /// (0x0074ED29).
    base_type: Int "BaseType" 0x5010EDC3, absent 0;
    /// The top height of a placeable's model. Its exe reader, `CCPlaceable::GetModelTopHeight` 0x0074CC80 (`PUSH 0x5d`
    /// at 0x0074CCC6), takes the model's box where it is absent or 0, so it answers none and that reader's port says
    /// what it takes.
    height: Float "Height" 0x0DD1F4C1, absent by reader;
} }
