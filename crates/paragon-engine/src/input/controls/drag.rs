//! Drag selection and its screen-space outline.

use super::{MouseButtons, Pointer};
use crate::scripting::Draws;
use bevy::prelude::*;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// The select button's drag box (DAOLib dev/PARTY.md "Box selection", "In detail"; b6602c8, read statically): a drag
/// begins once the pointer has moved 4 pixels across from the press (x only, no time test, in the close view as in the
/// tactical); while it lasts the living members of the active party (+0x234, in its order; no controllable test) whose
/// origin (+0x120), projected by the camera, is in the half-open rectangle are taken, one behind the camera never, and
/// with Shift those already selected are kept, even off the screen. At the release a list that is not empty replaces
/// the selection and control goes to its first member in the party's order; an empty one keeps the selection (a box
/// never deselects). Under 4 pixels it is a click (hud.rs `pick`). The outline is GraphicsStructures::SelectionBox, an
/// opaque gold (0xFF, 0xCC, 0x00) screen-space rectangle (the GUI system keeps it at +0xDC, made by its constructor
/// 0x00524240 with the arguments 255, 204, 0, 255 and given out by `GUISystem::GetSelectionBox` 0x00524650). The rule
/// follows core's `DragSelect::update_drag_select` (`UpdateDragSelect` 0x00712450). Inferred (#169): the colour's
/// channel order. The gate at slot 0x40 of the camera controller ([[app+0x114]+0x60], 0x0071248A) is not ported: the
/// explore controller's answers true, and `drag_box` runs in the explore and combat modes alone.
#[derive(Resource, Default)]
pub struct DragBox {
    /// The box select's state, its points in the window's pixels as `AxisPair(CursorPosition)` gives them.
    start: Option<[i32; 2]>,
    dragging: bool,
    members: Vec<u32>,
    marked: bool,
    /// The interface took the press this hold began with, so the game's input never saw it: the hold is not a drag's
    /// until the button is up (the exe's GUI input context keeps the press from the explore mode's `IsDown`, #253).
    interface_hold: bool,
}

impl DragBox {
    /// The members inside the box while the drag lasts (the list 0x00712450 keeps at 0x00C36018 and marks with each
    /// creature's +0x430 through 0x0070C900, for the glow: glow.rs).
    pub fn inside(&self) -> &[u32] {
        if self.marked { &self.members } else { &[] }
    }

    /// A box being dragged (the dragging flag 0x00C35E75): the input's `DragSelectMode` (contexts.rs).
    pub fn dragging(&self) -> bool {
        self.dragging
    }
}

#[derive(Component)]
pub(crate) struct DragOutline;

/// The drag box's outline colour, red, green, blue: the arguments `GUISystem::GUISystem` 0x00524240 gives
/// `SelectionBox::SelectionBox` 0x005551B0 (0xFF at 0x005243D8, 0xCC at 0x005243D3, 0 at 0x005243D2; the alpha 0xFF at
/// 0x005243CD, opaque).
pub const SELECTION_BOX_COLOUR: [u8; 3] = [0xFF, 0xCC, 0x00];

pub(super) fn spawn_drag_outline(mut commands: Commands) {
    let [red, green, blue] = SELECTION_BOX_COLOUR;
    commands.spawn((
        DragOutline,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgb_u8(red, green, blue)),
        Visibility::Hidden,
    ));
}

/// What the drag box reads of the app: the buttons and inputs, the camera, and the drawn objects' places.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct DragFrame<'w, 's> {
    buttons: Res<'w, MouseButtons>,
    inputs: Res<'w, crate::input::Inputs>,
    gui: Res<'w, crate::ui::hud::GuiTaken>,
    pointer: Pointer<'w, 's>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Query<'w, 's, &'static GlobalTransform, With<Draws>>,
    party: Res<'w, paragon_core::game::party::PartyData>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
}

/// The drag box's outline on the screen.
pub(crate) type DragOutlines<'w, 's> = Query<'w, 's, (&'static mut Node, &'static mut Visibility), With<DragOutline>>;

/// Update the selection box and apply the party's selection on release.
pub(crate) fn drag_box(
    frame: Option<DragFrame>,
    object_table: Option<Res<Objects>>,
    mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    input: Option<Res<paragon_core::input::InputState>>,
    drag: Option<ResMut<DragBox>>,
    mut outlines: DragOutlines,
    objects: Query<(&Object, Option<&CreatureProperties>)>,
    mut members: Local<Vec<u32>>,
    mut commands: Commands,
) {
    use paragon_core::input::tables::NumberedInput;

    let (Some(table), Some(mode), Some(input), Some(mut drag)) = (object_table, mode, input, drag) else {
        return;
    };
    // The mode's leave hides the box (0x0071160B). Only explore and combat can start one.
    if !mode.mode().is_explore_or_combat() {
        if drag.start.is_some() {
            *drag = DragBox::default();
            if let Ok((_, mut shown)) = outlines.single_mut() {
                *shown = Visibility::Hidden;
            }
        }
        return;
    }
    let Some(f) = frame else {
        return;
    };
    // The numbered cursor axes keep reporting in whole physical pixels while the drag is outside the window.
    let (x, y) = f.inputs.axis_pair(NumberedInput::CursorPosition);
    let cursor = [x, y];
    let inclusive = f.inputs.is_down(NumberedInput::InclusiveDragSelect);
    let down = inclusive || f.inputs.is_down(NumberedInput::DragSelect);
    if !down {
        drag.interface_hold = false;
    } else if f.gui.took_press(f.buttons.select) {
        drag.interface_hold = true;
    }
    // A hold taken by the interface never becomes the game's drag. Aiming only prevents a new start.
    let held =
        down && !drag.interface_hold && (drag.start.is_some() || (!f.gui.0 && !input.aim.is_in_targeting_mode()));
    if !held && drag.start.is_none() && !drag.dragging {
        if let Ok((_, mut shown)) = outlines.single_mut() {
            *shown = Visibility::Hidden;
        }
        return;
    }

    let rebuild = held && drag.dragging;
    if !held {
        if drag.dragging && !drag.members.is_empty() {
            let selected = drag.members.clone();
            commands.queue(move |world: &mut World| {
                paragon_core::game::party::selection::set_selection_list(
                    RulesWorld::from_ecs_mut(world),
                    &selected,
                    true,
                );
            });
        }
        drag.start = None;
        drag.dragging = false;
        drag.marked = false;
    } else if let Some(start) = drag.start {
        if !drag.dragging {
            drag.dragging = cursor[0].wrapping_sub(start[0]).wrapping_abs().wrapping_mul(2) > 7;
        }
    } else {
        drag.start = (cursor != [-1, -1]).then_some(cursor);
    }
    let corners = drag.start.filter(|_| drag.dragging).map(|[x, y]| {
        (
            [x.min(cursor[0]), y.min(cursor[1])],
            [x.max(cursor[0]), y.max(cursor[1])],
        )
    });
    if rebuild && let Some(([lx, ly], [hx, hy])) = corners {
        let camera = f.cameras.iter().find(|(c, _)| c.is_active);
        members.clear();
        members.extend(f.party.membership.active().iter().copied().filter(|&id| {
            let entry = table.entity(id).and_then(|e| objects.get(e).ok());
            if entry.is_some_and(|(obj, props)| is_dead_creature(obj, props)) {
                return false;
            }
            if inclusive
                && f.party.selection.ids().contains(&id)
                && entry.is_some_and(|(obj, _)| obj.kind == ObjectType::Creature)
            {
                return true;
            }
            let point = camera.and_then(|(camera, eye)| {
                let place = f.creatures.get(f.objects.entity(id)?).ok()?;
                let point = camera.world_to_viewport(eye, place.translation()).ok()?;
                Some(f.pointer.pixel(point).as_ivec2())
            });
            point.is_some_and(|point| lx <= point.x && point.x < hx && ly <= point.y && point.y < hy)
        }));
    }
    if rebuild && corners.is_some() {
        std::mem::swap(&mut drag.members, &mut members);
        drag.marked = true;
    }
    let Ok((mut node, mut visibility)) = outlines.single_mut() else {
        return;
    };
    if let Some(([lx, ly], [hx, hy])) = corners {
        let scale = f.pointer.scale_factor();
        let low = Vec2::new(lx as f32, ly as f32) / scale;
        let high = Vec2::new(hx as f32, hy as f32) / scale;
        node.left = Val::Px(low.x);
        node.top = Val::Px(low.y);
        node.width = Val::Px(high.x - low.x);
        node.height = Val::Px(high.y - low.y);
        *visibility = Visibility::Visible;
    } else {
        *visibility = Visibility::Hidden;
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// `GUISystem::GUISystem` 0x00524240 makes the selection box with 0xFF, 0xCC, 0, 0xFF (0x005243CD-0x005243DF): the
    /// drag box's outline is an opaque gold, and is hidden until a drag.
    #[test]
    fn gui_system_0x00524240_makes_the_selection_box_opaque_gold() {
        use bevy::ecs::system::RunSystemOnce;
        assert_eq!(SELECTION_BOX_COLOUR, [255, 204, 0]);
        let mut world = bevy::ecs::world::World::new();
        world.run_system_once(spawn_drag_outline).unwrap();
        let mut outlines = world.query_filtered::<(&BorderColor, &Visibility), With<DragOutline>>();
        let (border, visibility) = outlines.single(&world).unwrap();
        assert_eq!(border.top, Color::srgba_u8(255, 204, 0, 255));
        assert_eq!(border.left, Color::srgba_u8(255, 204, 0, 255));
        assert_eq!(*visibility, Visibility::Hidden);
    }

    /// #253: the interface's press is the interface's release too, per button.
    #[test]
    fn the_interface_takes_the_press_it_took() {
        let mut gui = crate::ui::hud::GuiTaken::default();
        assert!(!gui.took_press(MouseButton::Left));
        gui.1[0] = true;
        assert!(gui.took_press(MouseButton::Left));
        assert!(!gui.took_press(MouseButton::Right));
    }
}
