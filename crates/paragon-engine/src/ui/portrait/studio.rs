//! Portrait requests, offscreen rendering, and picture registration.

use super::rig::shoot;
use super::rows::{override_of, row_of};
use super::sitter::{collect_bones, pose, sitter_look_from_parts};
use super::{
    Compiling, DisplayScale, LAYER, PAPERDOLL, PortraitNames, PortraitRig, Registered, Rig, drawn, figure_camera,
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

/// Where the portrait's scene stands: far under the level.
pub(super) const SCENE_AT: Vec3 = Vec3::new(0.0, -2000.0, 0.0);

#[derive(Resource, Default)]
pub struct Studio {
    /// Members to make a portrait of, in turn.
    queue: Vec<u32>,
    /// Members asked for already (made, being made, or queued).
    asked: HashSet<u32>,
    /// Extra subjects requested directly by mods or callers (e.g. non-party creatures in combat UI).
    extra_subjects: HashSet<u32>,
    /// The one under way.
    current: Option<Current>,
    /// The count of the renderers set up, as the engine's (`Setup::s_counter` 0x00C3905C).
    counter: u32,
    /// Render target edge size (in physical pixels) scaled to the current game resolution.
    rendered_size: u32,
    /// The active portrait's pixels once the GPU readback completes.
    done: Option<Vec<u8>>,
    /// Stage figure used for the registered portrait. An older readback may arrive after a preset change.
    pub(crate) paper_source: Option<Entity>,
    /// Generation of [`crate::scripting::rules::RulesReplaced`] this studio state belongs to.
    rules_generation: u32,
    /// Lowercase [`Registered`] keys inserted by the studio, removed selectively on session resets so mod-registered
    /// `img://` textures survive save loads, new games, and returns to the start menu.
    owned_keys: HashSet<String>,
}

impl Studio {
    pub(super) fn has_work(&self) -> bool {
        !self.queue.is_empty() || self.current.is_some()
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
) {
    for release in releases.read() {
        studio.asked.remove(&release.creature);
        studio.queue.retain(|&q| q != release.creature);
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
    studio.done = None;
    studio.paper_source = None;
    if let Some(c) = studio.current.take() {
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
        if !in_chargen {
            // The bar's members and summons, then the camp's pool and the party picker's followers.
            let pool = tree.pool_members.iter().filter(|_| tree.in_camp);
            members.extend(
                tree.members
                    .iter()
                    .chain(tree.summons.iter().flatten())
                    .chain(pool)
                    .map(|m| m.id),
            );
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

/// The rules [`make`] reads for the next portrait in the queue, where the studio comes to begin one this frame: none
/// under way, or the one under way finished (its picture read back).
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
) -> Option<Subject> {
    let begins = studio.current.is_none() || studio.done.is_some();
    if !begins {
        return None;
    }
    let has_paper = paper.iter().next().is_some();
    // Pick the first queued subject whose figure is actually present in the scene so absent
    // members never trigger per-frame `.utc` disk parses or starve queued live figures.
    let member = studio.queue.iter().copied().find(|&m| {
        if m == PAPERDOLL {
            has_paper
        } else {
            drawings.entity(m).is_some()
        }
    })?;
    let subject = table.entity(member).and_then(|entity| objects.get(entity).ok());
    let creature = subject.and_then(|(_, _, creature, _, _)| creature);
    let holdings = subject.and_then(|(_, _, _, holdings, _)| holdings);
    let paper = paper.iter().next().map(|(_, paper)| paper);
    let who = if member == PAPERDOLL {
        (
            "paperdoll".into(),
            paper.map_or(0, |p| p.appearance),
            paper.map_or(0, |p| p.gender),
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
        paper,
        hero_morphs.as_deref(),
    );
    // The hero's record alone (`ApplySavedPortraitSettings` 0x006ADA50 is the player character's); the paper creature,
    // no object of the rules, has the page's sliders for one ([`make`]).
    let record = (member == hero.0)
        .then(|| hero_record(table.entity(member).and_then(|entity| records.get(entity).ok())))
        .flatten();
    Some(Subject {
        member,
        who,
        original: creature.and_then(|c| c.original_appearance),
        looks,
        record,
    })
}

/// The studio: one portrait at a time, a camera until the figure is drawn, then the readback. The rules of the portrait
/// it begins are [`subject`]'s.
pub(super) fn make(
    In(subject): In<Option<Subject>>,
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
    // Whether a subject has a figure in the scene (one not drawn yet, or not in the area, has no portrait yet).
    let in_scene = |member: u32| -> bool {
        if member == PAPERDOLL {
            paper.iter().next().is_some()
        } else {
            objects.entity(member).is_some()
        }
    };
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
    // A finished picture: registered under the name its target was set up with, which is the token. `Setup`
    // (0x007F3E20) hands the token over before the render (0x007F3FD5), the target being live; here it is given once
    // the copy is there to be asked for. The registry finds a picture by its name in lower case (the texture cache's
    // names have no case).
    if let Some(padded) = studio.done.take()
        && let Some(c) = studio.current.take()
    {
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
        commands.entity(c.camera).despawn();
        commands.entity(c.light).despawn();
        commands.entity(c.scene).despawn();
    }
    // The one under way: the figure drawn and dressed, the frames it needs to draw (the pipelines may still be
    // compiling), then the readback.
    let studio = &mut *studio;
    if let Some(current) = studio.current.as_mut() {
        let now = Instant::now();
        // The pictures still to come for the figure's own textures.
        let own_pending =
            |textures: &HashSet<AssetId<Image>>| pending_assets.as_ref().map_or(0, |p| p.pictures_for(textures));
        // Its progress: until the figure is dressed its textures are not known, and while any is still to come it
        // waits in the pool's queue with the area's, so the queue's draining is its progress. Once its own textures
        // are in, the frames it counts towards the read are (below), and the area's queue no longer matters.
        if !current.read && (!current.dressed || own_pending(&current.textures) > 0) {
            current
                .wait
                .note(pending_assets.as_ref().map_or(0, |p| p.remaining()), now);
        }
        if let Some(gave_up) = current.wait.gave_up(now) {
            let c = studio.current.take().expect("checked Some above");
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
            return;
        }
        if !current.dressed && figure_meshes(current.sitter, &children, &meshes, &materials, &standards).1 {
            current.dressed = true;
            current.bones = collect_bones(current.sitter, &children, &bone_nodes);
            // On the portrait layer alone, and each character material its own, which the rig lights.
            for d in children.iter_descendants(current.sitter) {
                if meshes.get(d).is_err() {
                    continue;
                }
                let mut entity = commands.entity(d);
                entity.insert(RenderLayers::layer(LAYER));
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
                "portrait: read after {} frames, {} character materials lit",
                current.frames,
                current.materials.len()
            );
            current.read = true;
            let expected_generation = studio.rules_generation;
            let expected_camera = current.camera;
            commands.spawn(ReadbackOnce::texture(current.image.clone())).observe(
                move |mut event: On<ReadbackComplete>, mut studio: ResMut<Studio>, mut commands: Commands| {
                    if studio.rules_generation == expected_generation
                        && studio.current.as_ref().is_some_and(|c| c.camera == expected_camera)
                    {
                        studio.done = Some(std::mem::take(&mut event.data));
                    }
                    commands.entity(event.entity).try_despawn();
                },
            );
        }
        return;
    }
    // Read for this member by [`subject`], which picked the first queued subject present in the scene.
    let Some(Subject {
        member,
        who: (tag, appearance, gender),
        original,
        looks: (file, mut look),
        record,
    }) = subject
    else {
        return;
    };
    if let Some(pos) = studio.queue.iter().position(|&q| q == member) {
        studio.queue.remove(pos);
    }
    if !in_scene(member) {
        // Not in the scene (yet): asked again later.
        studio.asked.remove(&member);
        return;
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
    // The portrait's scene: the game's axes (Z up), far under the level, the figure at its origin turned by the
    // rotation.
    let scene = commands
        .spawn((
            Name::new(format!("portrait scene {tag}")),
            Transform::from_translation(SCENE_AT).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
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
            RenderLayers::layer(LAYER),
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
    let light = commands.spawn((stand_in_light(LAYER), Transform::default(), Rig)).id();
    let handle = gamma_target(&mut images, size, size);
    let [red, green, blue, alpha] = PORTRAIT_CLEAR_COLOR;
    let camera = commands
        .spawn((
            figure_camera(&handle, PORTRAIT_FOV, PORTRAIT_NEAR, PORTRAIT_FAR),
            Camera {
                order: -2,
                clear_color: Color::srgba(red, green, blue, alpha).into(),
                ..default()
            },
            Hdr,
            Transform::default(),
            RenderLayers::layer(LAYER),
            Rig,
        ))
        .id();
    studio.current = Some(Current {
        member,
        paper_source: paper.iter().next().map(|(entity, _)| entity),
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

        let sitter = world.run_system_once(subject).unwrap().expect("the hero sits");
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
        world.resource_mut::<Studio>().current = Some(Current {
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
        world.run_system_once_with(make, None).unwrap();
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
        world.resource_mut::<Studio>().current = Some(Current {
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
            let current = world.resource::<Studio>().current.as_ref();
            current.map(|c| (c.dressed, c.frames, c.textures.contains(&decal.id())))
        };

        // Dressed, its decal still to come: no frame counted.
        world.run_system_once_with(make, None).unwrap();
        assert_eq!(current(world), Some((true, 0, true)));

        // Its decal in, an area texture still to come: the frames count.
        {
            let mut pending = world.resource_mut::<PendingAssets>();
            pending.advance_generation();
            pending.push_test_pending();
        }
        world.run_system_once_with(make, None).unwrap();
        assert_eq!(current(world), Some((true, 1, true)));

        // Waiting on its decal again past the ceiling, the queue having just drained a job: given up.
        world
            .resource_mut::<PendingAssets>()
            .push_test_pending_for(vec![decal.clone()]);
        {
            let began = Instant::now() - (WAIT_MOST + std::time::Duration::from_secs(1));
            let mut wait = Wait::begin(began);
            wait.note(3, began);
            world.resource_mut::<Studio>().current.as_mut().unwrap().wait = wait;
        }
        world.run_system_once_with(make, None).unwrap();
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
            studio.done = Some(vec![1, 2, 3, 4]);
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
        assert!(studio.done.is_none(), "stale GPU readback pixels must be discarded");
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
}
