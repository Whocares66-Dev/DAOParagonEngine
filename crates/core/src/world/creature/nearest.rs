//! What a GetNearestObject* asks for besides the type and the flags.

/// What a GetNearestObject* asks for (the shared handler ScriptCommand::GetNearestObjects 0x00671510 serves 127 and 433
/// to 436) besides the type and the flags: a tag (435; empty for the
/// rest), a group (436; -1, any, for the rest) and whether only hostile objects count (127, an
/// on/off switch; off for the rest). The handler starts the group at -1 and the hostility at 0
/// (0x0067156E, 0x00671572), which the commands that pop neither keep.
pub(crate) struct Nearest {
    pub(crate) tag: String,
    pub(crate) group: i32,
    pub(crate) hostile: bool,
}

impl Nearest {
    pub(crate) fn any() -> Self {
        Nearest {
            tag: String::new(),
            group: -1,
            hostile: false,
        }
    }
}
