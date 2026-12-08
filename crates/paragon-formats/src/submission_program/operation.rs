/// How a class draws what it takes: its mode (`render`), `0..=4` in the engine (`0x0046EAA0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum RenderMode {
    Disabled = 0,
    Batched = 1,
    Pass = 2,
    Multipass = 3,
    #[default]
    Plain = 4,
}

/// The operations a class runs, as `Renderer::ISubmissionOperation::Create` (`0x004718E0`) numbers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum OperationType {
    DistanceSortNearest = 0,
    DistanceSortFarthest = 1,
    #[default]
    MaterialSort = 2,
    SemanticOverride = 3,
    MaterialOverride = 4,
    EventTrigger = 5,
    EffectStage = 6,
    StartPartition = 7,
    StopPartition = 8,
    BlurPartition = 9,
    BindBackbuffer = 10,
    ResetInvisibleCasters = 11,
    RenderFadedSpeedTrees = 12,
}

/// When an operation runs (`0x00472370`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum OperationWhen {
    #[default]
    Before = 0,
    PerObject = 1,
    After = 2,
}

/// One operation of a class, in the order the file's lines made them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Operation {
    pub op_type: OperationType,
    pub when: OperationWhen,
    /// A partition number, or a trigger's event number (see [`trigger_event`]).
    pub number: i32,
    pub first: String,
    pub second: String,
}

/// Returns the frame-buffer effect event a `trigger` names, `0..=10`, or `-1` for an unknown word (`0x00455980`).
pub fn trigger_event(name: &str) -> i32 {
    const EVENTS: [(&str, i32); 12] = [
        ("start", 0),
        ("stop", 1),
        ("beginframe", 2),
        ("endframe", 3),
        ("staticgeomstart", 5),
        ("staticgeom_start", 5),
        ("staticgeomend", 6),
        ("staticgeom_end", 6),
        ("motiongeometrystart", 7),
        ("motiongeometryend", 8),
        ("distortionmaskend", 9),
        ("userdefined", 10),
    ];
    for (event_name, number) in EVENTS {
        if name.eq_ignore_ascii_case(event_name) {
            return number;
        }
    }
    -1
}

/// What a class needs before it is drawn (`requires`, `0x0046F680`). A second `requires` replaces the first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Gate {
    #[default]
    None,
    ShadowsEnabled,
    FbEffects,
}
