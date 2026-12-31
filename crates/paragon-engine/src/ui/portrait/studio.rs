//! Portrait requests, offscreen rendering, and picture registration.

use super::rig::shoot;
use super::rows::{override_of, row_of};
use super::sitter::{collect_bones, pose, sitter_look_from_parts};
use super::{
    Compiling, DisplayScale, LAYERS, PAPERDOLL, PortraitNames, PortraitRig, Registered, Rig, drawn, figure_camera,
    figure_meshes, gamma_target, light, scaled_figure_size, stand_in_light, unpadded,
};
use crate::render::material::character::DaoCharacter;
use crate::scripting::Draws;
use crate::ui::loadscreen::Wait;
use crate::world::level::{Install, figures::Paperdoll};
use bevy::camera::Hdr;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::transform::helper::TransformHelper;
use paragon_assets::Clip;
use paragon_assets::atlas::Image as Picture;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::items::{ItemData, list_item_location::Holdings};
use paragon_core::gui::PortraitRender;
use paragon_core::gui::portrait::{
    GENDER_FEMALE, PORTRAIT_CLEAR_COLOR, PORTRAIT_FAR, PORTRAIT_FOV, PORTRAIT_NEAR, PORTRAIT_SCENE_KEEPS_ALPHA,
    PORTRAIT_SIZE, Pose, is_clone_bare_inventory_slot, paper_moves, refresh_clone, rendering_moves,
};
use paragon_core::world::ActiveHero;
use paragon_core::world::creature::portrait::PortraitSettings;
use paragon_core::world::state::{
    object::{Object, model_state::ModelState},
    object_table::Objects,
};
use paragon_formats::save::SavedPortrait;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Where the portrait's first scene stands: far under the level.
pub(super) const SCENE_AT: Vec3 = Vec3::new(0.0, -2000.0, 0.0);

/// Horizontal separation between concurrent offscreen portrait scenes.
const SLOT_SPACING: f32 = 50.0;

/// Distinct camera orders for concurrent portrait slots (avoiding paperdoll `-3`, screenshot `-4`, and world `0`).
const SLOT_CAMERA_ORDERS: [isize; LAYERS.len()] = [-2, -5, -6, -7];

/// World-space origin of concurrent portrait `slot`'s scene.
fn scene_at(slot: usize) -> Vec3 {
    SCENE_AT + Vec3::X * (slot as f32 * SLOT_SPACING)
}

#[derive(Resource, Default)]
pub struct Studio {
    /// Members to make a portrait of, in turn.
    queue: Vec<u32>,
    /// Members asked for already (made, being made, or queued).
    asked: HashSet<u32>,
    /// Extra subjects requested directly by mods or callers (e.g. non-party creatures in combat UI).
    extra_subjects: HashSet<u32>,
    /// Portraits currently under way in parallel (at most [`LAYERS.len()`], each on its own render layer).
    active: Vec<Current>,
    /// The count of the renderers set up, as the engine's (`Setup::s_counter` 0x00C3905C).
    counter: u32,
    /// Render target edge size (in physical pixels) scaled to the current game resolution.
    rendered_size: u32,
    /// Completed GPU readbacks keyed by the active slot's camera entity.
    done: HashMap<Entity, Vec<u8>>,
    /// Stage figure used for the registered portrait. An older readback may arrive after a preset change.
    pub(crate) paper_source: Option<Entity>,
    /// Generation of [`crate::scripting::rules::RulesReplaced`] this studio state belongs to.
    rules_generation: u32,
    /// Lowercase [`Registered`] keys inserted by the studio, removed selectively on session resets so mod-registered
    /// `img://` textures survive save loads, new games, and returns to the start menu.
    owned_keys: HashSet<String>,
}

/// Visible HUD portrait bar subjects (`portraits.gfx`): party members and summons when not in character creation
/// (`front_end == 1`, where only `PAPERDOLL` renders).
fn hud_members(tree: &paragon_core::gui::tree::Tree) -> impl Iterator<Item = u32> + '_ {
    (tree.front_end != 1)
        .then(|| tree.members.iter().chain(tree.summons.iter().flatten()).map(|m| m.id))
        .into_iter()
        .flatten()
}

/// Whether a portrait subject has a live figure in the scene (one not drawn yet, or not in the area, cannot render).
fn subject_in_scene(member: u32, drawings: &crate::scripting::objects::ObjectDrawings, has_paper: bool) -> bool {
    if member == PAPERDOLL {
        has_paper
    } else {
        drawings.entity(member).is_some()
    }
}

impl Studio {
    pub(super) fn has_work(&self) -> bool {
        !self.queue.is_empty() || !self.active.is_empty()
    }

    /// Count of visible HUD portrait bar subjects currently drawn in the scene that are still awaiting their first
    /// portrait from this studio.
    pub(crate) fn pending_hud_portraits(
        &self,
        tree: &paragon_core::gui::tree::Tree,
        names: &PortraitNames,
        drawings: &crate::scripting::objects::ObjectDrawings,
    ) -> usize {
        hud_members(tree)
            .filter(|&id| subject_in_scene(id, drawings, false) && !names.0.contains_key(&id) && self.awaiting(id))
            .count()
    }

    /// Whether `member` is still awaiting a portrait render attempt from this studio: either not yet asked,
    /// queued, or currently rendering. Returns `false` if the studio already finished or gave up on `member`.
    fn awaiting(&self, member: u32) -> bool {
        !self.asked.contains(&member) || self.queue.contains(&member) || self.is_active(member)
    }

    fn is_active(&self, member: u32) -> bool {
        self.active.iter().any(|c| c.member == member)
    }

    fn first_free_slot(&self) -> Option<usize> {
        (0..LAYERS.len()).find(|&slot| !self.active.iter().any(|c| c.slot == slot))
    }

    /// Requests that the portrait studio render and register `img://portrait_<name>` for `creature_id`.
    pub fn request_portrait(&mut self, creature_id: u32) {
        if creature_id != 0 {
            self.extra_subjects.insert(creature_id);
        }
    }
}

/// The target a creature's renderer stands under, which a render again draws into (`PortraitRenderer::Setup` 0x007F3E20
/// runs once a renderer): its portrait's name, where that is a picture of the studio's at `size` (not a static
/// portrait, nor one made at another UI scale).
fn standing_target(names: &PortraitNames, registered: &Registered, member: u32, size: u32) -> Option<String> {
    let name = names.0.get(&member)?;
    let pictures = registered.0.lock().unwrap();
    let picture = pictures.get(&name.to_ascii_lowercase())?;
    (picture.width == size && picture.height == size).then(|| name.clone())
}

/// `CCCreature::ReleasePortrait` (0x0069F470), as core tells it ([`paragon_core::gui::PortraitRelease`]): the
/// creature's portrait renderer deleted, which is the studio's: its picture let go where no other creature shows it;
/// asked again, it is made anew.
pub(super) fn release(
    mut releases: MessageReader<paragon_core::gui::PortraitRelease>,
    mut studio: ResMut<Studio>,
    mut names: ResMut<PortraitNames>,
    registered: Res<Registered>,
    mut commands: Commands,
) {
    for release in releases.read() {
        studio.asked.remove(&release.creature);
        studio.queue.retain(|&q| q != release.creature);
        let mut i = 0;
        while i < studio.active.len() {
            if studio.active[i].member == release.creature {
                let c = studio.active.remove(i);
                studio.done.remove(&c.camera);
                commands.entity(c.camera).try_despawn();
                commands.entity(c.light).try_despawn();
                commands.entity(c.scene).try_despawn();
            } else {
                i += 1;
            }
        }
        if let Some(name) = names.0.remove(&release.creature)
            && !names.0.values().any(|used| used.eq_ignore_ascii_case(&name))
        {
            let key = name.to_ascii_lowercase();
            registered.0.lock().unwrap().remove(&key);
            studio.owned_keys.remove(&key);
        }
    }
}

/// Resets portrait studio queues, in-flight captures, and registered rendered portraits whenever a
/// full rules-world replacement (save load, new game, or return to start menu) advances
/// [`crate::scripting::rules::RulesReplaced`].
pub(super) fn sync_generation(
    rules_replaced: Option<Res<crate::scripting::rules::RulesReplaced>>,
    mut studio: ResMut<Studio>,
    mut names: ResMut<PortraitNames>,
    registered: Res<Registered>,
    mut commands: Commands,
) {
    let Some(replaced) = rules_replaced else {
        return;
    };
    if replaced.0 == studio.rules_generation {
        return;
    }
    studio.rules_generation = replaced.0;
    studio.queue.clear();
    studio.asked.clear();
    studio.extra_subjects.clear();
    studio.done.clear();
    studio.paper_source = None;
    for c in studio.active.drain(..) {
        commands.entity(c.camera).try_despawn();
        commands.entity(c.light).try_despawn();
        commands.entity(c.scene).try_despawn();
    }
    names.0.clear();
    let mut reg = registered.0.lock().unwrap();
    for key in studio.owned_keys.drain() {
        reg.remove(&key);
    }
}

struct Current {
    slot: usize,
    layer: usize,
    member: u32,
    paper_source: Option<Entity>,
    /// The target's name, which becomes the member's `Portrait` token (`paragon_core::gui::portrait::setup`).
    name: String,
    camera: Entity,
    /// The portrait's own scene (a root in the game's axes) and the figure in it, drawn from the creature's looks
    /// (level.rs's `Sitter`): posed as the engine's clone is (the portrait expression clip at the row's Expression), on
    /// the portrait layer alone, in materials of its own lit by the portrait's rig, so nothing that moves or lights the
    /// creature in the scene reaches the picture.
    scene: Entity,
    sitter: Entity,
    pose: Pose,
    light: Entity,
    /// The figure's bones by name (lower case), once it is drawn.
    bones: HashMap<String, Entity>,
    /// The figure's own character materials, which the rig lights.
    materials: Vec<Handle<DaoCharacter>>,
    dressed: bool,
    /// The pose clip.
    clip: Option<Clip>,
    image: Handle<Image>,
    /// Render target edge size (pixels) of `image`.
    size: u32,
    frames: u32,
    /// The wait on its work, which gives the portrait up when it stalls or runs too long (the load screen's bounds:
    /// its textures come from the same pool as the area's).
    wait: Wait,
    /// The figure's own textures, known once it is dressed: the background work the picture waits on.
    textures: HashSet<AssetId<Image>>,
    /// The frames in a row no pipeline has been waiting.
    quiet: u32,
    read: bool,
    /// Last rig lights applied to `materials`, to avoid dirtying `Assets<DaoCharacter>` every frame.
    lit: Option<[(Vec3, f32, Vec3); 3]>,
}

/// Portrait-visible state tracked per subject so figure rebuilds that cannot alter the rendered portrait
/// (weapon swaps, helmet equips, and cutscene `cut_worn` toggles — all stripped by [`refresh_clone`]) do not
/// trigger redundant offscreen renders and `img://` reloads (which flicker in `portraits.gfx`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PortraitState {
    Paperdoll(Entity, Option<Entity>, usize),
    Creature {
        appearance: i32,
        gender: i32,
        /// Each worn item's slot and id with the material and the heraldry its figure shows.
        worn: Vec<(i32, u32, Option<(i32, i32)>)>,
    },
}

impl PortraitState {
    /// Only allocate a snapshot when the ordered equipment or the sitter changes. `look` is an item's material and its
    /// own heraldry; the heraldry tracked is the one the figure shows, the creature's appearance slot's over the item's
    /// ([`crate::creature::character::slot_heraldry`]: `SetItemHeraldry` 0x0065D7D0 writes the slot and builds the
    /// figure again).
    fn for_creature(
        model: Option<&ModelState>,
        creature: Option<&CreatureData>,
        holdings: Option<&Holdings>,
        look: impl Fn(u32) -> Option<(i32, i32)>,
        previous: Option<&Self>,
    ) -> Option<Self> {
        let appearance = model.map_or(0, |m| m.appearance);
        let gender = paragon_core::world::creature::appearance::gender(creature);
        let slot_looks = creature.map(|c| &c.slot_looks);
        let worn = holdings
            .into_iter()
            .flat_map(|h| &h.equipped)
            .filter(|&(&slot, _)| !is_clone_bare_inventory_slot(slot))
            .map(|(&slot, &item)| {
                let shown = look(item).map(|(material, heraldry)| {
                    (
                        material,
                        crate::creature::character::slot_heraldry(slot_looks, slot, heraldry),
                    )
                });
                (slot, item, shown)
            });
        if let Some(Self::Creature {
            appearance: old_appearance,
            gender: old_gender,
            worn: old_worn,
        }) = previous
            && *old_appearance == appearance
            && *old_gender == gender
            && worn.clone().eq(old_worn.iter().copied())
        {
            return None;
        }
        Some(Self::Creature {
            appearance,
            gender,
            worn: worn.collect(),
        })
    }
}

/// The party's members that have no portrait yet are asked for, in the party's order.
pub(super) fn ask(
    tree: Res<crate::ui::gui::SharedTree>,
    install: Res<Install>,
    (table, subject_data, model_states, items): (
        Res<Objects>,
        Query<(&Object, Option<&CreatureData>, Option<&ModelState>, Option<&Holdings>)>,
        Query<&ModelState>,
        Query<&ItemData>,
    ),
    mut renders: MessageReader<PortraitRender>,
    mut studio: ResMut<Studio>,
    mut names: ResMut<PortraitNames>,
    objects: Query<(Entity, &Draws)>,
    paper: Query<(Entity, &Paperdoll)>,
    models: crate::creature::figure::Figured<&crate::creature::model_lod::ModelLods>,
    children: Query<&Children>,
    meshes: Query<(), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
    mut figures: Local<HashMap<u32, PortraitState>>,
    mut live_figures: Local<HashSet<u32>>,
    (mut last_moves, mut members, mut last_rules_gen): (Local<Vec<(u8, f32)>>, Local<Vec<u32>>, Local<u32>),
    (stage, rules_replaced): (
        Option<ResMut<crate::ui::stage::Stage>>,
        Option<Res<crate::scripting::rules::RulesReplaced>>,
    ),
    display_scale: DisplayScale,
) {
    if let Some(replaced) = rules_replaced
        && replaced.0 != *last_rules_gen
    {
        *last_rules_gen = replaced.0;
        figures.clear();
        last_moves.clear();
    }
    let desired_size = scaled_figure_size((PORTRAIT_SIZE, PORTRAIT_SIZE), display_scale.factor()).0;
    if studio.rendered_size != 0 && studio.rendered_size != desired_size {
        studio.asked.clear();
    }
    studio.rendered_size = desired_size;
    members.clear();
    let (paper_up, moves) = {
        let tree = tree.lock();
        let in_chargen = tree.front_end == 1;
        // During character creation (`front_end == 1`), `portraits.gfx` is never shown — only `PAPERDOLL` renders.
        members.extend(hud_members(&tree));
        if !in_chargen {
            // After the bar's members and summons: the camp's pool and the party picker's followers.
            if tree.in_camp {
                members.extend(tree.pool_members.iter().map(|m| m.id));
            }
            if let Some(picker) = &tree.picker {
                members.extend(picker.names.keys().copied());
            }
        }
        let paper_up = paper.iter().next().is_some() && in_chargen;
        (
            paper_up,
            if paper_up {
                rendering_moves(paper_moves(&tree))
            } else {
                Vec::new()
            },
        )
    };
    if paper_up {
        members.push(PAPERDOLL);
    }
    for &id in &studio.extra_subjects {
        if !members.contains(&id) {
            members.push(id);
        }
    }
    // A model rebuilt (the figure made again, its meshes made again: an appearance or equipment change, a new area's
    // figure) is photographed again, as the engine's model rebuild (0x006BDC70) ends in Render(1, 1, 1) where the
    // creature has a renderer (0x006BE2A0-0x006BE2C0; DAOLib dev/GUI.md, "Triggers"). The model is known by its own
    // meshes (ModelLods, made with it): what else hangs under the creature (an effect's meshes, an arrow stuck in it, a
    // weapon's trail) comes and goes without a rebuild. Nothing else re-renders a portrait: no timer, and not a
    // cutscene's or a conversation's temporary `cut_worn` helmet hide or restoration (the picture is of the renderer's
    // own clone, which neither poses).
    live_figures.clear();
    let subjects = objects
        .iter()
        .filter_map(|(e, d)| {
            let (object, creature, model, holdings) = subject_data.get(d.0).ok()?;
            Some((e, object.id, Some((model, creature, holdings))))
        })
        .chain(paper.iter().map(|(e, _)| (e, PAPERDOLL, None)));
    for (entity, object, creature_state) in subjects {
        // Only inspect figures that are portrait candidates or already tracked; skips all placeables and ambient NPCs.
        if !members.contains(&object) && !studio.asked.contains(&object) {
            continue;
        }
        live_figures.insert(object);
        // A figure with no model of its own yet (or none: the paperdoll's) by the count of its meshes.
        let model = models
            .of(entity)
            .and_then(crate::creature::model_lod::ModelLods::first_mesh);
        let count = if model.is_some() {
            0
        } else {
            children
                .iter_descendants(entity)
                .filter(|d| meshes.get(*d).is_ok())
                .count()
        };
        if model.is_none() && count == 0 {
            continue;
        }
        let previous = figures.get(&object);
        let now = match creature_state {
            Some((model, creature, holdings)) => PortraitState::for_creature(
                model,
                creature,
                holdings,
                |id| {
                    let item = items.get(table.entity(id)?).ok()?;
                    Some((item.material, item.heraldry))
                },
                previous,
            ),
            None => Some(PortraitState::Paperdoll(entity, model, count)).filter(|now| previous != Some(now)),
        };
        if let Some(now) = now
            && figures.insert(object, now).is_some()
        {
            studio.asked.remove(&object);
        }
    }
    figures.retain(|id, _| live_figures.contains(id));
    // `Paperdoll.UpdatePortrait` (0x007BC6C0): the paper creature's portrait is rendered again, where there is one.
    if let Some(mut stage) = stage
        && stage.reportrait
        && paragon_core::game_modes::chargen::gui_paperdoll::handle_message_update_portrait_message(
            &mut stage.reportrait,
            paper_up,
        )
    {
        studio.asked.remove(&PAPERDOLL);
    }
    // `CCCreature::UpdatePortrait` (0x006AE2D0) asked of the core (a follower chosen in the party picker away from
    // camp, `SelectEntry` 0x00766040): each creature's portrait is rendered again.
    for render in renders.read() {
        studio.asked.remove(&render.creature);
    }
    // A portrait slider moved: the paper creature's portrait is rendered again (each SetPortrait* ends in
    // CCCreature::RenderPortrait; the Background's does not, 0x007FF450).
    if *last_moves != moves {
        *last_moves = moves;
        studio.asked.remove(&PAPERDOLL);
    }
    for &id in &*members {
        if !studio.asked.insert(id) {
            continue;
        }
        let appearance = paper.iter().find(|_| id == PAPERDOLL).map_or_else(
            || {
                table
                    .entity(id)
                    .and_then(|e| model_states.get(e).ok())
                    .map_or(0, |o| o.appearance)
            },
            |(_, p)| p.appearance,
        );
        // A static portrait needs no render.
        if let Some(name) = override_of(&install.0, appearance) {
            names.0.insert(id, name.to_ascii_lowercase());
            studio.queue.retain(|&q| q != id);
        } else if studio.queue.contains(&id) {
            continue;
        } else if names.0.contains_key(&id) {
            studio.queue.push(id);
        } else {
            // One with no picture yet (a member just joined) before the pictures made again, which have one to show
            // meanwhile.
            let at = studio
                .queue
                .iter()
                .position(|q| names.0.contains_key(q))
                .unwrap_or(studio.queue.len());
            studio.queue.insert(at, id);
        }
    }
}

/// What the studio reads of the figures and the camera (a system takes sixteen parameters).
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Figures<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    bone_nodes: Query<'w, 's, (&'static Name, Has<bevy::animation::AnimationTargetId>)>,
    meshes: Query<'w, 's, (), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
    /// The figures' local transforms (the pose written), the camera's and its light's, and the places made from the
    /// locals ([`TransformHelper`], which reads every `Transform`): one at a time.
    transforms: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, &'static mut Transform, Without<Rig>>,
            Query<'w, 's, &'static mut Transform, With<Rig>>,
            TransformHelper<'w, 's>,
        ),
    >,
    rests: Query<'w, 's, &'static crate::world::level::creature_spawn::ClipRest>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    rig: Option<Res<'w, PortraitRig>>,
    tree: Res<'w, crate::ui::gui::SharedTree>,
}

/// What [`make`] reads of the rules for the portrait it begins: the subject, what it is called by, its appearance and
/// its gender, its appearance's original type where one is kept, its looks, and the hero's portrait record where the
/// subject is the hero and has one ([`hero_record`]).
pub(super) struct Subject {
    member: u32,
    who: (String, i32, i32),
    original: Option<i32>,
    looks: (String, Option<paragon_assets::Look>),
    record: Option<SavedPortrait>,
}

/// The hero's portrait record as a save's struct holds it, for [`subject_pose`]: the creature's own where it holds one
/// (`held`: what character creation, an import, or a save load wrote it, core's `PortraitSettings`), every float of it
/// set; none where it holds none.
///
/// The exe keeps the hero's record in the client's save game's player struct, which character creation writes
/// (`SavePortraitSettingsToPlayerChar` 0x007FECF0) and a load reads (`CCCreature::LoadFromStruct` 0x006BE980), and
/// which each of the hero's portrait updates copies onto the creature (`CCCreature::ApplySavedPortraitSettings`
/// 0x006ADA50). Here core's `PortraitSettings` component is the single source of truth (preserved across
/// `World::unload_module` via `RuntimeParts`), matching `paragon_core::world::creature::portrait`.
///
/// The backdrop is no part of the pose: the hero's own is the member's tint (`tree_refresh`).
fn hero_record(held: Option<&PortraitSettings>) -> Option<SavedPortrait> {
    held.map(|held| SavedPortrait {
        pitch: Some(held.pitch),
        yaw: Some(held.yaw),
        expression: Some(held.expression),
        distance: Some(held.distance),
        position_h: Some(held.move_h),
        position_v: Some(held.move_v),
        tint: None,
    })
}

/// A subject's portrait pose: its rows' ([`row_of`]), and for the hero with a portrait record ([`hero_record`]) that
/// record's camera and expression.
///
/// `PortraitRenderer::Render` (0x007F46E0) reads both off the creature's record (+0x598): the five camera floats it
/// gives `PlaceCamera` for the hero and the paper creature (0x007F499E to 0x007F4A14, which [`row_of`] takes as the
/// record's, a forced row still over them), and the time its expression clip is held at (+0x7C, by
/// `PortraitRenderer::RefreshClone` 0x007F4440). The hero's renderer starts that time at 0 with no row read
/// (`ReadPortraitRow` 0x007F3740), and each of the hero's portrait updates copies the player's saved seven over the
/// record before it renders (`ApplySavedPortraitSettings`, for the player character alone, called by
/// `CCCreature::UpdatePortrait` 0x006AE2D0, a float the save has unset passed over): so the hero is drawn with the
/// expression its record holds, and any other creature with its row's.
///
/// With no record the hero's camera is the Default row's, as character creation copies it into the paper creature's
/// record that it then saves for the hero ([`row_of`]).
fn subject_pose(
    install: &paragon_assets::Index,
    tag: &str,
    (appearance, original): (i32, i32),
    record: Option<SavedPortrait>,
) -> Pose {
    let mut pose = row_of(install, tag, appearance, original, record);
    if let Some(expression) = record.and_then(|held| held.expression) {
        pose.expression = expression;
    }
    pose
}

/// The rules [`make`] reads for the next portraits in the queue, up to the number of free concurrent slots
/// (counting active slots whose readbacks already completed and will drain at the start of [`make`]).
pub(super) fn subject(
    install: Res<Install>,
    studio: Res<Studio>,
    drawings: crate::scripting::objects::ObjectDrawings,
    paper: Query<(Entity, &Paperdoll)>,
    hero: Res<ActiveHero>,
    table: Res<Objects>,
    objects: Query<(
        &Object,
        Option<&ModelState>,
        Option<&CreatureData>,
        Option<&Holdings>,
        Option<&ItemData>,
    )>,
    records: Query<&PortraitSettings>,
    hero_morphs: Option<Res<crate::creature::character::HeroMorphs>>,
) -> Vec<Subject> {
    let finishing = studio
        .active
        .iter()
        .filter(|c| studio.done.contains_key(&c.camera))
        .count();
    let available = LAYERS
        .len()
        .saturating_sub(studio.active.len().saturating_sub(finishing));
    if available == 0 {
        return Vec::new();
    }
    let has_paper = paper.iter().next().is_some();
    let paper_ref = paper.iter().next().map(|(_, paper)| paper);
    // Pick up to `available` queued subjects whose figures are present in the scene and not already rendering,
    // so absent members never trigger per-frame `.utc` disk parses or starve queued live figures.
    let mut subjects = Vec::new();
    for &member in &studio.queue {
        if subjects.len() >= available {
            break;
        }
        if !subject_in_scene(member, &drawings, has_paper) {
            continue;
        }
        let still_active = studio
            .active
            .iter()
            .any(|c| c.member == member && !studio.done.contains_key(&c.camera));
        if still_active || subjects.iter().any(|s: &Subject| s.member == member) {
            continue;
        }
        let subject = table.entity(member).and_then(|entity| objects.get(entity).ok());
        let creature = subject.and_then(|(_, _, creature, _, _)| creature);
        let holdings = subject.and_then(|(_, _, _, holdings, _)| holdings);
        let who = if member == PAPERDOLL {
            (
                "paperdoll".into(),
                paper_ref.map_or(0, |p| p.appearance),
                paper_ref.map_or(0, |p| p.gender),
            )
        } else {
            (
                subject.map_or_else(String::new, |(object, _, _, _, _)| object.tag.clone()),
                subject
                    .and_then(|(_, model, _, _, _)| model)
                    .map_or(0, |model| model.appearance),
                paragon_core::world::creature::appearance::gender(creature),
            )
        };
        let looks = sitter_look_from_parts(
            &install.0,
            member,
            hero.0,
            subject.map(|(object, model, creature, holdings, _)| (object, model, creature, holdings)),
            || {
                crate::creature::character::worn_items_with_looks(holdings, creature.map(|c| &c.slot_looks), |id| {
                    let (object, _, _, _, item) = objects.get(table.entity(id)?).ok()?;
                    Some((object, item?))
                })
            },
            paper_ref,
            hero_morphs.as_deref(),
        );
        // The hero's record alone (`ApplySavedPortraitSettings` 0x006ADA50 is the player character's); the paper creature,
        // no object of the rules, has the page's sliders for one ([`make`]).
        let record = (member == hero.0)
            .then(|| hero_record(table.entity(member).and_then(|entity| records.get(entity).ok())))
            .flatten();
        subjects.push(Subject {
            member,
            who,
            original: creature.and_then(|c| c.original_appearance),
            looks,
            record,
        });
    }
    subjects
}

/// The studio: up to [`LAYERS.len()`] portraits in parallel, each on its own render layer and camera until its figure
/// is drawn, then read back. The rules of the portraits it begins are [`subject`]'s.
pub(super) fn make(
    In(subjects): In<Vec<Subject>>,
    mut commands: Commands,
    mut studio: ResMut<Studio>,
    mut images: ResMut<Assets<Image>>,
    install: Res<Install>,
    registered: Res<Registered>,
    mut names: ResMut<PortraitNames>,
    objects: crate::scripting::ObjectDrawings,
    paper: Query<(Entity, &Paperdoll)>,
    figures: Figures,
    compiling: Res<Compiling>,
    pending_assets: Option<Res<crate::world::level::pending::PendingAssets>>,
    settings: Option<Res<crate::settings::Settings>>,
    mut drawn_portraits: MessageWriter<super::PortraitDrawn>,
) {
    let has_paper = paper.iter().next().is_some();
    let Figures {
        children,
        names: node_names,
        bone_nodes,
        meshes,
        mut characters,
        mut transforms,
        rests,
        materials,
        standards,
        rig,
        tree,
    } = figures;
    let Some(rig) = rig.as_deref() else {
        return;
    };
    // Finished pictures: registered under the name each target was set up with, which is the token. `Setup`
    // (0x007F3E20) hands the token over before the render (0x007F3FD5), the target being live; here it is given once
    // the copy is there to be asked for. The registry finds a picture by its name in lower case (the texture cache's
    // names have no case).
    let studio = &mut *studio;
    let mut i = 0;
    while i < studio.active.len() {
        let camera = studio.active[i].camera;
        if let Some(padded) = studio.done.remove(&camera) {
            let c = studio.active.remove(i);
            let picture = Picture {
                width: c.size,
                height: c.size,
                rgba: unpadded(&padded, c.size, c.size),
            };
            if c.member == PAPERDOLL {
                studio.paper_source = c.paper_source;
            }
            let name = c.name;
            info!("portrait: {name} made ({}x{})", c.size, c.size);
            // PARAGON_PORTRAIT_DUMP=<folder>: each picture as a PNG, for a look.
            if let Some(dir) = settings.as_ref().and_then(|s| s.gui.portrait_dump.as_deref()) {
                let _ = std::fs::write(
                    std::path::Path::new(&dir).join(format!("{name}.png")),
                    paragon_gui::gfx::encode_png(&picture),
                );
            }
            let key = name.to_ascii_lowercase();
            let previous = names.0.insert(c.member, name.clone());
            let mut reg = registered.0.lock().unwrap();
            reg.insert(key.clone(), picture);
            studio.owned_keys.insert(key);
            if let Some(previous) = previous
                && !names.0.values().any(|used| used.eq_ignore_ascii_case(&previous))
            {
                let prev_key = previous.to_ascii_lowercase();
                reg.remove(&prev_key);
                studio.owned_keys.remove(&prev_key);
            }
            drop(reg);
            drawn_portraits.write(super::PortraitDrawn { name });
            commands.entity(c.camera).try_despawn();
            commands.entity(c.light).try_despawn();
            commands.entity(c.scene).try_despawn();
        } else {
            i += 1;
        }
    }
    studio
        .done
        .retain(|camera, _| studio.active.iter().any(|c| c.camera == *camera));
    // Active portraits under way: each figure drawn and dressed on its own render layer, the frames it needs to draw
    // (the pipelines may still be compiling), then its readback.
    let now = Instant::now();
    // The pictures still to come for a figure's own textures.
    let own_pending =
        |textures: &HashSet<AssetId<Image>>| pending_assets.as_ref().map_or(0, |p| p.pictures_for(textures));
    let expected_generation = studio.rules_generation;
    let mut i = 0;
    while i < studio.active.len() {
        let current = &mut studio.active[i];
        // Its progress: until the figure is dressed its textures are not known, and while any is still to come it
        // waits in the pool's queue with the area's, so the queue's draining is its progress. Once its own textures
        // are in, the frames it counts towards the read are (below), and the area's queue no longer matters.
        if !current.read && (!current.dressed || own_pending(&current.textures) > 0) {
            current
                .wait
                .note(pending_assets.as_ref().map_or(0, |p| p.remaining()), now);
        }
        if let Some(gave_up) = current.wait.gave_up(now) {
            let c = studio.active.remove(i);
            studio.done.remove(&c.camera);
            warn!(
                "portrait: gave up ({gave_up:?}) waiting for {} after {:.1} s (dressed={}, read={})",
                c.name,
                c.wait.elapsed(now).as_secs_f32(),
                c.dressed,
                c.read
            );
            commands.entity(c.camera).try_despawn();
            commands.entity(c.light).try_despawn();
            commands.entity(c.scene).try_despawn();
            continue;
        }
        if !current.dressed && figure_meshes(current.sitter, &children, &meshes, &materials, &standards).1 {
            current.dressed = true;
            current.bones = collect_bones(current.sitter, &children, &bone_nodes);
            // On this slot's portrait layer alone, and each character material its own, which the rig lights.
            for d in children.iter_descendants(current.sitter) {
                if meshes.get(d).is_err() {
                    continue;
                }
                let mut entity = commands.entity(d);
                entity.insert(RenderLayers::layer(current.layer));
                if let Ok(MeshMaterial3d(handle)) = materials.get(d)
                    && let Some(mut material) = characters.get(handle).cloned()
                {
                    material.state = material.state.apply_state(PORTRAIT_SCENE_KEEPS_ALPHA);
                    current.textures.extend(material.textures().map(Handle::id));
                    let own = characters.add(material);
                    crate::render::render_path::PathMaterials::bind_private_character(&mut entity, &own);
                    current.materials.push(own);
                }
            }
        }
        if current.dressed {
            if let Some(clip) = &current.clip {
                let rest = rests.get(current.sitter).ok();
                pose(
                    clip,
                    current.pose.expression,
                    rest,
                    &current.bones,
                    &mut transforms.p0(),
                );
            }
            let shot = shoot(
                current.sitter,
                current.scene,
                &current.pose,
                rig,
                &children,
                &node_names,
                &transforms.p2(),
            );
            if let Some(shot) = shot {
                let mut rigs = transforms.p1();
                if let Ok(mut t) = rigs.get_mut(current.camera)
                    && *t != shot.camera
                {
                    *t = shot.camera;
                }
                if let Ok(mut t) = rigs.get_mut(current.light)
                    && *t != shot.camera
                {
                    *t = shot.camera;
                }
                if current.lit != Some(shot.lights) {
                    current.lit = Some(shot.lights);
                    for handle in &current.materials {
                        if let Some(mut material) = characters.get_mut(handle) {
                            light(&mut material.params, &shot.lights);
                        }
                    }
                }
            }
            // Counted once the figure is dressed and its own textures have arrived, whatever else the pool still makes.
            if own_pending(&current.textures) == 0 {
                current.frames += 1;
                current.quiet = if compiling.waiting() == 0 { current.quiet + 1 } else { 0 };
                if !current.read {
                    current.wait.progress(now);
                }
            } else {
                current.quiet = 0;
            }
        }
        let ready = drawn(current.frames, current.quiet);
        if ready && !current.read {
            debug!(
                "portrait: read {} after {} frames, {} character materials lit (slot {}, layer {})",
                current.name,
                current.frames,
                current.materials.len(),
                current.slot,
                current.layer,
            );
            current.read = true;
            let expected_camera = current.camera;
            commands.spawn(ReadbackOnce::texture(current.image.clone())).observe(
                move |mut event: On<ReadbackComplete>, mut studio: ResMut<Studio>, mut commands: Commands| {
                    if studio.rules_generation == expected_generation
                        && studio.active.iter().any(|c| c.camera == expected_camera)
                    {
                        studio.done.insert(expected_camera, std::mem::take(&mut event.data));
                    }
                    commands.entity(event.entity).try_despawn();
                },
            );
        }
        i += 1;
    }
    // Fill any free concurrent slots with the queued subjects read by [`subject`].
    let paper_source = paper.iter().next().map(|(entity, _)| entity);
    for Subject {
        member,
        who: (tag, appearance, gender),
        original,
        looks: (file, mut look),
        record,
    } in subjects
    {
        let Some(slot) = studio.first_free_slot() else {
            break;
        };
        if studio.is_active(member) {
            continue;
        }
        if let Some(pos) = studio.queue.iter().position(|&q| q == member) {
            studio.queue.remove(pos);
        }
        if !subject_in_scene(member, &objects, has_paper) {
            // Not in the scene (yet): asked again later.
            studio.asked.remove(&member);
            continue;
        }
        let size = studio.rendered_size.max(PORTRAIT_SIZE);
        // `PortraitRenderer::Setup` (0x007F3E20): the target's name, and the clone's appearance type and gender, by which
        // its clips are found. Setup runs once a renderer: a creature whose renderer stands (a picture of the studio's at
        // this size under its name) is rendered again into that target under that name (`CCCreature::UpdatePortrait`
        // 0x006AE2D0), so the movies showing it are drawn the new picture with no reload.
        let setup = match standing_target(&names, &registered, member, size) {
            Some(name) => paragon_core::gui::portrait::Setup {
                name,
                appearance,
                gender,
            },
            None => paragon_core::gui::portrait::setup(&mut studio.counter, &tag, appearance, gender),
        };
        let female = setup.gender == GENDER_FEMALE;
        // The appearance's original type (+0x5A), which PlaceCamera compares with the type: none kept is the type itself
        // (`SetAppearanceType` records one when it first changes the type).
        let original = original.unwrap_or(appearance);
        let mut pose = subject_pose(&install.0, &tag, (appearance, original), record);
        if member == PAPERDOLL {
            pose.apply_moves(&paper_moves(&tree.lock()));
        }
        // The appearance's type as a humanoid's or not (`ForScript_IsHumanoid` 0x006A25A0).
        let humanoid = paragon_data::install_data::is_combat_humanoid(&install.0, appearance);
        // The figure's looks, without the weapons and the helmet, and the clip it is held in (`refresh_clone`, 0x007F4440).
        let worn = look.as_mut().map(|look| std::mem::take(&mut look.equipment));
        let clone = refresh_clone(
            worn.unwrap_or_default(),
            |item| item.slot,
            appearance,
            original,
            humanoid,
            gender,
        );
        let posed = clone.clip;
        if let Some(look) = look.as_mut() {
            look.equipment = clone.wears;
        }
        let layer = LAYERS[slot];
        let order = SLOT_CAMERA_ORDERS[slot];
        // The portrait's scene: the game's axes (Z up), far under the level, the figure at its origin turned by the
        // rotation.
        let scene = commands
            .spawn((
                Name::new(format!("portrait scene {tag}")),
                Transform::from_translation(scene_at(slot))
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                Visibility::default(),
            ))
            .id();
        let sitter = commands
            .spawn((
                Name::new(format!("portrait figure {tag}")),
                // Turned about Z to face as PlaceCamera's SetOrientation has it (its bearing, `Vector3::ToAngle`, in
                // degrees).
                Transform::from_rotation(Quat::from_rotation_z(
                    paragon_core::gui::portrait::figure_facing(pose.rotation)
                        .to_angle()
                        .to_radians(),
                )),
                Visibility::default(),
                RenderLayers::layer(layer),
                crate::world::level::figures::Sitter {
                    file,
                    look,
                    cube: rig.cube.clone(),
                    drawn: false,
                    posed: false,
                },
                ChildOf(scene),
            ))
            .id();
        // The clip it is posed by (`refresh_clone`'s: anim_base 677 male, 678 female, the portrait expression, where the
        // appearance is its original one and a humanoid's; for the appearance as it stands, the clip behind it by the name
        // pattern if the table's row has no file).
        let clip = posed
            .and_then(|id| {
                install
                    .0
                    .anim_clip(setup.appearance, setup.gender, id)
                    .or_else(|| Some(format!("default.{}_exp.ani", if female { "hf" } else { "hm" })))
            })
            .and_then(|file| install.0.read(&file).ok())
            .and_then(|b| Clip::parse(&b).ok());
        if posed.is_some() && clip.is_none() {
            warn!("portrait: no expression clip for {tag}: the figure keeps its bind pose");
        }
        let light = commands.spawn((stand_in_light(layer), Transform::default(), Rig)).id();
        let handle = gamma_target(&mut images, size, size);
        let [red, green, blue, alpha] = PORTRAIT_CLEAR_COLOR;
        let camera = commands
            .spawn((
                figure_camera(&handle, PORTRAIT_FOV, PORTRAIT_NEAR, PORTRAIT_FAR),
                Camera {
                    order,
                    clear_color: Color::srgba(red, green, blue, alpha).into(),
                    ..default()
                },
                Hdr,
                Transform::default(),
                RenderLayers::layer(layer),
                Rig,
            ))
            .id();
        studio.active.push(Current {
            slot,
            layer,
            member,
            paper_source,
            name: setup.name,
            camera,
            scene,
            sitter,
            pose,
            light,
            bones: HashMap::new(),
            materials: Vec::new(),
            dressed: false,
            clip,
            image: handle,
            size,
            frames: 0,
            wait: Wait::begin(Instant::now()),
            textures: HashSet::new(),
            quiet: 0,
            read: false,
            lit: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the hero's tag (`g_TagPlayer` 0x00C39060) and an appearance type that is its own original.
    const PLAYER: &str = "player";
    const HUMAN: (i32, i32) = (15, 15);

    /// Fixture: a record character creation's sliders left the hero, each float its own and none the Default row's.
    const CHOSEN: PortraitSettings = PortraitSettings {
        pitch: -3.5,
        yaw: 15.0,
        distance: 0.65,
        move_h: 0.01,
        move_v: 0.04,
        expression: 0.25,
    };

    /// Fixture: an install with no file (the portraits table has no row), with its folder to remove.
    fn empty_install(test: &str) -> (paragon_assets::Index, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("paragon_portrait_{test}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        (install, dir)
    }

    /// The hero's portrait shall be framed by the camera its own record holds, the sideways move the other way, and
    /// its expression clip held at the record's expression; with no record it shall be framed by the Default row with
    /// the expression at 0. [`PortraitRenderer::Render` 0x007F46E0 gives `PlaceCamera` the record's pitch, turn,
    /// distance, up and sideways times -1.0, 0x007F499E to 0x007F4A14; `RefreshClone` 0x007F4440 holds the clip at the
    /// record's +0x7C; `ReadPortraitRow` 0x007F3740 starts the hero's at 0 and `ApplySavedPortraitSettings` 0x006ADA50
    /// writes the saved one over it]
    #[test]
    fn the_hero_is_drawn_by_its_own_records_camera_and_expression() {
        let (install, dir) = empty_install("hero_record");
        let record = hero_record(Some(&CHOSEN));
        let pose = subject_pose(&install, PLAYER, HUMAN, record);
        assert_eq!(
            (pose.pitch, pose.rotation, pose.distance, pose.x, pose.z),
            (CHOSEN.pitch, CHOSEN.yaw, CHOSEN.distance, -CHOSEN.move_h, CHOSEN.move_v)
        );
        assert_eq!(pose.expression, CHOSEN.expression);

        let unwritten = subject_pose(&install, PLAYER, HUMAN, hero_record(None));
        let row = Pose::DEFAULT;
        assert_eq!(
            (
                unwritten.pitch,
                unwritten.rotation,
                unwritten.distance,
                unwritten.x,
                unwritten.z
            ),
            (row.pitch, row.rotation, row.distance, -row.x, row.z)
        );
        assert_eq!(unwritten.expression, 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The hero's record is built solely from its `PortraitSettings` component, and `subject_pose` honors each float
    /// set in a `SavedPortrait` while leaving unset floats at the row's camera and expression at 0.
    /// [`SavePortraitSettingsToPlayerChar` 0x007FECF0; `ApplySavedPortraitSettings` 0x006ADA50]
    #[test]
    fn hero_record_maps_portrait_settings_and_subject_pose_honors_partial_records() {
        let own = hero_record(Some(&CHOSEN)).expect("the creature's own");
        assert_eq!(
            (own.pitch, own.yaw, own.distance, own.position_h, own.position_v),
            (
                Some(CHOSEN.pitch),
                Some(CHOSEN.yaw),
                Some(CHOSEN.distance),
                Some(CHOSEN.move_h),
                Some(CHOSEN.move_v)
            )
        );
        assert_eq!((own.expression, own.tint), (Some(CHOSEN.expression), None));
        assert_eq!(hero_record(None), None);

        let full = SavedPortrait {
            pitch: Some(1.0),
            yaw: Some(2.0),
            tint: Some(3.0),
            expression: Some(0.5),
            distance: Some(0.7),
            position_h: Some(0.02),
            position_v: Some(0.03),
        };
        let (install, dir) = empty_install("loaded_record");
        let loaded = subject_pose(&install, PLAYER, HUMAN, Some(full));
        assert_eq!(
            (loaded.pitch, loaded.rotation, loaded.distance, loaded.x, loaded.z),
            (1.0, 2.0, 0.7, -0.02, 0.03)
        );
        assert_eq!(loaded.expression, 0.5, "a saved expression is the clip's time");
        let partial = SavedPortrait {
            yaw: Some(2.0),
            ..Default::default()
        };
        let framed = subject_pose(&install, PLAYER, HUMAN, Some(partial));
        assert_eq!(framed.rotation, 2.0);
        assert_eq!(framed.expression, 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// PortraitRenderer::Setup sets the scene's flag (0x007F41A4), so the figure's blended passes keep the larger
    /// alpha: a hair pass blending SRCALPHA over INVSRCALPHA blends its alpha ONE and ONE by MAX in the portrait.
    #[test]
    fn the_portrait_scene_keeps_its_alpha() {
        use crate::render::state::Draw;
        use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState, CompareFunction};
        let hair = Draw {
            depth_test: true,
            depth_write: false,
            depth_compare: CompareFunction::GreaterEqual,
            cull: None,
            blend: Some(BlendState::ALPHA_BLENDING),
            color_write_mask: 15,
            depth_bias: 0,
            slope_bias: 0,
            alpha_test: None,
            stencil: None,
        };
        let blend = hair.apply_state(PORTRAIT_SCENE_KEEPS_ALPHA).blend.expect("blended");
        assert_eq!(
            blend.alpha,
            BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Max,
            }
        );
        assert_eq!(blend.color, BlendState::ALPHA_BLENDING.color);
    }

    /// Weapon swaps (main/off hand/ammo), helmet equips, and cutscene `cut_worn` toggles rebuild the 3D world figure
    /// but are stripped by `refresh_clone`, so none of them should invalidate the portrait; armor or appearance
    /// changes (and paperdoll figure rebuilds in chargen) still do.
    #[test]
    fn bare_slot_and_cut_worn_changes_do_not_invalidate_portrait() {
        let model = ModelState {
            appearance: 1,
            ..Default::default()
        };
        let mut creature = CreatureData::default();
        let mut holdings = Holdings::default();
        holdings.equipped.insert(0, 100); // main hand sword
        holdings.equipped.insert(1, 101); // off hand shield
        holdings.equipped.insert(4, 200); // chest armor
        let state =
            |model: &ModelState, creature: &CreatureData, holdings: &Holdings, before: Option<&PortraitState>| {
                PortraitState::for_creature(Some(model), Some(creature), Some(holdings), |_| None, before)
            };
        let initial = state(&model, &creature, &holdings, None).unwrap();
        assert!(state(&model, &creature, &holdings, Some(&initial)).is_none());

        holdings.equipped.insert(0, 102);
        holdings.equipped.remove(&1);
        holdings.equipped.insert(2, 103); // ammo
        holdings.equipped.insert(5, 104); // helmet
        assert!(state(&model, &creature, &holdings, Some(&initial)).is_none());
        creature.cut_worn = Some(0x37);
        assert!(state(&model, &creature, &holdings, Some(&initial)).is_none());

        holdings.equipped.insert(4, 201);
        let new_armor = state(&model, &creature, &holdings, Some(&initial)).unwrap();
        let shifted_model = ModelState {
            appearance: 60,
            ..Default::default()
        };
        assert!(state(&shifted_model, &creature, &holdings, Some(&new_armor)).is_some());

        // Chargen paperdoll still invalidates when its rendered figure meshes rebuild.
        let mut world = World::new();
        let paper = world.spawn_empty().id();
        let m1 = world.spawn_empty().id();
        let m2 = world.spawn_empty().id();
        let first = PortraitState::Paperdoll(paper, Some(m1), 0);
        assert_eq!(first, PortraitState::Paperdoll(paper, Some(m1), 0));
        assert_ne!(first, PortraitState::Paperdoll(paper, Some(m2), 0));
    }

    /// `SetItemHeraldry` (0x0065D7D0) writes the appearance slot's heraldry and builds the figure again, so the slot's
    /// heraldry over a worn item's own is a change the portrait shows; the item's own under a written slot is not.
    #[test]
    fn the_appearance_slots_heraldry_invalidates_the_portrait() {
        use paragon_core::game::items::SLOT_CHEST;
        let model = ModelState {
            appearance: 1,
            ..Default::default()
        };
        let mut creature = CreatureData::default();
        let mut holdings = Holdings::default();
        holdings.equipped.insert(SLOT_CHEST, 200);
        let state = |creature: &CreatureData, own: i32, before: Option<&PortraitState>| {
            PortraitState::for_creature(
                Some(&model),
                Some(creature),
                Some(&holdings),
                |_| Some((50, own)),
                before,
            )
        };
        let initial = state(&creature, 1, None).unwrap();
        assert!(state(&creature, 1, Some(&initial)).is_none());
        assert!(
            state(&creature, 2, Some(&initial)).is_some(),
            "the item's own shows on an unwritten slot"
        );

        let slot = paragon_core::animation::character::slot_of_inventory_slot(SLOT_CHEST);
        creature.slot_looks.set_slot_heraldry(slot, 7);
        let written = state(&creature, 1, Some(&initial)).expect("the slot's heraldry shows");
        assert!(
            state(&creature, 2, Some(&written)).is_none(),
            "the slot's hides the item's own"
        );
    }

    /// The portrait's sitter wears what its figure does: the heraldry `SetItemHeraldry` (0x0065D7D0) wrote into the
    /// creature's appearance slot (`CAppearance::SetSlotHeraldry` 0x00747D90), over the worn item's own.
    #[test]
    fn the_sitter_wears_its_appearance_slots_heraldry() {
        use bevy::ecs::system::RunSystemOnce;
        use paragon_core::game::items::{ItemTemplate, SLOT_CHEST};
        use paragon_core::scripting::value::OBJECT_INVALID;
        use paragon_core::world::state::object::ObjectType;

        let (mut app, dir) = ask_test_app("heraldry");
        let world = app.world_mut();
        let w = crate::scripting::rules::rules_mut(world);
        let hero = w.hero();
        let armour = w.add(
            ObjectType::Item,
            "plate",
            "plate",
            OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let own = ItemTemplate {
            heraldry: 1,
            ..Default::default()
        };
        w.insert_part(armour, ItemData::of(&own));
        w.holdings_mut(hero).unwrap().equipped.insert(SLOT_CHEST, armour);
        w.insert_part(
            hero,
            ModelState {
                appearance: 1,
                ..Default::default()
            },
        );
        let slot = paragon_core::animation::character::slot_of_inventory_slot(SLOT_CHEST);
        w.creature_mut(hero).unwrap().slot_looks.set_slot_heraldry(slot, 7);
        crate::scripting::objects::spawn_drawing(world, hero, ());
        world.resource_mut::<Studio>().queue.push(hero);

        let sitter = world
            .run_system_once(subject)
            .unwrap()
            .into_iter()
            .next()
            .expect("the hero sits");
        let _ = std::fs::remove_dir_all(dir);
        let look = sitter.looks.1.expect("the hero's look");
        let worn: Vec<_> = look.equipment.iter().map(|item| (item.slot, item.heraldry)).collect();
        assert_eq!(worn, [(SLOT_CHEST, 7)]);
    }

    fn ask_test_app(tag: &str) -> (App, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("paragon_portrait_ask_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_message::<PortraitRender>()
            .insert_resource(Install(std::sync::Arc::new(install)))
            .insert_resource(crate::ui::gui::SharedTree::default())
            .init_resource::<Studio>()
            .init_resource::<PortraitNames>()
            .add_systems(Update, ask);
        (app, dir)
    }

    #[test]
    fn portrait_face_heads_updates_bound_material_on_dress() {
        use crate::render::material::character::{FaceHead, base_character};
        use bevy::ecs::system::RunSystemOnce;

        let (mut app, dir) = ask_test_app("face");
        app.init_resource::<Registered>()
            .init_resource::<Compiling>()
            .add_message::<super::super::PortraitDrawn>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<DaoCharacter>>()
            .insert_resource(PortraitRig {
                lights: default(),
                cube: String::new(),
            });
        let world = app.world_mut();
        let scene = world.spawn(Transform::IDENTITY).id();
        let sitter = world.spawn((Transform::IDENTITY, ChildOf(scene))).id();
        let head = world.spawn((Transform::IDENTITY, ChildOf(sitter))).id();
        let original = world.resource_mut::<Assets<DaoCharacter>>().add(base_character());
        let mesh = world
            .spawn((
                ChildOf(sitter),
                Mesh3d::default(),
                MeshMaterial3d(original.clone()),
                FaceHead {
                    head,
                    material: original.clone(),
                },
            ))
            .id();
        world.resource_mut::<Studio>().active.push(Current {
            slot: 0,
            layer: LAYERS[0],
            member: 1,
            paper_source: None,
            name: String::new(),
            camera: Entity::PLACEHOLDER,
            scene,
            sitter,
            pose: Pose::DEFAULT,
            light: Entity::PLACEHOLDER,
            bones: default(),
            materials: Vec::new(),
            dressed: false,
            clip: None,
            image: default(),
            size: PORTRAIT_SIZE,
            frames: 0,
            wait: Wait::begin(Instant::now()),
            textures: HashSet::new(),
            quiet: 0,
            read: false,
            lit: None,
        });
        world.run_system_once_with(make, Vec::new()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        let bound = &world.get::<MeshMaterial3d<DaoCharacter>>(mesh).unwrap().0;
        assert_ne!(bound, &original);
        let face = world.get::<FaceHead>(mesh).unwrap();
        assert_eq!(face.head, head);
        assert_eq!(&face.material, bound);
    }

    /// A dressed portrait counts its frames towards the read once its own textures are in, whatever the area's queue
    /// still holds; while one of its own is still to come it waits, and it gives up at the ceiling even while the
    /// queue keeps draining.
    #[test]
    fn portrait_waits_on_its_own_textures_and_gives_up_at_the_ceiling() {
        use crate::render::material::character::base_character;
        use crate::ui::loadscreen::WAIT_MOST;
        use crate::world::level::pending::PendingAssets;
        use bevy::ecs::system::RunSystemOnce;

        let (mut app, dir) = ask_test_app("own_textures");
        app.init_resource::<Registered>()
            .init_resource::<Compiling>()
            .add_message::<super::super::PortraitDrawn>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<PendingAssets>()
            .insert_resource(PortraitRig {
                lights: default(),
                cube: String::new(),
            });
        let world = app.world_mut();
        let decal = world.resource_mut::<Assets<Image>>().reserve_handle();
        let mut material = base_character();
        material.decal = decal.clone();
        let material = world.resource_mut::<Assets<DaoCharacter>>().add(material);
        let scene = world.spawn(Transform::IDENTITY).id();
        let sitter = world.spawn((Transform::IDENTITY, ChildOf(scene))).id();
        world.spawn((ChildOf(sitter), Mesh3d::default(), MeshMaterial3d(material)));
        {
            let mut pending = world.resource_mut::<PendingAssets>();
            pending.push_test_pending_for(vec![decal.clone()]);
            pending.push_test_pending();
        }
        world.resource_mut::<Studio>().active.push(Current {
            slot: 0,
            layer: LAYERS[0],
            member: 1,
            paper_source: None,
            name: String::new(),
            camera: Entity::PLACEHOLDER,
            scene,
            sitter,
            pose: Pose::DEFAULT,
            light: Entity::PLACEHOLDER,
            bones: default(),
            materials: Vec::new(),
            dressed: false,
            clip: None,
            image: default(),
            size: PORTRAIT_SIZE,
            frames: 0,
            wait: Wait::begin(Instant::now()),
            textures: HashSet::new(),
            quiet: 0,
            read: false,
            lit: None,
        });
        let current = |world: &World| {
            let current = world.resource::<Studio>().active.first();
            current.map(|c| (c.dressed, c.frames, c.textures.contains(&decal.id())))
        };

        // Dressed, its decal still to come: no frame counted.
        world.run_system_once_with(make, Vec::new()).unwrap();
        assert_eq!(current(world), Some((true, 0, true)));

        // Its decal in, an area texture still to come: the frames count.
        {
            let mut pending = world.resource_mut::<PendingAssets>();
            pending.advance_generation();
            pending.push_test_pending();
        }
        world.run_system_once_with(make, Vec::new()).unwrap();
        assert_eq!(current(world), Some((true, 1, true)));

        // Waiting on its decal again past the ceiling, the queue having just drained a job: given up.
        world
            .resource_mut::<PendingAssets>()
            .push_test_pending_for(vec![decal.clone()]);
        {
            let began = Instant::now() - (WAIT_MOST + std::time::Duration::from_secs(1));
            let mut wait = Wait::begin(began);
            wait.note(3, began);
            world.resource_mut::<Studio>().active[0].wait = wait;
        }
        world.run_system_once_with(make, Vec::new()).unwrap();
        assert_eq!(current(world), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ask_redraws_once_when_the_same_chest_armor_changes_material() {
        use crate::scripting::rules::rules_mut;
        use paragon_core::game::items::{ItemTemplate, SLOT_CHEST};
        use paragon_core::world::state::object::ObjectType;

        let (mut app, dir) = ask_test_app("chest_material");
        let rules = rules_mut(app.world_mut());
        let hero = rules.hero();
        let here = rules.place(hero).unwrap().area;
        let chest = rules.add(ObjectType::Item, "armor", "", here, default());
        let mut armor = ItemData::of(&ItemTemplate {
            base_item: 11, // heavy armor
            variation: 1,
            material: 1, // iron
            ..default()
        });
        armor.owner = hero;
        rules.insert_part(chest, armor);
        rules.holdings_mut(hero).unwrap().equipped.insert(SLOT_CHEST, chest);
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), hero, ());
        app.world_mut().spawn((ChildOf(drawing), Mesh3d::default()));
        app.world_mut().resource_mut::<Studio>().request_portrait(hero);

        let frame = |app: &mut App| {
            app.update();
            std::mem::take(&mut app.world_mut().resource_mut::<Studio>().queue)
        };
        assert_eq!(frame(&mut app), [hero]);
        assert!(frame(&mut app).is_empty());

        // SetItemMaterialType replaces the tint without changing the equipped object or slot.
        rules_mut(app.world_mut()).item_mut(chest).unwrap().material = 5; // red steel
        assert_eq!(frame(&mut app), [hero]);
        assert!(frame(&mut app).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ask_skips_party_members_during_chargen_and_resumes_after() {
        let (mut app, dir) = ask_test_app("chargen_skip");
        let hero_id = app.world().resource::<ActiveHero>().0;
        {
            let tree = app.world().resource::<crate::ui::gui::SharedTree>().clone();
            let mut tree = tree.lock();
            tree.front_end = 1;
            tree.members.push(paragon_core::gui::tree::Member {
                id: hero_id,
                ..Default::default()
            });
        }
        app.world_mut().spawn(Paperdoll {
            look: None,
            appearance: 1,
            gender: 1,
            at: Vec3::ZERO,
            turn: Quat::IDENTITY,
            drawn: true,
        });

        app.update();
        assert_eq!(
            app.world().resource::<Studio>().queue,
            vec![PAPERDOLL],
            "only PAPERDOLL should be queued while front_end == 1"
        );

        // Leaving character creation resumes queuing party members.
        app.world().resource::<crate::ui::gui::SharedTree>().lock().front_end = 0;
        app.update();
        assert!(
            app.world().resource::<Studio>().queue.contains(&hero_id),
            "party member should be queued once front_end leaves 1"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ask_deduplicates_queued_portrait_requests() {
        let (mut app, dir) = ask_test_app("dedup");
        let hero_id = app.world().resource::<ActiveHero>().0;
        {
            let tree = app.world().resource::<crate::ui::gui::SharedTree>().clone();
            let mut tree = tree.lock();
            tree.front_end = 0;
            tree.members.push(paragon_core::gui::tree::Member {
                id: hero_id,
                ..Default::default()
            });
        }

        // First frame queues hero_id once.
        app.update();
        assert_eq!(app.world().resource::<Studio>().queue, vec![hero_id]);

        // Adjacent frame invalidation while hero_id is still queued must NOT push a duplicate.
        app.world_mut().write_message(PortraitRender { creature: hero_id });
        app.update();
        assert_eq!(
            app.world().resource::<Studio>().queue,
            vec![hero_id],
            "studio.queue must not accumulate duplicate entries for the same creature"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A creature rendered again keeps its renderer's target and name (Setup 0x007F3E20 runs once a renderer), so the
    /// movies showing it load nothing again: a portrait of the studio's at the size stands; a static one, one at
    /// another size, or none, does not.
    #[test]
    fn a_creature_rendered_again_keeps_its_targets_name() {
        let mut names = PortraitNames::default();
        let registered = Registered::default();
        let picture = |side: u32| Picture {
            width: side,
            height: side,
            rgba: vec![0; (side * side * 4) as usize],
        };
        names.0.insert(7, "portrait_Alistair0".into());
        names.0.insert(8, "static_portrait".into());
        registered
            .0
            .lock()
            .unwrap()
            .insert("portrait_alistair0".to_owned(), picture(146));
        assert_eq!(
            standing_target(&names, &registered, 7, 146).as_deref(),
            Some("portrait_Alistair0")
        );
        assert_eq!(standing_target(&names, &registered, 7, 292), None, "another size");
        assert_eq!(standing_target(&names, &registered, 8, 146), None, "a static portrait");
        assert_eq!(standing_target(&names, &registered, 9, 146), None, "no portrait");
    }

    /// A portrait let go takes its name and its picture with it, and the creature is asked anew when it is a member
    /// again. [CCCreature::ReleasePortrait 0x0069F470]
    #[test]
    fn a_released_portrait_is_let_go_and_asked_anew() {
        use paragon_core::gui::PortraitRelease;
        let mut app = App::new();
        app.init_resource::<Studio>()
            .init_resource::<PortraitNames>()
            .init_resource::<Registered>()
            .add_message::<PortraitRelease>()
            .add_systems(Update, release);
        let (follower, other) = (7, 8);
        app.world_mut().resource_mut::<Studio>().asked.extend([follower, other]);
        let mut names = app.world_mut().resource_mut::<PortraitNames>();
        names.0.insert(follower, "portrait_follower0".into());
        names.0.insert(other, "portrait_other1".into());
        for name in ["portrait_follower0", "portrait_other1"] {
            app.world().resource::<Registered>().0.lock().unwrap().insert(
                name.to_owned(),
                Picture {
                    width: 1,
                    height: 1,
                    rgba: vec![0; 4],
                },
            );
        }
        app.world_mut().write_message(PortraitRelease { creature: follower });
        app.update();
        let names = &app.world().resource::<PortraitNames>().0;
        assert!(!names.contains_key(&follower) && names.contains_key(&other));
        let registered = app.world().resource::<Registered>().0.lock().unwrap();
        assert!(!registered.contains_key("portrait_follower0") && registered.contains_key("portrait_other1"));
        drop(registered);
        let asked = &app.world().resource::<Studio>().asked;
        assert!(!asked.contains(&follower) && asked.contains(&other));
    }

    #[test]
    fn sync_generation_clears_studio_and_registered_portraits_on_rules_replaced() {
        let (mut app, dir) = ask_test_app("rules_replaced_reset");
        let hero_id = app.world().resource::<ActiveHero>().0;
        app.init_resource::<Registered>()
            .insert_resource(crate::scripting::rules::RulesReplaced(0))
            .add_systems(Update, sync_generation.before(ask));
        {
            let tree = app.world().resource::<crate::ui::gui::SharedTree>().clone();
            let mut tree = tree.lock();
            tree.front_end = 0;
            tree.members.push(paragon_core::gui::tree::Member {
                id: hero_id,
                ..Default::default()
            });
        }
        // Seed stale state from a previous save session.
        {
            let mut studio = app.world_mut().resource_mut::<Studio>();
            studio.request_portrait(999);
            studio.done.insert(Entity::PLACEHOLDER, vec![1, 2, 3, 4]);
            studio.owned_keys.insert("portrait_old".to_owned());
        }
        app.world_mut()
            .resource_mut::<PortraitNames>()
            .0
            .insert(hero_id, "portrait_old".to_owned());
        app.world().resource::<Registered>().0.lock().unwrap().insert(
            "portrait_old".to_owned(),
            Picture {
                width: 1,
                height: 1,
                rgba: vec![255, 0, 0, 255],
            },
        );

        app.update();
        assert_eq!(app.world().resource::<Studio>().queue, vec![999, hero_id]);

        // Advance RulesReplaced (simulating Save Load / New Game / Exit to Start Menu).
        app.world_mut()
            .resource_mut::<crate::scripting::rules::RulesReplaced>()
            .0 += 1;
        app.update();

        let studio = app.world().resource::<Studio>();
        assert_eq!(studio.rules_generation, 1);
        assert!(studio.done.is_empty(), "stale GPU readback pixels must be discarded");
        assert!(
            studio.extra_subjects.is_empty(),
            "stale extra portrait requests from the prior save must be cleared"
        );
        assert_eq!(
            studio.queue,
            vec![hero_id],
            "active party member should be cleanly re-queued after reset"
        );
        assert!(
            app.world().resource::<PortraitNames>().0.is_empty(),
            "stale portrait token names must be cleared on rules replacement"
        );
        assert!(
            app.world().resource::<Registered>().0.lock().unwrap().is_empty(),
            "stale rendered portraits must be cleared on rules replacement"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_generation_preserves_mod_registered_textures_while_clearing_studio_portraits() {
        let (mut app, dir) = ask_test_app("rules_replaced_mod_textures");
        let hero_id = app.world().resource::<ActiveHero>().0;
        app.init_resource::<Registered>()
            .insert_resource(crate::scripting::rules::RulesReplaced(0))
            .add_systems(Update, sync_generation);

        let pixel = |r: u8| Picture {
            width: 1,
            height: 1,
            rgba: vec![r, 0, 0, 255],
        };
        app.world_mut().resource_mut::<PortraitNames>().0.extend([
            (hero_id, "portrait_Hero0".to_owned()),
            (hero_id + 1, "portrait_09".to_owned()),
        ]);
        app.world_mut()
            .resource_mut::<Studio>()
            .owned_keys
            .extend(["portrait_hero0".to_owned(), "portrait_orphan1".to_owned()]);
        {
            let mut reg = app.world().resource::<Registered>().0.lock().unwrap();
            reg.insert("portrait_hero0".to_owned(), pixel(10));
            reg.insert("portrait_orphan1".to_owned(), pixel(20));
            reg.insert("portrait_09".to_owned(), pixel(150));
            reg.insert("mod_custom_badge".to_owned(), pixel(200));
        }

        app.world_mut()
            .resource_mut::<crate::scripting::rules::RulesReplaced>()
            .0 += 1;
        app.update();

        assert!(app.world().resource::<PortraitNames>().0.is_empty());
        assert!(app.world().resource::<Studio>().owned_keys.is_empty());
        let reg = app.world().resource::<Registered>().0.lock().unwrap();
        assert!(
            !reg.contains_key("portrait_hero0"),
            "named studio portrait must be cleared"
        );
        assert!(
            !reg.contains_key("portrait_orphan1"),
            "studio-owned portrait key must be cleared"
        );
        let static_mod_tex = reg
            .get("portrait_09")
            .expect("mod img:// texture sharing a static override name must survive rules replacement");
        assert_eq!(static_mod_tex.rgba, vec![150, 0, 0, 255]);
        let mod_tex = reg
            .get("mod_custom_badge")
            .expect("mod-registered img:// texture must survive rules replacement");
        assert_eq!(mod_tex.rgba, vec![200, 0, 0, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_portraits_spawn_on_distinct_layers_and_finish_out_of_order() {
        use paragon_core::scripting::value::OBJECT_INVALID;
        use paragon_core::world::state::object::ObjectType;

        let (mut app, dir) = ask_test_app("parallel_slots");
        app.init_resource::<Registered>()
            .init_resource::<Compiling>()
            .add_message::<super::super::PortraitDrawn>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<DaoCharacter>>()
            .insert_resource(PortraitRig {
                lights: default(),
                cube: String::new(),
            })
            .add_systems(Update, subject.pipe(make).after(ask));

        // Spawn 5 creatures (> LAYERS.len() = 4) into the scene.
        let mut ids = Vec::new();
        for idx in 0..5 {
            let id = crate::scripting::rules::rules_mut(app.world_mut()).add(
                ObjectType::Creature,
                &format!("party_{idx}"),
                &format!("party_{idx}"),
                OBJECT_INVALID,
                paragon_core::math::Vec3::ZERO,
            );
            crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
            ids.push(id);
        }
        {
            let tree = app.world().resource::<crate::ui::gui::SharedTree>().clone();
            let mut tree = tree.lock();
            tree.front_end = 0;
            for &id in &ids {
                tree.members.push(paragon_core::gui::tree::Member {
                    id,
                    ..Default::default()
                });
            }
        }

        // First update: all 4 concurrent slots fill in parallel; the 5th waits in the queue.
        app.update();
        let (slot2_member, slot2_camera, slot2_scene, slot2_light, slot2_size) = {
            let studio = app.world().resource::<Studio>();
            assert_eq!(studio.active.len(), LAYERS.len());
            assert_eq!(studio.queue, vec![ids[4]]);
            let slots: Vec<usize> = studio.active.iter().map(|c| c.slot).collect();
            let layers: Vec<usize> = studio.active.iter().map(|c| c.layer).collect();
            assert_eq!(slots, vec![0, 1, 2, 3]);
            assert_eq!(layers, LAYERS.to_vec());
            for c in &studio.active {
                assert_eq!(
                    app.world().get::<RenderLayers>(c.camera),
                    Some(&RenderLayers::layer(c.layer)),
                    "camera must isolate to its slot's render layer"
                );
                assert_eq!(
                    app.world().get::<RenderLayers>(c.sitter),
                    Some(&RenderLayers::layer(c.layer)),
                    "sitter must isolate to its slot's render layer"
                );
            }
            let c2 = &studio.active[2];
            (c2.member, c2.camera, c2.scene, c2.light, c2.size)
        };

        // Re-queuing an already-active member must NOT spawn a duplicate concurrent render for it.
        app.world_mut().resource_mut::<Studio>().queue.insert(0, ids[0]);

        // Complete slot 2's readback out of order (before slots 0, 1, 3).
        let row_bytes = (slot2_size as usize * 4).next_multiple_of(256);
        let padded = vec![0x7fu8; row_bytes * slot2_size as usize];
        app.world_mut()
            .resource_mut::<Studio>()
            .done
            .insert(slot2_camera, padded);

        app.update();

        // Slot 2's portrait is now registered, its entities are despawned, and ids[4] took freed slot 2
        // (while ids[0] stayed queued until its own active render finishes).
        assert!(app.world().resource::<PortraitNames>().0.contains_key(&slot2_member));
        assert!(app.world().get_entity(slot2_camera).is_err());
        assert!(app.world().get_entity(slot2_scene).is_err());
        assert!(app.world().get_entity(slot2_light).is_err());
        let studio = app.world().resource::<Studio>();
        assert_eq!(studio.active.len(), LAYERS.len());
        let fifth = studio
            .active
            .iter()
            .find(|c| c.member == ids[4])
            .expect("5th queued member should take freed slot 2");
        assert_eq!(fifth.slot, 2);
        assert_eq!(fifth.layer, LAYERS[2]);
        assert_eq!(
            studio.active.iter().filter(|c| c.member == ids[0]).count(),
            1,
            "must never run two concurrent renders for the same member"
        );
        assert_eq!(studio.queue, vec![ids[0]]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn awaiting_distinguishes_unasked_queued_active_and_gave_up() {
        let mut studio = Studio::default();
        assert!(studio.awaiting(1), "unasked member is awaited");

        studio.asked.insert(1);
        studio.queue.push(1);
        assert!(studio.awaiting(1), "queued member is awaited");

        studio.queue.clear();
        assert!(
            !studio.awaiting(1),
            "asked member no longer queued or active (finished or gave up) must not block load screen"
        );
    }
}
