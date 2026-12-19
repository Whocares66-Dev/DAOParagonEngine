use super::super::door;
use super::super::placeable::{for_script_set_placeable_state, state_of};
use super::collect_node_points;
use crate::game::Game;
use crate::game::effects::{projectiles, shimmer};
use crate::math::Vec3;
use crate::tables::bitm_base;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::script_commands;

/// `CCPlaceable::FinishLoad` (0x007528D0), the end of every load of a placeable (its template's,
/// `InitFromTemplate` 0x0074BB30; an area instance's or a save's, `LoadFromAreaInstance` 0x0074EFE0): its action
/// labels made again (`RefreshActionLabels(true)` at 0x0075298B, [`super::refresh_action_labels`]), then its model asked
/// for. A placeable that is a body bag (+0x600) asks for none; one holding a corpse's loot (+0x664 not -1) asks for
/// the corpse's (`GetBodyBagModelName` 0x0074CB80, never empty); any other for its appearance's `ModelName`
/// (placeable_types, hash 0xFD8403D5). Where no model is loading (none asked for, an empty name), what its model's
/// readiness would do is done at once ([`on_model_ready`]'s first acts): the state applied at once
/// (`ForScript_SetPlaceableState(state, 1)`) and the activity set to what `IsActive` answers (`SetActive`).
/// The last marker check (0x00752ABB..0x00752AD2) runs either way. Loading items can add a marker before
/// the saved interactive flag is restored.
///
/// INFERRED (#169): a model named is loaded (`LoadModel` failing, which also takes the at-once branch, is not
/// modelled). Done elsewhere: the occlusion factor (placeable_types `OcclusionFactor`) and the name copied to the
/// placeable's name attribute are the host's drawing and labels; the tag's named slot (`SetNamedSlot`) is the
/// module's tag lookup. The top height (+0x6C8) is [`super::super::get_height`]'s, answered from the model.
pub fn finish_load(game: &mut Game<'_>, o: u32) {
    super::refresh_action_labels(game, o, true);
    let Some(p) = game.world.placeable(o) else {
        return;
    };
    let appearance = game.world.model_state(o).map_or(0, |m| m.appearance);
    let loading = p.container.is_body_bag == 0
        && (p.container.lootable_object.is_some()
            || !crate::tables::placeable_types::model_name(game.tables, appearance).is_empty());
    let state = p.state();
    if let Some(p) = game.world.placeable_mut(o) {
        p.no_model = !loading;
    }
    if !loading {
        for_script_set_placeable_state(game, o, state, true);
        if let Some(active) = game
            .world
            .activity(o)
            .map(crate::world::state::activity::Activity::is_active)
        {
            script_commands::set_active(game, o, active);
        }
    }
    shimmer::refresh_marker(game, o);
}

/// `CCPlaceable::OnModelReady` (0x00751FB0), which the model's load calls back (`OnModelReadyCallback` 0x007520E0)
/// with whether it failed: a failed one does nothing. Else the model is placed at the placeable's place (+0x120,
/// 0x00752007) and turned by its loaded quaternion (+0x140, 0x00752015,
/// [`crate::world::state::object::place::Place::rotation`]) and given its type's `BlendTree` (placeable_types, hash
/// 0x70F463FA, AnimBase slot 0x8C at 0x00752068): the host's drawing. Then the stored state is applied again with
/// the instant flag (0x00752076, [`for_script_set_placeable_state`]), the use points are collected
/// (`CollectNodePoints` 0x00751EA0 at 0x0075207D, [`collect_node_points`]), the activity is set to what
/// `IsActive` answers (slot 0x140 at 0x00752096, `CCPlaceable::SetActive` 0x0074F200: `CCObject::SetActive`
/// 0x00698CD0, [`crate::world::objects::script_commands::set_active`], which clears a deactivation pending and so
/// leaves such a placeable inactive, then the walk patch) and the top height stored (+0x6C8, `GetModelTopHeight`
/// 0x0074CC80, which [`super::super::get_height`] answers from the model's being made). Last it sets the model-ready
/// byte (+0x6D4, [`crate::world::objects::placeable::Placeable::load_finished`]), which the exe reads nowhere but the
/// copy (0x007525A4) and the host's drawing reads so as to make a model ready once.
///
/// The model's entry to the scene (`AddToScene` 0x0074F7A0) comes with it: its collision mask taken and its patch
/// stamped the first time ([`World::add_to_scene_walk_patch`]) before the state is applied and the activity
/// set, so an inactive placeable's stamp is lifted again by its `SetActive(0)`; its door collision and fade last.
pub fn on_model_ready(game: &mut Game<'_>, o: u32, failed: bool) {
    if failed {
        return;
    }
    if let Some(p) = game.world.placeable_mut(o) {
        p.no_model = false;
    }
    game.world.add_to_scene_walk_patch(game.tables, o);
    let Some(state) = game.world.get(o).map(|_| state_of(game.world.placeable(o))) else {
        return;
    };
    let appearance = game.world.model_state(o).map_or(0, |m| m.appearance);
    let tree = crate::tables::placeable_types::blend_tree(game.tables, appearance);
    if !tree.is_empty()
        && let Some(rows) = game.world.made_part(o, crate::animation::playing::PlayingRows::default)
    {
        rows.trees_mut().apply(crate::animation::trees::APPLY, &tree, None);
    }
    // 0x00752071 `PUSH 0x1`: at once.
    for_script_set_placeable_state(game, o, state, true);
    collect_node_points(game, o); // 0x0075207D
    if let Some(active) = game
        .world
        .activity(o)
        .map(crate::world::state::activity::Activity::is_active)
    {
        // 0x00752096: the whole `SetActive`, not the byte alone.
        script_commands::set_active(game, o, active);
    }
    // The model's entry to the scene (`AddToScene` 0x0074F7A0), which the host's drawing makes with its readiness:
    // its last act is the door's collision and fade (`UpdateDoorCollision(0)`).
    door::update_door_collision(game, o, false);
    // `loadFinished = 1`, `OnModelReady`'s last store; a placeable its state removed at once has none to mark.
    if let Some(p) = game.world.placeable_mut(o) {
        p.load_finished = true;
    }
}

/// `GdaTables::AnimTypeHasFlag` (0x005CA610): true where the animation row is not 0 and the Animations table's `Type`
/// column (worksheet 0, `CRules::GetInt(0, row, 0x12A02374)`) has a bit of the mask; `CCObject::IsAnimationLooping`
/// (0x00695390) asks it with mask 1 of an object with no animation base.
pub(crate) fn anim_type_has_flag(data: &dyn Data, row: i32, mask: i32) -> bool {
    row != 0 && crate::tables::anim_base::type_(data, row) & mask != 0
}

/// `CCPlaceable::OnAnimEventProjectileLoad` (0x00751410), the animation event "Projectile Load" of a placeable that
/// shoots: the first item of its inventory, in its order (`ItemIteratorHandle` 0x007641D0, the loop
/// 0x0075146F..0x007514D2), whose base item's bitm_base `Projectile` (column 0x15032BB, `CRules::GetInt` on table 6
/// at 0x007514B8) is not 0 gives the projectile: that prj_base row (+0x4A4), the placeable as its owner (+0x4BC),
/// the item's base item (+0x4B0) and its local `ITEM_CRUST` (well-known variable 10, `ForScript_GetLocalInt` at
/// 0x007514EB) as its crust (+0x4AC). It is put on the placeable's projectile queue (`CCObject::GetProjectileQueue`
/// 0x006984F0, the push at 0x0075156C; no look-at, which is a creature's) and added in the placeable's area
/// (`CCObject::GetArea` 0x00695CD0, `AddProjectile` 0x00679EA0 at 0x0075158C; `CProjectile::Start` 0x007E8700 takes
/// the controlled creature's where that is none, `Functions::add_projectile`). Its id, none where no item has a
/// projectile: nothing is made.
///
/// The function writes no target, point or source and does not launch it (+0x448 stays the constructor's 0): it is
/// held, not flown (`crate::game::effects::projectiles::fly_projectiles`), until a launch pops the queue. Left to
/// their own ports: the placeable's animation event that calls this (the host raises only a placeable's sound
/// events) and its launch.
pub fn placeable_on_anim_event_projectile_load(game: &mut Game<'_>, o: u32) -> Option<u32> {
    let p = game.world.holdings(o)?;
    let (item, base_item, kind) = p.inventory.iter().find_map(|&item| {
        let base = game.world.item(item)?.base_item;
        let row = bitm_base::projectile(game.tables, base);
        (row != 0).then_some((item, base, row))
    })?;
    let crust = game
        .world
        .script_state(item)
        .and_then(|i| i.locals.ints.get("ITEM_CRUST").copied())
        .unwrap_or(0);
    // Its own area (`GetArea`); the start takes the controlled creature's where that is none (`add_projectile`).
    let area = game
        .world
        .place(o)
        .map_or(crate::scripting::value::OBJECT_INVALID, |p| p.area);
    // The constructor's source: nothing here writes it; the start hangs the model on its owner's hold node
    // (`AttachToHoldNode` 0x007E6F70, the host's).
    let source = crate::game::effects::projectiles::CONSTRUCTED_SOURCE;
    let id = projectiles::add_projectile(game.world, game.tables, kind, area, source, |p| {
        p.owner = o;
        p.base_item = base_item;
        p.crust = crust;
    });
    if let Some(p) = game.world.loaded_shots_mut(o) {
        p.queue.push(id);
    }
    Some(id)
}

/// The label of a use-point node's struct in a model file (`.mmh`): `usrp`, the four bytes of 0x70727375, for which the
/// model's reader runs `GraphicsStructures::ReadUsePointBlueprint` (0x00590CF0; the compare at 0x00590E53).
pub const USE_POINT_NODE: &str = "usrp";

/// A model file's node, as much of it as places the model's use points: its parent's index in the file's order (a
/// parent is before its children), whether it is a use-point node ([`USE_POINT_NODE`]), and its own translation,
/// rotation and scale under its parent (`ObjectNodeBlueprint::InitNode` 0x00572230 copies the three to the node).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelNode {
    pub parent: Option<usize>,
    pub use_point: bool,
    pub translation: Vec3,
    pub rotation: crate::math::Quat,
    pub scale: f32,
}

/// Where a model's use-point nodes are in the model's own frame, at rest, in the file's order: what the host answers
/// [`Data::use_points`](crate::world::game::Data::use_points) with, for `CCPlaceable::CollectNodePoints` (0x00751EA0)
/// to place. Each node's place is its translation scaled and turned by its parents' and added to its parent's place.
pub fn use_points_of_model(nodes: &[ModelNode]) -> Vec<Vec3> {
    use crate::math::Quat;
    // Each node's place, turn and scale in the model's frame.
    let mut placed: Vec<(Vec3, Quat, f32)> = Vec::with_capacity(nodes.len());
    let mut points = Vec::new();
    for node in nodes {
        let (at, turn, scale) =
            node.parent
                .and_then(|p| placed.get(p).copied())
                .unwrap_or((Vec3::ZERO, Quat::IDENTITY, 1.0));
        let own = at + turn.rotate(node.translation * scale);
        if node.use_point {
            points.push(own);
        }
        placed.push((own, turn * node.rotation, scale * node.scale));
    }
    points
}

/// The point `CCPlaceable::CollectNodePoints` (0x00751EA0) keeps of a node's world translation and w (x, y, z, w): the
/// three divided by the w, by the float reciprocal (0x00751F52 `FDIVRP`, then the three `FMUL`s from 0x00751F64); a w
/// equal to 0 leaves them as they are (0x00751F45 `FUCOM` against 0, 0x00751F4E `JNP` taken only when equal, 0x00751F58
/// `FLD1`), and one that is not a number divides like any other.
pub fn node_point([x, y, z, w]: [f32; 4]) -> Vec3 {
    let k = if w == 0.0 { 1.0 } else { 1.0 / w };
    Vec3::new(k * x, k * y, k * z)
}

/// `CCPlaceable::GetNearestPointInList` (0x0074F650): of the placeable's use points (+0x698, `CollectNodePoints`
/// 0x00751EA0, [`crate::world::objects::placeable::Placeable::use_points`]) the one nearest `from`; with none, the
/// placeable's own place.
pub fn nearest_use_point(placeable_at: Vec3, points: &[Vec3], from: Vec3) -> Vec3 {
    points
        .iter()
        .copied()
        .map(|p| (p, p.distance_squared(from)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(placeable_at, |(p, _)| p)
}

/// Where `CommandJumpToObject` (`CSSubActionHandler::JumpToObject` 0x007A3DC0, its placeable branch) puts a creature
/// sent to a placeable, before the safe-location search, and the way it faces: the placeable's use point nearest the
/// placeable's own place (its own place where its model has none), turned to face the placeable: the way from the point
/// to the placeable made unit (`Vector3::Normalized` 0x00451A30 at 0x007A3DE2), so (1, 0, 0) where the point is the
/// place. [`crate::game::party::follow::jump_spot`] answers this for a placeable.
pub fn jump_point_of_placeable(world: &World, target: u32) -> Option<(Vec3, Vec3)> {
    world.get(target)?;
    let t_place = world.place(target)?;
    let placeable = world.placeable(target)?;
    // `GetNearestPointInList` (0x0074F650 at 0x007A3DC0) from the placeable's own place (+0x120, 0x007A3DAF).
    let spot = nearest_use_point(t_place.position, &placeable.use_points, t_place.position);
    Some((spot, (t_place.position - spot).normalized()))
}

/// `CCPlaceable::GetModelTopHeight` (0x0074CC80, stored at +0x6C8 as the model loads): how far above its place a
/// placeable's model reaches. The `placeable_types` float (hash 0x0DD1F4C1) if the host has the model and the row gives
/// a non-zero one; else the highest z of the model's bounding box corners minus the placeable's z (+0x128); 0 with no
/// model or no box.
///
/// `corner_z` is the z of each of the eight corners `GetWorldBoundingBoxCorners` (0x00543010) gives, in its order. The
/// highest starts at the first corner and a later one replaces it only where it is greater (0x0074CD59-0x0074CE07), so
/// a first corner that is not a number stays.
///
/// Left: [`super::super::get_height`] gives no box. The corners are the model object's cached box (+0x13C to +0x154) placed by
/// its transform, and the code does not settle what the cache holds when `OnModelReady` (0x00751FB0) and `FinishLoad`
/// (0x007528D0) call this: the constructor's flat box (0x0054FB5F, z 0 to 0, so 0 for an upright placeable, as no box
/// gives here) until `Object::GetBounds` (0x00549B80, its only writer, 0x00549C0C) has run for the model, the mesh's
/// real box after.
pub fn model_top_height(table: Option<f32>, corner_z: Option<[f32; 8]>, z: f32) -> f32 {
    match (table, corner_z) {
        (Some(t), _) if t != 0.0 => t,
        (_, Some(zs)) => zs[1..].iter().fold(zs[0], |top, &c| if top < c { c } else { top }) - z,
        _ => 0.0,
    }
}

#[cfg(test)]
mod finish_load_tests {
    use super::finish_load;
    use crate::world::objects::placeable::contract_support::{Offers, functions, held_item, made_of, markers};

    #[test]
    fn finish_load_adds_a_missing_loot_marker_and_preserves_its_id() {
        let (mut world, chest) = made_of(300);
        held_item(&mut world, chest, 1);
        let game = &mut functions(&mut world, &Offers, None).game;
        finish_load(game, chest);
        assert_eq!(markers(game.world, chest), 1);
        let id = game.world.effects(chest).unwrap().valid().next().unwrap().id;
        finish_load(game, chest);
        assert_eq!(markers(game.world, chest), 1);
        assert_eq!(game.world.effects(chest).unwrap().valid().next().unwrap().id, id);
    }

    #[test]
    fn finish_load_sets_no_model_and_on_model_ready_clears_it() {
        let (mut world, chest) = made_of(300);
        let game = &mut functions(&mut world, &Offers, None).game;
        finish_load(game, chest);
        assert!(game.world.placeable(chest).unwrap().no_model);
        super::on_model_ready(game, chest, true);
        assert!(game.world.placeable(chest).unwrap().no_model);
        super::on_model_ready(game, chest, false);
        assert!(!game.world.placeable(chest).unwrap().no_model);
    }

    /// `OnModelReady` (0x00751FB0) stores the model-ready byte (+0x6D4) last, and only for a model that did not fail:
    /// a placeable as made, one whose load ended (`FinishLoad` 0x007528D0) and one whose model failed are not marked.
    #[test]
    fn on_model_ready_marks_the_load_finished_unless_the_model_failed() {
        let (mut world, chest) = made_of(300);
        let game = &mut functions(&mut world, &Offers, None).game;
        assert!(!game.world.placeable(chest).unwrap().load_finished());
        finish_load(game, chest);
        assert!(!game.world.placeable(chest).unwrap().load_finished());
        super::on_model_ready(game, chest, true);
        assert!(!game.world.placeable(chest).unwrap().load_finished());
        super::on_model_ready(game, chest, false);
        assert!(game.world.placeable(chest).unwrap().load_finished());
    }
}

/// `AnimTypeHasFlag` (0x005CA610): whether an animation row's `Type` has a bit, as the loop test asks it.
#[cfg(test)]
mod anim_type_flag_tests {
    use super::anim_type_has_flag;

    /// An Animations table (worksheet 0) whose `Type` is 1 at row 0, 3 at row 5, 0 at row 6 and 4 at row 7; worksheet 1
    /// gives `Type` 1 at row 9; there is nothing else.
    const TYPES: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (0, "Type", 0, 1),
            (0, "Type", 5, 3),
            (0, "Type", 6, 0),
            (0, "Type", 7, 4),
            (1, "Type", 9, 1),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// `AnimTypeHasFlag` (0x005CA610): row 0 answers false, though its `Type` has every bit asked (0x005CA614 `TEST
    /// EAX, EAX` / `JBE`); a row with no `Type` cell in worksheet 0 answers false, whatever the mask, a cell of another
    /// worksheet not asked (0x005CA63C `CMP AL, 0x1` / `JNZ`, `PUSH 0x0` at 0x005CA62D); `Type & mask` non-zero answers
    /// true, one shared bit enough (0x005CA640..0x005CA64C), and no shared bit false, `Type` 0 and mask 0 included
    /// (0x005CA644 `AND` giving 0). `AnimBase::IsAnimationLooping` (0x00A5E940) with no model asks it with
    /// [`crate::animation::ANIM_TYPE_LOOPS`] (0x00A5E9C3).
    #[test]
    fn anim_type_has_flag_0x005ca610() {
        use crate::animation::ANIM_TYPE_LOOPS;
        for (row, mask, has) in [
            (0, 1, false),
            (0, -1, false),
            (8, -1, false),
            (9, 1, false),
            (5, ANIM_TYPE_LOOPS, true),
            (5, 2, true),
            (7, 6, true),
            (5, -1, true),
            (7, ANIM_TYPE_LOOPS, false),
            (6, -1, false),
            (5, 0, false),
            (5, 4, false),
        ] {
            assert_eq!(anim_type_has_flag(&TYPES, row, mask), has, "row {row} mask {mask}");
            if mask == ANIM_TYPE_LOOPS {
                assert_eq!(crate::animation::is_animation_looping(&TYPES, row, None), has);
            }
        }
    }
}
