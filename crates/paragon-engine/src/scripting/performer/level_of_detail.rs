//! The creatures' level of detail bands and the scene's fades.

use crate::scripting::{Draws, rules};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::dialog_participant::SceneBound;
use paragon_core::game::party::PartyData;
use paragon_core::game::performing::{BandPassAsked, Candidate, ChunkOrigin, LayoutOrigin, LodManager, PassContext};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::resources::VisibleOrder;
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::sync::Arc;

/// The LodManager's band pass (0x006184E0, tick 0x00619060; DAOLib dev/PARTY.md:529 on), every 1/3 s (0x00B03C10) of
/// the frame clock (`GameMode::Update` 0x00694640 hands `LodManager::Update` the step `FrameUpdate` 0x005D7560 read of
/// the frame timer, which no pause stops and no time scale stretches, so the pass goes on while the game is paused
/// and in the GUI mode, `GameModeGUI::Update` 0x00717FA0 calling the same): each creature's 3-D distance from the camera's point to its model, where it is drawn (another area or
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
/// Bumped on every level teardown (`despawn_level`) so [`lod_bands`] and [`apply_bands`] discard any stale
/// previous-area `ChunkOrigin`, scene-bound set, and `LodManager` queues/tallies before classifying the new area.
#[derive(Resource, Default)]
pub(crate) struct LodResetGeneration(u64);

/// Marks the LOD band pass and classifier to reset their area-scoped state on the next update.
pub(crate) fn reset_lod_state(world: &mut World) {
    let mut generation = world.get_resource_or_init::<LodResetGeneration>();
    generation.0 = generation.0.wrapping_add(1);
}

pub(in crate::scripting) fn lod_bands(
    mut commands: Commands,
    object_table: Option<Res<Objects>>,
    mut asked: Option<MessageReader<BandPassAsked>>,
    reset_gen: Option<Res<LodResetGeneration>>,
    scene: Option<LodScene>,
    mut bindings: Option<SceneBindings>,
    mut pass: Local<LodPass>,
) {
    let generation = reset_gen.map_or(0, |g| g.0);
    if pass.generation != generation {
        pass.reset_for_area(generation);
    }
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
        generation,
        asked: std::mem::take(&mut pass.asked),
        shown: Arc::clone(&pass.shown),
        install: scene.install.0.clone(),
        eye,
        force,
        copied: copy.map(ToCore::core),
        jumped,
        context: pass_context(mode, scene.real.delta_secs(), scene.frame.delta_secs()),
    };
    commands.run_system_cached_with(apply_bands, update);
}

/// What a band pass of this frame is handed: the mode's band rules, the render clock's step `real` for the fades it
/// starts, and for the time between passes (`game_dt`, `LodManager::Update`'s argument) the frame clock's step
/// `frame`, as `GameMode::Update` (0x00694640) passes its own `dt` on.
fn pass_context(mode: GameMode, real: f32, frame: f32) -> PassContext {
    PassContext {
        explore: mode == GameMode::Explore,
        cutscene: mode == GameMode::Cutscene,
        dt: real,
        game_dt: frame,
    }
}

type ShownFigure = (Option<(i32, i32)>, Vec3);

#[derive(Default)]
pub(in crate::scripting) struct LodPass {
    generation: u64,
    asked: bool,
    bound: Vec<u32>,
    chunk_origin: ChunkOrigin,
    cut_seen: Option<String>,
    line_seen: Option<(String, u32)>,
    shown: Arc<HashMap<u32, ShownFigure>>,
}

impl LodPass {
    fn reset_for_area(&mut self, generation: u64) {
        self.generation = generation;
        self.asked = true;
        self.bound.clear();
        self.chunk_origin = ChunkOrigin::default();
        self.cut_seen = None;
        self.line_seen = None;
    }
}

#[derive(Default)]
struct BandClassifier {
    generation: u64,
    manager: LodManager,
    sizes: HashMap<(i32, i32, Option<u32>), f32>,
}

struct LodUpdate {
    generation: u64,
    asked: bool,
    shown: Arc<HashMap<u32, ShownFigure>>,
    install: Arc<paragon_assets::Index>,
    eye: Option<paragon_core::math::Vec3>,
    force: bool,
    copied: Option<paragon_core::math::Vec3>,
    jumped: bool,
    context: PassContext,
}

// Applying a band updates the AI level and can reapply an object's effects through core's game API.
fn apply_bands(In(update): In<LodUpdate>, world: &mut World, mut classifier: Local<BandClassifier>) {
    if classifier.generation != update.generation {
        classifier.generation = update.generation;
        classifier.manager = LodManager::default();
    }
    let BandClassifier { manager, sizes, .. } = &mut *classifier;
    if update.asked {
        manager.ask();
    }
    let shown = &update.shown;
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
            // The exe's active test (0x00699FA0): the active byte set and no deactivation pending, so an object a move
            // deactivates at its end is out of the pass from the move's start.
            if !(creature || object.kind == ObjectType::Placeable && shown.contains_key(&id)) || !activity.is_active() {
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
                        .or_insert_with(|| crate::world::level::appearance_size(install, appearance, gender, stored))
                }
                _ => 0.0,
            };
            let door = paragon_core::world::objects::door::is_door(w, &paragon_core::game::NO_TABLES, id);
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
        crate::scripting::install_data::with_install_data(rules::rules_mut(world), install, |f| {
            manager.update(&mut f.game, cx.game_dt, cx, &mut from_origin, 0, &mut clock);
            if update.force {
                manager.update(&mut f.game, 1000.0, cx, &mut from_origin, 0, &mut clock);
            }
        });
    }
    if let Some(copied) = update.copied {
        world
            .resource_mut::<LayoutOrigin>()
            .set_if_neq(LayoutOrigin(Some(copied)));
    }
    if update.jumped {
        crate::scripting::install_data::with_install_data(rules::rules_mut(world), install, |f| {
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

/// The fades of the scene's objects each frame (`CCObject::UpdateFade` 0x00695A90, from the client AI master's update,
/// paused or not): an object the band pass hid leaves the scene when its half second is over. The render clock's, not
/// the game's (`paragon_core::world::objects::scene::tick_scene`). The fade that takes an object off the client
/// master's list also resets its visual state in the same call (`ResetVisualState` 0x00696F50, right after
/// `UnregisterObject` at the fade's end): its effects' visuals are stopped and the pictures held against it removed
/// at once (core's `reset_visual_state`), queued here on the world and so done before the client pass takes its turns.
pub(in crate::scripting) fn scene_fades(
    mut commands: Commands,
    party: Option<Res<PartyData>>,
    objects: Option<Res<Objects>>,
    real: Option<Res<Time<Real>>>,
    existing: Query<(), With<Object>>,
    mut models: Query<(&ObjectId, Option<&Object>, &mut ModelState)>,
    visible: Option<ResMut<VisibleOrder>>,
    mut client: Option<ResMut<crate::creature::update_gate::ClientAiMaster>>,
    mut standalone: Local<Vec<u32>>,
) {
    let (Some(party), Some(objects), Some(real), Some(mut visible)) = (party, objects, real, visible) else {
        return;
    };
    let controlled = paragon_core::game::party::selection::controlled(&party);
    let nobody_controlled = objects.entity(controlled).is_none_or(|e| !existing.contains(e));
    // The client pass takes this frame's turns in the original order, then flushes the removals.
    let defer = client.is_some();
    let unlisted = client.as_deref_mut().map_or(&mut *standalone, |c| &mut c.removals);
    paragon_core::world::objects::scene::step_scene_fades(
        models.iter_mut(),
        nobody_controlled,
        real.delta_secs(),
        unlisted,
    );
    if !unlisted.is_empty() {
        let faded_out = unlisted.clone();
        commands.queue(move |world: &mut World| {
            let rules = rules::rules_mut(world);
            for id in faded_out {
                paragon_core::world::objects::scene::reset_visual_state(rules, id);
            }
        });
    }
    if !defer && !unlisted.is_empty() {
        paragon_core::world::objects::scene::apply_visible_changes(&mut visible, unlisted);
    }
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
    frame: Res<'w, Time<crate::frame::Frame>>,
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

    /// GameModeController::Update (0x00641F90) skips ClientAIMaster::Update (0x0064A2D0)
    /// entirely in PartyPicker, including CCObject::UpdateFade (0x00695A90).
    #[test]
    fn ecs_proof_party_picker_skips_client_fades() {
        use crate::scripting::world_pass::{ClientPass, ClientProjectiles, FrameSwitched, world_frame};
        use paragon_core::gui::GameMode;

        let mut made = paragon_core::world::World::default();
        let id = made.add(
            ObjectType::Placeable,
            "fade",
            "",
            made.module(),
            paragon_core::math::Vec3::ZERO,
        );
        set_visibility_target(&mut made, id, false);
        made.set_game_mode(GameMode::PartyPicker, false);
        made.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        assert_eq!(made.game_mode_controller().mode(), GameMode::PartyPicker);
        assert_eq!(draw_alpha(&made, id), 1.0);
        let mut real = Time::<Real>::default();
        real.advance_by(Duration::from_millis(100));
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("ecs-proof"), None, None).unwrap();
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        app.insert_resource(real)
            .init_resource::<Time>()
            .init_resource::<Time<crate::frame::Frame>>()
            .init_resource::<crate::scripting::ScriptCache>()
            .insert_resource(crate::world::level::Install(index.into()))
            .init_schedule(FrameSwitched)
            .init_schedule(ClientProjectiles)
            .add_systems(ClientPass, scene_fades)
            .add_systems(Update, world_frame);
        app.update();
        let world = rules::rules(app.world());
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
        assert_eq!(draw_alpha(world, id), 1.0);
    }

    #[test]
    fn a_creature_gets_its_last_client_turn_when_the_fade_unregisters_it() {
        use crate::creature::update_gate::{ClientAiMaster, gate};
        use paragon_core::game::{Game, party::selection::set_selection};
        use paragon_core::math::Vec3;
        use paragon_core::world::objects::scene::set_visible;

        let mut made = paragon_core::world::World::default();
        let area = made.add(ObjectType::Area, "a", "a", made.module(), Vec3::ZERO);
        let hero = made.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        set_selection(&mut made, hero, false);
        let id = made.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        made.model_state_mut(id).unwrap().shown_automatic = false;
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
        let mut real = Time::<Real>::default();
        real.advance_by(Duration::from_millis(250));
        app.init_resource::<ClientAiMaster>()
            .init_resource::<Time>()
            .insert_resource(real)
            .add_systems(Update, (scene_fades, gate).chain());
        app.update();

        // SetVisible takes the first fade step. The next reaches zero but leaves the walker listed.
        let world = rules::rules_mut(app.world_mut());
        set_visible(&mut Game::bare(world), id, false, 0.25);
        world.clock_mut().now += 0.25;
        app.update();
        let world = rules::rules(app.world());
        assert_eq!(draw_alpha(world, id), 0.0);
        assert!(world.visible_order().contains(&id));
        assert!(app.world().resource::<ClientAiMaster>().turns.is_empty());

        // The throttle reaches its half-second gap on the very turn that takes the walker off the list.
        rules::rules_mut(app.world_mut()).clock_mut().now += 0.25;
        app.update();
        assert!(!rules::rules(app.world()).visible_order().contains(&id));
        assert_eq!(app.world().resource::<ClientAiMaster>().turns, [(drawing, id, 0.5)]);
        rules::rules_mut(app.world_mut()).clock_mut().now += 0.5;
        app.update();
        assert!(app.world().resource::<ClientAiMaster>().turns.is_empty());
    }

    /// When a hidden object's fade ends and takes it off the client master's list, the fade shall in that frame have
    /// the pictures held against the object removed at once, exactly once. [CCObject::UpdateFade 0x00695A90:
    /// `UnregisterObject`, then `ResetVisualState` 0x00696F50 -> `RemoveVisualEffects` 0x006978C0]
    #[test]
    fn a_fade_that_unregisters_an_object_resets_its_visual_state() {
        use paragon_core::game::effects::visuals::VisualOrder;
        use paragon_core::game::{Game, party::selection::set_selection};
        use paragon_core::math::Vec3;
        use paragon_core::world::objects::scene::set_visible;

        /// Fixture: the render clock's step of each frame, half the fade's first step so two frames end it.
        const FRAME: Duration = Duration::from_millis(250);

        let mut made = paragon_core::world::World::default();
        let area = made.add(ObjectType::Area, "a", "a", made.module(), Vec3::ZERO);
        let hero = made.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        set_selection(&mut made, hero, false);
        let id = made.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        made.model_state_mut(id).unwrap().shown_automatic = false;
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        let mut real = Time::<Real>::default();
        real.advance_by(FRAME);
        app.init_resource::<Time>()
            .insert_resource(real)
            .add_systems(Update, scene_fades);
        app.update();
        let removals_told = |app: &App| {
            rules::rules(app.world())
                .told_iter::<VisualOrder>()
                .filter(|order| matches!(order, VisualOrder::Removal(r) if r.object == id && !r.gracefully))
                .count()
        };

        // SetVisible takes the first fade step; the next frame reaches zero and leaves the object listed.
        set_visible(
            &mut Game::bare(rules::rules_mut(app.world_mut())),
            id,
            false,
            FRAME.as_secs_f32(),
        );
        app.update();
        assert!(rules::rules(app.world()).visible_order().contains(&id));
        assert_eq!(removals_told(&app), 0, "nothing is reset while the object is listed");

        app.update();
        assert!(!rules::rules(app.world()).visible_order().contains(&id));
        assert_eq!(removals_told(&app), 1, "reset in the frame the fade unregisters it");

        app.update();
        assert_eq!(removals_told(&app), 1, "a fade that has ended resets nothing more");
    }

    /// When a band pass is due, the time between passes shall be counted in the frame clock's step, whatever the
    /// game's clock did in the frame (a pause leaves it 0), and the fades it starts in the render clock's.
    /// [GameMode::Update 0x00694640 -> LodManager::Update 0x00619060 with FrameUpdate's `dt`, 0x005D7560]
    #[test]
    fn a_band_pass_counts_its_interval_in_the_frame_clocks_step() {
        /// Fixture: the two clocks' steps of a frame, unlike each other.
        const REAL: f32 = 0.016;
        const FRAME: f32 = 0.033;

        let paused = pass_context(GameMode::Gui, REAL, FRAME);
        assert_eq!((paused.game_dt, paused.dt), (FRAME, REAL));
        assert!(!paused.explore && !paused.cutscene);
        assert!(pass_context(GameMode::Explore, REAL, FRAME).explore);
        assert!(pass_context(GameMode::Cutscene, REAL, FRAME).cutscene);
    }

    #[test]
    fn client_gate_sees_fades_advanced_in_the_same_pass() {
        let mut made = paragon_core::world::World::default();
        let object = made.add(
            ObjectType::Placeable,
            "fade",
            "",
            made.module(),
            paragon_core::math::Vec3::ZERO,
        );
        set_visibility_target(&mut made, object, false);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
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

    /// `reset_lod_state` (called by `despawn_level`) must advance `LodResetGeneration` and wipe previous-area
    /// `ChunkOrigin`, scene-bound actors, and seen cutscenes so a new area never classifies creatures from the
    /// prior area's camera focus.
    #[test]
    fn reset_lod_state_clears_previous_area_chunk_origin_and_asks_fresh_pass() {
        let mut world = World::new();
        let mut pass = LodPass::default();
        pass.chunk_origin
            .copy_focus(paragon_core::math::Vec3::new(236.0, 396.0, 0.76), true);
        pass.bound.push(42);
        pass.cut_seen = Some("old_cut".into());
        pass.line_seen = Some(("old.dlg".into(), 7));
        assert!(pass.chunk_origin.point().is_some());

        reset_lod_state(&mut world);
        let generation = world.resource::<LodResetGeneration>().0;
        assert_ne!(generation, pass.generation);
        pass.reset_for_area(generation);

        assert_eq!(pass.generation, generation);
        assert!(pass.asked, "fresh area must request an immediate band pass");
        assert!(
            pass.chunk_origin.point().is_none(),
            "stale previous-area origin cleared"
        );
        assert!(pass.bound.is_empty());
        assert!(pass.cut_seen.is_none());
        assert!(pass.line_seen.is_none());
    }
}
