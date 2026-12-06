//! Starting the effects: the script world's visual effects on the objects drawn, a projectile's model and a room's, each
//! made an [`VisualEffect`] with its nodes (emitters, lights, crust hooks) under its owner, and the owner's shapes the
//! emitters are born on (`BindEmittersToPhysics` 0x0054DD80).

use crate::creature::model_parts::{CrustHook, PhysicsPart};
use crate::render::material::{effects::ATTRIBUTE_VFX_BINORMAL, effects::ATTRIBUTE_VFX_FRAME};
use crate::render::render_path::AreaLook;
use crate::render::vfx::asset::{EffectAsset, EffectLibrary};
use crate::render::vfx::emitter::EmitterSim;
use crate::render::vfx::materials::{VfxAssets, VfxMaterial};
use crate::render::vfx::playing::{
    VfxMeshNode, VisualEffect, end, fitted_duration, kept_life_of, life_of, node_of, spawn_visual, stop,
};
use crate::scripting::{Draws, ObjectDrawings, rules};
use crate::vector::ToGlam;
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::ecs::system::SystemParam;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::effects::held_pictures;
use paragon_core::game::effects::visuals::VisualOrder;
use paragon_core::game::items::model_object::{ItemModelObject, WearerModel, get_model_object};
use paragon_core::rendering::lights::effect::LightSim;
use paragon_core::rendering::visual_effect::ending::{EffectObjects, Ending, Endings};
use std::sync::Arc;

/// A shape an effect's emitters are born on: its node, its place in the node's frame and its numbers.
pub(crate) struct BoundShape {
    pub(crate) node: Entity,
    pub(crate) local: Affine3A,
    pub(crate) shape: daolib_sys::PhysicsShape,
}

/// An effect's model played on an object by its name, not a row: a projectile's look (prj_base's
/// ModelName, the engine's projectile object with that model). Held while its object lasts: it
/// starts at its duration (the launch plays anim 501, 0x007E80E0), which loops, and it ends with
/// its object.
#[derive(Component, Clone, Debug)]
pub struct ModelEffect(pub String);

/// A visual effects row the engine itself places on an object, no script's effect behind it: a projectile's crust effect
/// (+0x4AC), which its start places on it (`CProjectile::AttachToHoldNode` 0x007E6F70: `VfxManager::Get` and `Place` from
/// 0x007E7062, the params the row, the projectile's id as owner and a scale of 1, `FLD1` at 0x007E706E; the effect kept at
/// +0x480). It plays from its first phase as any placed effect (`FinishPlacement` 0x0079D9F0) and is stopped with its owner.
#[derive(Component, Clone, Copy, Debug)]
pub struct PlacedEffect(pub i64);

/// A model placed by a room (its `.rml`'s model list), any whose hierarchy has emitters, as the engine's loop has no
/// filter on the model's kind: the flames of a candle or a statue's bowl (`fxe_fire_cnd_p`, `fxe_fire_small_p`).
/// `scale` is the record's.
#[derive(Component, Clone, Debug)]
pub struct RoomEffect {
    pub model: String,
    pub scale: f32,
    /// The record's user params (EnvModelUserParamList): an emitter that names one has its material's
    /// mml_vUserColorMultiplier set to its value (0x005413E0, `paragon_core::physics::object_node::set_user_parameters`).
    pub params: Vec<(String, [f32; 4])>,
    /// Its EnvModelCutAwayOverride is 2: the slot 0x148 call (0x00546650) set its owner's Object flag bit 8 (+0x258),
    /// so the area's cutoff writes its emitters' opacity (+0x4E0; DAOLib dev/CAMERA.md, "Object flag 8").
    pub cut_away: bool,
}

/// The place of a visual effect held by an area, applied at a location (Engine_ApplyEffectAtLocation), or of an
/// area of effect's visual: the area's slot 0x3C (`CCArea::vfunction16`, its call to 0x0079F540 at 0x0067AB96) makes it
/// with the effect's vector 0 and 1, and its slot 0x40 (`CCArea::vfunction17`) hands both to `VfxManager::Place`,
/// whose maker (0x0079E8A0) sets the effect's position (0x007E9A10) and its orientation (slot 0x1C0). The script
/// world keeps the orientation as a facing, turned about z as an object's is.
#[derive(Component)]
pub struct LocationAnchor;

/// What an effect's start reads to find its owner's shapes and the weapons drawn on it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct OwnerParts<'w, 's> {
    parts: Query<'w, 's, &'static PhysicsPart>,
    names: Query<'w, 's, &'static Name>,
    parents: Query<'w, 's, &'static ChildOf>,
    weapons: crate::creature::figure::Figured<'w, 's, &'static crate::world::level::creature_spawn::Weapons>,
    markers: Res<'w, MoveMarkers>,
}

/// What [`plan_effects`] reads for [`start_effects`] besides the rules' orders ([`VisualOrder`]): the objects whose
/// graphics are placed this frame (0x00697830 makes the pictures of the effects an object holds as its graphics are
/// placed: a drawing come to draw its object), the figures whose weapons changed, the area shown last frame, and the stops
/// of pictures spawned this frame, which wait a frame for their entity.
#[derive(SystemParam)]
pub(crate) struct PictureEvents<'w, 's> {
    placed: Query<'w, 's, &'static Draws, Added<Draws>>,
    rewielded: Query<'w, 's, Entity, Changed<crate::world::level::creature_spawn::Weapons>>,
    shown: Res<'w, crate::world::level::ShownArea>,
    shown_area: Local<'s, Option<u32>>,
    carried: Local<'s, Vec<((u32, i32), bool)>>,
}

/// The area slots of the creatures' move orders (core `move_marker`, `UpdatePartyAreaSlot` 0x006AE780): each held one is
/// a "Movement Indicator" (vfx 30000) drawn at the place walked to.
#[derive(Resource, Default)]
pub(crate) struct MoveMarkers(paragon_core::game::move_marker::AreaSlots);

/// Each creature's area slot brought up to date, as its update does; and the party's members' slots let go as dialogue mode
/// or a script's cutscene begins (`GameModeDialog::Enter` 0x0068FE40 and `GameModeCutscene::Enter` 0x00692980, step 8:
/// `CCParty::RemoveMembersAreaEntries` 0x006300B0, `CCCreature::ReleaseAreaSlot` 0x006A0D40 of each member of the active party,
/// +0x234; at every enter, a cut following a cut too: each switch published since the last frame into a mode whose enter
/// does it, `GameMode::releases_party_area_slots`, crate::modes), the update then reserving again for whoever still has a
/// move target. The slots are taken out of [`MoveMarkers`] for the update over the rules by [`take_move_markers`] and put
/// back by [`keep_move_markers`]; answers whether any was asked of, which marks the markers changed.
pub(crate) fn update_move_markers(
    In(mut slots): In<paragon_core::game::move_marker::AreaSlots>,
    world: &World,
    mut switches: MessageReader<StateTransitionEvent<paragon_core::gui::GameMode>>,
) -> (paragon_core::game::move_marker::AreaSlots, bool) {
    use paragon_core::gui::GameMode;
    let w = rules::rules(world);
    // Every message read, so none is seen again next frame.
    let scenes = switches
        .read()
        .filter(|switch| switch.entered.is_some_and(GameMode::releases_party_area_slots))
        .count();
    if scenes > 0 {
        slots.remove_members_area_entries(w);
    }
    let ids = w.ids();
    for &id in &ids {
        slots.update(w, id);
    }
    (slots, scenes > 0 || !ids.is_empty())
}

/// The area slots taken out of [`MoveMarkers`] for [`update_move_markers`], which reads the rules' whole world, the
/// markers left unmarked: [`keep_move_markers`] marks them as the update wrote them.
pub(crate) fn take_move_markers(mut markers: ResMut<MoveMarkers>) -> paragon_core::game::move_marker::AreaSlots {
    std::mem::take(&mut markers.bypass_change_detection().0)
}

/// The area slots [`update_move_markers`] brought up to date put back, the markers marked changed where it asked any of
/// them, as its writes through the resource did.
pub(crate) fn keep_move_markers(
    In((slots, asked)): In<(paragon_core::game::move_marker::AreaSlots, bool)>,
    mut markers: ResMut<MoveMarkers>,
) {
    markers.bypass_change_detection().0 = slots;
    if asked {
        markers.set_changed();
    }
}

/// The shapes the owner's emitters are born on (0x0054DD80 BindEmittersToPhysics, once at the attach): the physics
/// shapes of the owner's parts that allow it. A humanoid's parts are merged into one object, each part's rigid body
/// replacing its bone's (0x00571670), so a later part's shapes under a bone take the place of an earlier part's; a
/// weapon or shield is an object of its own (`item`), with its own list.
fn bind_shapes(
    install: &daolib_sys::Index,
    owner: Entity,
    item: bool,
    children: &Query<&Children>,
    physics: &OwnerParts,
) -> Vec<BoundShape> {
    let mut parts: Vec<&PhysicsPart> = children
        .iter_descendants(owner)
        .filter_map(|e| physics.parts.get(e).ok())
        .filter(|p| p.item == item)
        .collect();
    parts.sort_by_key(|p| p.order);
    let mut by_node: HashMap<String, Vec<BoundShape>> = HashMap::new();
    for part in parts {
        let Ok(bytes) = install.read(&format!("{}.phy", part.model.to_ascii_lowercase())) else {
            continue;
        };
        let shapes = daolib_sys::physics_shapes(&bytes);
        if shapes.is_empty() {
            continue;
        }
        let mut nodes: HashMap<String, Entity> = HashMap::new();
        for e in children.iter_descendants(part.scope) {
            if let Ok(name) = physics.names.get(e) {
                nodes.entry(name.as_str().to_ascii_lowercase()).or_insert(e);
            }
        }
        let mut own: HashMap<String, Vec<BoundShape>> = HashMap::new();
        for shape in shapes {
            let key = shape.node.to_ascii_lowercase();
            let Some(&node) = nodes.get(&key) else { continue };
            let list = own.entry(key).or_default();
            // Any shape whose allow-emitter-spawn flag is set is bound, whatever its kind (BindToPhysicsShapes, 0x00542166).
            if shape.allow_emitter_spawn {
                let q = shape.rotation;
                let local = Affine3A::from_rotation_translation(
                    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize(),
                    Vec3::from_array(shape.position),
                );
                list.push(BoundShape { node, local, shape });
            }
        }
        by_node.extend(own);
    }
    by_node.into_values().flatten().collect()
}

/// The attachment type bound to the actor the owner follows (`CMP dword ptr [ESI], 0x4` at 0x00548BD6).
pub(crate) const FOLLOWED_ACTOR_ATTACHMENT: u32 = 4;

/// `Object::BindEmittersToFollowedActorShapes` (0x00548A70): the shapes a non-crust effect's type-4 emitters are born on.
/// An effect with a crust map binds none here (0x00548A95; its type-4 emitters are the crust route's, [`hook_bones`]). Else
/// the effect follows its owner (its first dependency's target object, +4 as `AttachToObjectNode` 0x0054D915 compares it,
/// 0x00548AC8), and the owner's first attach dependency with a node (slot 0x18, true for an `ObjectAttachDependency`,
/// 0x00548B32; the node at +8, 0x00548B3C, the one `Dependency::SetTarget` 0x00568C5D found by name) is Bevy's hierarchy: the
/// node is the owner's parent (`parent`), on the object it follows (the nearest ancestor that `is_object`). The actor bound
/// is that of the node's parent (+0x170, written by `ObjectNode::AddChild` 0x0055F074; read at 0x00548B49, its
/// `ObjectNode::GetPhysicsActor` 0x0053CBF0 called at 0x00548B60), so the
/// shapes are those of the followed object's own parts (`bind`, [`bind_shapes`]) that the bone carries (`name`, compared
/// without case) and that allow emitter spawn (`BindToPhysicsShapes` 0x00542166); a weapon in hand is born over its hand's
/// bone. Every type-4 emitter of the effect binds them (0x00548BD6); an owner attached to nothing (the level's own objects)
/// binds none, and none bound is the exe's false (a node with no parent, or a parent with no actor: 0x00548B55, and
/// `BindToPhysicsShapes` binds nothing to no actor, 0x00542104).
///
/// Left to the caller's loop (`BindEmittersToPhysics` 0x0054DF0C calls this once for each type-4 attachment of an emitter not
/// yet bound, and each call appends, 0x00548BEC): an emitter here has one attachment and binds each shape once. The arrays'
/// default slots (0x00548B24, 0x00548BAF) and the null object (0x00548A7B) are the exe's own guards: slices and an effect
/// that exists have neither.
pub(crate) fn bind_emitters_to_followed_actor_shapes(
    crust: bool,
    items: &[daolib_sys::EffectItem],
    owner: Entity,
    parent: impl Fn(Entity) -> Option<Entity>,
    is_object: impl Fn(Entity) -> bool,
    name: impl Fn(Entity) -> Option<String>,
    bind: impl FnOnce(Entity) -> Vec<BoundShape>,
) -> Vec<BoundShape> {
    let type4 = items.iter().any(|i| {
        i.emitter
            .as_ref()
            .is_some_and(|e| e.attachment.is_some_and(|a| a.kind == FOLLOWED_ACTOR_ATTACHMENT))
    });
    if crust || !type4 {
        return Vec::new();
    }
    let Some(node) = parent(owner) else {
        return Vec::new();
    };
    let Some(bone) = parent(node) else {
        return Vec::new();
    };
    let followed = std::iter::successors(Some(bone), |&e| parent(e)).find(|&e| is_object(e));
    let (Some(followed), Some(bone)) = (followed, name(bone)) else {
        return Vec::new();
    };
    bind(followed)
        .into_iter()
        .filter(|b| b.shape.allow_emitter_spawn && b.shape.node.eq_ignore_ascii_case(&bone))
        .collect()
}

/// By item and then by copy, the bone a crust effect's type-4 emitters are born on (0x0054B760): the parent of the owner's
/// hook node that the copy is paired with (the copy's own, as [`spawn_effect`] pairs them), by its name in lower case;
/// none where the pairing was refused ([`hooks_pair`]: no copy has an attach dependency to read the hook from).
fn hook_bones(
    asset: &EffectAsset,
    owner_hooks: &[(u8, Entity)],
    parents: &Query<&ChildOf>,
    names: &Query<&Name>,
) -> Vec<Vec<Option<String>>> {
    let items = &asset.effect.items;
    let counts = copy_counts(items, asset.row.crust, |id| hooks_of(owner_hooks, id).count());
    let paired = hooks_pair(items, asset.row.crust, &counts, owner_hooks);
    items
        .iter()
        .enumerate()
        .map(|(at, item)| {
            let type4 = paired
                && asset.row.crust
                && item
                    .emitter
                    .as_ref()
                    .is_some_and(|e| e.attachment.is_some_and(|a| a.kind == 4));
            let hook_item = type4
                .then(|| {
                    std::iter::successors(Some(item), |i| i.parent.and_then(|p| items.get(p)))
                        .find_map(|i| i.crust_hook)
                })
                .flatten();
            (0..counts[at].max(1))
                .map(|copy| {
                    let hook = hooks_of(owner_hooks, hook_item?).nth(copy)?;
                    let bone = parents.get(hook).ok()?.parent();
                    Some(names.get(bone).ok()?.as_str().to_ascii_lowercase())
                })
                .collect()
        })
        .collect()
}

/// `Object::AttachEffectObject` (0x00543BD0), the owner model's slot 0xDC, which `AttachToOwnerModel` (0x0079D690) calls
/// for a crust-attached effect ([`crate::render::vfx::remote::crust_attached`]): the effect's root is moved from the owner
/// to the owner's node named GOB ([`paragon_core::rendering::visual_effect::placement::attach_effect_object`], over the owner's nodes depth
/// first, each before its children), a child of it with no offset; where the owner has no such node the effect is
/// attached to nothing and stays in the level's space. Its hooks are already paired with the owner's by [`spawn_effect`].
fn attach_effect_object(
    commands: &mut Commands,
    effect: &VisualEffect,
    children: &Query<&Children>,
    names: &Query<&Name>,
    level_root: Entity,
) {
    let mut nodes = Vec::new();
    let mut stack: Vec<Entity> = children
        .get(effect.owner)
        .map(|below| below.iter().rev().collect())
        .unwrap_or_default();
    while let Some(node) = stack.pop() {
        nodes.push(node);
        if let Ok(below) = children.get(node) {
            stack.extend(below.iter().rev());
        }
    }
    let found = paragon_core::rendering::visual_effect::placement::attach_effect_object(
        nodes
            .iter()
            .map(|&node| names.get(node).map_or("", |name| name.as_str())),
    );
    let parent = found.map_or(level_root, |at| nodes[at]);
    commands.entity(effect.root).insert(ChildOf(parent));
}

/// The owner's hooks of an id, in the order the owner holds them (the crust map's vector for the id, 0x00563450).
fn hooks_of(owner_hooks: &[(u8, Entity)], id: u8) -> impl Iterator<Item = Entity> + '_ {
    owner_hooks.iter().filter(move |h| h.0 == id).map(|h| h.1)
}

/// Whether a crust effect's hook copies are paired with the owner's hooks: `CrustHookMap::AttachObject` (0x00562FE0)
/// pairs none where `HasSameNodeCounts` (0x00562E50, [`paragon_core::rendering::visual_effect::placement::has_same_node_counts`]) refuses, the
/// effect's map asked about the owner's (0x00543C10-0x00543C27). The effect's map holds every copy made of every hook
/// item, under the item's id (`ObjectNodeCrustBlueprint::InstantiateHook` 0x005B3180 files each copy with
/// `Object::AddCrustNode` 0x0054EA50; the node `Instantiate` 0x005B3080 hangs the copies on is filed nowhere), so two
/// hook items of one id hold twice the owner's hooks of it and the whole pairing is refused, every id's.
fn hooks_pair(items: &[daolib_sys::EffectItem], crust: bool, counts: &[usize], owner_hooks: &[(u8, Entity)]) -> bool {
    let own: Vec<u8> = items
        .iter()
        .zip(counts)
        .filter_map(|(item, &copies)| item.crust_hook.filter(|_| crust).map(|id| (id, copies)))
        .flat_map(|(id, copies)| std::iter::repeat_n(id, copies))
        .collect();
    let other: Vec<u8> = owner_hooks.iter().map(|hook| hook.0).collect();
    paragon_core::rendering::visual_effect::placement::has_same_node_counts(&own, &other)
}

/// By item, how many copies of it the effect makes: a crust hook's subtree is made once per hook of its id on the owner
/// (`ObjectNodeCrustBlueprint::Instantiate` 0x005B3080: one copy per `CrustHookMap::GetNodeCount`, 0x00562E10), so none
/// where the owner has no hook of the id; any other node, one. A copy pairs with the owner's hook of its own index
/// (`CrustHookMap::AttachObject` 0x00562FE0: the parent's node i with the child's node i, unless [`hooks_pair`] refuses;
/// `DetachObject` 0x00563270 and `Tidy` 0x005633C0 are the entities' despawn).
fn copy_counts(items: &[daolib_sys::EffectItem], crust: bool, hooks: impl Fn(u8) -> usize) -> Vec<usize> {
    items
        .iter()
        .map(|item| {
            if !crust {
                return 1;
            }
            std::iter::successors(Some(item), |i| i.parent.and_then(|p| items.get(p)))
                .find_map(|i| i.crust_hook)
                .map_or(1, &hooks)
        })
        .collect()
}

/// What core told the effects' pictures since the last frame ([`VisualOrder`]), read by [`take_effect_orders`] and
/// split by kind: the visuals to make and keep, the ones to stop, and the instant effects' to play once; the objects
/// made active or inactive and the objects removed, as the endings take them (object, active) and (object, gracefully);
/// and the engine's own placements. Within a kind, in the order told. Of the order across kinds, what the frame needs:
/// the stops told after a show of their effect, which are for the picture that show makes.
#[derive(Default)]
pub(crate) struct EffectOrders {
    applied: Vec<(u32, i32, i32)>,
    stops: Vec<(u32, i32, bool)>,
    stops_after_show: Vec<(u32, i32)>,
    asked: Vec<(u32, paragon_core::game::effects::EffectData)>,
    actives: Vec<(u32, bool)>,
    removals: Vec<(u32, bool)>,
    engine_placed: Vec<paragon_core::game::effects::engine_adds::VfxPlace>,
}

/// What the rules told the effects' pictures since the last frame ([`VisualOrder`]), read for [`start_effects`]: read
/// every frame, so that none is read twice or let go unread, nearly always nothing. None while no level is drawn: what
/// is told then waits for the frame that draws one, as the orders wait in the rules' world for the host, and goes with
/// that world where it is replaced first (a load, a new game: [`rules::RulesReplaced`]), as its untaken messages do.
pub(crate) fn take_effect_orders(
    mut told: MessageReader<VisualOrder>,
    mut waiting: Local<Vec<VisualOrder>>,
    replaced: Res<rules::RulesReplaced>,
    roots: Query<Entity, With<LevelRoot>>,
) -> Option<EffectOrders> {
    // Cleared before this frame's read: what is read now was told by the world that replaced it.
    if replaced.is_changed() {
        waiting.clear();
    }
    waiting.extend(told.read().cloned());
    if roots.single().is_err() {
        return None;
    }
    let mut orders = EffectOrders::default();
    for order in waiting.drain(..) {
        use paragon_core::game::effects::visuals::Order;
        match order {
            VisualOrder::Visual(Order::Show { holder, id, row }) => orders.applied.push((holder, id, row)),
            VisualOrder::Visual(Order::Stop { holder, id, immediate }) => {
                if orders.applied.iter().any(|&(h, i, _)| (h, i) == (holder, id)) {
                    orders.stops_after_show.push((holder, id));
                }
                orders.stops.push((holder, id, immediate));
            }
            VisualOrder::Visual(Order::PlayOnce { holder, effect }) => orders.asked.push((holder, *effect)),
            VisualOrder::Activity(a) => orders.actives.push((a.object, a.active)),
            VisualOrder::Removal(r) => orders.removals.push((r.object, r.gracefully)),
            VisualOrder::Place(p) => orders.engine_placed.push(p),
        }
    }
    Some(orders)
}

/// A picture to start, as [`plan_effects`] found it: its object (the area, for one at a location), its effect's id on the
/// object (none for an instant one or the engine's own placement), its row, its place where it is at a location, what its
/// effect gives its visual, the entity the object is drawn by, the creature's appearance (0 for every other kind) and the
/// wearer of a wielded item.
pub(crate) struct PictureStart {
    object: u32,
    id: Option<i32>,
    row: i64,
    place: Option<(paragon_core::math::Vec3, f32)>,
    look: VisualLook,
    drawn: Option<Entity>,
    appearance: i32,
    wearer: Option<u32>,
}

/// What [`start_effects`] does with the effects in a frame, read over the rules by [`plan_effects`]: each effect playing that
/// ends and how, and the pictures to start, in order.
pub(crate) struct EffectPlan {
    /// The area shown, whose scene draws the effects at a location.
    area: u32,
    ends: Vec<(Entity, Ending)>,
    starts: Vec<PictureStart>,
}

/// What the rules told since the last frame ([`take_effect_orders`]) read over the rules for [`start_effects`]: the effects
/// that end, and the pictures to make with what each is drawn on. None where nothing was told and nothing changed.
pub(crate) fn plan_effects(
    In(orders): In<Option<EffectOrders>>,
    world: &World,
    objects: Query<(Entity, &Draws)>,
    index: ObjectDrawings,
    physics: OwnerParts,
    playing: Query<(Entity, &VisualEffect)>,
    mut seen: PictureEvents,
) -> Option<EffectPlan> {
    let EffectOrders {
        applied,
        stops,
        stops_after_show,
        asked,
        actives,
        removals,
        engine_placed,
    } = orders?;
    let w = rules::rules(world);
    // The world's events since the last frame. The engine makes an effect's picture at its apply and stops it at its removal
    // (0x007A00A0, 0x0079FC10; 0x007A0150), takes an object's off at its deactivation and makes them again at its activation
    // (`CCObject::SetActive` 0x00698CD0: slot +0x8C, 0x0079EC20; `ResumeEffects` 0x006978F0), and an object's graphics placed
    // makes the pictures of the effects it holds (0x00697830); nothing walks the held effects each frame, so neither does this.
    // The area shown: the one whose scene draws, its located effects with it.
    let area = seen.shown.0.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    let placed: Vec<u32> = seen.placed.iter().filter_map(|d| d.id(world)).collect();
    let rewielded: Vec<Entity> = seen
        .rewielded
        .iter()
        .filter_map(|figure| physics.parents.get(figure).ok().map(ChildOf::parent))
        .collect();
    let area_entered = *seen.shown_area != Some(area);
    let left_area = seen.shown_area.filter(|_| area_entered);
    *seen.shown_area = Some(area);
    let markers_moved = physics.markers.is_changed();
    if applied.is_empty()
        && stops.is_empty()
        && actives.is_empty()
        && removals.is_empty()
        && asked.is_empty()
        && engine_placed.is_empty()
        && placed.is_empty()
        && rewielded.is_empty()
        && seen.carried.is_empty()
        && !area_entered
        && !markers_moved
    {
        return None;
    }
    let mut held: HashMap<u32, Entity> = HashMap::new();
    // A weapon, shield or ammunition its wielder has equipped is an owner of its own for the effects added to the item
    // (AddItemVisualEffect): the weapon model `get_model_object` gives it (`CCItem::GetModelObject` 0x00753E70), drawn by
    // its appearance slot. By item: its wearer, whose id the weapon model answers for the item's crust rows
    // (`EffectObjects::create`).
    let mut items: HashMap<u32, u32> = HashMap::new();
    let mut wielded_now: Vec<u32> = Vec::new();
    for (entity, draws) in &objects {
        let (Some(wielded), Some(creature), Some(worn)) = (
            physics.weapons.of(entity),
            world.get::<paragon_core::world::state::object::Object>(draws.0),
            world.get::<paragon_core::game::items::list_item_location::Holdings>(draws.0),
        ) else {
            continue;
        };
        for &item in worn.equipped.values() {
            let ItemModelObject::Weapon(slot) = get_model_object(item, Some(&worn.equipped), WearerModel::Wields)
            else {
                continue;
            };
            if let Some(w) = wielded.0.iter().find(|w| w.slot == i32::from(slot)) {
                held.insert(item, w.holder);
                items.insert(item, creature.id);
                if rewielded.contains(&entity) {
                    wielded_now.push(item);
                }
            }
        }
    }
    // The entity an object is drawn by: a wielded item's holder, else the object's own entity.
    let drawn = |id: u32| held.get(&id).copied().or_else(|| index.entity(id));
    // Stops first: an object destroyed has its effects stopped, their cessation played (`RemoveEffectsOfObject(id, true)`
    // 0x0079EC20, called by `~CCObject` 0x0069A440), a creature's taken off at once (`~CCCreature` 0x006BB37C passes false:
    // `VisualOrder::Removal`); an effect's picture stopped plays its cessation (0x007A0150); an object made
    // inactive has its pictures taken off at once, no cessation (slot +0x8C); the area left takes its located effects with it.
    // A stop for a picture spawned this very frame (applied and taken off before it was drawn: a conjure's effect of 0 s, an
    // Instant ability's, issue #137) waits a frame for the entity, then plays its cessation as the engine's effect object does.
    // Only a stop told after the effect's show is that picture's: one told before it was the earlier picture's, as when
    // an object made inactive is made active again (`SetActive` 0x00698CD0: the pictures taken off by slot +0x8C, made
    // anew by `ResumeEffects` 0x006978F0), and the picture made again stays.
    let removed_owners: Vec<(Entity, bool)> = removals
        .iter()
        .filter_map(|&(id, gracefully)| drawn(id).map(|owner| (owner, gracefully)))
        .collect();
    // Each stop by its effect, with whether it is immediate (the holder's keep byte, 0x007A0169: destroyed, no cessation).
    // The stops carried from the last frame may wait again.
    let carried_before: Vec<(u32, i32)> = seen.carried.iter().map(|&(key, _)| key).collect();
    let mut endings = Endings::new(
        removals,
        &actives,
        stops
            .iter()
            .map(|&(holder, id, immediate)| ((holder, id), immediate))
            .chain(seen.carried.drain(..)),
        left_area,
    );
    let held_markers: Vec<(i32, paragon_core::math::Vec3)> = physics
        .markers
        .0
        .held()
        .map(|(_, slot)| (-i32::try_from(slot.serial).unwrap_or(i32::MAX), slot.at))
        .collect();
    let mut have: std::collections::HashSet<(u32, i32)> = std::collections::HashSet::new();
    let mut ends: Vec<(Entity, Ending)> = Vec::new();
    for (entity, effect) in &playing {
        // Core's endings (`RemoveEffectsOfObject` 0x0079EC20, `RemoveVfx` 0x00695360, the area's contents): an effect no
        // game object placed is matched by the entity it is drawn on; a marker released (`ReleaseAreaSlot` 0x006A0D40)
        // stops its effect.
        let owner = effect.owner;
        let drawn_on = Ending::strongest(removed_owners.iter().filter(|r| r.0 == owner).map(|r| r.1));
        let marker_released = effect.key.is_some_and(|key| {
            markers_moved && key.0 == area && key.1 < 0 && !held_markers.iter().any(|m| m.0 == key.1)
        });
        let ending = endings
            .ending(effect.objects, effect.key, drawn_on)
            .or(marker_released.then_some(Ending::Stop));
        match ending {
            Some(ending) => ends.push((entity, ending)),
            None => {
                if let Some(key) = effect.key {
                    have.insert(key);
                }
            }
        }
    }
    // The pictures to make: each effect applied; every effect an object holds as its graphics are placed, it is made active, or
    // a weapon of it is wielded; the located effects of an area entered; a marker held.
    let mut starts: Vec<(u32, Option<i32>, i64, Option<(paragon_core::math::Vec3, f32)>)> = Vec::new();
    let want =
        |starts: &mut Vec<_>, have: &mut std::collections::HashSet<(u32, i32)>, object: u32, id: i32, row: i64| {
            let Some(o) = w.activity(object) else { return };
            // An inactive object draws none of its effects (issue #92). SetActive(false) (0x00698CD0) hides the object (slot
            // +0x13C, 0x0069A950) and calls slot +0x8C, which through 0x0079EC20 takes every client effect whose owner (+0x450)
            // or crust target (+0x454) it is off its owner at once (0x0079DF10: detached and pooled, no cessation); the hide's
            // slot +0x108 (0x0069A950 out of explore and combat, 0x00695A90 at the fade's end) calls +0x8C again. The effect's
            // placing (0x00697830) makes no picture unless the owner's graphics object (+0x154) is placed (0x00694FC0) or its
            // slot +0x14 answers; its activation makes them (`VisualOrder::Activity`). An owner with no area makes none
            // (0x0069786C: `SEffectsHolder_CreateVisual`, slot 0xA0 null), nor one whose graphics are not placed (0x00697879).
            let located = object == area;
            let graphics_placed = drawn(object).is_some();
            if !located && (!o.active || !paragon_core::game::effects::draws_its_visuals(w, object, graphics_placed)) {
                return;
            }
            if !have.insert((object, id)) {
                return;
            }
            // An effect applied at a location is drawn at its place, turned by its orientation's yaw (`ApplyEffectAtLocation`
            // 0x0065C9AF: vector 0 the place, vector 1 the orientation).
            let listed = w.effects(object);
            let place = located.then(|| listed?.valid_of(id)).flatten().and_then(|e| {
                e.script
                    .vectors()
                    .first()
                    // The location's facing, as GETFACINGFROMLOCATION reads it from its orientation vector (CALL 0x0065B697).
                    .map(|&at| (at, e.script.vectors().get(1).map_or(0.0, |&v| v.to_angle()))) // CALL 0x0065B697
            });
            starts.push((object, Some(id), row, place));
        };
    for &(object, id, row) in &applied {
        want(&mut starts, &mut have, object, id, i64::from(row));
    }
    let resumed = actives.iter().filter(|a| a.1).map(|a| a.0);
    let entered = area_entered.then_some(area);
    for object in placed.iter().copied().chain(resumed).chain(wielded_now).chain(entered) {
        // ResumeEffects as SetActive calls it.
        let held = held_pictures(w, object); // CALL 0x00698E22
        for (id, row) in held {
            want(&mut starts, &mut have, object, id, row);
        }
    }
    // A held area slot is a marker of the area, drawn at its place until released (`ReserveAreaSlot` 0x006A0CE0 places
    // `CCArea::PlacePooledVfx` 0x00685E50's row 30000, `ReleaseAreaSlot` 0x006A0D40 hides it); its key is the slot's serial.
    if markers_moved || area_entered {
        for &(id, at) in &held_markers {
            if have.insert((area, id)) {
                starts.push((
                    area,
                    Some(id),
                    i64::from(paragon_core::game::move_marker::MOVEMENT_INDICATOR),
                    Some((at, 0.0)),
                ));
            }
        }
    }
    // A stop for a picture made this frame waits for its entity (above).
    seen.carried.extend(endings.unclaimed_stops().filter(|(key, _)| {
        (stops_after_show.contains(key) || carried_before.contains(key))
            && starts.iter().any(|s| (s.0, s.1) == (key.0, Some(key.1)))
    }));
    let instants: Vec<(u32, i64, Option<(paragon_core::math::Vec3, f32)>, VisualLook)> = asked
        .into_iter()
        .filter_map(|(target, e)| {
            // `ShouldStartEffectVisual` (0x007C4A60, CALL 0x007A00DA): an instant effect's visual is refused for a holder whose
            // model level of detail (`GetModelLodLevel`, as `lod_of_band` draws it) is above 2.
            let level =
                paragon_core::rendering::model_node::lod_of_band(paragon_core::rendering::lod_band::band(w, target))
                    as i32; // 0x007A00DA
            let refused = !paragon_core::game::effects::near_enough_to_show(e.duration_type, level); // CALL 0x007A00DA
            if refused {
                return None;
            }
            let place = e
                .script
                .vectors()
                .first()
                .map(|&at| (at, e.script.vectors().get(1).map_or(0.0, |&v| v.to_angle())));
            Some((target, i64::from(*e.script.ints().first()?), place, VisualLook::of(&e)))
        })
        .collect();
    // What each picture gives its visual besides the row (`GetVisualParams` 0x0079F540): read from the effect it was made for,
    // which an effect already gone from its holder (applied and removed before it was drawn) no longer has; an instant one brings
    // its own.
    let starts: Vec<_> = starts
        .into_iter()
        .map(|(object, id, row, place)| {
            let look = id
                .and_then(|id| w.effects(object).and_then(|o| o.valid_of(id)))
                .map_or_else(VisualLook::default, VisualLook::of);
            (object, id, row, place, look)
        })
        .chain(
            instants
                .into_iter()
                .map(|(object, row, place, look)| (object, None, row, place, look)),
        )
        // The engine's own placements (`VfxManager::Place` on the object, no effect behind them and no `ShouldStartEffectVisual`
        // test): the row alone, with no effect's look (`GetVisualParams` 0x0079F540 reads one from an effect).
        .chain(
            engine_placed
                .into_iter()
                .map(|p| (p.object, None, i64::from(p.row), None, VisualLook::default())),
        )
        .map(|(object, id, row, place, look)| PictureStart {
            object,
            id,
            row,
            place,
            look,
            drawn: drawn(object),
            // Only a creature has a size (slot 39; every other kind's is 0).
            appearance: w
                .get(object)
                .filter(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)
                .and(w.model_state(object))
                .map_or(0, |m| m.appearance),
            wearer: items.get(&object).copied(),
        })
        .collect();
    Some(EffectPlan { area, ends, starts })
}

/// Starts each visual effect the script world keeps on an object drawn, and the instant ones it
/// handed over; stops each whose effect is gone from its holder (death takes a crust: effects.rs). What the rules told
/// is taken by [`take_effect_orders`] and read over the rules by [`plan_effects`]; here the pictures are made and ended.
pub(crate) fn start_effects(
    In(plan): In<Option<EffectPlan>>,
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    objects: Query<(), With<Draws>>,
    children: Query<&Children>,
    hooks: Query<&CrustHook>,
    physics: OwnerParts,
    roots: Query<Entity, With<LevelRoot>>,
    mut playing: Query<(Entity, &mut VisualEffect)>,
    (models, room_models, placed_rows): (
        Query<(Entity, &ModelEffect), Added<ModelEffect>>,
        Query<(Entity, &RoomEffect), Added<RoomEffect>>,
        Query<(Entity, &PlacedEffect), Added<PlacedEffect>>,
    ),
) {
    let Ok(level_root) = roots.single() else { return };
    // The room's effect models (the candles' and statue bowls' fires): played from their placement, for as long as
    // the room lasts (lib-agent-2's dev note on the flames, 2026-10-20: 0x005CEA80 loops the .rml's records and
    // 0x0053A510 adds each to the scene, which presimulates it).
    for (owner, room) in &room_models {
        let Some(asset) = library.model_effect(&install.0, &definitions.0, &mut assets, &look, &room.model) else {
            continue;
        };
        if !asset.effect.items.iter().any(|i| i.emitter.is_some()) {
            continue;
        }
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &[],
            level_root,
            None,
            1.0,
        );
        // The placement's scale is on the owner's transform, so the nodes' places follow it; the sprites' sizes
        // take it as the object's own (twice, as read).
        effect.scale = room.scale;
        effect.cut_away = room.cut_away;
        // Each emitter's material given the record's user parameter it names (ObjectNodeEmitter::SetUserParameters,
        // 0x005413E0); an emitter is spawned only with a material, its instance.
        for sim in &effect.emitters {
            let (Some(emitter), Some(Some(material))) = (
                effect.asset.effect.items[sim.item()].emitter.as_ref(),
                effect.asset.materials.get(sim.item()),
            ) else {
                continue;
            };
            let Some(value) =
                paragon_core::physics::object_node::set_user_parameters(&emitter.user_param_name, true, &room.params)
            else {
                continue;
            };
            if let VfxMaterial::Sprite(handle) =
                library.with_user_colour(&mut assets, material, Vec4::from_array(*value))
            {
                commands.entity(sim.mesh_entity).insert(MeshMaterial3d(handle));
            }
        }
        effect.life = kept_life_of(&effect.asset);
        spawn_visual(
            &mut commands,
            Name::new(format!("vfx {} on {owner}", room.model)),
            effect,
        );
    }
    for (owner, model) in &models {
        let Some(asset) = library.model_effect(&install.0, &definitions.0, &mut assets, &look, &model.0) else {
            continue;
        };
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &[],
            level_root,
            None,
            1.0,
        );
        effect.life = kept_life_of(&effect.asset);
        spawn_visual(&mut commands, Name::new(format!("vfx {} on {owner}", model.0)), effect);
    }
    // The rows the engine places on an object itself (a projectile's crust effect): made as an engine placement of the row on
    // that owner, its size 0 as it is no creature (slot 39), at the scale of 1 times the size's ratio (`LoadFromRow`
    // 0x007EA550); a crust row on an owner with no crust hooks draws nothing (0x00579EB0), as below.
    for (owner, placed) in &placed_rows {
        let Some((asset, ratio)) = library.effect(&install.0, &definitions.0, &mut assets, &look, placed.0, 0.0) else {
            continue;
        };
        let owner_hooks: Vec<(u8, Entity)> = children
            .iter_descendants(owner)
            .filter_map(|e| hooks.get(e).ok().map(|h| (h.0, e)))
            .collect();
        let crust = asset.row.crust;
        if crust && owner_hooks.is_empty() {
            continue;
        }
        let crust_attached = crate::render::vfx::remote::crust_attached(&asset);
        let fixed_orientation = asset.row.fixed_orientation;
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &owner_hooks,
            level_root,
            None,
            ratio,
        );
        effect.follows = (!crust_attached).then_some(fixed_orientation);
        if crust_attached {
            attach_effect_object(&mut commands, &effect, &children, &physics.names, level_root);
        }
        if effect
            .asset
            .effect
            .items
            .iter()
            .any(|i| i.emitter.as_ref().is_some_and(|e| e.attachment.is_some()))
        {
            effect.shapes = bind_shapes(&install.0, owner, false, &children, &physics);
            effect.bones = hook_bones(&effect.asset, &owner_hooks, &physics.parents, &physics.names);
            effect.followed = bind_emitters_to_followed_actor_shapes(
                crust,
                &effect.asset.effect.items,
                owner,
                |e| physics.parents.get(e).ok().map(ChildOf::parent),
                |e| objects.contains(e),
                |e| physics.names.get(e).ok().map(|n| n.as_str().to_owned()),
                |followed| bind_shapes(&install.0, followed, false, &children, &physics),
            );
        }
        spawn_visual(&mut commands, Name::new(format!("vfx {} on {owner}", placed.0)), effect);
    }
    let Some(plan) = plan else { return };
    let area = plan.area;
    for (entity, ending) in plan.ends {
        match ending {
            Ending::Destroy => end(&mut commands, entity),
            Ending::Stop => {
                if let Ok((_, mut effect)) = playing.get_mut(entity)
                    && !effect.life.is_stopping()
                {
                    effect.removed = true;
                    stop(&mut commands, entity, &mut effect);
                }
            }
        }
    }
    for PictureStart {
        object,
        id,
        row,
        place,
        look: look_of,
        drawn,
        appearance,
        wearer,
    } in plan.starts
    {
        let at_location = object == area && place.is_some();
        if !at_location && drawn.is_none() {
            continue;
        }
        let size = if appearance > 0 {
            library.space_of(&install.0, appearance)
        } else {
            0.0
        };
        // `VfxManager::LoadAndPlace` calls `LoadFromRow` here (CALL 0x0079DBF0).
        let tinted = library.effect_tinted(&install.0, &definitions.0, &mut assets, &look, row, size, look_of.tint); // CALL 0x0079DBF0
        let Some((asset, ratio)) = tinted else {
            continue;
        };
        // `LoadFromRow` (0x007EA550) scales the visual by the params' scale times the owner's size ratio (FMUL at 0x007EAA4E, then
        // `VfxObject::SetScale`, CALL 0x007EAA5F).
        let scale = look_of.scale * ratio;
        // A crust row applied at a location draws nothing (DAOLib EFFECTS.md, "A crust row at a location draws
        // nothing", #225): the area's holder (0x0067C070) makes the area the owner with a crust target of 0, the maker
        // (0x0079E8A0) finds no owner (GetObjectById casts an area to null, CCArea's slot 6 0x004137B0), so never asks
        // its slot 0x10C for a target; the model load (0x007EA550) fails a CrustEffect row with no target
        // (0x007EA853) and the effect is removed at once (0x0079D9F0). The cones' visible crust is their
        // EffectConeCasting's on the caster (`EffectData::shown_row`).
        // At a location the owner is the area, which has no model to target (None); any other owner drawn here has one.
        let crust_target = (!at_location).then_some(object);
        if asset.row.crust && crust_target.is_none() {
            continue; // `LoadFromRow` 0x007EA853: a crust row with no crust target fails
        }
        // The scene the effect is added to (`VfxManager::AddEffectToScene` 0x0079D410). The level is the one scene
        // drawn, so the scene shown and the scene of any model drawn are its root; an area is no game object, so an
        // effect at a location has no owner here; a crust row's target is its owner's drawn model (the maker
        // 0x0079E8A0 asks the owner's slot 0x10C for it).
        let owner_scene = drawn.map(|_| level_root);
        let scene = paragon_core::rendering::visual_effect::placement::add_effect_to_scene(
            Some(level_root),
            asset.row.crust.then_some(owner_scene),
            (!at_location).then_some(owner_scene),
        );
        let Some(level_root) = scene else {
            continue;
        };
        // Any other row the area holds is made at its location, an anchor of its own under the level's root, in world
        // space (0x0079D410: under the area's scene, the location's position and orientation; no hook).
        let anchor = at_location.then(|| {
            let (at, facing) = place.unwrap_or_default();
            // The maker keeps the place while the effect is unstarted (`SetPosition` 0x007E9A10, CALL 0x0079E8F8) and the
            // placement's end puts the area's effect there (CALL 0x0079DA9C): it stands where it was made.
            let drawn_at = at;
            commands
                .spawn((
                    Name::new(format!("vfx {row} at a location")),
                    LocationAnchor,
                    Transform::from_translation(drawn_at.glam())
                        .with_rotation(Quat::from_rotation_z(facing.to_radians())),
                    Visibility::default(),
                    ChildOf(level_root),
                ))
                .id()
        });
        let Some(owner) = anchor.or(drawn) else {
            continue;
        };
        let owner_hooks: Vec<(u8, Entity)> = children
            .iter_descendants(owner)
            .filter_map(|e| hooks.get(e).ok().map(|h| (h.0, e)))
            .collect();
        // A crust row is made only on an owner with crust hooks (0x00579EB0 returns no object for
        // one with no crust map): on any other, nothing draws. An item without one (the kite shield) keeps its
        // remote material (the rim), which the manager lays on the item's own object (0x0079ECA0), and no particles.
        let is_item = wearer.is_some();
        if asset.row.crust && owner_hooks.is_empty() && !is_item {
            continue;
        }
        let crust = asset.row.crust;
        let crust_attached = crate::render::vfx::remote::crust_attached(&asset);
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &owner_hooks,
            level_root,
            id.map(|id| (object, id)),
            scale,
        );
        // The objects it is held against (`VfxManager::CreateEffect` 0x0079E8A0): the area of an effect at a location is no
        // object the client finds, so it gives no model; a drawn item is its wearer's (the only items drawn are wielded).
        let model = if at_location { None } else { wearer.or(Some(object)) };
        effect.objects = EffectObjects::create(object, crust, model);
        // Not crust-bound, on an object: it follows its owner (`SyncEffectToOwner` 0x0079D580).
        effect.follows = (!at_location && !crust_attached).then_some(effect.asset.row.fixed_orientation);
        if crust_attached {
            attach_effect_object(&mut commands, &effect, &children, &physics.names, level_root);
        }
        if crust && owner_hooks.is_empty() {
            for sim in effect.emitters.drain(..) {
                commands.entity(sim.mesh_entity).despawn();
            }
        } else if effect
            .asset
            .effect
            .items
            .iter()
            .any(|i| i.emitter.as_ref().is_some_and(|e| e.attachment.is_some()))
        {
            effect.shapes = bind_shapes(&install.0, owner, is_item, &children, &physics);
            effect.bones = hook_bones(&effect.asset, &owner_hooks, &physics.parents, &physics.names);
            effect.followed = bind_emitters_to_followed_actor_shapes(
                crust,
                &effect.asset.effect.items,
                owner,
                |e| physics.parents.get(e).ok().map(ChildOf::parent),
                |e| objects.contains(e),
                |e| physics.names.get(e).ok().map(|n| n.as_str().to_owned()),
                |followed| bind_shapes(&install.0, followed, false, &children, &physics),
            );
            debug!(
                "vfx {row} on {object}: {} shapes bound (item {is_item})",
                effect.shapes.len()
            );
        }
        effect.anchor = anchor;
        // FitDurationToVisual (0x0079FA70): a visual played once is the host's alone, played for the length the fit
        // gives an instant effect; a kept effect's duration is fitted in core, at the effect's first update, from the
        // same clips' lengths (`Data::visual_clip_seconds`).
        if id.is_none() {
            effect.stop_after = fitted_duration(&effect.asset, 1, 0.0).map(|(_, seconds)| seconds);
        }
        debug!("vfx {row} started on {object} (at a location: {at_location})");
        spawn_visual(&mut commands, Name::new(format!("vfx {row} on {object}")), effect);
    }
}

/// What an effect gives its visual besides its row: the params `CGameEffect::GetVisualParams` (0x0079F540) reads from it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct VisualLook {
    /// The scale ([`paragon_core::game::effects::EffectData::visual_scale`]).
    scale: f32,
    /// The tint, where the effect has one ([`paragon_core::game::effects::EffectData::visual_tint`]).
    tint: Option<Vec4>,
}

impl Default for VisualLook {
    fn default() -> Self {
        Self { scale: 1.0, tint: None }
    }
}

impl VisualLook {
    fn of(e: &paragon_core::game::effects::EffectData) -> Self {
        Self {
            scale: e.visual_scale(),                     // GetVisualParams, CALL 0x0079FC92
            tint: e.visual_tint().map(Vec4::from_array), // GetVisualParams, CALL 0x0079FC92
        }
    }
}

/// On the character creation paperdoll's figure: the visual effects rows it wears, as `CopyEquipmentToPaperCreature`
/// (0x007B8950) chose them from the hero's (`paragon_core::game::effects::paperdoll::paperdoll_effect_rows`), started by
/// [`start_paperdoll_effects`] once the figure is drawn.
#[derive(Component, Clone, Debug, Default)]
pub struct PaperEffects(pub Vec<i64>);

/// [`PaperEffects`] started.
#[derive(Component)]
pub(crate) struct PaperEffectsStarted;

/// Starts the effects the paperdoll's figure wears, once, each held on the figure (`DuplicateAttachedEffects` copies
/// them to the figure as they play on the hero). The copies' burst emitters (emit type 1) are hidden (the second loop
/// of 0x007B8950 sets their nodes' flag 0x200 when `emitter+0x414 == 1`): they are not drawn, so the host drops them. The
/// other emitters are presimulated for 2 s (slot +0x88 with (1, 2.0), 0x007B8CCF): [`paragon_core::game::effects::paperdoll::paper_emitter`].
pub(crate) fn start_paperdoll_effects(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    figures: Query<
        (
            Entity,
            Option<&crate::world::level::figures::Paperdoll>,
            Option<&crate::world::level::creature_spawn::ClipTree>,
            &PaperEffects,
        ),
        (Without<PaperEffectsStarted>, With<Children>),
    >,
    children: Query<&Children>,
    hooks: Query<&CrustHook>,
    physics: OwnerParts,
    roots: Query<Entity, With<LevelRoot>>,
) {
    let Ok(level_root) = roots.single() else { return };
    for (owner, figure, tree, rows) in &figures {
        // The paperdoll's figure once it is drawn; a party picker's stage clone (`GameModePartyPicker::CreateStageClone`
        // 0x007662A0 makes the same call, at 0x007664E0) once its draw has given it its tree.
        let appearance = match (figure, tree) {
            (Some(figure), _) if figure.drawn => figure.appearance,
            (None, Some(tree)) => tree.appearance,
            _ => continue,
        };
        commands.entity(owner).insert(PaperEffectsStarted);
        let size = if appearance > 0 {
            library.space_of(&install.0, appearance)
        } else {
            0.0
        };
        let owner_hooks: Vec<(u8, Entity)> = children
            .iter_descendants(owner)
            .filter_map(|e| hooks.get(e).ok().map(|h| (h.0, e)))
            .collect();
        for &row in &rows.0 {
            let Some((asset, scale)) = library.effect(&install.0, &definitions.0, &mut assets, &look, row, size) else {
                continue;
            };
            // `DuplicateAttachedEffects` (0x0079EF50, the call at 0x007B8B3F) copies only the hero's effects with +0x440 == 1
            // (the compare at 0x0079F00A..): the crust-attached ones (`AttachToOwnerModel` 0x0079D690 sets it), and whose node
            // is the hero's (+0x14 of the node's owner is the hero, `fromObject`), as every effect held in the hero's list is.
            if !crate::render::vfx::remote::crust_attached(&asset) {
                continue;
            }
            if asset.row.crust && owner_hooks.is_empty() {
                continue;
            }
            let mut effect = spawn_effect(
                &mut commands,
                &mut assets.meshes,
                asset,
                owner,
                &owner_hooks,
                level_root,
                None,
                scale,
            );
            attach_effect_object(&mut commands, &effect, &children, &physics.names, level_root);
            let items = &effect.asset.effect.items;
            let (hidden, kept): (Vec<_>, Vec<_>) = effect.emitters.drain(..).partition(|sim| {
                items[sim.item()]
                    .emitter
                    .as_ref()
                    .map(|e| paragon_core::game::effects::paperdoll::paper_emitter(e.kind))
                    == Some(paragon_core::game::effects::paperdoll::PaperEmitter::Hidden)
            });
            for sim in hidden {
                commands.entity(sim.mesh_entity).despawn();
            }
            effect.emitters = kept;
            effect.bones = hook_bones(&effect.asset, &owner_hooks, &physics.parents, &physics.names);
            effect.life = kept_life_of(&effect.asset);
            // The copy's model is given flags 0x3020 (slot 0x9C at 0x007B8BD2): PauseAnimate among them, so it plays on
            // the real clock whatever its row says.
            effect.object_flags = paragon_core::game::effects::paperdoll::paper_copy_flags(effect.object_flags);
            // Each emitter that is not a burst starts presimulated for 2 s (0x007B8CCF: slot 0x88(1, 2.0)).
            effect.presimulate = paragon_core::game::effects::paperdoll::PAPER_PRESIMULATE;
            spawn_visual(&mut commands, Name::new(format!("vfx {row} on the paperdoll")), effect);
        }
    }
}

/// An effect's nodes spawned on its owner: the whole at the owner (a crust-attached one's is then moved to
/// the owner's GOB, [`attach_effect_object`] 0x00543BD0), a crust row's hooks under the owner's hooks of their ids,
/// taking their place (`NodeAttachDependency`, 0x0079D690); and each sprite emitter's drawing
/// under the level's root. `scale` is the model's (its size's ratio, 0x007E9C40). Where the pairing is refused
/// ([`hooks_pair`]) no copy is given a dependency (0x0056302C skips them all), and each stays in the effect where
/// `Instantiate` (0x005B3080) made it: under its item's parent, below the crust node that holds the copies, which
/// carries the item's transform as each copy does (`InitNode` 0x00572230 at 0x005B30E0 and 0x005B31BF), so twice.
pub(crate) fn spawn_effect(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    asset: Arc<EffectAsset>,
    owner: Entity,
    owner_hooks: &[(u8, Entity)],
    level_root: Entity,
    key: Option<(u32, i32)>,
    scale: f32,
) -> VisualEffect {
    let asset_remote = asset.effect.remote_material;
    let root = commands
        .spawn((
            Name::new(format!("vfx {}", asset.row.label)),
            Transform::from_scale(Vec3::splat(scale)),
            Visibility::default(),
            ChildOf(owner),
        ))
        .id();
    let crust = asset.row.crust;
    let counts = copy_counts(&asset.effect.items, crust, |id| hooks_of(owner_hooks, id).count());
    let paired = hooks_pair(&asset.effect.items, crust, &counts, owner_hooks);
    let mut nodes: Vec<Entity> = Vec::with_capacity(asset.effect.items.len());
    let mut extra_nodes: Vec<(usize, usize, Entity)> = Vec::new();
    let mut rest = Vec::with_capacity(asset.effect.items.len());
    for (at, item) in asset.effect.items.iter().enumerate() {
        let own = Transform {
            translation: Vec3::from_array(item.translation),
            rotation: Quat::from_array(item.rotation).normalize(),
            scale: Vec3::splat(item.scale),
        };
        let hook_id = item.crust_hook.filter(|_| crust);
        // A node with no copy (no hook of its id on the owner) is kept as a bare node at the root, to keep the items'
        // indices; nothing is drawn from it.
        for copy in 0..counts[at].max(1) {
            let (parent, transform) = match hook_id {
                Some(_) if !paired => (
                    item.parent.and_then(|p| nodes.get(p).copied()).unwrap_or(root),
                    own * own,
                ),
                Some(id) => match hooks_of(owner_hooks, id).nth(copy) {
                    Some(hook) => (hook, Transform::from_scale(Vec3::splat(scale))),
                    None => (root, own),
                },
                None => (
                    item.parent
                        .and_then(|p| node_of(&nodes, &extra_nodes, p, copy))
                        .unwrap_or(root),
                    own,
                ),
            };
            let node = commands
                .spawn((
                    Name::new(item.name.clone()),
                    transform,
                    Visibility::default(),
                    ChildOf(parent),
                ))
                .id();
            if copy == 0 {
                rest.push(transform);
                nodes.push(node);
            } else {
                extra_nodes.push((at, copy, node));
            }
        }
    }
    // Its meshes, each under its node, so the clips' transforms carry it; a VFX mesh's kept, for its colour.
    let mut vfx_meshes = Vec::new();
    for m in &asset.meshes {
        for copy in 0..counts[m.item] {
            let Some(node) = node_of(&nodes, &extra_nodes, m.item, copy) else {
                continue;
            };
            let entity = commands
                .spawn((
                    Name::new(format!("mesh {}", asset.effect.items[m.item].name)),
                    Mesh3d(m.mesh.clone()),
                    MeshMaterial3d(m.material.clone()),
                    Transform::IDENTITY,
                    ChildOf(node),
                ))
                .id();
            if m.material_colour.is_some() {
                vfx_meshes.push(VfxMeshNode {
                    item: m.item,
                    entity,
                    own: None,
                });
            }
        }
    }
    // Its lights.
    let mut lights = Vec::new();
    for (i, item) in asset.effect.items.iter().enumerate() {
        let Some(light) = item.light.as_ref() else { continue };
        for copy in 0..counts[i] {
            lights.push(LightSim {
                item: i,
                copy,
                colour: light.colour,
                radius: light.radius,
                domain: light.affect_domain,
                tint: asset
                    .tint
                    .filter(|_| light.use_variation_tint)
                    .map_or([1.0; 4], |tint| tint.to_array()),
                wave: (
                    light.intensity_variation,
                    light.intensity_period,
                    light.intensity_period_delta,
                ),
                intensity: 1.0,
            });
        }
    }
    let mut emitters = Vec::new();
    for (i, item) in asset.effect.items.iter().enumerate() {
        let Some(emitter) = asset.emitter(i) else { continue };
        let Some(Some(material)) = asset.materials.get(i) else {
            continue;
        };
        if skipped_emitter(&item.name) {
            continue;
        }
        for copy in 0..counts[i] {
            let material = material.clone();
            // The distortion's material takes the tangent vertex (a vertex stream of kind 6, 0x00553D4D).
            let tangents = matches!(material, VfxMaterial::Distortion(_));
            let mesh = meshes.add(emitter_mesh());
            let mut drawn = commands.spawn((
                Name::new(format!("particles {}", item.name)),
                Mesh3d(mesh.clone()),
                Transform::IDENTITY,
                Visibility::Hidden,
                NoFrustumCulling,
                // Its sort centre, moved to its quads each frame (#380); `calculate_bounds` leaves out what is never culled.
                Aabb::default(),
                ChildOf(level_root),
            ));
            match material {
                VfxMaterial::Sprite(m) => drawn.insert(MeshMaterial3d(m)),
                VfxMaterial::Distortion(m) => drawn.insert(crate::render::distortion_mask::DistortionDraw(m)),
                // Its own entities draw it ([`draw_mesh_particles`]).
                VfxMaterial::Mesh(..) => drawn.remove::<Mesh3d>(),
            };
            let mesh_entity = drawn.id();
            let splat_mesh = asset.splat_materials.get(i).cloned().flatten().map(|material| {
                let mesh = meshes.add(empty_mesh());
                let entity = commands
                    .spawn((
                        Name::new(format!("splats {}", item.name)),
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                        NoFrustumCulling,
                        ChildOf(level_root),
                    ))
                    .id();
                (entity, mesh)
            });
            emitters.push(EmitterSim {
                sim: paragon_core::rendering::emitter::sim::EmitterSim::new(
                    i,
                    copy,
                    emitter,
                    tangents,
                    crate::render::vfx::emitter::resolve_target(&asset.effect, emitter),
                ),
                chunky: Vec::new(),
                splat_mesh,
                mesh_entity,
                mesh,
            });
        }
    }
    let life = life_of(&asset, false);
    VisualEffect {
        presimulate: asset.effect.presimulate_time,
        asset,
        life,
        time: 0.0,
        weight: 0.0,
        leaving: None,
        bound: Vec::new(),
        stop_after: None,
        removed: false,
        remote_attached: false,
        remote_removed: false,
        key,
        follows: None,
        nodes,
        extra_nodes,
        rest,
        root,
        owner,
        objects: Default::default(),
        scale,
        opacity: 1.0,
        cut_away: false,
        object_flags: 0,
        lights,
        vfx_meshes,
        emitters,
        step: 0.0,
        shapes: Vec::new(),
        bones: Vec::new(),
        followed: Vec::new(),
        anchor: None,
        remote: asset_remote,
    }
}

/// PARAGON_VFX_SKIP="smoke,glow" leaves the emitters of those node names out, to see which of an effect's
/// emitters a difference from the game comes from.
fn skipped_emitter(name: &str) -> bool {
    static SKIP: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    SKIP.get_or_init(|| {
        std::env::var("PARAGON_VFX_SKIP")
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    })
    .iter()
    .any(|s| s.eq_ignore_ascii_case(name))
}

fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; 4])
        .with_inserted_attribute(ATTRIBUTE_VFX_FRAME, vec![[0.0f32; 2]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0f32, 0.0, 0.0, 1.0]; 4])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 2, 3, 0]))
}

/// An emitter's quads' mesh: [`empty_mesh`] with the binormal its fill writes (the 68-byte vertex's,
/// `SetParticleVertexTangent` 0x005506B0).
fn emitter_mesh() -> Mesh {
    empty_mesh().with_inserted_attribute(ATTRIBUTE_VFX_BINORMAL, vec![[0.0f32, 1.0, 0.0]; 4])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;
    use daolib_sys::EffectItem;

    /// When a switch into the dialogue or the cutscene mode is published, the party's members' area slots shall be let go
    /// in that frame, a cut following a cut included, and the same update reserve anew for a member still ordered to move;
    /// a frame with no switch, or a switch into another mode, shall keep them. [CCParty::RemoveMembersAreaEntries
    /// 0x006300B0 at GameModeDialog::Enter 0x0068FECB and GameModeCutscene::Enter 0x00692BFA; UpdatePartyAreaSlot 0x006AE780]
    #[test]
    fn a_scenes_switch_lets_the_partys_area_slots_go_in_its_frame() {
        use paragon_core::game::commands::{CommandData, FLAG_PLAYER, Location, MOVE_TO_LOCATION};
        use paragon_core::gui::GameMode;
        let mut world = paragon_core::world::World::default();
        let hero = world.hero();
        let mut order = CommandData {
            kind: MOVE_TO_LOCATION,
            location: Some(Location {
                position: paragon_core::math::Vec3::new(1.0, 2.0, 0.0),
                ..Location::default()
            }),
            ..CommandData::default()
        };
        order.set_flag(FLAG_PLAYER, true);
        world.orders_mut(hero).expect("the hero").commands.push_back(order);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.init_resource::<MoveMarkers>()
            .add_plugins(crate::modes::ModesPlugin)
            .add_systems(
                Update,
                take_move_markers.pipe(update_move_markers).pipe(keep_move_markers),
            );
        let serial = |app: &App| {
            let markers = app.world().resource::<MoveMarkers>();
            let mut held = markers.0.held();
            held.find_map(|(id, slot)| (id == hero).then_some(slot.serial))
        };
        app.update();
        for (case, switch, released) in [
            ("no switch", None, false),
            ("into combat", Some(GameMode::Combat), false),
            ("a conversation", Some(GameMode::Dialog), true),
            ("a cut", Some(GameMode::Cutscene), true),
            ("a cut following a cut", Some(GameMode::Cutscene), true),
        ] {
            let before = serial(&app).expect("the hero's marker");
            if let Some(mode) = switch {
                crate::modes::enter_for_test(app.world_mut(), mode);
            }
            app.update();
            let after = serial(&app).expect("reserved anew");
            assert_eq!(after != before, released, "{case}");
        }
    }

    /// What the effects' plan ended in each frame.
    #[derive(Resource, Default)]
    struct Ended(Vec<Vec<(Entity, Ending)>>);

    /// When an object is destroyed in a frame, the effects drawn on its drawing shall be stopped in that frame, a
    /// placeable's with their cessation played: one held against the object, and one no game object placed, matched by the
    /// drawing it is drawn on, which is found by the destroyed object's id through the frame though the object's entity is
    /// gone. An effect drawn on another object's drawing shall be kept. [`RemoveEffectsOfObject` 0x0079EC20, called by
    /// `~CCObject` 0x0069A440 with stopGracefully true]
    #[test]
    fn a_destroyed_owners_effects_are_stopped_in_the_frame_of_the_destroy() {
        use crate::scripting::objects::{despawn_gone, mark_gone, spawn_drawing};
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_observer(mark_gone)
            .init_resource::<MoveMarkers>()
            .init_resource::<crate::world::level::ShownArea>()
            .init_resource::<Ended>();
        let placeable = |app: &mut App, tag: &str| {
            let w = rules::rules_mut(app.world_mut());
            let area = w.module();
            w.add(
                paragon_core::world::state::object::ObjectType::Placeable,
                tag,
                "",
                area,
                paragon_core::math::Vec3::ZERO,
            )
        };
        let (owner, kept) = (placeable(&mut app, "owner"), placeable(&mut app, "kept"));
        app.world_mut().spawn(LevelRoot);
        let owner_drawing = spawn_drawing(app.world_mut(), owner, ());
        let kept_drawing = spawn_drawing(app.world_mut(), kept, ());
        let mut held = VisualEffect::bare([None, None, None, None], owner_drawing);
        held.objects = EffectObjects::create(owner, false, None);
        let held = app.world_mut().spawn(held).id();
        let placed = app
            .world_mut()
            .spawn(VisualEffect::bare([None, None, None, None], owner_drawing))
            .id();
        app.world_mut()
            .spawn(VisualEffect::bare([None, None, None, None], kept_drawing));
        let destroy_once = move |world: &mut World, mut done: Local<bool>| {
            if !*done {
                *done = true;
                rules::rules_mut(world).destroy(owner);
            }
        };
        let record = |In(plan): In<Option<EffectPlan>>, mut ended: ResMut<Ended>| {
            let mut ends = plan.map_or_else(Vec::new, |plan| plan.ends);
            ends.sort();
            ended.0.push(ends);
        };
        app.add_systems(
            Update,
            (destroy_once, take_effect_orders.pipe(plan_effects).pipe(record)).chain(),
        )
        .add_systems(Last, despawn_gone);
        app.update();
        let mut stopped = vec![(held, Ending::Stop), (placed, Ending::Stop)];
        stopped.sort();
        assert_eq!(app.world().resource::<Ended>().0, [stopped]);
        assert!(
            app.world().get_entity(owner_drawing).is_err(),
            "the drawing gone at the frame's end"
        );
    }

    /// Fixture: the visual effects row of the effect a placeable holds, and the effect's id.
    const PICTURE_ROW: i32 = 77;
    const PICTURE_ID: i32 = 1;

    /// What the effects' plan ended and started in each frame: the ends by entity, the starts by (object, effect id).
    #[derive(Resource, Default)]
    struct Planned(Vec<(Vec<(Entity, Ending)>, Vec<(u32, Option<i32>)>)>);

    /// An app whose frames plan the effects and record the plan ([`Planned`]) without drawing it: a level, and a
    /// placeable in its area holding a lasting visual effect of [`PICTURE_ID`] whose visual is made, drawn by a
    /// drawing; the drawing's first frame, which makes the pictures of what its object holds, run and forgotten. The
    /// placeable and its drawing.
    fn planned_frames() -> (App, u32, Entity) {
        use paragon_core::game::effects::{EffectData, TYPE_VISUAL_EFFECT, Visual};
        use paragon_core::world::state::object::ObjectType;
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            ObjectType::Area,
            "a",
            "a",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let c = world.add(ObjectType::Placeable, "c", "", area, paragon_core::math::Vec3::ZERO);
        let mut held = EffectData {
            id: PICTURE_ID,
            kind: TYPE_VISUAL_EFFECT,
            ..Default::default()
        };
        held.script.set_ints(vec![PICTURE_ROW]);
        held.engine.set_ints(vec![0, 0, PICTURE_ROW]);
        held.visual = Visual::Made;
        *world.effects_mut(c).unwrap() = vec![held].into();
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.add_message::<VisualOrder>()
            .init_resource::<MoveMarkers>()
            .init_resource::<crate::world::level::ShownArea>()
            .init_resource::<Planned>();
        app.world_mut().spawn(LevelRoot);
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), c, ());
        let record = |In(plan): In<Option<EffectPlan>>, mut planned: ResMut<Planned>| {
            let (mut ends, starts) = match plan {
                Some(plan) => (plan.ends, plan.starts.iter().map(|s| (s.object, s.id)).collect()),
                None => (Vec::new(), Vec::new()),
            };
            ends.sort();
            planned.0.push((ends, starts));
        };
        app.add_systems(Update, take_effect_orders.pipe(plan_effects).pipe(record));
        app.update();
        app.world_mut().resource_mut::<Planned>().0.clear();
        (app, c, drawing)
    }

    /// A picture of the placeable's effect [`PICTURE_ID`] on its drawing, as [`start_effects`] spawns it.
    fn spawn_picture(app: &mut App, c: u32, drawing: Entity) -> Entity {
        let mut picture = VisualEffect::bare([None, None, None, None], drawing);
        picture.key = Some((c, PICTURE_ID));
        picture.objects = EffectObjects::create(c, false, None);
        app.world_mut().spawn(picture).id()
    }

    /// The rules' orders to the effects' pictures told, in this order, before the next frame.
    fn tell(app: &mut App, orders: impl IntoIterator<Item = VisualOrder>) {
        let w = rules::rules_mut(app.world_mut());
        for order in orders {
            w.tell(order);
        }
    }

    /// The effects to make that [`take_effect_orders`] handed out in each frame, none for a frame it handed out nothing.
    #[derive(Resource, Default)]
    struct Taken(Vec<Option<Vec<(u32, i32, i32)>>>);

    /// When the rules' world is replaced (by a world moved in, or by a module's unload: a load, a new game) while no level
    /// is drawn, the orders to the effects' pictures the replaced world told and the host has not yet taken shall be let
    /// go with it: the first frame with a level drawn shall take only what the new world told. [`ClientExoApp::UnloadModule`
    /// 0x005D6A50 lets the old module's objects go, and with them the effects they held]
    #[test]
    fn orders_told_by_a_replaced_rules_world_are_let_go_with_it() {
        use paragon_core::game::effects::visuals::Order;
        let show = |holder| {
            VisualOrder::Visual(Order::Show {
                holder,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            })
        };
        let by_move: fn(&mut World) = |w| rules::rules_into(w, paragon_core::world::World::default());
        let by_unload: fn(&mut World) = |w| rules::unload_module(w, paragon_core::world::World::default());
        for (case, replace) in [("moved in", by_move), ("unloaded", by_unload)] {
            let mut app = App::new();
            rules::rules_into(app.world_mut(), paragon_core::world::World::default());
            let record = |In(orders): In<Option<EffectOrders>>, mut taken: ResMut<Taken>| {
                taken.0.push(orders.map(|o| o.applied));
            };
            app.add_message::<VisualOrder>()
                .init_resource::<Taken>()
                .add_systems(Update, take_effect_orders.pipe(record));
            const OLD: u32 = 7;
            const NEW: u32 = 8;
            tell(&mut app, [show(OLD)]);
            app.update();
            replace(app.world_mut());
            tell(&mut app, [show(NEW)]);
            app.world_mut().spawn(LevelRoot);
            app.update();
            assert_eq!(
                app.world().resource::<Taken>().0,
                [None, Some(vec![(NEW, PICTURE_ID, PICTURE_ROW)])],
                "{case}"
            );
        }
    }

    /// When the rules stop an effect's picture and make it again in one frame, the host shall end the picture drawn and
    /// start a new one in that frame: the frame's stops are taken before its starts. [RemoveVisualEffect 0x007A0150,
    /// then ApplyVisualEffect 0x007A00A0, each acting at its call]
    #[test]
    fn a_picture_stopped_and_made_again_in_one_frame_is_ended_and_started_in_it() {
        use paragon_core::game::effects::visuals::Order;
        let (mut app, c, drawing) = planned_frames();
        let drawn = spawn_picture(&mut app, c, drawing);
        tell(
            &mut app,
            [
                VisualOrder::Visual(Order::Stop {
                    holder: c,
                    id: PICTURE_ID,
                    immediate: false,
                }),
                VisualOrder::Visual(Order::Show {
                    holder: c,
                    id: PICTURE_ID,
                    row: PICTURE_ROW,
                }),
            ],
        );
        app.update();
        assert_eq!(
            app.world().resource::<Planned>().0,
            [(vec![(drawn, Ending::Stop)], vec![(c, Some(PICTURE_ID))])]
        );
    }

    /// When the rules make an effect's picture and stop it in one frame, before it is drawn, the host shall start the
    /// picture in that frame and end it, its cessation played, in the next, once its entity exists. [#137;
    /// ApplyVisualEffect 0x007A00A0, then RemoveVisualEffect 0x007A0150]
    #[test]
    fn a_stop_of_a_picture_made_in_its_frame_waits_a_frame_for_it() {
        use paragon_core::game::effects::visuals::Order;
        let (mut app, c, drawing) = planned_frames();
        tell(
            &mut app,
            [
                VisualOrder::Visual(Order::Show {
                    holder: c,
                    id: PICTURE_ID,
                    row: PICTURE_ROW,
                }),
                VisualOrder::Visual(Order::Stop {
                    holder: c,
                    id: PICTURE_ID,
                    immediate: false,
                }),
            ],
        );
        app.update();
        let made = spawn_picture(&mut app, c, drawing);
        app.update();
        assert_eq!(
            app.world().resource::<Planned>().0,
            [
                (Vec::new(), vec![(c, Some(PICTURE_ID))]),
                (vec![(made, Ending::Stop)], Vec::new())
            ]
        );
    }

    /// When an object is made inactive and active again in one frame, the host shall take its pictures off at once and
    /// make them again in that frame, and keep the pictures made again: the stop its deactivation told was for the
    /// pictures taken off. [CCObject::SetActive 0x00698CD0: slot +0x8C at 0x00698E35 (`RemoveVisualEffects`
    /// 0x006978C0), then `ResumeEffects` 0x006978F0 at 0x00698E22]
    #[test]
    fn an_object_made_inactive_and_active_in_one_frame_has_its_pictures_made_again() {
        use paragon_core::game::effects::visuals::Order;
        use paragon_core::world::state::effect_pictures::ActivityChange;
        let (mut app, c, drawing) = planned_frames();
        let drawn = spawn_picture(&mut app, c, drawing);
        // As SetActive tells them: the change, its effects' visuals stopped, the change back, the resume's visual made.
        tell(
            &mut app,
            [
                VisualOrder::Activity(ActivityChange {
                    object: c,
                    active: false,
                }),
                VisualOrder::Visual(Order::Stop {
                    holder: c,
                    id: PICTURE_ID,
                    immediate: false,
                }),
                VisualOrder::Activity(ActivityChange {
                    object: c,
                    active: true,
                }),
                VisualOrder::Visual(Order::Show {
                    holder: c,
                    id: PICTURE_ID,
                    row: PICTURE_ROW,
                }),
            ],
        );
        app.update();
        // The picture made again, as start_effects spawns it.
        spawn_picture(&mut app, c, drawing);
        app.update();
        assert_eq!(
            app.world().resource::<Planned>().0,
            [
                (vec![(drawn, Ending::Destroy)], vec![(c, Some(PICTURE_ID))]),
                (Vec::new(), Vec::new())
            ]
        );
    }

    /// When the engine places a visual on an object itself, the host shall start its picture in the frame it was told.
    /// [VfxManager::Place 0x0079EDC0]
    #[test]
    fn an_engine_placement_is_started_in_the_frame_told() {
        let (mut app, c, _) = planned_frames();
        tell(
            &mut app,
            [VisualOrder::Place(paragon_core::game::effects::engine_adds::VfxPlace {
                object: c,
                row: PICTURE_ROW,
            })],
        );
        app.update();
        assert_eq!(app.world().resource::<Planned>().0, [(Vec::new(), vec![(c, None)])]);
    }

    fn item(parent: Option<usize>, hook: Option<u8>) -> EffectItem {
        EffectItem {
            parent,
            crust_hook: hook,
            ..Default::default()
        }
    }

    /// `ObjectNodePointLightBlueprint::Instantiate` (0x0055FAC0) as an effect's light is made: the blueprint's colour
    /// (`SetColor`, 0x0055FB0C), radius (0x0055FB11), domain and flicker values; its wave is made as it joins the scene
    /// (render/vfx/lights.rs).
    #[test]
    fn an_effect_light_takes_its_blueprints_colour_radius_and_flicker() {
        let light = daolib_sys::EffectLight {
            colour: [0.9, 0.6, 0.3, 1.0],
            radius: 4.5,
            intensity_variation: 0.2,
            intensity_period: 0.1,
            intensity_period_delta: 0.05,
            affect_domain: 1,
            use_variation_tint: false,
        };
        let effect = daolib_sys::Effect {
            items: vec![EffectItem {
                name: "lamp".into(),
                kind: "nplt".into(),
                light: Some(light),
                ..Default::default()
            }],
            ..Default::default()
        };
        let asset = Arc::new(EffectAsset {
            row: daolib_sys::EffectRow::default(),
            tint: None,
            emitters: crate::render::vfx::emitter::blueprints(&effect),
            effect,
            phases: Default::default(),
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        });
        let mut ecs = World::new();
        let owner = ecs.spawn_empty().id();
        let level_root = ecs.spawn_empty().id();
        let mut meshes = Assets::<Mesh>::default();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &ecs);
        let made = spawn_effect(&mut commands, &mut meshes, asset, owner, &[], level_root, None, 1.0);
        assert_eq!(made.lights.len(), 1);
        let sim = &made.lights[0];
        assert_eq!(sim.colour, [0.9, 0.6, 0.3, 1.0]);
        assert_eq!(sim.radius, 4.5);
        assert_eq!(sim.domain, 1);
        assert_eq!(sim.wave, (0.2, 0.1, 0.05));
        assert_eq!((sim.intensity, sim.tint), (1.0, [1.0; 4]));
    }

    /// Fixture: a scale and a tint an effect gives its visual.
    const FIXTURE_SCALE: f32 = 2.0;
    /// Fixture: a tint an effect gives its visual.
    const FIXTURE_TINT: [f32; 3] = [0.5, 0.25, 1.0];

    /// `GetVisualParams` (0x0079F540) as the host takes it: the effect's scale and tint, the defaults for an effect with none.
    #[test]
    fn get_visual_params_reach_the_visual() {
        let none = VisualLook::of(&paragon_core::game::effects::EffectData::default());
        assert_eq!(none, VisualLook::default());
        let mut e = paragon_core::game::effects::EffectData::default();
        e.engine.set_floats(vec![0.0, 0.0, 0.0, FIXTURE_SCALE]);
        e.engine.set_ints(vec![0, 0, 0, 0, 1]);
        e.engine.set_vectors(vec![
            Vec3::ZERO.core(),
            Vec3::ZERO.core(),
            Vec3::ZERO.core(),
            paragon_core::math::Vec3::from_array(FIXTURE_TINT),
        ]);
        let look = VisualLook::of(&e);
        assert_eq!(look.scale, FIXTURE_SCALE);
        assert_eq!(look.tint, Some(Vec3::from_array(FIXTURE_TINT).extend(1.0)));
    }

    /// `ResumeEffects` (0x006978F0): an object made active or placed makes the pictures of the effects it holds that show one,
    /// and none of a stopped one.
    #[test]
    fn resume_effects_0x006978f0_makes_the_held_effects_pictures() {
        /// Fixture: a visual effects row.
        const ROW: i32 = 77;
        /// Fixture: the id of the stopped effect.
        const STOPPED_ID: i32 = 2;
        let mut world = paragon_core::world::World::default();
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "",
            0,
            Vec3::ZERO.core(),
        );
        let mut shown = paragon_core::game::effects::EffectData {
            id: 1,
            kind: paragon_core::game::effects::TYPE_VISUAL_EFFECT,
            ..Default::default()
        };
        shown.script.set_ints(vec![ROW]);
        shown.engine.set_ints(vec![0, 0, ROW]);
        shown.visual = paragon_core::game::effects::Visual::Made;
        let mut stopped = shown.clone();
        stopped.id = STOPPED_ID;
        stopped.visual = paragon_core::game::effects::Visual::None;
        *world.effects_mut(c).unwrap() = vec![shown, stopped].into();
        assert_eq!(
            paragon_core::game::effects::held_pictures(&world, c),
            [(1, i64::from(ROW))]
        );
    }

    /// Fixture: a creature with a hand bone, the hand's attach node under it, and a weapon held at the node.
    const CREATURE: u32 = 1;
    const BONE: u32 = 2;
    const NODE: u32 = 3;
    const HELD: u32 = 4;
    /// Fixture: the hand bone's name, and another bone's.
    const BONE_NAME: &str = "RHand";
    const OTHER_BONE: &str = "Chest1";

    fn entity(n: u32) -> Entity {
        Entity::from_raw_u32(n).unwrap()
    }

    /// Fixture: the hierarchy creature > bone > node > held weapon.
    fn parent_of(e: Entity) -> Option<Entity> {
        [(HELD, NODE), (NODE, BONE), (BONE, CREATURE)]
            .iter()
            .find(|&&(child, _)| entity(child) == e)
            .map(|&(_, p)| entity(p))
    }

    fn name_of(e: Entity) -> Option<String> {
        (e == entity(BONE)).then(|| BONE_NAME.to_owned())
    }

    fn is_creature(e: Entity) -> bool {
        e == entity(CREATURE)
    }

    fn shape(node: &str, allow: bool) -> BoundShape {
        BoundShape {
            node: entity(BONE),
            local: Affine3A::IDENTITY,
            shape: daolib_sys::PhysicsShape {
                node: node.to_owned(),
                kind: daolib_sys::ShapeKind::Sphere,
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                dimensions: [0.0; 3],
                radius: 1.0,
                height: 0.0,
                allow_emitter_spawn: allow,
                volume: 1.0,
                mask: 0,
            },
        }
    }

    /// An effect with one emitter of the attachment type `kind`.
    fn emitting(kind: u32) -> Vec<EffectItem> {
        vec![EffectItem {
            emitter: Some(daolib_sys::Emitter {
                attachment: Some(daolib_sys::Attachment {
                    kind,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }]
    }

    /// The followed object's shapes, as `bind_shapes` gives them: one on the hand bone, one elsewhere.
    fn creature_shapes() -> Vec<BoundShape> {
        vec![shape(BONE_NAME, true), shape(OTHER_BONE, true)]
    }

    fn bound(crust: bool, items: &[EffectItem], owner: u32, shapes: Vec<BoundShape>) -> Vec<String> {
        bind_emitters_to_followed_actor_shapes(crust, items, entity(owner), parent_of, is_creature, name_of, |o| {
            assert_eq!(o, entity(CREATURE), "the shapes bound are the followed object's");
            shapes
        })
        .into_iter()
        .map(|b| b.shape.node)
        .collect()
    }

    /// 0x00548A91-0x00548A95: an effect with a crust map binds nothing by this route.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_nothing_for_a_crust_effect() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        assert!(bound(true, &items, HELD, creature_shapes()).is_empty());
    }

    /// 0x00548A9B-0x00548AB3: an effect on nothing attached (no dependency) binds nothing.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_nothing_without_a_dependency() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        assert!(bound(false, &items, CREATURE, creature_shapes()).is_empty());
    }

    /// 0x00548AC1-0x00548AC8: the effect follows its owner, so the owner's attachment is the one read: a weapon held at
    /// the hand's node binds the creature's shapes, not the weapon's.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_follows_the_owners_attachment() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        assert_eq!(bound(false, &items, HELD, creature_shapes()), [BONE_NAME]);
    }

    /// 0x00548B32-0x00548B43, 0x00548C18: the first attach dependency with a node is the one used; the object followed is
    /// the nearest one above the node, the search going no further.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_uses_the_first_attach_dependency() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        let nearest = |e: Entity| e == entity(CREATURE) || e == entity(BONE);
        let mut asked = None;
        bind_emitters_to_followed_actor_shapes(false, &items, entity(HELD), parent_of, nearest, name_of, |o| {
            asked = Some(o);
            Vec::new()
        });
        assert_eq!(asked, Some(entity(BONE)));
    }

    /// 0x00548B49-0x00548B62: the actor is the one at the node's +0x170, the node's parent bone's: only the shapes on that
    /// bone, compared without case.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_the_nodes_bone_shapes() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        let shapes = vec![shape(&BONE_NAME.to_ascii_lowercase(), true), shape(OTHER_BONE, true)];
        assert_eq!(bound(false, &items, HELD, shapes), [BONE_NAME.to_ascii_lowercase()]);
    }

    /// BindToPhysicsShapes 0x00542166: a shape whose allow-emitter-spawn flag is clear is not bound.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_only_spawn_shapes() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        let shapes = vec![shape(BONE_NAME, false), shape(BONE_NAME, true)];
        assert_eq!(bound(false, &items, HELD, shapes).len(), 1);
        assert!(bound(false, &items, HELD, vec![shape(BONE_NAME, false)]).is_empty());
    }

    /// 0x00548BD6: only type-4 attachments are bound by this route; an effect with none binds nothing.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_only_type_4() {
        assert!(bound(false, &emitting(1), HELD, creature_shapes()).is_empty());
    }

    /// 0x00548B4F-0x00548B55: a node with no actor (no bone above it to name) binds nothing, and nothing bound is false.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_nothing_for_a_node_with_no_actor() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        let shapes = bind_emitters_to_followed_actor_shapes(
            false,
            &items,
            entity(HELD),
            parent_of,
            is_creature,
            |_| None,
            |_| creature_shapes(),
        );
        assert!(shapes.is_empty());
        // A node with no parent (the owner hangs from the followed object's own root) has no actor either.
        assert!(bound(false, &items, BONE, creature_shapes()).is_empty());
    }

    /// 0x00548BF1: the result is true when any shape is bound: shapes bound where the bone carries one, none where it does not.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_is_true_when_a_shape_binds() {
        let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
        assert!(!bound(false, &items, HELD, creature_shapes()).is_empty());
        assert!(bound(false, &items, HELD, vec![shape(OTHER_BONE, true)]).is_empty());
    }

    /// A crust hook's subtree is made once per hook of its id on the owner (0x005B3080), none where it has none; other
    /// nodes, and any node of an effect that is no crust, once.
    #[test]
    fn a_crust_subtree_copies_once_per_owner_hook() {
        // 0 a plain node, 1 a hook of id 4 with 2 under it, 3 a hook of id 9.
        let items = [
            item(None, None),
            item(Some(0), Some(4)),
            item(Some(1), None),
            item(Some(0), Some(9)),
        ];
        let hooks = |id: u8| if id == 4 { 3 } else { 0 };
        assert_eq!(copy_counts(&items, true, hooks), [1, 3, 3, 0]);
        assert_eq!(copy_counts(&items, false, hooks), [1, 1, 1, 1]);
    }

    /// Fixture: the crust hook id the effects' hook nodes carry.
    const HOOK: u8 = 4;
    /// Fixture: another crust hook id, of an owner hook no node of the effects carries.
    const OTHER_HOOK: u8 = 9;

    /// An effect of `items` (a crust row's or not) spawned on an owner with hooks of `hook_ids`, in order; the commands
    /// applied. Answers the world, the effect, the owner and the owner's hooks' entities.
    fn attach(items: Vec<EffectItem>, crust: bool, hook_ids: &[u8]) -> (World, VisualEffect, Entity, Vec<Entity>) {
        attach_scaled(items, crust, hook_ids, 1.0)
    }

    /// [`attach`], the effect given `scale` (`VfxObject::SetScale` 0x007E9C40, as `LoadFromRow` 0x007EA550 passes it).
    fn attach_scaled(
        items: Vec<EffectItem>,
        crust: bool,
        hook_ids: &[u8],
        scale: f32,
    ) -> (World, VisualEffect, Entity, Vec<Entity>) {
        let effect = daolib_sys::Effect {
            items,
            ..Default::default()
        };
        let row = daolib_sys::EffectRow {
            crust,
            ..Default::default()
        };
        let asset = Arc::new(EffectAsset {
            row,
            tint: None,
            emitters: crate::render::vfx::emitter::blueprints(&effect),
            effect,
            phases: Default::default(),
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        });
        let mut ecs = World::new();
        let owner = ecs.spawn_empty().id();
        let hooks: Vec<Entity> = hook_ids.iter().map(|_| ecs.spawn(ChildOf(owner)).id()).collect();
        let owner_hooks: Vec<(u8, Entity)> = hook_ids.iter().copied().zip(hooks.iter().copied()).collect();
        let level_root = ecs.spawn_empty().id();
        let mut meshes = Assets::<Mesh>::default();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let made = {
            let mut commands = Commands::new(&mut queue, &ecs);
            spawn_effect(
                &mut commands,
                &mut meshes,
                asset,
                owner,
                &owner_hooks,
                level_root,
                None,
                scale,
            )
        };
        queue.apply(&mut ecs);
        (ecs, made, owner, hooks)
    }

    fn parent(ecs: &World, e: Entity) -> Entity {
        ecs.get::<ChildOf>(e).expect("a parent").parent()
    }

    /// The owner's nodes of `names`, each under the node at its `parents` index (the owner itself where none), spawned in
    /// order; then an effect with a crust hook node spawned on the owner, which holds no hooks, and attached to it.
    /// Answers the world, the effect, the owner's nodes and the level's root.
    fn attached_to(names: &[&str], parents: &[Option<usize>]) -> (World, VisualEffect, Vec<Entity>, Entity) {
        let items = vec![item(None, None), item(Some(0), Some(HOOK))];
        let (mut ecs, made, owner, _) = attach(items, true, &[]);
        let mut nodes: Vec<Entity> = Vec::new();
        for (name, up) in names.iter().zip(parents) {
            let under = up.map_or(owner, |p| nodes[p]);
            nodes.push(ecs.spawn((Name::new(name.to_string()), ChildOf(under))).id());
        }
        let level_root = ecs.spawn_empty().id();
        let mut state = bevy::ecs::system::SystemState::<(Commands, Query<&Children>, Query<&Name>)>::new(&mut ecs);
        {
            let (mut commands, children, named) = state.get_mut(&mut ecs).expect("the queries");
            attach_effect_object(&mut commands, &made, &children, &named, level_root);
        }
        state.apply(&mut ecs);
        (ecs, made, nodes, level_root)
    }

    /// 0x00543C2C-0x00543C92: the effect is attached at the owner's node named "GOB" (the owner's `FindNodeByName`, CALL
    /// 0x00543C52; the effect's `AttachToObjectNode`, CALL 0x00543C92), not at the owner itself: its root is the GOB
    /// node's child, wherever the node is under the owner, and its own nodes stay under its root.
    #[test]
    fn attach_effect_object_hangs_the_whole_at_the_owners_gob() {
        let gob = paragon_core::rendering::visual_effect::placement::EFFECT_OBJECT_NODE;
        let (ecs, made, nodes, _) = attached_to(&["body", gob, "spine"], &[None, Some(0), Some(1)]);
        assert_eq!(parent(&ecs, made.root), nodes[1]);
        assert_ne!(parent(&ecs, made.root), made.owner);
        assert_eq!(parent(&ecs, made.nodes[0]), made.root);
    }

    /// `ObjectNode::FindNodeByName` (0x0055E280) tests a node before its children's subtrees, each in order
    /// (0x0055E2D0-0x0055E300), without case (0x0055E29F): of two nodes of the name, the one deep in the first child's
    /// subtree is the attach node, not the owner's later child.
    #[test]
    fn attach_effect_object_takes_the_first_gob_depth_first_in_any_case() {
        // 0 body, 1 spine under body, 2 gob under spine, 3 GOB under the owner.
        let (ecs, made, nodes, _) = attached_to(&["body", "spine", "gob", "GOB"], &[None, Some(0), Some(1), None]);
        assert_eq!(parent(&ecs, made.root), nodes[2]);
    }

    /// An owner with no node named GOB gives a null node, which `AttachToObjectNode` refuses (0x0054D898): the effect is
    /// attached to nothing, neither the owner nor any node of it.
    #[test]
    fn attach_effect_object_without_a_gob_attaches_to_nothing_of_the_owner() {
        let (ecs, made, nodes, level_root) = attached_to(&["body", "GOBLIN"], &[None, Some(0)]);
        assert_eq!(parent(&ecs, made.root), level_root);
        assert_ne!(parent(&ecs, made.root), made.owner);
        assert!(!nodes.contains(&parent(&ecs, made.root)));
    }

    /// The attach is given no offsets (the two PUSH 0 at 0x00543C7D and 0x00543C7F): the effect sits on the GOB node
    /// itself, no translation and no turn from it, and keeps its own scale.
    #[test]
    fn attach_effect_object_sits_on_the_gob_with_no_offset() {
        let gob = paragon_core::rendering::visual_effect::placement::EFFECT_OBJECT_NODE;
        let (ecs, made, nodes, _) = attached_to(&[gob], &[None]);
        assert_eq!(parent(&ecs, made.root), nodes[0]);
        let at = ecs.get::<Transform>(made.root).unwrap();
        assert_eq!(at.translation, Vec3::ZERO);
        assert_eq!(at.rotation, Quat::IDENTITY);
        assert_eq!(at.scale, Vec3::ONE);
    }

    /// Both skips of the hook pairing (JZ 0x00543C03, JZ 0x00543C18) land on the lookup at 0x00543C2C: an owner with no
    /// crust hooks pairs nothing, the effect's hook node bare on its root, and the effect is at the GOB all the same.
    #[test]
    fn attach_effect_object_attaches_at_the_gob_where_no_hooks_are_paired() {
        let gob = paragon_core::rendering::visual_effect::placement::EFFECT_OBJECT_NODE;
        let (ecs, made, nodes, _) = attached_to(&[gob], &[None]);
        assert!(made.extra_nodes.is_empty());
        assert_eq!(parent(&ecs, made.nodes[1]), made.root);
        assert_eq!(parent(&ecs, made.root), nodes[0]);
    }

    /// Both maps held (0x00543BF8, 0x00543C10): `CrustHookMap::AttachObject` (0x00562FE0) puts the effect's copy i of a
    /// hook node under the owner's hook i of its id, skipping the owner's hooks of other ids; a node under the hook
    /// node goes with its copy.
    #[test]
    fn attach_effect_object_pairs_crust_copies_with_the_owners_hooks_by_id_and_index() {
        let items = vec![item(None, None), item(Some(0), Some(HOOK)), item(Some(1), None)];
        let (ecs, made, _, hooks) = attach(items, true, &[HOOK, OTHER_HOOK, HOOK]);
        let first = node_of(&made.nodes, &made.extra_nodes, 1, 0).unwrap();
        let second = node_of(&made.nodes, &made.extra_nodes, 1, 1).unwrap();
        assert_eq!(parent(&ecs, first), hooks[0]);
        assert_eq!(parent(&ecs, second), hooks[2]);
        assert_eq!(
            parent(&ecs, node_of(&made.nodes, &made.extra_nodes, 2, 0).unwrap()),
            first
        );
        assert_eq!(
            parent(&ecs, node_of(&made.nodes, &made.extra_nodes, 2, 1).unwrap()),
            second
        );
        assert_eq!(made.extra_nodes.len(), 2);
    }

    /// `CrustHookMap::AttachObject` (0x00562FE0) walks the effect's ids only (0x0056304A-0x00563251): the owner's hooks of
    /// an id no node of the effect carries are given no node of it.
    #[test]
    fn attach_object_leaves_the_owners_hooks_of_other_ids_bare() {
        let items = vec![item(None, None), item(Some(0), Some(HOOK))];
        let (ecs, made, _, hooks) = attach(items, true, &[OTHER_HOOK, HOOK, OTHER_HOOK]);
        let mut all = made.nodes.clone();
        all.extend(made.extra_nodes.iter().map(|n| n.2));
        for other in [hooks[0], hooks[2]] {
            assert!(all.iter().all(|&n| parent(&ecs, n) != other));
        }
        assert_eq!(parent(&ecs, made.nodes[1]), hooks[1]);
    }

    /// An effect that is no crust holds no hook map (0x00543C18 skips the attach): its hook node stays under its own
    /// root with its own transform, whatever hooks the owner holds.
    #[test]
    fn attach_effect_object_leaves_a_non_crust_effects_hook_nodes_on_its_root() {
        let mut hooked = item(Some(0), Some(HOOK));
        hooked.translation = [1.0, 2.0, 3.0];
        let (ecs, made, _, hooks) = attach(vec![item(None, None), hooked], false, &[HOOK]);
        assert_eq!(parent(&ecs, made.nodes[1]), made.nodes[0]);
        assert!(!hooks.contains(&parent(&ecs, made.nodes[1])));
        assert_eq!(
            ecs.get::<Transform>(made.nodes[1]).unwrap().translation,
            Vec3::new(1.0, 2.0, 3.0)
        );
        assert!(made.extra_nodes.is_empty());
    }

    /// `HasSameNodeCounts` (0x00562E50) refuses AttachObject's pairing where an id both maps hold has different counts
    /// (0x00562F80). An effect with one hook item of each id makes as many copies of it as the owner has hooks of it
    /// (0x005B3080), so every id agrees and every owner hook is paired with one copy of the item of its id.
    #[test]
    fn has_same_node_counts_holds_for_one_hook_item_of_each_id() {
        let items = vec![
            item(None, None),
            item(Some(0), Some(HOOK)),
            item(Some(0), Some(OTHER_HOOK)),
        ];
        let ids = [HOOK, OTHER_HOOK, HOOK, OTHER_HOOK, OTHER_HOOK];
        let counts = copy_counts(&items, true, |id| ids.iter().filter(|&&i| i == id).count());
        assert_eq!(counts, [1, 2, 3]);
        let (ecs, made, _, hooks) = attach(items, true, &ids);
        for (at, id) in [(1, HOOK), (2, OTHER_HOOK)] {
            let mut paired: Vec<Entity> = (0..counts[at])
                .map(|copy| parent(&ecs, node_of(&made.nodes, &made.extra_nodes, at, copy).unwrap()))
                .collect();
            paired.sort();
            let mut owned: Vec<Entity> = ids
                .iter()
                .zip(&hooks)
                .filter(|(i, _)| **i == id)
                .map(|(_, h)| *h)
                .collect();
            owned.sort();
            assert_eq!(paired, owned);
        }
    }

    /// Two hook items of one id file twice the owner's hooks of it in the effect's map (each copy by `InstantiateHook`
    /// 0x005B3180 through `AddCrustNode` 0x0054EA50), so `HasSameNodeCounts` answers false (0x00562F82) and
    /// `AttachObject` pairs nothing (0x0056302C), the id that agrees included: every copy stays in the effect under
    /// its item's parent, none on a hook of the owner.
    #[test]
    fn has_same_node_counts_refusing_leaves_every_copy_in_the_effect() {
        let items = vec![
            item(None, None),
            item(Some(0), Some(HOOK)),
            item(Some(0), Some(HOOK)),
            item(Some(0), Some(OTHER_HOOK)),
        ];
        let (ecs, made, _, hooks) = attach(items, true, &[HOOK, OTHER_HOOK]);
        assert!(made.extra_nodes.is_empty());
        for at in 1..4 {
            assert_eq!(parent(&ecs, made.nodes[at]), made.nodes[0]);
            assert!(!hooks.contains(&parent(&ecs, made.nodes[at])));
        }
    }

    /// A copy left unpaired keeps its place in the effect: the crust node `Instantiate` hangs the copies on and the copy
    /// itself both carry the item's transform (`InitNode` 0x00572230 at 0x005B30E0 and 0x005B31BF), so it is applied
    /// twice, where a paired copy takes its hook's place instead.
    #[test]
    fn has_same_node_counts_refusing_leaves_a_copy_its_own_transform_twice() {
        let mut moved = item(Some(0), Some(HOOK));
        moved.translation = [1.0, 2.0, 3.0];
        moved.rotation = [0.0, 0.0, 0.0, 1.0];
        moved.scale = 1.0;
        let items = vec![item(None, None), moved.clone(), item(Some(0), Some(HOOK))];
        let (ecs, made, _, _) = attach(items, true, &[HOOK]);
        assert_eq!(
            ecs.get::<Transform>(made.nodes[1]).unwrap().translation,
            Vec3::new(2.0, 4.0, 6.0)
        );
        let (ecs, made, _, hooks) = attach(vec![item(None, None), moved], true, &[HOOK]);
        assert_eq!(parent(&ecs, made.nodes[1]), hooks[0]);
        assert_eq!(ecs.get::<Transform>(made.nodes[1]).unwrap().translation, Vec3::ZERO);
    }

    /// An id the effect holds and the owner does not is not compared (0x00562F52-0x00562F58): it does not stop the
    /// effect's other ids pairing with the owner's hooks.
    #[test]
    fn has_same_node_counts_skips_an_id_only_one_map_holds() {
        let items = vec![
            item(None, None),
            item(Some(0), Some(HOOK)),
            item(Some(0), Some(OTHER_HOOK)),
        ];
        let (ecs, made, _, hooks) = attach(items, true, &[HOOK]);
        assert_eq!(parent(&ecs, made.nodes[1]), hooks[0]);
        assert_eq!(parent(&ecs, made.nodes[2]), made.root);
    }

    /// An empty map passes (0x00562E69): a crust effect with no hook nodes on an owner with no hooks keeps its nodes
    /// under its own root.
    #[test]
    fn has_same_node_counts_passes_an_empty_map() {
        let (ecs, made, _, _) = attach(vec![item(None, None), item(Some(0), None)], true, &[]);
        assert_eq!(parent(&ecs, made.nodes[0]), made.root);
        assert_eq!(parent(&ecs, made.nodes[1]), made.nodes[0]);
        assert!(made.extra_nodes.is_empty());
    }

    /// An owner with no hook of the node's id pairs nothing with it (0x00562FE0 has no node of the id to pair): the
    /// hook node is kept bare on the effect's root with its own transform.
    #[test]
    fn attach_effect_object_pairs_nothing_where_the_owner_has_no_hook_of_the_id() {
        let mut hooked = item(None, Some(HOOK));
        hooked.translation = [1.0, 2.0, 3.0];
        let (ecs, made, _, hooks) = attach(vec![hooked], true, &[OTHER_HOOK]);
        assert_eq!(parent(&ecs, made.nodes[0]), made.root);
        assert_ne!(parent(&ecs, made.nodes[0]), hooks[0]);
        assert_eq!(
            ecs.get::<Transform>(made.nodes[0]).unwrap().translation,
            Vec3::new(1.0, 2.0, 3.0)
        );
        assert!(made.extra_nodes.is_empty());
    }

    /// `SetScale` (0x007E9C40) hands the scale to the visual's object (slot +0xAC, CALL 0x007E9C69), one factor for
    /// every axis: the effect's root is scaled by it.
    #[test]
    fn set_scale_scales_the_effects_object_uniformly() {
        let (ecs, made, _, _) = attach_scaled(vec![item(None, None)], false, &[], 2.5);
        assert_eq!(ecs.get::<Transform>(made.root).unwrap().scale, Vec3::splat(2.5));
    }

    /// The scale is the object's, not its nodes': a node keeps its own translation and scale under the scaled root,
    /// which carries them, and its rest is its own.
    #[test]
    fn set_scale_leaves_the_nodes_their_own_transforms() {
        let mut moved = item(Some(0), None);
        moved.translation = [1.0, 2.0, 3.0];
        moved.scale = 1.5;
        let (ecs, made, _, _) = attach_scaled(vec![item(None, None), moved], false, &[], 2.0);
        let node = ecs.get::<Transform>(made.nodes[1]).unwrap();
        assert_eq!(node.translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(node.scale, Vec3::splat(1.5));
        assert_eq!(made.rest[1].translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(parent(&ecs, made.nodes[0]), made.root);
    }

    /// A copy paired with an owner's hook leaves the scaled root for the hook, and carries the object's scale there.
    #[test]
    fn set_scale_carries_to_a_copy_on_an_owners_hook() {
        let (ecs, made, _, hooks) =
            attach_scaled(vec![item(None, None), item(Some(0), Some(HOOK))], true, &[HOOK], 3.0);
        assert_eq!(parent(&ecs, made.nodes[1]), hooks[0]);
        assert_eq!(ecs.get::<Transform>(made.nodes[1]).unwrap().scale, Vec3::splat(3.0));
    }

    /// The object's scale is the one its particles' sprites are sized by: the effect keeps it.
    #[test]
    fn set_scale_is_the_effects_sprite_scale() {
        let (_, made, _, _) = attach_scaled(vec![item(None, None)], false, &[], 0.75);
        assert_eq!(made.scale, 0.75);
    }

    /// A hook item holding a light, under a plain root node.
    fn lit_hook_items() -> Vec<EffectItem> {
        let mut hooked = item(Some(0), Some(HOOK));
        hooked.light = Some(daolib_sys::EffectLight::default());
        vec![item(None, None), hooked]
    }

    /// `Instantiate` (0x005B3080) copies the hook item once per node the target's crust map holds of the blueprint's id
    /// (`GetNodeCount` 0x00562E10 at 0x005B30B4, the loop 0x005B3100-0x005B312F): three hooks of the id on the owner
    /// make three copies, each of its own node, and each copy's light is made, whatever hooks of other ids it holds.
    #[test]
    fn instantiate_makes_one_copy_per_owner_hook_of_the_id() {
        let (_, made, _, _) = attach(lit_hook_items(), true, &[HOOK, OTHER_HOOK, HOOK, HOOK]);
        let copies: Vec<Entity> = (0..3)
            .map(|copy| node_of(&made.nodes, &made.extra_nodes, 1, copy).expect("a copy"))
            .collect();
        assert_eq!(made.extra_nodes.len(), 2);
        // No fourth copy: `node_of` answers the item's own node for a copy never made, so ask the copies themselves.
        assert!(!made.extra_nodes.iter().any(|&(item, copy, _)| item == 1 && copy == 3));
        assert!(copies[0] != copies[1] && copies[1] != copies[2] && copies[0] != copies[2]);
        let lit: Vec<(usize, usize)> = made.lights.iter().map(|l| (l.item, l.copy)).collect();
        assert_eq!(lit, [(1, 0), (1, 1), (1, 2)]);
    }

    /// A count of 0 makes no copy (JBE 0x005B30F5 past the loop): an owner whose hooks are all of other ids gets
    /// nothing drawn from the hook item, its light not made.
    #[test]
    fn instantiate_makes_no_copy_where_the_owner_has_no_hook_of_the_id() {
        let (_, made, _, _) = attach(lit_hook_items(), true, &[OTHER_HOOK]);
        assert!(made.lights.is_empty());
        assert!(made.extra_nodes.is_empty());
    }

    /// A target with no crust hook map (+0x274 null, JZ 0x005B30AB) gives no crust node and no copy: an owner holding
    /// no hooks at all gets nothing drawn from the hook item.
    #[test]
    fn instantiate_makes_nothing_for_an_owner_without_hooks() {
        let (_, made, _, _) = attach(lit_hook_items(), true, &[]);
        assert!(made.lights.is_empty());
        assert!(made.extra_nodes.is_empty());
    }

    /// With no target (JZ 0x005B308A to 0x005B3149) the hook item is made once by `InstantiateHook` (slot +0xa8),
    /// with no crust node: one light, whatever hooks the owner holds.
    #[test]
    fn instantiate_without_a_target_makes_the_hook_item_once() {
        let (_, made, _, _) = attach(lit_hook_items(), false, &[HOOK, HOOK]);
        let lit: Vec<(usize, usize)> = made.lights.iter().map(|l| (l.item, l.copy)).collect();
        assert_eq!(lit, [(1, 0)]);
    }
}
