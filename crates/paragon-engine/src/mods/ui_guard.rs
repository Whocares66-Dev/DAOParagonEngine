//! Pointer hit-testing and world-click shielding for native Bevy UI created by mods.
//!
//! Because Paragon intentionally disables Bevy's picking backend (using its own PhysX + Scaleform
//! ray pick), this system performs a single fast rect hit-test each frame over visible
//! [`BlocksWorldPointer`] and [`ModInteractive`] UI nodes so mod buttons respond reliably and
//! never leak clicks into the 3D world or Scaleform HUD.

use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::PrimaryWindow;
use paragon_plugin::ui::{BlocksWorldPointer, ModInteractive, ModUiState};

use crate::ui::hud::{GuiTaken, PointerOverGui};

/// Hit-tests all visible mod UI nodes, updates [`ModInteractive`], and shields world picking.
pub(super) fn update_mod_ui_pointer(
    windows: Query<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    #[cfg(feature = "gui")] remote: Option<Res<crate::ui::gui::remote_hooks::GuiInput>>,
    mut ui_state: ResMut<ModUiState>,
    mut pointer_over: Option<ResMut<PointerOverGui>>,
    mut gui_taken: Option<ResMut<GuiTaken>>,
    blockers: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<BlocksWorldPointer>>,
    mut interactives: Query<(
        Entity,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
        Option<&GlobalZIndex>,
        &mut ModInteractive,
    )>,
    mut pressed_on_mod_ui: Local<[bool; 3]>,
) {
    #[cfg(feature = "gui")]
    let remote_cursor = remote
        .as_deref()
        .and_then(|r| r.cursor)
        .map(|(x, y)| Vec2::new(x as f32, y as f32));
    #[cfg(not(feature = "gui"))]
    let remote_cursor: Option<Vec2> = None;

    let cursor = remote_cursor.or_else(|| {
        windows.single().ok().and_then(|w| {
            let scale = w.scale_factor();
            w.cursor_position().map(|pos| pos * scale)
        })
    });

    let left_down = mouse.pressed(MouseButton::Left);
    let left_just_pressed = mouse.just_pressed(MouseButton::Left);
    let left_just_released = mouse.just_released(MouseButton::Left);
    let right_just_pressed = mouse.just_pressed(MouseButton::Right);
    let mid_just_pressed = mouse.just_pressed(MouseButton::Middle);

    // Clear per-frame edge flags and find topmost hovered interactive node.
    let mut top_interactive: Option<(Entity, i32)> = None;
    for (entity, computed, transform, vis, z, mut inter) in &mut interactives {
        inter.just_clicked = false;
        inter.just_right_clicked = false;
        if !vis.get() {
            inter.hovered = false;
            inter.pressed = false;
            continue;
        }
        let hit = cursor.is_some_and(|pt| hit_node(pt, computed, transform));
        if hit {
            let z_val = z.map_or(0, |g| g.0);
            if top_interactive.is_none_or(|(_, best_z)| z_val >= best_z) {
                top_interactive = Some((entity, z_val));
            }
        }
    }

    let top_entity = top_interactive.map(|(e, _)| e);
    for (entity, _, _, vis, _, mut inter) in &mut interactives {
        if !vis.get() {
            continue;
        }
        let is_top = top_entity == Some(entity);
        inter.hovered = is_top;
        if is_top && left_just_pressed {
            inter.pressed = true;
        }
        if is_top && right_just_pressed {
            inter.just_right_clicked = true;
        }
        if left_just_released {
            if is_top && inter.pressed {
                inter.just_clicked = true;
            }
            inter.pressed = false;
        } else if !left_down {
            inter.pressed = false;
        }
    }

    let over_blocker = cursor.is_some_and(|pt| {
        blockers
            .iter()
            .any(|(computed, transform, vis)| vis.get() && hit_node(pt, computed, transform))
    });
    let over_any = top_entity.is_some() || over_blocker;
    ui_state.over_mod_ui = over_any;
    ui_state.cursor_logical = windows
        .single()
        .ok()
        .and_then(Window::cursor_position)
        .map(|p| paragon_core::math::Vec2::new(p.x, p.y));
    ui_state.over_vanilla_gui = pointer_over.as_deref().is_some_and(|p| p.over) && !over_any;

    if left_just_pressed {
        pressed_on_mod_ui[0] = over_any;
    } else if !left_down && !left_just_released {
        pressed_on_mod_ui[0] = false;
    }
    if right_just_pressed {
        pressed_on_mod_ui[1] = over_any;
    } else if !mouse.pressed(MouseButton::Right) && !mouse.just_released(MouseButton::Right) {
        pressed_on_mod_ui[1] = false;
    }
    if mid_just_pressed {
        pressed_on_mod_ui[2] = over_any;
    } else if !mouse.pressed(MouseButton::Middle) && !mouse.just_released(MouseButton::Middle) {
        pressed_on_mod_ui[2] = false;
    }

    if over_any && let Some(ref mut over) = pointer_over {
        over.over = true;
    }
    if (over_any || pressed_on_mod_ui.iter().any(|&p| p))
        && let Some(ref mut taken) = gui_taken
    {
        taken.0 = true;
        for i in 0..3 {
            taken.1[i] |= pressed_on_mod_ui[i];
        }
    }
}

fn hit_node(point_px: Vec2, computed: &ComputedNode, transform: &UiGlobalTransform) -> bool {
    let size = computed.size();
    if size.x <= 0.0 || size.y <= 0.0 {
        return false;
    }
    let center = transform.translation;
    let half = size * 0.5;
    point_px.x >= center.x - half.x
        && point_px.x <= center.x + half.x
        && point_px.y >= center.y - half.y
        && point_px.y <= center.y + half.y
}
