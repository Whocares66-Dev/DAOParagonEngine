//! Updates pushed to individual movies and results published after playback.

use super::Kept;
use crate::ui::gui::SharedTree;
use crate::ui::gui::movies::{GUI_MOVIE_CURSOR, Movies};
use bevy::ecs::system::InRef;
use bevy::prelude::*;
use paragon_gui::player::{ExternalValue, Gui};

pub(super) fn deliver(
    name: &str,
    loaded_stem: &str,
    started: bool,
    gui: &mut Gui,
    tree: &SharedTree,
    map_batch: &mut (u64, u64),
    suppress_pause_indicator: bool,
) {
    // Other Campaigns and the credits picker are both ModuleList in startmenu2.gfx.
    // Let Escape use their Back button. Calling Back on MainMenu would restart the title animation.
    if name == "startmenu2"
        && std::mem::take(&mut tree.lock().start_menu_back)
        && matches!(gui.get_variable("SceneManager.sm_sCurrentSceneName"), ExternalValue::String(page) if page == "ModuleList")
    {
        gui.invoke("StartMenu", "Back", &[]);
    }
    // The conversation movie is told when a line's voice ends (`Conversation.OnNPCLineFinished`, the engine's
    // call from the dialogue mode): with subtitles at 0 it shows a voiced line's text, if replies are to come,
    // 5 s after.
    if name == paragon_core::gui::views::CONVERSATION_MOVIE {
        let over = tree.lock().conversation.as_ref().is_some_and(|c| c.voice_over);
        // The exe invokes `Conversation.OnNPCLineFinished` every frame while voice is over (0x0068DDD0 ->
        // 0x0068CC60), where `Conversation.as` returns immediately when `Conversation.m_bDoCallback == false`.
        // Pre-checking `m_bDoCallback` via read-only `get_variable` avoids setting `Gui::dirty` and forcing
        // redundant full-stage re-renders once the callback has already run (or when subtitles are enabled).
        if over
            && let Some(call) = paragon_core::gui::views::invoke_conversation_on_npc_line_finished(&[name])
            && !matches!(
                gui.get_variable("Conversation.m_bDoCallback"),
                ExternalValue::Bool(false)
            )
        {
            gui.invoke(&call.object, &call.method, &[]);
        }
    }
    // The floaty layer's lists, given once a frame as the engine's update gives them (0x0063E5B0, floaty.rs),
    // kept while the movie cannot take them.
    if name == "floatylayer" {
        // Only suppress the pause indicator while a mod explicitly requests it; never force `_visible = true`
        // when unpaused or cache a one-shot latch that Flash can reset.
        if started && suppress_pause_indicator {
            gui.enforce_variable("_root.PauseIndicator_mc._visible", ExternalValue::Bool(false));
        }
        let floaty_mode = if loaded_stem.eq_ignore_ascii_case("gp_floatylayer") {
            paragon_core::gui::controller::UiMode::Console
        } else {
            paragon_core::gui::controller::UiMode::Pc
        };
        let batch = {
            let mut t = tree.lock();
            t.floaty_ready = true;
            t.take_floaty(floaty_mode)
        };
        crate::ui::floaty::deliver(batch, gui);
    }
    // The area map's batch of creatures, as the engine pushes it (`SharedMap.Batch*`), then the movie's update.
    //
    // map.rs builds each scene's batch when `UpdateSharedMapCreatures` (0x00610D50) would: the minimap's at
    // most 15 times a second, the full map's when it is shown. Each is sent once its movie has started (the
    // exe's gate: the scene's movie found, `ScaleformManager::FindMovie`).
    let (pending, fogged) = if matches!(name, "minimap" | "map") && started {
        let t = tree.lock();
        let (built, sent) = if name == "minimap" {
            // HideMinimap cleans up during input. Discard any unsent batch so reopening gets fresh positions.
            if !t.minimap_open() {
                map_batch.0 = t.mapview.minimap_batch.serial;
                return;
            }
            (&t.mapview.minimap_batch, &mut map_batch.0)
        } else {
            (&t.mapview.map_batch, &mut map_batch.1)
        };
        let pending = (built.serial != *sent).then(|| {
            *sent = built.serial;
            let list = ExternalValue::List;
            (
                list(built.ids.iter().map(|&i| ExternalValue::Number(f64::from(i))).collect()),
                list(
                    built
                        .positions
                        .iter()
                        .map(|&f| ExternalValue::Number(f64::from(f)))
                        .collect(),
                ),
                list(
                    built
                        .flags
                        .iter()
                        .map(|&i| ExternalValue::Number(f64::from(i)))
                        .collect(),
                ),
            )
        });
        (pending, name == "map" && t.mapview.fogged)
    } else {
        (None, false)
    };
    // The area map's fog: the clip for `mapmask` holds the picture through the explored ground (gui_map.rs,
    // fog.rs), shown as it is, in the place of the three layers' `alpha` and `erase` blends, which Ruffle does
    // not make of them what the game's Scaleform does: that clip is drawn normally and the two copies of the
    // picture are hidden. Enforced live so async `img://mapmask.dds` loads resetting `blendMode` self-heal
    // without dirtying the stage once applied.
    if fogged {
        gui.enforce_variable(
            "Map.cm_MapContainer.Map_mc.MapMask_mc.blendMode",
            ExternalValue::String("normal".into()),
        );
        for path in [
            "Map.cm_MapContainer.Map_mc.MapImage_mc._visible",
            "Map.cm_MapContainer.Map_mc.MapImageAlpha_mc._visible",
        ] {
            gui.enforce_variable(path, ExternalValue::Bool(false));
        }
    }
    if let Some((ids, positions, flags)) = pending {
        gui.set_variable("SharedLibrary.SharedMap.BatchCreatureIDs", ids);
        gui.set_variable("SharedLibrary.SharedMap.BatchCreaturePositionsOrientations", positions);
        gui.set_variable("SharedLibrary.SharedMap.BatchCreatureFlags", flags);
        if name == "minimap" {
            gui.invoke("MiniMap.Instance", "UpdateMinimap", &[]);
        } else {
            gui.invoke("Map", "UpdateAreaMap", &[]);
        }
    }
}

/// The frame's movie output published: the pointer over the interface and the portrait under it for the cursor's pick
/// (a click on a portrait is the mode's own, on the cursor's object: input/clicks.rs), then the scripted click.
pub(super) fn publish(world: &mut World, movies: &Movies, keep: &Kept) {
    world
        .run_system_cached_with(publish_input, (movies, keep))
        .expect("movie output resources");
    if let Some((x, y, at)) = crate::settings::Settings::in_world(world).gui.click
        && let Some(action) = scripted(movies, at)
        && let Err(e) = crate::ui::gui::remote_hooks::act(world, action, (x, y), 0, 0.0)
    {
        warn!("gui: scripted click: {e}");
    }
}

fn publish_input(
    (InRef(movies), InRef(keep)): (InRef<Movies>, InRef<Kept>),
    tree: Res<SharedTree>,
    mut pointer_over: ResMut<crate::ui::hud::PointerOverGui>,
    mut load_screen: Option<ResMut<crate::ui::loadscreen::LoadScreen>>,
) {
    // For the cursor's pick (controls.rs `update_cursor`): MouseOverInterface (0x00511420) and GUITargetedPlayer.
    pointer_over.over = keep.pointer.over_interface(true);
    // The default cursor (`ScaleformManager::Update` 0x00516760): the capture movie's, else the topmost one under the
    // pointer's.
    let loading_closed = {
        let mut t = tree.lock();
        // `GUI.Dragging` (StartDraggingMessage 0x0060F3D0 sets it, StopDragging clears it).
        pointer_over.asked.append(&mut t.cursor_asks);
        let of = |at: Option<usize>| {
            let movie = movies.list.get(at?).filter(|m| m.gui.is_some())?;
            Some(t.cursors.get(&movie.name).map_or(GUI_MOVIE_CURSOR, String::as_str))
        };
        let capture = of(keep.pointer.capture);
        // As `interface_default`: retain the previous cursor when over the interface with no live movie.
        let asked = if pointer_over.over || capture.is_some() {
            capture.or_else(|| of(keep.pointer.front()))
        } else {
            Some(paragon_core::input::cursor::STANDARD)
        };
        if let Some(asked) = asked {
            let name = if t.drag.active {
                paragon_core::input::cursor::DRAG_CURSOR
            } else {
                asked
            };
            pointer_over.cursor.clear();
            pointer_over.cursor.push_str(name);
        }
        t.loading_closed
    };
    if loading_closed
        && let Some(screen) = load_screen.as_deref_mut()
        && screen.up
        && !screen.closed
    {
        screen.closed = true;
    }
    pointer_over.targeted_player = tree
        .lock()
        .written
        .get("GameModeExplore.GUITargetedPlayer")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .and_then(paragon_core::gui::system::targeted_player);
}

fn callback_target_indexed<'a>(movies: &'a mut Movies, name: &str) -> Option<(usize, &'a mut Gui)> {
    let (idx, movie) = movies
        .list
        .iter_mut()
        .enumerate()
        .find(|(_, m)| m.name.eq_ignore_ascii_case(name))?;
    let gui = movie.gui.as_mut()?;
    if !gui.is_ready() {
        return None;
    }
    movie.last_hit = None;
    Some((idx, gui))
}

/// The loaded movie of this name that a call can be made into now: its player has run its first frame.
/// InvokeCallbackMessage can reach a loaded movie even when hidden. The callback may move its controls before the next
/// hit test, including when the pointer has not moved. None while the player is still loading: the exe's view is whole
/// as it is made, where a Ruffle player preloads over the frames after, and a call into it before then is lost.
pub(super) fn callback_target<'a>(movies: &'a mut Movies, name: &str) -> Option<&'a mut Gui> {
    callback_target_indexed(movies, name).map(|(_, gui)| gui)
}

/// Whether a call into a movie that cannot take it now waits for the movie: its player is made and still loading
/// (`loaded`), or its scene is open (`open`) and its player is made at the drive's next step, unless its view failed
/// (`failed`), which is not made again. With neither, no movie of the name is there or coming, and the call comes to
/// nothing, as the exe's does with no movie found (`ScaleformManager::FindMovie` 0x00511730, the test at 0x0060ED60).
pub(super) fn call_waits(loaded: bool, failed: bool, open: bool) -> bool {
    loaded || (open && !failed)
}

pub(super) fn deliver_callbacks(
    tree: &SharedTree,
    movies: &mut Movies,
    invokes: &mut Vec<paragon_core::gui::tree::Invoke>,
    pointer: &mut paragon_core::gui::pointer::Pointer,
    at: (i32, i32),
    touched: &mut [bool],
) {
    // `HandleMessage_InvokeCallbackMessage` (0x0060ED40) and the engine's own calls find the movie by name and call it
    // now, hidden or not. One for a movie still loading or about to be made waits for it (`call_waits`), with or
    // without an argument; one for a movie neither loaded nor coming is dropped.
    invokes.extend(tree.lock().invokes.extract_if(.., |call| !call.is_stop_movie()));
    invokes.retain_mut(|call| {
        // Console `radialquickbar.gfx` sends `CombinedHUD BattleMenu.<Method>` (the Xbox 360 merged HUD name);
        // route `BattleMenu` callbacks to the standalone `battlemenu` movie.
        let target_movie = if call.movie.eq_ignore_ascii_case("combinedhud") && call.object == "BattleMenu" {
            "battlemenu"
        } else {
            call.movie.as_str()
        };
        if let Some((idx, gui)) = callback_target_indexed(movies, target_movie) {
            let args = call.argument.take().map(ExternalValue::String);
            gui.invoke(&call.object, &call.method, args.as_slice());
            if let Some(flag) = touched.get_mut(idx) {
                *flag = true;
            }
            return false;
        }
        let waits = movies
            .list
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(target_movie))
            .is_some_and(|m| {
                let failed = m.gui.is_none() && m.started;
                call_waits(m.gui.is_some(), failed, tree.lock().screen_open(&m.name))
            });
        if !waits {
            debug!("gui: no movie {} for {}.{}", call.movie, call.object, call.method);
        }
        waits
    });
    // Those that wait go back ahead of the calls the movies made meanwhile: the order they were asked in.
    {
        let mut t = tree.lock();
        invokes.append(&mut t.invokes);
        std::mem::swap(invokes, &mut t.invokes);
    }
    // The posted stops (`HandleMessage_StopMovieMessage` 0x00511A50, delivered in `GUISystem::Update` after the
    // movies' step): each stops the loaded movie of its name (matched case-insensitively), hidden or not, and is
    // dropped with none loaded.
    invokes.extend(tree.lock().invokes.extract_if(.., |call| call.is_stop_movie()));
    for stop in invokes.drain(..) {
        if let Some((i, movie)) = movies
            .list
            .iter_mut()
            .enumerate()
            .find(|(_, m)| m.gui.is_some() && m.name.eq_ignore_ascii_case(&stop.movie))
        {
            movie.stop(at);
            pointer.forget(i);
        } else {
            debug!("gui: no movie {} to stop", stop.movie);
        }
    }
}

/// Scripted input for pictures and tests: `PARAGON_GUI_CLICK="x,y[,seconds]"` presses the left button at the window's
/// point `seconds` after the first movie started and lets go 0.1 s later, as the remote control's do (the game's input,
/// then the movies' routing): the action of the frame, none for one with neither.
fn scripted(movies: &Movies, at: f32) -> Option<&'static str> {
    let movie = movies.list.first().filter(|m| m.started && m.gui.is_some())?;
    // The frame the time is crossed in: 20 ms either side is the same frame at any rate worth having.
    if (movie.elapsed - at).abs() < 0.02 {
        Some("press")
    } else if (movie.elapsed - at - 0.1).abs() < 0.02 {
        Some("release")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::deliver;
    use crate::ui::gui::{Shared, SharedTree};
    use paragon_core::gui::views::ConversationView;
    use paragon_gui::player::{ExternalValue, Gui};

    #[test]
    fn conversation_npc_line_finished_skips_invoke_when_do_callback_is_false() {
        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = Shared::default();
        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);
        let mut gui = Gui::on_device(
            device,
            &swf,
            "conversation",
            (32, 32),
            Box::new(|_| None),
            None,
            &[],
            (shared.0.layers.clone(), 0),
        )
        .unwrap();
        gui.tick(0.0);
        assert!(gui.is_ready());
        gui.invoke(
            "_root",
            "createEmptyMovieClip",
            &[ExternalValue::String("Conversation".into()), ExternalValue::Number(1.0)],
        );

        let tree = SharedTree::default();
        tree.lock().conversation = Some(ConversationView {
            voice_over: true,
            ..ConversationView::default()
        });
        let mut map_batch = (0, 0);

        // `m_bDoCallback == false`: skip `Conversation.OnNPCLineFinished` so the movie stays clean.
        assert!(gui.set_variable("Conversation.m_bDoCallback", ExternalValue::Bool(false)));
        assert_eq!(
            gui.get_variable("Conversation.m_bDoCallback"),
            ExternalValue::Bool(false)
        );
        gui.render();
        assert!(!gui.needs_render());
        deliver(
            "conversation",
            "conversation",
            true,
            &mut gui,
            &tree,
            &mut map_batch,
            false,
        );
        assert!(
            !gui.needs_render(),
            "must not invoke OnNPCLineFinished or dirty stage when Conversation.m_bDoCallback is false"
        );

        // `m_bDoCallback == true`: invoke `Conversation.OnNPCLineFinished` (marks stage dirty).
        assert!(gui.set_variable("Conversation.m_bDoCallback", ExternalValue::Bool(true)));
        gui.render();
        assert!(!gui.needs_render());
        deliver(
            "conversation",
            "conversation",
            true,
            &mut gui,
            &tree,
            &mut map_batch,
            false,
        );
        assert!(
            gui.needs_render(),
            "must invoke OnNPCLineFinished when Conversation.m_bDoCallback is true"
        );

        // `m_bDoCallback == undefined` (e.g. custom/mod movie): still invoke, matching AS2 `!= false`.
        assert!(gui.set_variable("Conversation.m_bDoCallback", ExternalValue::Undefined));
        gui.render();
        assert!(!gui.needs_render());
        deliver(
            "conversation",
            "conversation",
            true,
            &mut gui,
            &tree,
            &mut map_batch,
            false,
        );
        assert!(
            gui.needs_render(),
            "must invoke OnNPCLineFinished when Conversation.m_bDoCallback is undefined"
        );

        // `voice_over == false`: never invoke even when `m_bDoCallback == true`.
        tree.lock().conversation.as_mut().unwrap().voice_over = false;
        assert!(gui.set_variable("Conversation.m_bDoCallback", ExternalValue::Bool(true)));
        gui.render();
        assert!(!gui.needs_render());
        deliver(
            "conversation",
            "conversation",
            true,
            &mut gui,
            &tree,
            &mut map_batch,
            false,
        );
        assert!(!gui.needs_render());
    }
}
