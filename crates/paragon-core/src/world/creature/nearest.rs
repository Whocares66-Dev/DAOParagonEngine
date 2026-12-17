//! What a GetNearestObject* asks for besides the type and the flags.

use crate::scripting::value::Value;
use crate::world::World;

/// The closest match in the reference object's area, filtered by the GetNearestObjectByTag
/// type mask. UT_GetNearestObjectByTag (0x0066DB20) asks for all types (-1).
/// GetNearestObjects (0x006849C0) keeps the area's walk order for equal distances.
/// A nonempty tag admits inactive objects (0x0067FEC0), such as the hidden bookcase
/// that bhm000pt_tranquility finds to reveal it.
pub fn by_tag(world: &World, from: u32, tag: &str, kinds: i32, include_self: bool) -> Option<u32> {
    world.object(from)?;
    let area = world.area(from)?;
    let at = world.place(from)?.position;
    let what = Nearest {
        tag: tag.to_owned(),
        ..Nearest::any()
    };
    super::get_nearest_objects(world, area, at, from, kinds, 1, false, false, include_self, &what)
        .first()
        .and_then(Value::object)
}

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
        Self {
            tag: String::new(),
            group: -1,
            hostile: false,
        }
    }
}
