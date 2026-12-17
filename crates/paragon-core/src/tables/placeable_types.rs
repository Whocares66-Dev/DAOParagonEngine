//! placeable_types (m2da_base 93, Placeables): one row a placeable's appearance.

use super::table;

table! { placeable_types = 93 {
    /// The placeable's base type, kept in a byte (+0x638). The loaded byte defaults to 0. `CCPlaceable::ReadFields`
    /// 0x00750370 writes the byte only where the read answers, over the 0 `CCPlaceable::InitFields` 0x0074EA90 set
    /// (0x0074ED29).
    base_type: Int "BaseType" 0x5010EDC3, absent by reader;
    /// The top height of a placeable's model. Its exe reader, `CCPlaceable::GetModelTopHeight` 0x0074CC80 (`PUSH 0x5d`
    /// at 0x0074CCC6), takes the model's box where it is absent or 0, so it answers none and that reader's port says
    /// what it takes.
    height: Float "Height" 0x0DD1F4C1, absent by reader;
    /// The placeable's turn rate in degrees a second (+0x63C); 0.0 where absent (`CCPlaceable::ReadFields` 0x00750370
    /// at 0x007508BF over `InitFields` 0x0074EA90's 0.0).
    turn_rate: Float "TurnRate" 0x5F75A070, absent 0.0;
    /// The 2D sound event played when a container opens; empty where absent, none (`CCPlaceable::PlayOpenContainerSound`
    /// 0x0074C2B0).
    open_container_sound: Text "OpenContainerSound" 0x98094859, absent "";
    /// Whether the placeable is removed when its health reaches 0; 0 where absent (`CCPlaceable::IsRemovedWhenDead`
    /// 0x0074D1B0), read as every int is (`GetIntByRowId` 0x004EBE20: the cell's four bytes, 0x004EC420), so a float
    /// cell's bits: 0.5 is not 0.
    remove_when_dead: Int "RemoveWhenDead" 0x1DEAA1EA, absent 0;
    /// The model of a placeable of this appearance; empty where absent, when none is loaded (`CCPlaceable::FinishLoad`
    /// 0x007528D0, `CRules::GetString(0x5d, appearance, 0xFD8403D5)`).
    model_name: Text "ModelName" 0xFD8403D5, absent "";
    /// OnModelReady (0x00751FB0) adds this tree before applying the current state.
    blend_tree: Text "BlendTree" 0x70F463FA, absent "";
} }
