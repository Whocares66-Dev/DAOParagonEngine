//! Placeable rules for interaction, models, containers, updates, and collision.
//! The state machine is in [`super::placeable`] and door collision and fade are in [`super::door`].

use crate::game::Game;
use crate::math::{Mat4, Vec3};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;

mod actions;
mod collision;
mod container;
mod model;
mod update;

pub use actions::{
    can_perform_placeable_action, is_pickable, placeable_should_show_interactive_effect, refresh_action_labels,
};
pub use collision::{
    DOOR_OPEN_MASK, Shapes, covers, patch_covers, placeable_shapes, set_collision_blocking, shapes_of,
};
pub use container::{
    IS_BODY_BAG, TREASURE_CATEGORY, TREASURE_RANK, is_inventory_empty, set_is_body_bag, set_placeable_current_health,
};
pub(crate) use container::{open_container_sound, placeable_on_item_added};
pub(crate) use model::anim_type_has_flag;
pub use model::{
    ModelNode, USE_POINT_NODE, jump_point_of_placeable, model_top_height, nearest_use_point, node_point,
    on_model_ready, placeable_on_anim_event_projectile_load, use_points_of_model,
};
pub(crate) use update::INITIAL_AI_LEVEL;
pub use update::{
    DARKNESS_TOLERANCE, chosen_ai_level, placeable_ai_update, placeable_ai_update_parts, placeable_set_facing_angle,
    placeable_update_turn, room_darkness, update_ai_level,
};

pub(crate) fn object_field_word(world: &World, o: u32, key: &str, default: i32) -> i32 {
    world.object_field(o, key).and_then(|v| v.word()).unwrap_or(default)
}

impl Functions<'_> {
    pub(crate) fn state_of(&self, o: u32, key: &str, default: i32) -> i32 {
        object_field_word(self.game.world, o, key, default)
    }

    pub(crate) fn placeable_on_item_added(&mut self, to: u32) {
        placeable_on_item_added(&mut self.game, to);
    }
}

/// A placeable's turn rate in degrees a second (+0x63C): the constructor's 0 (`InitFields` 0x0074EA90 at 0x0074EC7C),
/// replaced when `ReadFields` (0x00750370, at 0x007508BF) finds the cell: `placeable_types` (table 93) `TurnRate` (hash
/// 0x5F75A070, a float) at the row of the placeable's Appearance (+0x4F0). Only the core's Ballista 2 row gives one
/// (20); a placeable told to turn with none takes its angle at once.
pub(crate) fn turn_rate(data: Option<&dyn Data>, appearance: i32) -> f32 {
    data.and_then(|d| d.m2da_float(93, "TurnRate", appearance, ""))
        .unwrap_or(0.0)
}

/// `CCPlaceable::ForScript_SetLocName` (0x0074CFC0, the placeable's vtable slot 0x130): the placeable's name takes the
/// LocString given whole, its text (the wstring at +8, `std::wstring::operator=` 0x004C2AB0) and its strref (the dword
/// at +4), each replaced or cleared as the given one has it or not. The exe writes it twice, to the name attribute
/// (+0xD4, its slot +0x54 at 0x0074CFD9) and to the placeable's own copy (+0x454's +0xC, 0x0074CFEA..0x0074D011), whose
/// notify (slot +0x24, `Stub::ReturnThis` 0x0079AF30) does nothing: one name here. Every other class takes CCObject's
/// (`CCObject::ForScript_SetLocName` 0x00699F80: `nameAttribute.Set`), the same store.
pub fn for_script_set_loc_name(world: &mut World, o: u32, text: Option<String>, strref: Option<i32>) {
    let Some(p) = world.get_mut(o) else { return };
    p.name = crate::world::state::object::TlkString { strref, text };
}

/// `CCPlaceable::CollectNodePoints` (0x00751EA0), run once as the placeable's model is made (`OnModelReady`
/// 0x00751FB0 at 0x0075207D, the model by then placed at +0x120 and turned by +0x140): each use-point node of the
/// model (`GetUsePointCount`, the model object's slot 0x128 at 0x00751EF1, then `GetUsePointNode`, slot 0x12C at
/// 0x00751F1F, for each index in turn) gives its world translation and w (the node's slot 0x10 at 0x00751F2D,
/// `ObjectNode::UpdateAndGetWorldTranslation` 0x0055DE20: the fourth column of its world matrix), and
/// [`node_point`] of that is added to the placeable's list (+0x698, `push_back` at 0x00751F8B). The list is not
/// emptied first, so a model made again adds its points after the ones held.
///
/// The nodes are the host's ([`crate::world::game::Data::use_points`], in the model's frame), put through the
/// placement the model was just given: the placeable's place and loaded quaternion.
///
/// Left: a use-point node below a node the state's animation moves is taken where the model file rests it; the code
/// read does not settle the pose the model object holds when its transforms are updated here (0x0055DE32).
pub(crate) fn collect_node_points(game: &mut Game<'_>, o: u32) {
    let Some(appearance) = game.world.model_state(o).map(|p| p.appearance) else {
        return;
    };
    let nodes = game.tables.map_or_default(|d| d.use_points(appearance));
    let Some(at) = game.world.place(o) else { return };
    let placed = Mat4::from_quaternion_translation(at.rotation, at.position);
    // The placeable's own list: `CollectNodePoints` is a `CCPlaceable` method, called only for one.
    let Some(placeable) = game.world.placeable_mut(o) else {
        return;
    };
    placeable.use_points.extend(
        nodes
            .into_iter()
            .map(|Vec3 { x, y, z }| node_point(placed.multiply_vector4([x, y, z, 1.0]))),
    );
}
