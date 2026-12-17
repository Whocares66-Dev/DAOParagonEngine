//! Read rules events and plan which pictures start and end this frame.
use super::OwnerParts;
use crate::render::vfx::playing::VisualEffect;
use crate::scripting::{Draws, ObjectDrawings, rules::RulesReplaced};
use crate::world::level::LevelRoot;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::effects::DURATION_INSTANT;
use paragon_core::game::effects::visuals::{Order, VisualOrder};
use paragon_core::game::items::model_object::{ItemModelObject, WearerModel, get_model_object};
use paragon_core::game::items::{ItemData, list_item_location::Holdings};
use paragon_core::rendering::visual_effect::ending::{Ending, Endings};
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState, place::Place};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::collections::HashSet;

/// What [`plan_effects`] reads for [`super::start_effects`] besides the rules' orders ([`VisualOrder`]): the objects whose
/// graphics are placed this frame (0x00697830 makes the pictures of the effects an object holds as its graphics are
/// placed: a drawing come to draw its object), the figures whose weapons changed, the area shown last frame, and the
/// stops of pictures spawned this frame, which wait a frame for their entity.
#[derive(SystemParam)]
pub(crate) struct PictureEvents<'w, 's> {
    new_level: Query<'w, 's, (), Added<LevelRoot>>,
    placed: Query<'w, 's, &'static Draws, Added<Draws>>,
    rebuilt: Query<'w, 's, (Entity, &'static Draws), Changed<crate::creature::figure::HasFigure>>,
    rewielded: Query<'w, 's, Entity, Changed<crate::world::level::creature_spawn::Weapons>>,
    shown: Res<'w, crate::world::level::ShownArea>,
    replaced: Res<'w, RulesReplaced>,
    shown_area: Local<'s, Option<u32>>,
    carried: Local<'s, Vec<((u32, i32), bool)>>,
    rebuilt_owners: Local<'s, Vec<Entity>>,
    rewielded_owners: Local<'s, Vec<Entity>>,
    equipped: Local<'s, EquippedItems>,
    have: Local<'s, HashSet<(u32, i32)>>,
    resume_duration: Local<'s, HashSet<(u32, i32)>>,
}

/// Folded `Show`, `PlayOnce` and `Stop` sequence for a single `(holder, id)` within a frame,
/// preserving intra-frame arrival order instead of splitting shows and stops into separate lists.
#[derive(Clone, Copy)]
pub(super) enum VisualLifecycle {
    /// Only `Stop` arrived this frame: end any existing visual for this key.
    Stop { immediate: bool },
    /// Ended in `Show`: end any existing visual if `stop_existing` is set, then start `picture` and keep it.
    Show {
        picture: Picture,
        stop_existing: Option<bool>,
    },
    /// Ended in `Show` followed by `Stop`: end any existing visual (with `stop_existing` if stopped before `Show`,
    /// or `stop_after` if already playing), start `picture` if no prior visual absorbed the stop, and carry `stop_after`
    /// into the next frame to end the newly spawned visual.
    ShowThenStop {
        picture: Picture,
        stop_existing: Option<bool>,
        stop_after: bool,
    },
}

impl VisualLifecycle {
    fn on_show(self, picture: Picture) -> Self {
        match self {
            Self::Stop { immediate } => Self::Show {
                picture,
                stop_existing: Some(immediate),
            },
            Self::Show { stop_existing, .. } => Self::Show { picture, stop_existing },
            Self::ShowThenStop {
                stop_existing,
                stop_after,
                ..
            } => Self::Show {
                picture,
                stop_existing: Some(stop_existing.map_or(stop_after, |prev| prev || stop_after)),
            },
        }
    }

    fn on_stop(self, immediate: bool) -> Self {
        match self {
            Self::Stop { immediate: prev } => Self::Stop {
                immediate: prev || immediate,
            },
            Self::Show { picture, stop_existing } => Self::ShowThenStop {
                picture,
                stop_existing,
                stop_after: immediate,
            },
            Self::ShowThenStop {
                picture,
                stop_existing,
                stop_after,
            } => Self::ShowThenStop {
                picture,
                stop_existing,
                stop_after: stop_after || immediate,
            },
        }
    }

    pub(super) fn show_row(self) -> Option<i32> {
        match self {
            Self::Stop { .. } => None,
            Self::Show { picture, .. } | Self::ShowThenStop { picture, .. } => Some(picture.row),
        }
    }

    fn stop_existing(self) -> Option<bool> {
        match self {
            Self::Stop { immediate } => Some(immediate),
            Self::Show { stop_existing, .. } => stop_existing,
            Self::ShowThenStop {
                stop_existing,
                stop_after,
                ..
            } => Some(stop_existing.unwrap_or(stop_after)),
        }
    }

    fn stop_after_start(self) -> Option<bool> {
        match self {
            Self::ShowThenStop { stop_after, .. } => Some(stop_after),
            Self::Stop { .. } | Self::Show { .. } => None,
        }
    }
}

/// What core told the effects' pictures since the last frame ([`VisualOrder`]), read by [`take_effect_orders`]:
/// per-`(holder, id)` lifecycles folded in arrival order, objects made
/// active or inactive and objects removed as `(object, active)` and `(object, gracefully)`, and engine placements.
#[derive(Default)]
pub(crate) struct EffectOrders {
    pub(super) visuals: Vec<((u32, i32), VisualLifecycle)>,
    actives: Vec<(u32, bool)>,
    removals: Vec<(u32, bool)>,
    engine_placed: Vec<paragon_core::game::effects::engine_adds::VfxPlace>,
}

impl EffectOrders {
    fn push_show(&mut self, holder: u32, id: i32, picture: Picture) {
        let key = (holder, id);
        if let Some((_, lifecycle)) = self.visuals.iter_mut().find(|(k, _)| *k == key) {
            *lifecycle = lifecycle.on_show(picture);
        } else {
            self.visuals.push((
                key,
                VisualLifecycle::Show {
                    picture,
                    stop_existing: None,
                },
            ));
        }
    }

    fn push_stop(&mut self, holder: u32, id: i32, immediate: bool) {
        let key = (holder, id);
        if let Some((_, lifecycle)) = self.visuals.iter_mut().find(|(k, _)| *k == key) {
            *lifecycle = lifecycle.on_stop(immediate);
        } else {
            self.visuals.push((key, VisualLifecycle::Stop { immediate }));
        }
    }
}

/// What the rules told the effects' pictures since the last frame ([`VisualOrder`]), read for [`super::start_effects`]: read
/// every frame, so that none is read twice or let go unread, nearly always nothing. None while no level is drawn: what
/// is told then waits for the frame that draws one, as the orders wait in the rules' world for the host, and goes with
/// that world where it is replaced first (a load, a new game: [`RulesReplaced`]), as its untaken messages do.
pub(crate) fn take_effect_orders(
    mut told: MessageReader<VisualOrder>,
    mut waiting: Local<EffectOrders>,
    replaced: Res<RulesReplaced>,
    roots: Query<Entity, With<LevelRoot>>,
) -> Option<super::EffectOrders> {
    // Cleared before this frame's read: what is read now was told by the world that replaced it.
    if replaced.is_changed() {
        *waiting = EffectOrders::default();
    }
    for order in told.read() {
        match order {
            &VisualOrder::Visual(Order::Show { holder, id, row }) => waiting.push_show(holder, id, Picture::held(row)),
            &VisualOrder::Visual(Order::Stop { holder, id, immediate }) => waiting.push_stop(holder, id, immediate),
            VisualOrder::Visual(Order::PlayOnce { holder, effect }) => {
                if let Some(&row) = effect.script.ints().first() {
                    waiting.push_show(
                        *holder,
                        effect.id,
                        Picture {
                            row,
                            instant: Some(InstantPicture {
                                place: script_place(effect),
                                look: VisualLook::of(effect),
                            }),
                        },
                    );
                }
            }
            VisualOrder::Activity(a) => waiting.actives.push((a.object, a.active)),
            VisualOrder::Removal(r) => waiting.removals.push((r.object, r.gracefully)),
            VisualOrder::Place(p) => waiting.engine_placed.push(*p),
        }
    }
    roots.single().ok().map(|_| std::mem::take(&mut *waiting))
}

/// A one-shot retains the placement and look sent at apply, even if its holder has already dropped it.
#[derive(Clone, Copy)]
pub(super) struct Picture {
    row: i32,
    instant: Option<InstantPicture>,
}

impl Picture {
    fn held(row: i32) -> Self {
        Self { row, instant: None }
    }
}

#[derive(Clone, Copy)]
struct InstantPicture {
    place: Option<(paragon_core::math::Vec3, f32)>,
    look: VisualLook,
}

/// A picture to start, as [`plan_effects`] found it: its object (the area, for one at a location), its effect's id on
/// the object (none for the engine's own placement), its row, its place where it is at a location,
/// what its effect gives its visual, the entity the object is drawn by, the creature's appearance (0 for every other
/// kind), the wearer of an equipped item, and whether the item's model is a separate weapon holder rather than the
/// wearer's body drawing.
pub(crate) struct PictureStart {
    pub(super) object: u32,
    pub(super) id: Option<i32>,
    pub(super) play_once: bool,
    pub(super) row: i64,
    pub(super) place: Option<(paragon_core::math::Vec3, f32)>,
    pub(super) look: VisualLook,
    pub(super) drawn: Option<Entity>,
    pub(super) appearance: i32,
    pub(super) wearer: Option<u32>,
    pub(super) weapon_model: bool,
    pub(super) resume_duration: bool,
}

/// What [`super::start_effects`] does with the effects in a frame, read over the rules by [`plan_effects`]: each effect
/// playing that ends and how, the pictures to start, in order, and owners whose figure was rebuilt so surviving
/// non-crust effects can rebind their emitter shapes in place without restarting.
pub(crate) struct EffectPlan {
    /// The area shown, whose scene draws the effects at a location.
    pub(super) area: u32,
    pub(super) ends: Vec<(Entity, Ending)>,
    pub(super) starts: Vec<PictureStart>,
    pub(super) rebuilt_owners: Vec<Entity>,
}

fn script_place(e: &paragon_core::game::effects::EffectData) -> Option<(paragon_core::math::Vec3, f32)> {
    let vectors = e.script.vectors();
    vectors
        .first()
        .map(|&at| (at, vectors.get(1).map_or(0.0, |&v| v.to_angle())))
}

/// The game objects that hold effects or supply their models and placements.
#[derive(SystemParam)]
pub(crate) struct EffectHolders<'w, 's> {
    table: Res<'w, Objects>,
    ids: Query<'w, 's, &'static ObjectId>,
    objects: Query<'w, 's, &'static Object>,
    places: Query<'w, 's, &'static Place>,
    items: Query<'w, 's, &'static ItemData>,
    activity: Query<'w, 's, &'static Activity>,
    effects: Query<'w, 's, &'static Effects>,
    models: Query<'w, 's, &'static ModelState>,
    creatures: Query<'w, 's, &'static CreatureData>,
    holdings: Query<'w, 's, (&'static Object, &'static Holdings)>,
}

impl EffectHolders<'_, '_> {
    fn effects(&self, id: u32) -> Option<&Effects> {
        self.effects.get(self.table.entity(id)?).ok()
    }

    fn visual_area(&self, entity: Entity) -> Option<u32> {
        let object = self.objects.get(entity).ok()?;
        let entity = if object.kind == ObjectType::Item {
            let owner = self.table.entity(self.items.get(entity).ok()?.owner)?;
            if !self.objects.get(owner).ok()?.kind.is_object() {
                return None;
            }
            owner
        } else {
            entity
        };
        let area = self.places.get(entity).ok()?.area;
        (self.objects.get(self.table.entity(area)?).ok()?.kind == ObjectType::Area).then_some(area)
    }
}

/// The drawn model an equipped item's visual effects attach to (`CCItem::GetModelObject` 0x00753E70): a wielded weapon
/// holder (`weapon_model = true`, `PhysicsPart.item == true`) or the wearer's own drawing (`weapon_model = false`,
/// `PhysicsPart.item == false`), together with the wearer's object id (the crust target answered by the model).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EquippedModel {
    entity: Entity,
    wearer: u32,
    weapon_model: bool,
}

/// Equipped items with a drawn model (weapons, shields, ammunition, and armour/accessories), with their drawing and
/// wearer.
#[derive(Default)]
struct EquippedItems {
    models: HashMap<u32, EquippedModel>,
    changed: Vec<u32>,
}

impl EquippedItems {
    // Every equipped item whose wearer is drawn is an owner of its own for effects on the item
    // (`AddItemVisualEffect`, `replay_item_effects`), attached to the model `CCItem::GetModelObject` (0x00753E70)
    // answers: a weapon holder for a wielded weapon/shield/ammo (`ItemModelObject::Weapon`), or the wearer's own
    // drawing (`ItemModelObject::Wearer`) for armour and accessories (or any slot on a non-wielding figure). In both
    // cases the model answers the wearer's id for the item's crust rows (`EffectObjects::create`).
    fn collect(
        &mut self,
        holders: &Query<(&Object, &Holdings)>,
        objects: &Query<(Entity, &Draws)>,
        physics: &OwnerParts,
        rewielded: &[Entity],
        placed: &[u32],
        resumed: &[u32],
    ) {
        for (entity, draws) in objects {
            let Ok((creature, worn)) = holders.get(draws.0) else {
                continue;
            };
            if worn.equipped.is_empty() {
                continue;
            }
            let wielded = physics.weapons.of(entity);
            let wearer_model = if wielded.is_some() {
                WearerModel::Wields
            } else {
                WearerModel::Other
            };
            let wearer_restarted = placed.contains(&creature.id) || resumed.contains(&creature.id);
            let wearer_rewielded = rewielded.contains(&entity);
            for &item in worn.equipped.values() {
                let model = match get_model_object(item, Some(&worn.equipped), wearer_model) {
                    ItemModelObject::None => continue,
                    ItemModelObject::Weapon(slot) => {
                        let Some(w) = wielded.and_then(|list| list.0.iter().find(|w| w.slot == i32::from(slot))) else {
                            continue;
                        };
                        EquippedModel {
                            entity: w.holder,
                            wearer: creature.id,
                            weapon_model: true,
                        }
                    }
                    ItemModelObject::Wearer => EquippedModel {
                        entity,
                        wearer: creature.id,
                        weapon_model: false,
                    },
                };
                self.models.insert(item, model);
                if wearer_restarted || (model.weapon_model && wearer_rewielded) {
                    self.changed.push(item);
                }
            }
        }
    }
}

/// What the rules told since the last frame ([`take_effect_orders`]) read over the rules for [`super::start_effects`]: the
/// effects that end, and the pictures to make with what each is drawn on. None where nothing was told and nothing
/// changed.
pub(crate) fn plan_effects(
    In(orders): In<Option<super::EffectOrders>>,
    entities: &bevy::ecs::entity::Entities,
    holders: EffectHolders,
    objects: Query<(Entity, &Draws)>,
    index: ObjectDrawings,
    physics: OwnerParts,
    playing: Query<(Entity, &VisualEffect)>,
    mut seen: super::PictureEvents,
) -> Option<EffectPlan> {
    // A new level has no pictures, even when loading the same area with the
    // same object IDs. Old stops and playback phases belonged to its predecessor.
    let new_level = !seen.new_level.is_empty();
    if seen.replaced.is_changed() || new_level {
        *seen.shown_area = None;
        seen.carried.clear();
        seen.resume_duration.clear();
    }
    let EffectOrders {
        visuals,
        actives,
        removals,
        engine_placed,
    } = orders?;
    // The world's events since the last frame. The engine makes an effect's picture at its apply and stops it at its
    // removal (0x007A00A0, 0x0079FC10; 0x007A0150), takes an object's off at its deactivation and makes them again at
    // its activation (`CCObject::SetActive` 0x00698CD0: slot +0x8C, 0x0079EC20; `ResumeEffects` 0x006978F0), and an
    // object's graphics placed makes the pictures of the effects it holds (0x00697830); nothing walks the held effects
    // each frame, so neither does this. The area shown: the one whose scene draws, its located effects with it.
    let area = seen.shown.0.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    let placed = || seen.placed.iter().filter_map(|d| d.id_in(&holders.ids));
    let rebuilt_owners = &mut *seen.rebuilt_owners;
    rebuilt_owners.clear();
    rebuilt_owners.extend(seen.rebuilt.iter().map(|(entity, _)| entity));
    let rebuilt_ids = || seen.rebuilt.iter().filter_map(|(_, d)| d.id_in(&holders.ids));
    let rewielded = &mut *seen.rewielded_owners;
    rewielded.clear();
    rewielded.extend(
        seen.rewielded
            .iter()
            .filter_map(|figure| physics.parents.get(figure).ok().map(ChildOf::parent)),
    );
    let area_entered = *seen.shown_area != Some(area);
    let left_area = seen.shown_area.filter(|_| area_entered);
    *seen.shown_area = Some(area);
    let markers_moved = physics.markers.is_changed();
    let held_markers = || {
        physics
            .markers
            .held()
            .map(|(_, slot)| (-i32::try_from(slot.serial).unwrap_or(i32::MAX), slot.at))
    };
    // A held slot may need another picture if its prior visual ended or failed to start.
    let marker_pass = markers_moved || holders.table.iter().next().is_some();
    let marker_released =
        |key: (u32, i32)| marker_pass && key.0 == area && key.1 < 0 && !held_markers().any(|(id, _)| id == key.1);
    let has_shows = visuals.iter().any(|(_, v)| v.show_row().is_some());
    let show_held = has_shows
        || actives.iter().any(|a| a.1)
        || placed().next().is_some()
        || !rebuilt_owners.is_empty()
        || !rewielded.is_empty()
        || area_entered;
    let place_markers = marker_pass || area_entered;
    let has_markers = place_markers && held_markers().next().is_some();
    let needs_drawings = show_held || !removals.is_empty() || !engine_placed.is_empty();
    if !needs_drawings && visuals.is_empty() && actives.is_empty() && seen.carried.is_empty() && !markers_moved {
        let released = playing.iter().any(|(_, e)| e.key.is_some_and(marker_released));
        let missing =
            has_markers && held_markers().any(|(id, _)| playing.iter().all(|(_, e)| e.key != Some((area, id))));
        if !released && !missing {
            return None;
        }
    }
    let mut placed_ids = Vec::new();
    let mut resumed_ids = Vec::new();
    let equipped = &mut *seen.equipped;
    equipped.models.clear();
    equipped.changed.clear();
    if needs_drawings || has_markers {
        if new_level {
            // A drawing that survived the swap also lost its attached pictures.
            placed_ids.extend(objects.iter().filter_map(|(_, drawing)| drawing.id_in(&holders.ids)));
        } else {
            placed_ids.extend(placed());
        }
        for id in rebuilt_ids() {
            if !placed_ids.contains(&id) {
                placed_ids.push(id);
            }
        }
        resumed_ids.extend(actives.iter().filter(|a| a.1).map(|a| a.0));
        equipped.collect(
            &holders.holdings,
            &objects,
            &physics,
            rewielded,
            &placed_ids,
            &resumed_ids,
        );
    }
    // The entity an object is drawn by: an equipped item's model entity (weapon holder or wearer), else the object's
    // own drawing entity.
    let drawn = |id: u32| equipped.models.get(&id).map(|m| m.entity).or_else(|| index.entity(id));
    // Stops first: an object destroyed has its effects stopped, their cessation played (`RemoveEffectsOfObject(id,
    // true)` 0x0079EC20, called by `~CCObject` 0x0069A440), a creature's taken off at once (`~CCCreature` 0x006BB37C
    // passes false: `VisualOrder::Removal`); an effect's picture stopped plays its cessation (0x007A0150); an object
    // made inactive has its pictures taken off at once, no cessation (slot +0x8C); the area left takes its located
    // effects with it. A stop for a picture spawned this very frame (applied and taken off before it was drawn: a
    // conjure's effect of 0 s, an Instant ability's, issue #137) waits a frame for the entity, then plays its cessation
    // as the engine's effect object does. Only a stop told after the effect's show is that picture's: one told before
    // it was the earlier picture's, as when an object made inactive is made active again (`SetActive` 0x00698CD0: the
    // pictures taken off by slot +0x8C, made anew by `ResumeEffects` 0x006978F0), and the picture made again stays.
    // Match only objects with their own drawing (`index.entity`), never an equipped item borrowing its wearer's
    // drawing: destroying an item stops its own effects via `effect.objects.owner` without touching the wearer's.
    let removed_owners: Vec<(Entity, bool)> = removals
        .iter()
        .filter_map(|&(id, gracefully)| index.entity(id).map(|owner| (owner, gracefully)))
        .collect();
    // Each stop by its effect, with whether it is immediate (the holder's keep byte, 0x007A0169: destroyed, no
    // cessation). The stops carried from the last frame may wait again.
    let carried_before: Vec<(u32, i32)> = seen.carried.iter().map(|&(key, _)| key).collect();
    let mut endings = Endings::new(
        removals,
        &actives,
        seen.carried.drain(..).chain(
            visuals
                .iter()
                .filter_map(|&(key, lifecycle)| lifecycle.stop_existing().map(|immediate| (key, immediate))),
        ),
        left_area,
    );
    let have = &mut *seen.have;
    have.clear();
    let mut ends: Vec<(Entity, Ending)> = Vec::new();
    for (entity, effect) in &playing {
        // Core's endings (`RemoveEffectsOfObject` 0x0079EC20, `RemoveVfx` 0x00695360, the area's contents): an effect
        // no game object placed is matched by the entity it is drawn on; a marker released (`ReleaseAreaSlot`
        // 0x006A0D40) stops its effect.
        let owner = effect.owner;
        let drawn_on = Ending::strongest(removed_owners.iter().filter(|r| r.0 == owner).map(|r| r.1));
        // Only destroy and replay an effect whose scene root was actually despawned with the old figure
        // (crust-attached effects whose root lives under the figure's `GOB`). Non-crust owner-attached
        // effects survive `take_away` and rebind their emitter shapes in place without replaying onset.
        let figure_invalidated = effect.key.is_some() && !entities.contains(effect.root);
        if figure_invalidated
            && let Some(key) = effect.key
            && effect.life.phase() == paragon_core::rendering::visual_effect::phases::Phase::Duration
        {
            seen.resume_duration.insert(key);
        }
        let ending = endings
            .ending(effect.objects, effect.key, drawn_on)
            .or_else(|| effect.key.is_some_and(marker_released).then_some(Ending::Stop))
            .or_else(|| figure_invalidated.then_some(Ending::Destroy));
        match ending {
            Some(ending) => ends.push((entity, ending)),
            None => {
                if (show_held || has_markers)
                    && let Some(key) = effect.key
                {
                    have.insert(key);
                }
            }
        }
    }
    // The pictures to make: each effect applied; every effect an object holds as its graphics are placed, it is made
    // active, or a weapon of it is wielded; the located effects of an area entered; a marker held.
    let mut starts = Vec::new();
    let resume_duration = &mut *seen.resume_duration;
    let mut make_start = |object, id, row, place, look, play_once| PictureStart {
        play_once,
        object,
        id,
        row,
        place,
        look,
        drawn: drawn(object),
        // Only a creature has a size (slot 39; every other kind's is 0).
        appearance: holders.table.entity(object).map_or(0, |entity| {
            holders
                .objects
                .get(entity)
                .ok()
                .filter(|o| o.kind == ObjectType::Creature)
                .and_then(|_| holders.models.get(entity).ok())
                .map_or(0, |m| m.appearance)
        }),
        wearer: equipped.models.get(&object).map(|m| m.wearer),
        weapon_model: equipped.models.get(&object).is_some_and(|m| m.weapon_model),
        resume_duration: id.is_some_and(|id| resume_duration.remove(&(object, id))),
    };
    // An effect already gone from its holder (applied and removed before it was drawn) has no visual parameters.
    let held_look = |object, id| {
        holders
            .effects(object)
            .and_then(|o| o.valid_of(id))
            .map_or_else(VisualLook::default, VisualLook::of)
    };
    let mut want = |starts: &mut Vec<_>, have: &mut HashSet<(u32, i32)>, object: u32, id: i32, picture: Picture| {
        let row = i64::from(picture.row);
        if let Some(instant) = picture.instant {
            // ShouldStartEffectVisual (0x007C4A60) refuses instant visuals above model LOD 2.
            let band = holders
                .table
                .entity(object)
                .and_then(|entity| holders.creatures.get(entity).ok())
                .and_then(|c| c.model_levels.level);
            let level = paragon_core::rendering::model_node::lod_of_band(band) as i32;
            if paragon_core::game::effects::near_enough_to_show(DURATION_INSTANT, level) && have.insert((object, id)) {
                starts.push(make_start(object, Some(id), row, instant.place, instant.look, true));
            }
            return;
        }
        let Some(entity) = holders.table.entity(object) else {
            return;
        };
        let Ok(o) = holders.activity.get(entity) else { return };
        // An inactive object draws none of its effects (issue #92). SetActive(false) (0x00698CD0) hides the object
        // (slot +0x13C, 0x0069A950) and calls slot +0x8C, which through 0x0079EC20 takes every client effect whose
        // owner (+0x450) or crust target (+0x454) it is off its owner at once (0x0079DF10: detached and pooled, no
        // cessation); the hide's slot +0x108 (0x0069A950 out of explore and combat, 0x00695A90 at the fade's end)
        // calls +0x8C again. The effect's placing (0x00697830) makes no picture unless the owner's graphics object
        // (+0x154) is placed (0x00694FC0) or its slot +0x14 answers; its activation makes them
        // (`VisualOrder::Activity`). An owner with no area makes none (0x0069786C: `SEffectsHolder_CreateVisual`,
        // slot 0xA0 null), nor one whose graphics are not placed (0x00697879).
        let located = object == area;
        let graphics_placed = drawn(object).is_some();
        if !located && (!o.active || !graphics_placed || holders.visual_area(entity).is_none()) {
            return;
        }
        if !have.insert((object, id)) {
            return;
        }
        // An effect applied at a location is drawn at its place, turned by its orientation's yaw
        // (`ApplyEffectAtLocation` 0x0065C9AF: vector 0 the place, vector 1 the orientation).
        // The location's facing, as GETFACINGFROMLOCATION reads it from its orientation vector (CALL 0x0065B697).
        let place = located
            .then(|| holders.effects(object)?.valid_of(id))
            .flatten()
            .and_then(script_place);
        starts.push(make_start(object, Some(id), row, place, held_look(object, id), false));
    };
    let ended_key = |key: (u32, i32)| {
        ends.iter()
            .any(|&(entity, _)| playing.get(entity).ok().and_then(|(_, e)| e.key) == Some(key))
    };
    for &((object, id), lifecycle) in &visuals {
        match lifecycle {
            VisualLifecycle::Stop { .. } => {}
            VisualLifecycle::Show { picture, .. } => want(&mut starts, have, object, id, picture),
            // If `Show -> Stop` arrived with no prior `Stop` and an already-playing visual absorbed the stop this
            // frame, don't spawn a duplicate just to stop it next frame.
            VisualLifecycle::ShowThenStop {
                picture, stop_existing, ..
            } => {
                if stop_existing.is_some() || !ended_key((object, id)) {
                    want(&mut starts, have, object, id, picture);
                }
            }
        }
    }
    let entered = area_entered.then_some(area);
    for object in placed_ids
        .into_iter()
        .chain(resumed_ids)
        .chain(equipped.changed.iter().copied())
        .chain(entered)
    {
        // ResumeEffects as SetActive calls it.
        let Some(effects) = holders.effects(object) else {
            continue;
        };
        for effect in effects
            .valid()
            .filter(|effect| effect.duration_type != DURATION_INSTANT)
        {
            if let Some(row) = effect.shown_row() {
                want(&mut starts, have, object, effect.id, Picture::held(row));
            }
        }
    }
    // A held area slot is a marker of the area, drawn at its place until released (`ReserveAreaSlot` 0x006A0CE0 places
    // `CCArea::PlacePooledVfx` 0x00685E50's row 30000, `ReleaseAreaSlot` 0x006A0D40 hides it); its key is the slot's
    // serial.
    if place_markers {
        for (id, at) in held_markers() {
            if have.insert((area, id)) {
                starts.push(make_start(
                    area,
                    Some(id),
                    i64::from(paragon_core::game::move_marker::MOVEMENT_INDICATOR),
                    Some((at, 0.0)),
                    held_look(area, id),
                    false,
                ));
            }
        }
    }
    // Stops for pictures spawned this frame wait one frame for their entity: either a same-frame `Show -> Stop`
    // (whose `stop_after` targets the newly spawned picture), or a prior frame's unclaimed carried stop not superseded
    // by a newer visual order for the same key.
    let started = |key: (u32, i32)| starts.iter().any(|s| (s.object, s.id) == (key.0, Some(key.1)));
    seen.carried.extend(visuals.iter().filter_map(|&(key, lifecycle)| {
        let immediate = lifecycle.stop_after_start()?;
        started(key).then_some((key, immediate))
    }));
    seen.carried.extend(
        endings.unclaimed_stops().filter(|&(key, _)| {
            carried_before.contains(&key) && !visuals.iter().any(|&(k, _)| k == key) && started(key)
        }),
    );
    // `VfxManager::Place` on the object gives the row alone, with neither a look nor a `ShouldStartEffectVisual` test.
    starts.extend(
        engine_placed
            .into_iter()
            .map(|p| make_start(p.object, None, i64::from(p.row), None, VisualLook::default(), true)),
    );
    Some(EffectPlan {
        area,
        ends,
        starts,
        rebuilt_owners: rebuilt_owners.clone(),
    })
}

/// What an effect gives its visual besides its row: the params `CGameEffect::GetVisualParams` (0x0079F540) reads from
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct VisualLook {
    /// The scale ([`paragon_core::game::effects::EffectData::visual_scale`]).
    pub(super) scale: f32,
    /// The tint, where the effect has one ([`paragon_core::game::effects::EffectData::visual_tint`]).
    pub(super) tint: Option<Vec4>,
}

impl Default for VisualLook {
    fn default() -> Self {
        Self { scale: 1.0, tint: None }
    }
}

impl VisualLook {
    pub(super) fn of(e: &paragon_core::game::effects::EffectData) -> Self {
        Self {
            scale: e.visual_scale(),                     // GetVisualParams, CALL 0x0079FC92
            tint: e.visual_tint().map(Vec4::from_array), // GetVisualParams, CALL 0x0079FC92
        }
    }
}
