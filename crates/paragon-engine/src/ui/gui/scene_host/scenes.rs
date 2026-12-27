//! Scene visibility, lifecycle events, book backing, and the saving overlay.

use super::QuickSaveKey;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::ui::gui::movies::MovieNode;
use bevy::prelude::*;
use paragon_core::gui::{Interface, full_screen::Screen};

/// The world behind a full-screen screen blurred and desaturated (da_blurdesaturate, switched on by the scene's
/// book-frame bit): in over 0.25 s, out over 1 s (lib-agent-2), off on the book back's close (`GUIBookback::Close`
/// 0x00717090), the rule [`paragon_core::rendering::frame_effects::FrameEffects::follow_book`].
pub(in crate::ui::gui) fn book_blur(
    tree: Res<SharedTree>,
    mut effects: ResMut<paragon_core::rendering::frame_effects::FrameEffects>,
) {
    let (up, back_up) = {
        let t = tree.lock();
        (t.book_up(), t.bookback.back_up)
    };
    let before = effects.blur_state();
    effects.bypass_change_detection().follow_book(up, back_up);
    if effects.blur_state() != before {
        effects.set_changed();
    }
}

pub(in crate::ui::gui) fn screens(tree: Res<SharedTree>, mut nodes: Query<(&MovieNode, &mut Visibility)>) {
    let tree = tree.lock();
    for (node, mut visibility) in &mut nodes {
        let want = if tree.screen_open(&node.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// The engine's ShowScene and its hide, told to the scripts: a scene that has come up raises EVENT_TYPE_GUI_OPENED (and
/// the inventory's, the level-up's and the tactics' their training events; paragon_core::gui::system::gui_opened), a
/// scene gone lets go of its shown flag (gui_closed). The rules' `gui_shown` is the one record of what is up as the
/// scripts know it. Openings queue the immediate script delivery at the scene system's schedule edge.
pub(in crate::ui::gui) fn scene_events(
    tree: Option<Res<SharedTree>>,
    interface: Option<ResMut<Interface>>,
    ready: Option<rules::ScriptResources>,
    mut commands: Commands,
) {
    let (Some(tree), Some(mut interface), Some(_)) = (tree, interface, ready) else {
        return;
    };
    let up = scene_snapshot(&tree.lock());
    let shown = |scene: &i32| up.iter().flatten().any(|&(id, _)| id == *scene);
    if interface.gui_shown.iter().any(|scene| !shown(scene)) {
        interface.gui_shown.retain(|scene| {
            if shown(scene) {
                true
            } else {
                debug!("gui: scene {scene} hidden");
                false
            }
        });
    }
    if up
        .iter()
        .flatten()
        .any(|(scene, _)| !interface.gui_shown.contains(scene))
    {
        let tree = tree.clone();
        commands.queue(move |world: &mut World| {
            for (scene, container) in up.into_iter().flatten() {
                // An earlier GUI_OPENED script can change which scenes are marked as shown.
                if world.resource::<Interface>().gui_shown.contains(&scene) {
                    continue;
                }
                // `ShowRequestedScene` (0x0060AE60) runs `scene->OnShow()` before delivering `EVENT_TYPE_GUI_OPENED`
                // (84). `GUICharacterRecord::OnShow` (0x0073C1D0) synchronously delivers `EVENT_TYPE_CHAR_RECORD_OPENED`
                // (95) on the module, so emit it immediately ahead of `gui_opened`.
                if scene == paragon_core::gui::scenes::CHARACTER_RECORD {
                    let selected = tree.lock().selected_char;
                    rules::with_scripts(world, |rules, install, cache, talks| {
                        if let Some(event) =
                            paragon_core::gui::adjacent_character::gui_character_record_on_show(rules, selected)
                        {
                            let module = event.creator;
                            if let Err(e) =
                                crate::scripting::event_now_with(rules, install, cache, talks, module, event, None)
                            {
                                warn!("gui: CHAR_RECORD_OPENED: {e}");
                            }
                        }
                    });
                }
                rules::with_game(world, |f| {
                    paragon_core::gui::system::gui_opened(&mut f.game, scene, container)
                });
                debug!("gui: scene {scene} shown (GUI_OPENED)");
            }
        });
    }
}

/// `Tree::scenes_up` in a fixed buffer: snapshot before scripts can change the tree, without a frame allocation.
pub(super) fn scene_snapshot(
    tree: &paragon_core::gui::tree::Tree,
) -> [Option<(i32, bool)>; paragon_core::gui::scenes::SCENES.len()] {
    use paragon_core::gui::scenes;

    std::array::from_fn(|i| {
        let scene = &scenes::SCENES[i];
        let shown = tree.front_end != 0
            && match Screen::of_id(scene.id) {
                Screen::None => {
                    matches!(
                        scene.id,
                        scenes::FLOATY_LAYER
                            | scenes::NAV_BAR
                            | scenes::ARMY_CONTROL
                            | scenes::MINIMAP
                            | scenes::PORTRAITS
                            | scenes::QUICKBAR
                            | scenes::NOTIFICATIONS
                            | scenes::CONVERSATION
                            | scenes::SLIDESHOW
                            | scenes::DEATH_SCREEN
                            | scenes::LOADING
                            | scenes::LIGHT_LOADING
                            | scenes::SAVING
                            | scenes::BOOK_BACK
                            | scenes::BOOK_FRONT
                            | scenes::CHARGEN
                    ) && tree.screen_open(scene.movie)
                }
                Screen::PopupLayer => false,
                screen => tree.up(screen),
            };
        shown.then_some((scene.id, scene.id == scenes::INVENTORY && tree.container.is_some()))
    })
}

/// The Saving scene's state between the save (saving.rs) and the tree the movie is shown by, and the quicksave key.
pub(in crate::ui::gui) fn saving_scene(
    tree: Res<SharedTree>,
    mut key: ResMut<QuickSaveKey>,
    saving: ResMut<crate::save::saving::Saving>,
    mut commands: Commands,
) {
    if key.0 {
        key.0 = false;
        // A quicksave can run MODULE_PRESAVE. Publish the scene after that handler returns.
        let tree = tree.clone();
        commands.queue(move |world: &mut World| {
            crate::save::saving::quicksave(world);
            sync_saving_scene(&tree, world.resource_mut::<crate::save::saving::Saving>());
        });
    } else {
        sync_saving_scene(&tree, saving.into());
    }
}

fn sync_saving_scene(tree: &SharedTree, mut saving: Mut<crate::save::saving::Saving>) {
    let mut t = tree.lock();
    if std::mem::take(&mut t.saving_key_frame) {
        saving.screen.key_frame = true;
    }
    if std::mem::take(&mut t.saving_closed) {
        saving.screen.up = false;
        saving.screen.outro = false;
    }
    t.saving_up = saving.screen.up;
    t.saving_outro = saving.screen.outro;
    t.saving_autosave = saving.screen.autosave;
}

/// The world map as the loading screen turning the book's black backing on (`GameModeLoading::UseWorldMapAsScreen`
/// 0x006C60D5), each frame; the book's show and hide at each show and close of a book scene, and the world map's close
/// turning the backing off (0x0072EF61), are the scene hooks' ([`crate::ui::scenes::hooks`]), run where the stack's
/// shows and closes are taken, before the movies' next tick.
pub(in crate::ui::gui) fn book_scene(tree: Res<SharedTree>) {
    tree.lock().book_scene(&[]);
}

/// The book's messages, which bookback.gfx and bookfront.gfx send: `GUIBookback.ShowBookContents` (0x00716A40: the
/// pages may show), `ShowBookFront` (0x007170C0), `HideBookFront` (0x00717100) and `HideBookBack` (0x00717120, at the
/// end of the book's outro). True where it was one of them.
///
/// `GUI::GUIBookback::RegisterHandler_ShowBookContentsMessage` (0x007172A0) is this routing for its message: the class
/// `ShowBookContentsMessage` (its name, `GetName` 0x00716C90) is registered to GUIBookback's `HandleMessage`
/// (0x00716A40). `GUI::GUIBookback::RegisterHandler_ShowBookFrontMessage` (0x00717320) is the same for
/// `ShowBookFrontMessage`: it is registered to GUIBookback's `HandleMessage` (0x007170C0,
/// [`paragon_core::gui::views::BookBack::show_book_front`]). `GUI::GUIBookback::RegisterHandler_HideBookFrontMessage`
/// (0x007173A0) is the same for `HideBookFrontMessage`: it is registered to GUIBookback's `HandleMessage` (0x00717100,
/// [`paragon_core::gui::views::BookBack::hide_book_front`]). `GUI::GUIBookback::RegisterHandler_HideBookBackMessage`
/// (0x00717420) is the same for `HideBookBackMessage`: it is registered to GUIBookback's `HandleMessage` (0x00717120,
/// [`paragon_core::gui::views::BookBack::hide_book_back`]).
pub(in crate::ui::gui) fn book_message(message: &str, tree: &SharedTree, world: &paragon_core::world::World) -> bool {
    let state = world.world_map().travel_state().number();
    tree.lock().book_message(message, state)
}

/// Exit Game (the Escape menu's): the application quits.
pub(in crate::ui::gui) fn quit_asked(tree: Res<SharedTree>, mut exit: MessageWriter<AppExit>) {
    if tree.lock().quit {
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::rendering::frame_effects::{FrameEffects, screen_fade::BlurState};

    #[test]
    fn book_blur_marks_frame_effects_changed_only_on_blur_state_transitions() {
        let mut app = App::new();
        app.init_resource::<SharedTree>()
            .init_resource::<FrameEffects>()
            .add_systems(Update, book_blur);

        app.update();
        let after_steady_1 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        app.update();
        assert_eq!(
            app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
            after_steady_1,
            "steady closed book must not dirty FrameEffects"
        );

        // Open a book screen -> transitions Off -> In.
        {
            let mut tree = app.world().resource::<SharedTree>().lock();
            tree.front_end = 2;
            tree.full_screens.show_and_push(Screen::Inventory);
            tree.bookback.back_up = true;
        }
        app.update();
        let after_open = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_ne!(after_open, after_steady_1);
        assert_eq!(app.world().resource::<FrameEffects>().blur_state(), BlurState::In);

        // Steady open book -> no state transition in book_blur.
        app.update();
        assert_eq!(
            app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
            after_open,
            "steady open book must not dirty FrameEffects from book_blur"
        );

        // Hide screen while back remains up -> In -> Out, then close back -> Out -> Off.
        app.world()
            .resource::<SharedTree>()
            .lock()
            .full_screens
            .hide_and_unstack(Screen::Inventory);
        app.update();
        let after_out = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_ne!(after_out, after_open);
        assert_eq!(app.world().resource::<FrameEffects>().blur_state(), BlurState::Out);

        app.world().resource::<SharedTree>().lock().bookback.back_up = false;
        app.update();
        let after_off = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_ne!(after_off, after_out);
        assert_eq!(app.world().resource::<FrameEffects>().blur_state(), BlurState::Off);
    }
}
