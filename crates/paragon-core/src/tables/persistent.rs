//! persistent (m2da_base 96, VFX Persistent): one row an area of effect's shape.

use super::table;

table! { persistent = 96 {
    /// The radius of an area of effect's circle; 0.0 where absent: `ScriptCommand::GETCLUSTERCENTER` 0x00671980 stores
    /// 0 in the out before the read (0x00671924's `local_120`, the `GetFloat` at 0x006719F9).
    radius: Float "Radius" 0xAE283C02, absent 0.0;
    /// A persistent area with no shape cell keeps its initial shape.
    shape: Text "Shape" 0x4DE70E62, absent by reader;
    /// A created or restored persistent area uses an empty tag where the label is absent.
    label: Text "Label" 0xB49CA166, absent "";
    /// The rectangular area's width, 0.0 where absent.
    width: Float "Width" 0xE2A7D62F, absent 0.0;
    /// The rectangular area's length, 0.0 where absent.
    length: Float "Length" 0xF8AA73DD, absent 0.0;
} }
