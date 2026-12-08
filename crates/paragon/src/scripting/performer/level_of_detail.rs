//! The creatures' level of detail bands and the scene's fades.

use crate::scripting::{Draws, rules};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::dialog_participant::SceneBound;
use paragon_core::game::performing::{BandPassAsked, Candidate, ChunkOrigin, LayoutOrigin, LodManager, PassContext};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::sync::Arc;

/// The LodManager's band pass (0x006184E0, tick 0x00619060; DAOLib dev/PARTY.md:529 on), every 1/3 s of game time
/// (0x00B03C10): each creature's 3-D distance from the camera's point to its model, where it is drawn (another area or
/// no model counts 1000; 0x006170F0), the point the area's layout keeps (`[area +0x658]+0x550`, 0x006170B0): in a cut
/// the player's LOD position, not a camera's (0x007D3A10, `Playing::lod_position`; the player has set the layout's
/// +0x580, 0x007E3DFE, so nothing else writes it), and in play the explore camera's focus, not its eye (seen in play,
/// 2026-10-23, Eluvian's frame capture in the camp: in the tactical view Bodahn, 2 m from the hero and 19 m from the
/// eye, kept his level 0 models, and Shale, 13 m from the panned focus and 6 m from the hero, had his level 2 head; its
/// copy is the module update's, after the pass, so the pass reads the previous frame's focus: `ChunkOrigin`,
/// ChunkManager::Update 0x005CA1B0), the band of it (`paragon_core::rendering::lod_band::band_of`: 10 and 29 m, a
/// cutscene 19 and 39), stored on the creature; a change runs UpdateAILevel at once (`set_band`), and the band is the
/// level of detail its models are drawn at (model_lod.rs). The distance (0x006170F0, read 2026-10-23) is x1.5 for a
/// creature under 0.7 of a man's size and x0.5 over 2, the size sqrt((2 PerSpace)^2 + Height^2) of its apr_base row
/// (Height_F for a woman: CAppearance 0x00748A40 and 0x007484A0, by the columns' hashes) over 1.8848; x1.2 for a dead
/// creature that is not the party's. In explore (game mode 0) a creature of LOD class 0, a party member (CCObject
/// +0x240: 2 at construction, 0 when added to the party, 0x00637560, or made a non-party follower,
/// ForScript_AddNonPartyFollower 0x006342E0; 1 when removed, 0x006377E0, or its appearance set,
/// CCCreature::SetAppearance; the active party and the non-party followers taken for the class 0 here), within band 2's
/// outer edge is band 0 whatever its distance (0x00618A90). A placeable is in the pass too (it is scene-controlled,
/// `CCObject::SetSceneControlled` 0x00698E50, as its model loads, `CCPlaceable::LoadModel` 0x00752600, and an inactive
/// object leaves the list, `CCObject::SetActive` 0x00698CD0): its distance is the same 3-D one to its model, a door's
/// x0.5 (the placeable's BaseType +0x638 is 1, 0x00617240), and the pass only shows or hides it
/// (`paragon_core::world::objects::scene::shown_at`); the band an object is put in is used for a creature alone here.
/// Not modelled: the bands' cost cap.
pub(in crate::scripting) fn lod_bands(
    mut commands: Commands,
    object_table: Option<Res<Objects>>,
    mut asked: Option<MessageReader<BandPassAsked>>,
    scene: Option<LodScene>,
    mut bindings: Option<SceneBindings>,
    mut pass: Local<LodPass>,
) {
    if object_table.is_none() {
        return;
    }
    // An ask survives until the next update, even when the mode currently gates the pass.
    if let Some(asked) = asked.as_mut()
        && !asked.is_empty()
    {
        asked.clear();
        pass.asked = true;
    }
    let (Some(scene), Some(bindings)) = (scene, bindings.as_mut()) else {
        return;
    };
    let mode = scene.mode.mode();
    let movie_playing = scene.movies.as_ref().is_some_and(|m| m.playing());
    let update = mode.should_update_lod(movie_playing, scene.interface.loading_lod);
    let focus = scene
        .game_camera
        .as_ref()
        .and_then(|c| c.eye_and_focus())
        .map(|(_, f)| f);
    // The previous frame's focus supplies the pass origin. This frame's copy follows the normal and forced passes.
    let origin = pass.chunk_origin.point().glam().or(focus);
    let copy = focus.filter(|_| matches!(mode, GameMode::Explore | GameMode::Combat));
    let jumped = copy.is_some_and(|f| pass.chunk_origin.copy_focus(f.core(), mode == GameMode::Explore));
    if !update && copy.is_none() {
        return;
    }

    let mut eye = None;
    let mut force = false;
    if update {
        let playing = scene.cut.as_ref().and_then(|c| c.playing.as_ref());
        let dialogue_playing = scene.dialogue.as_ref().is_some_and(|d| d.is_playing());
        let bound = playing.filter(|_| mode == GameMode::Cutscene || (mode == GameMode::Dialog && !dialogue_playing));
        if let Some(cut) = bound {
            if pass.bound.iter().copied().ne(cut.bound_object_ids()) {
                pass.bound = cut.bound_objects();
            }
        } else {
            pass.bound.clear();
        }
        for (entity, id) in &bindings.held {
            if !pass.bound.contains(&id.0) {
                commands.entity(entity).remove::<SceneBound>();
            }
        }
        for &id in &pass.bound {
            if let Some(entity) = bindings.objects.entity(id)
                && !bindings.held.contains(entity)
            {
                commands.entity(entity).insert_if_new(SceneBound);
            }
        }

        // Run a cut's or a dialogue line's first pass to completion after its camera has been placed.
        let cut_now = playing.map(|p| p.name.as_str());
        if cut_now != pass.cut_seen.as_deref() {
            force = cut_now.is_some();
            pass.cut_seen = cut_now.map(str::to_owned);
        }
        let line = scene
            .lod_origin
            .as_ref()
            .and_then(|o| o.0.as_ref())
            .filter(|_| mode == GameMode::Dialog && cut_now.is_none());
        if let Some((file, row, _)) = line {
            if pass.line_seen.as_ref().is_none_or(|s| s.0 != *file || s.1 != *row) {
                force = true;
                pass.line_seen = Some((file.clone(), *row));
            }
        } else {
            pass.line_seen = None;
        }
        eye = scene.cameras.single().ok().map(|camera| {
            let at = match (playing, line, origin) {
                (Some(playing), _, _) => playing.lod_position(),
                (_, Some((.., at)), _) => *at,
                (_, _, Some(origin)) if mode != GameMode::Cutscene => origin,
                _ => crate::coords::to_game(camera.translation),
            };
            at.core()
        });
    }
    if eye.is_none() && !jumped {
        if let Some(copied) = copy {
            bindings.origin.set_if_neq(LayoutOrigin(Some(copied.core())));
        }
        return;
    }
    let shown = Arc::make_mut(&mut pass.shown);
    shown.clear();
    // The figure can move independently of its object while a cut plays.
    shown.extend(scene.figures.iter().filter_map(|(draws, tree, at)| {
        let id = draws.id_in(&scene.ids)?;
        Some((id, (tree.map(|t| (t.appearance, t.gender)), at.translation)))
    }));
    let update = LodUpdate {
        asked: std::mem::take(&mut pass.asked),
        shown: Arc::clone(&pass.shown),
        install: scene.install.0.clone(),
        eye,
        force,
        copied: copy.map(ToCore::core),
        jumped,
        context: PassContext {
            explore: mode == GameMode::Explore,
            cutscene: mode == GameMode::Cutscene,
            dt: scene.real.delta_secs(),
            game_dt: scene.time.delta_secs(),
        },
    };
    commands.queue(move |world: &mut World| {
        world.init_resource::<BandClassifier>();
        world.resource_scope(|world, mut classifier: Mut<BandClassifier>| classifier.apply(world, update));
    });
}

type ShownFigure = (Option<(i32, i32)>, Vec3);

#[derive(Default)]
pub(in crate::scripting) struct LodPass {
    asked: bool,
    bound: Vec<u32>,
    chunk_origin: ChunkOrigin,
    cut_seen: Option<String>,
    line_seen: Option<(String, u32)>,
    shown: Arc<HashMap<u32, ShownFigure>>,
}

#[derive(Resource, Default)]
struct BandClassifier {
    manager: LodManager,
    sizes: HashMap<(i32, i32, Option<u32>), f32>,
}

struct LodUpdate {
    asked: bool,
    shown: Arc<HashMap<u32, ShownFigure>>,
    install: Arc<paragon_assets::Index>,
    eye: Option<paragon_core::math::Vec3>,
    force: bool,
    copied: Option<paragon_core::math::Vec3>,
    jumped: bool,
    context: PassContext,
}

impl BandClassifier {
    fn apply(&mut self, world: &mut World, update: LodUpdate) {
        if update.asked {
            self.manager.ask();
        }
        // Applying a band updates the AI level and can reapply an object's effects. Keep those mutations in core.
        let manager = &mut self.manager;
        let shown = &update.shown;
        let sizes = &mut self.sizes;
        let install = &update.install;
        let cx = update.context;
        let began_at = std::time::Instant::now();
        let mut clock = || began_at.elapsed().as_millis() as u64;
        // `RebuildBands` over the list of scene-controlled objects (0x00618DC0): each creature's and placeable's
        // `BandDistance` from the point `eye` (`UpdateOrigin` 0x006170B0) and LOD class (+0x240, `ModelState::lod_class`: 0
        // for the party and the non-party followers, 1 once removed from either or given an appearance, the constructor's 2
        // else).
        let mut gather = |w: &paragon_core::world::World, eye: paragon_core::math::Vec3| -> Vec<Candidate> {
            let mut list = Vec::new();
            // A placeable with no model drawn is not in the list (it is scene-controlled as its model loads), nor is an
            // inactive object, so the pass gives it no band and no AI level change while it is inactive.
            for (id, entity) in w.ecs().resource::<Objects>().iter() {
                let (Some(object), Some(model), Some(activity)) = (
                    w.ecs().get::<Object>(entity),
                    w.ecs().get::<ModelState>(entity),
                    w.ecs().get::<Activity>(entity),
                ) else {
                    continue;
                };
                let creature = object.kind == ObjectType::Creature;
                if !(creature || object.kind == ObjectType::Placeable && shown.contains_key(&id)) || !activity.active {
                    continue;
                }
                let (look, position) = shown
                    .get(&id)
                    .map_or((None, None), |(look, at)| (*look, Some(at.core())));
                // The creature's size, of its appearance's row and the height its sizing stored (core's
                // `appearance::height`); the placeable's door, of its BaseType byte (+0x638).
                let size = match look {
                    Some((appearance, gender)) if creature => {
                        let stored = w.creature(id).and_then(|c| c.appearance_height);
                        *sizes
                            .entry((appearance, gender, stored.map(f32::to_bits)))
                            .or_insert_with(|| {
                                crate::world::level::appearance_size(install, appearance, gender, stored)
                            })
                    }
                    _ => 0.0,
                };
                let door = paragon_core::world::objects::door::is_door(w, None, id);
                list.push(Candidate {
                    id,
                    distance: paragon_core::game::performing::band_distance(w, id, eye, position, size, door),
                    class: usize::try_from(model.lod_class).unwrap_or(0),
                });
            }
            list
        };
        // A due pass's point (`UpdateOrigin` 0x006170B0): the layout's, written below before each update; none, and no
        // rebuild, with no controlled creature's area or no layout point.
        let mut from_origin =
            |w: &paragon_core::world::World| paragon_core::game::performing::update_origin(w).map(|eye| gather(w, eye));
        if let Some(eye) = update.eye {
            world.resource_mut::<LayoutOrigin>().set_if_neq(LayoutOrigin(Some(eye)));
        }
        let rules = rules::rules_mut(world);
        if update.eye.is_some() {
            crate::scripting::install_data::with_install_data(rules, install, |f| {
                manager.update(&mut f.game, cx.game_dt, cx, &mut from_origin, 0, &mut clock);
                if update.force {
                    manager.update(&mut f.game, 1000.0, cx, &mut from_origin, 0, &mut clock);
                }
            });
        }
        if let Some(copied) = update.copied {
            rules
                .ecs_mut()
                .resource_mut::<LayoutOrigin>()
                .set_if_neq(LayoutOrigin(Some(copied)));
        }
        if update.jumped {
            crate::scripting::install_data::with_install_data(rules, install, |f| {
                manager.update(
                    &mut f.game,
                    1000.0,
                    cx,
                    &mut from_origin,
                    ChunkOrigin::JUMP_BUDGET_MS,
                    &mut clock,
                );
            });
        }
    }
}

/// The fades of the scene's objects each frame (`CCObject::UpdateFade` 0x00695A90, from the client AI master's update,
/// paused or not): an object the band pass hid leaves the scene when its half second is over. The render clock's, not
/// the game's (`paragon_core::world::objects::scene::tick_scene`).
pub(in crate::scripting) fn scene_fades(
    mut commands: Commands,
    object_table: Option<Res<Objects>>,
    time: Option<Res<Time>>,
    real: Option<Res<Time<Real>>>,
) {
    let (Some(_), Some(time), Some(real)) = (object_table, time, real) else {
        return;
    };
    let (game_dt, dt) = (time.delta_secs(), real.delta_secs());
    // Core steps the fades and keeps the client list in registration order.
    commands.queue(move |world: &mut World| {
        paragon_core::world::objects::scene::tick_scene(rules::rules_mut(world), dt, game_dt);
    });
}

#[derive(SystemParam)]
pub(in crate::scripting) struct SceneBindings<'w, 's> {
    objects: Res<'w, Objects>,
    held: Query<'w, 's, (Entity, &'static ObjectId), With<SceneBound>>,
    origin: ResMut<'w, LayoutOrigin>,
}

/// What the band pass reads of the app: the clocks, the install, the cameras, the cut and the conversation playing, the
/// movies, and each drawn figure's look and place.
#[derive(SystemParam)]
pub(in crate::scripting) struct LodScene<'w, 's> {
    mode: Res<'w, GameModeController>,
    interface: Res<'w, Interface>,
    time: Res<'w, Time>,
    real: Res<'w, Time<Real>>,
    install: Res<'w, crate::world::level::Install>,
    game_camera: Option<Res<'w, crate::camera::GameCamera>>,
    cut: Option<Res<'w, crate::conversation::cutscene::Cutscenes>>,
    dialogue: Option<Res<'w, crate::conversation::dialogue::open_conversation::Dialogue>>,
    lod_origin: Option<Res<'w, crate::conversation::line_camera::LodOrigin>>,
    cameras: Query<'w, 's, &'static Transform, With<crate::render::render_path::PathCamera>>,
    figures: Query<
        'w,
        's,
        (
            &'static Draws,
            Option<&'static crate::world::level::ClipTree>,
            &'static Transform,
        ),
    >,
    /// The ids of the objects the figures draw.
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    movies: Option<Res<'w, crate::ui::video::Movies>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::update_gate::UpdateGateSet;
    use paragon_core::world::objects::scene::{draw_alpha, set_visibility_target};
    use std::time::Duration;

    #[test]
    fn client_gate_sees_fades_advanced_in_the_same_pass() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        let object = {
            let w = rules::rules_mut(app.world_mut());
            let p = w.add(
                ObjectType::Placeable,
                "fade",
                "",
                w.module(),
                paragon_core::math::Vec3::ZERO,
            );
            set_visibility_target(w, p, false);
            p
        };
        let mut real = Time::<Real>::default();
        real.advance_by(Duration::from_millis(100));
        app.insert_resource(real).init_resource::<Time>().add_systems(
            Update,
            (
                scene_fades.before(UpdateGateSet),
                (move |world: &World| {
                    let alpha = draw_alpha(rules::rules(world), object);
                    assert!((alpha - 0.8).abs() < f32::EPSILON, "alpha at the gate: {alpha}");
                })
                .in_set(UpdateGateSet),
            ),
        );
        app.update();
    }
}
