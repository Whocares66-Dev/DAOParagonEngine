//! The creatures' level of detail bands and the scene's fades.

use crate::scripting::{Draws, rules};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::gui::GameMode;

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
    world: &mut World,
    asked: &mut SystemState<MessageReader<paragon_core::game::performing::BandPassAsked>>,
    scene: &mut SystemState<LodScene>,
    mut timing: Local<(
        paragon_core::game::performing::LodManager,
        paragon_core::game::performing::ChunkOrigin,
    )>,
    mut sizes: Local<HashMap<(i32, i32, Option<u32>), f32>>,
    mut cut_seen: Local<Option<String>>,
    mut line_seen: Local<Option<(String, u32)>>,
) {
    use paragon_core::game::performing::{Candidate, ChunkOrigin, PassContext};

    if !rules::has_rules(world) {
        return;
    }
    let (manager, chunk_origin) = &mut *timing;
    // An activation, a party join or a mode's entry asks for the pass at once (the exe's timer written -1), read each
    // frame whatever the pass does after: the -1 waits in the countdown for its next update, as the exe's timer does.
    if let Ok(mut asked) = asked.get_mut(world)
        && !asked.is_empty()
    {
        asked.clear();
        manager.ask();
    }
    // What the pass reads of the app, taken before the rules run over the whole world (exclusive: the band pass and the
    // origin's copy are core's over every scene-controlled object).
    let Ok(LodScene {
        time,
        real,
        install,
        game_camera,
        cut,
        dialogue,
        lod_origin,
        cameras,
        figures,
        ids,
        movies,
    }) = scene.get(world)
    else {
        return;
    };
    let install = install.0.clone();
    let movie_playing = movies.as_ref().is_some_and(|m| m.playing());
    let focus = game_camera.as_ref().and_then(|c| c.eye_and_focus()).map(|(_, f)| f);
    let (dt, game_dt) = (real.delta_secs(), time.delta_secs());
    // The cut playing: its name, its LOD position and the objects its player has bound.
    let playing = cut
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .map(|p| (p.name.clone(), p.lod_position(), p.bound_objects()));
    let dialogue_playing = dialogue.as_ref().is_some_and(|d| d.is_playing());
    let lod_origin = lod_origin.as_ref().and_then(|o| o.0.clone());
    let camera = cameras.single().ok().map(|c| c.translation);
    // Each drawn creature's look and its model's place: where it is drawn, which a cut moves while the object's own
    // position stays where the cut found it (#345: Gorim, his object 10 m off at the conversation's start, drew his
    // level 2 armour in close shots).
    let shown: HashMap<u32, (Option<(i32, i32)>, Vec3)> = figures
        .iter()
        .filter_map(|(draws, tree, at)| {
            let id = ids.get(draws.0).ok()?.0;
            Some((id, (tree.map(|t| (t.appearance, t.gender)), at.translation)))
        })
        .collect();
    let world = rules::rules_mut(world);
    // `GameMode::Update` (0x00694640, 0x0069465D) runs `LodManager::Update` only when the mode's slot 0x44 says so; its
    // timer takes no time while it does not (it advances inside the update).
    let mode = world.game_mode_controller().mode();
    // The pass's point is the ChunkManager's +0x550 as the previous frame's module update left it (`ChunkOrigin`): this
    // frame's camera has set the focus already (slot 0x58), the copy comes after the pass (CCModule::Update, last,
    // below). Before any copy the focus itself stands in.
    let origin = chunk_origin.point().glam().or(focus);
    let cutscene = mode == GameMode::Cutscene;
    let cx = PassContext {
        explore: mode == GameMode::Explore,
        cutscene,
        dt,
        game_dt,
    };
    // The tick count `ClassifyDistancesTimed` reads (`GetTickCount` 0x00618F89): real milliseconds.
    let began_at = std::time::Instant::now();
    let mut clock = || began_at.elapsed().as_millis() as u64;
    // `RebuildBands` over the list of scene-controlled objects (0x00618DC0): each creature's and placeable's
    // `BandDistance` from the point `eye` (`UpdateOrigin` 0x006170B0) and LOD class (+0x240, `ModelState::lod_class`: 0
    // for the party and the non-party followers, 1 once removed from either or given an appearance, the constructor's 2
    // else).
    let mut gather = |w: &paragon_core::world::World, eye: Vec3| -> Vec<Candidate> {
        let mut list = Vec::new();
        // A placeable with no model drawn is not in the list (it is scene-controlled as its model loads), nor is an
        // inactive object, so the pass gives it no band and no AI level change while it is inactive.
        for id in paragon_core::world::objects::scene::scene_controlled_list(w, |id| shown.contains_key(&id)) {
            let (Some(o), Some(m)) = (w.get(id), w.model_state(id)) else {
                continue;
            };
            let creature = o.kind == paragon_core::world::state::object::ObjectType::Creature;
            let (look, model) = shown
                .get(&id)
                .map_or((None, None), |(look, at)| (*look, Some(at.core())));
            // The creature's size, of its appearance's row and the height its sizing stored (core's
            // `appearance::height`); the placeable's door, of its BaseType byte (+0x638).
            let size = match look {
                Some((appearance, gender)) if creature => {
                    let stored = w.creature(id).and_then(|c| c.appearance_height);
                    *sizes
                        .entry((appearance, gender, stored.map(f32::to_bits)))
                        .or_insert_with(|| crate::world::level::appearance_size(&install, appearance, gender, stored))
                }
                _ => 0.0,
            };
            let door = paragon_core::world::objects::door::is_door(w, None, id);
            list.push(Candidate {
                id,
                distance: paragon_core::game::performing::band_distance(w, id, eye.core(), model, size, door),
                class: usize::try_from(m.lod_class).unwrap_or(0),
            });
        }
        list
    };
    // A due pass's point (`UpdateOrigin` 0x006170B0): the layout's, written below before each update; none, and no
    // rebuild, with no controlled creature's area or no layout point.
    let mut from_origin = |w: &paragon_core::world::World| {
        paragon_core::game::performing::update_origin(w).map(|eye| gather(w, eye.glam()))
    };
    'frame: {
        if !world.should_update_lod(movie_playing) {
            break 'frame;
        }
        // The objects `IsObjectInDialogOrCutscene` (0x005D5600) answers for, which the pass leaves as they are: in
        // dialogue mode with no conversation open the player's bound objects (with one open the answer is its
        // participant list's alone, `World::frozen`, which `World::is_participant` reads itself, 0x0068CC30); in a
        // cutscene the player's bound objects (`GameModeCutscene::HasActor`).
        let bound: &[u32] = match (mode, &playing) {
            (GameMode::Dialog, _) if dialogue_playing => &[],
            (GameMode::Dialog | GameMode::Cutscene, Some(p)) => &p.2,
            _ => &[],
        };
        world.set_scene_bound(bound);
        // A cut's start runs the pass at once from its own LOD origin, as it binds (0x007D3A10 at 0x007E3EE4, then
        // LodManager::Update with 1000 s), so its first frame isn't drawn at the bands the explore camera left.
        let cut_now = playing.as_ref().map(|p| p.0.as_str());
        let began = cut_now.is_some() && cut_now != cut_seen.as_deref();
        if cut_now != cut_seen.as_deref() {
            *cut_seen = cut_now.map(str::to_owned);
        }
        // A no-cut line's origin is the dialogue camera, placed for that line (`LodOrigin`); the line's first pass runs
        // to its end at once (ShowLine 0x0068E250), once the camera is placed for it.
        let line_origin = lod_origin
            .as_ref()
            .filter(|_| mode == GameMode::Dialog && cut_now.is_none());
        let line_began =
            line_origin.is_some_and(|(file, line, _)| line_seen.as_ref().is_none_or(|s| s.0 != *file || s.1 != *line));
        if let Some((file, line, _)) = line_origin {
            if line_began {
                *line_seen = Some((file.clone(), *line));
            }
        } else {
            *line_seen = None;
        }
        let Some(camera) = camera else { break 'frame };
        let eye = match (playing.as_ref(), origin) {
            (Some(playing), _) => playing.1,
            (None, _) if line_origin.is_some() => line_origin.map_or(Vec3::ZERO, |(.., at)| *at),
            (None, Some(origin)) if !cutscene => origin,
            _ => crate::coords::to_game(camera),
        };
        // The layout's +0x550 (`LodManager::UpdateOrigin` 0x006170B0 reads it): a conversation camera's place
        // (0x0068D4B0) or a cutscene's LOD position (0x007D3A10), else the focus the module's update copied
        // (`ChunkManager::Update` 0x005CA1B0). `IsObjectNearCameraFocus` (0x007C4AE0) reads it from
        // `World::layout_origin`.
        *world.layout_origin_mut() = Some(eye.core());
        // The frame's own call, then the cut's and the line's with a thousand seconds (always due), over a game with
        // the install's tables: an object the pass shows has its effects applied again inside the call (`SetVisible`
        // 0x0069A950).
        crate::scripting::install_data::with_install_data(world, &install, |f| {
            manager.update(&mut f.game, game_dt, cx, &mut from_origin, 0, &mut clock);
            if began || line_began {
                manager.update(&mut f.game, 1000.0, cx, &mut from_origin, 0, &mut clock);
            }
        });
    }
    // `CCModule::Update` (0x006946D0), last: `ChunkManager::Update` 0x005CA1B0 copies the focus the camera set into the
    // origin, in explore and combat (a conversation's camera and a cut's LOD position are written by their own, and the
    // controller's focus is unchanged then), whatever the gate above said. A jump of the viewer in explore forces one
    // pass from the new point, its classification under a 1 ms budget (see `ChunkOrigin::copy_focus`).
    if matches!(mode, GameMode::Explore | GameMode::Combat)
        && let Some(f) = focus
        && {
            let jumped = chunk_origin.copy_focus(f.core(), mode == GameMode::Explore);
            *world.layout_origin_mut() = chunk_origin.point();
            jumped
        }
    {
        crate::scripting::install_data::with_install_data(world, &install, |f| {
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
/// the game's (`paragon_core::world::objects::scene::tick_scene`).
/// Exclusive, in the client pass: the fade is core's over every object of the scene.
pub(in crate::scripting) fn scene_fades(world: &mut World) {
    let (Some(game), Some(real)) = (
        world.get_resource::<Time>().map(Time::delta_secs),
        world.get_resource::<Time<Real>>().map(Time::delta_secs),
    ) else {
        return;
    };
    if !rules::has_rules(world) {
        return;
    }
    paragon_core::world::objects::scene::tick_scene(rules::rules_mut(world), real, game);
}

/// What the band pass reads of the app: the clocks, the install, the cameras, the cut and the conversation playing, the
/// movies, and each drawn figure's look and place.
#[derive(SystemParam)]
pub(in crate::scripting) struct LodScene<'w, 's> {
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
