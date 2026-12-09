//! Updates pushed to individual movies and results published after playback.

use super::Kept;
use crate::ui::gui::SharedTree;
use crate::ui::gui::movies::{GUI_MOVIE_CURSOR, Movies, stop_movie};
use crate::ui::gui::screen_messages::TalkAsked;
use bevy::ecs::system::InRef;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_gui::player::{ExternalValue, Gui};

pub(super) fn deliver(
    name: &str,
    started: bool,
    gui: &mut Gui,
    tree: &SharedTree,
    map_batch: &mut (u64, u64),
    suppress_pause_indicator: bool,
    options_tab: &mut Option<i32>,
    tactics_open: &mut bool,
) {
    // Strip the dead online Log In widget from the start menu and DLC manager (no BioWare servers exist).
    if started {
        if name == "startmenu2" {
            gui.set_variable("LoginWidgetContainer_mc._visible", ExternalValue::Bool(false));
        } else if name == "prccontentmanager" {
            gui.set_variable("LoginWidget_mc._visible", ExternalValue::Bool(false));
        } else if name == "optionsmenu" {
            let tab = match gui.get_variable("OptionsMenu.ms_nCurrentTab") {
                ExternalValue::Number(n) if n.is_finite() => n.round() as i32,
                _ => 0,
            };
            *options_tab = Some(tab);
        } else if name == "tactics" {
            *tactics_open = true;
        }
    }
    // A travel's leg: the engine's load step 7 asks the world map's movie whether it is still travelling and
    // animating its route (GUIWorldMap 0x0072EDC0, WorldMap.as's `GetTravelling` and `GetAnimating`);
    // gui_map.rs's `travel` holds the load.
    if name == "worldmap" && tree.lock().map_leg != paragon_core::gui::panels::world_map::Leg::None {
        let travelling = matches!(gui.invoke("WorldMap", "GetTravelling", &[]), ExternalValue::Bool(true));
        let animating = matches!(gui.invoke("WorldMap", "GetAnimating", &[]), ExternalValue::Bool(true));
        tree.lock().map_motion = Some((travelling, animating));
    }
    // The conversation movie is told when a line's voice ends (`Conversation.OnNPCLineFinished`, the engine's
    // call from the dialogue mode): with subtitles at 0 it shows a voiced line's text, if replies are to come,
    // 5 s after.
    if name == paragon_core::gui::views::CONVERSATION_MOVIE {
        let over = tree.lock().conversation.as_ref().is_some_and(|c| c.voice_over);
        // Each frame the voice is finished, as the exe calls it (0x0068DDD0 -> 0x0068CC60); the movie's own
        // `m_bDoCallback` lets the first call do its work (Conversation.as's OnNPCLineFinished).
        if over && let Some(call) = paragon_core::gui::views::invoke_conversation_on_npc_line_finished(&[name]) {
            gui.invoke(&call.object, &call.method, &[]);
        }
    }
    // The floaty layer's lists, given once a frame as the engine's update gives them (0x0063E5B0, floaty.rs),
    // kept while the movie cannot take them.
    if name == "floatylayer" {
        if started {
            gui.set_variable(
                "_root.PauseIndicator_mc._visible",
                ExternalValue::Bool(!suppress_pause_indicator),
            );
        }
        let batch = {
            let mut t = tree.lock();
            t.floaty_ready = true;
            std::mem::take(&mut t.floaty)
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
    // picture are hidden. The host's own, set each frame the map's movie is up (no part of the batch).
    if fogged {
        gui.set_variable(
            "Map.cm_MapContainer.Map_mc.MapMask_mc.blendMode",
            ExternalValue::String("normal".into()),
        );
        for path in [
            "Map.cm_MapContainer.Map_mc.MapImage_mc._visible",
            "Map.cm_MapContainer.Map_mc.MapImageAlpha_mc._visible",
        ] {
            gui.set_variable(path, ExternalValue::Bool(false));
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

pub(super) struct FrameResult {
    pub(super) at: (i32, i32),
    pub(super) shift: bool,
    pub(super) portrait_clicked: Option<u32>,
    pub(super) talk_asked: Option<u32>,
}

pub(super) fn publish(world: &mut World, tree: &SharedTree, movies: &mut Movies, keep: &mut Kept, result: FrameResult) {
    let selection = world
        .run_system_cached_with(publish_input, (&*movies, &*keep, &result))
        .expect("movie output resources");
    if let Some(member) = selection {
        // Selecting a party member can synchronously run the member's ON_SELECT script.
        let world = paragon_core::world::World::from_ecs_mut(world);
        let changed = paragon_core::game::party::selection::select(
            &mut paragon_core::scripting::delivery::functions(world).game,
            member,
            result.shift,
        );
        info!(
            "portrait click: {} {}",
            world.get(member).map_or("?", |o| o.tag.as_str()),
            if changed { "selected" } else { "kept" }
        );
    }
    deliver_callbacks(tree, movies, keep, result.at);
}

fn publish_input(
    (InRef(movies), InRef(keep), InRef(result)): (InRef<Movies>, InRef<Kept>, InRef<FrameResult>),
    tree: Res<SharedTree>,
    mut pointer_over: ResMut<crate::ui::hud::PointerOverGui>,
    mut talk: ResMut<TalkAsked>,
    party: Option<Res<PartyData>>,
) -> Option<u32> {
    // For the cursor's pick (controls.rs `update_cursor`): MouseOverInterface (0x00511420) and GUITargetedPlayer.
    pointer_over.over = keep.pointer.over_interface(true);
    // The default cursor (`ScaleformManager::Update` 0x00516760): the capture movie's, else the topmost one under the
    // pointer's.
    {
        let mut t = tree.lock();
        // `GUI.Dragging` (StartDraggingMessage 0x0060F3D0 sets it, StopDragging clears it).
        pointer_over.asked.append(&mut t.cursor_asks);
        let of = |at: Option<usize>| {
            let movie = movies.0.get(at?).filter(|m| m.gui.is_some())?;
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
    }
    pointer_over.targeted_player = tree
        .lock()
        .written
        .get("GameModeExplore.GUITargetedPlayer")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .and_then(paragon_core::gui::system::targeted_player);
    if result.talk_asked.is_some() {
        talk.0 = result.talk_asked;
    }
    result
        .portrait_clicked
        .filter(|member| party.is_some_and(|party| party.membership.active().contains(member)))
}

fn deliver_callbacks(tree: &SharedTree, movies: &mut Movies, keep: &mut Kept, at: (i32, i32)) {
    // `HandleMessage_InvokeCallbackMessage` (0x0060ED40) finds the movie by name and calls it now, hidden or not, and
    // comes to nothing with none loaded: what the loop above has left of the callbacks.
    keep.invokes
        .extend(tree.lock().invokes.extract_if(.., |call| call.argument.is_some()));
    for call in keep.invokes.drain(..) {
        if let Some(gui) = movies
            .0
            .iter_mut()
            .find(|m| m.name == call.movie)
            .and_then(|m| m.gui.as_mut())
        {
            let args = call.argument.map(ExternalValue::String);
            gui.invoke(&call.object, &call.method, args.as_slice());
        } else {
            debug!("gui: no movie {} for {}.{}", call.movie, call.object, call.method);
        }
    }
    // The posted stops the loop above has left (`HandleMessage_StopMovieMessage` 0x00511A50, delivered in the GUI
    // update after the movies' step): each stops the loaded movie of its name, hidden or not, and is dropped with none
    // loaded.
    keep.invokes
        .extend(tree.lock().invokes.extract_if(.., |call| call.is_stop_movie()));
    for stop in keep.invokes.drain(..) {
        if let Some(movie) = movies.0.iter_mut().find(|m| m.gui.is_some() && m.name == stop.movie) {
            stop_movie(movie, at);
        } else {
            debug!("gui: no movie {} to stop", stop.movie);
        }
    }
    scripted(movies);
}

/// Scripted input for pictures and tests: `PARAGON_GUI_CLICK="x,y[,seconds]"` clicks the first movie.
fn scripted(movies: &mut Movies) {
    let Ok(spec) = std::env::var("PARAGON_GUI_CLICK") else {
        return;
    };
    let mut values = spec.split(',').filter_map(|s| s.trim().parse::<f64>().ok());
    let (Some(x), Some(y)) = (values.next(), values.next()) else {
        return;
    };
    let at = values.next().unwrap_or(3.0) as f32;
    let Some(movie) = movies.0.first_mut() else { return };
    let (elapsed, started) = (movie.elapsed, movie.started);
    let Some(gui) = movie.gui.as_mut() else { return };
    if !started {
        return;
    }
    // The frame the time is crossed in: 20 ms either side is the same frame at any rate worth having.
    if (elapsed - at).abs() < 0.02 {
        gui.mouse_move(x, y);
        gui.mouse_button(x, y, 0, true);
    } else if (elapsed - at - 0.1).abs() < 0.02 {
        gui.mouse_button(x, y, 0, false);
    }
}
