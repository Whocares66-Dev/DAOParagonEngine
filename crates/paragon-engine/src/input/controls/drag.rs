//! Drag selection and its screen-space outline.

use super::Pointer;
use crate::scripting::Draws;
use bevy::prelude::*;
use paragon_core::world::World as RulesWorld;

/// The select button's drag box (DAOLib dev/PARTY.md "Box selection"): the rule is core's
/// `DragSelect::update_drag_select` (`GameModeExplore::UpdateDragSelect` 0x00712450), its state the explore mode's
/// statics kept here; the host hands it the inputs, the members' pixels and the world, and draws the outline
/// (GraphicsStructures::SelectionBox, the GUI system's +0xDC, made by its constructor 0x00524240, given out by
/// `GUISystem::GetSelectionBox` 0x00524650). Inferred (#169): the colour's channel order.
#[derive(Resource, Default)]
pub struct DragBox(paragon_core::gui::explore_drag_select::DragSelect);

impl DragBox {
    /// The members inside the box while the drag lasts (the list 0x00712450 keeps at 0x00C36018 and marks with each
    /// creature's +0x430 through 0x0070C900, for the glow: glow.rs).
    pub fn inside(&self) -> &[u32] {
        self.0.inside()
    }

    /// A box being dragged (the dragging flag 0x00C35E75): the input's `DragSelectMode` (contexts.rs).
    pub fn dragging(&self) -> bool {
        self.0.dragging()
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

/// What the drag box reads of the app: the inputs, the camera, and the members' drawn places.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct DragFrame<'w, 's> {
    inputs: Res<'w, crate::input::Inputs>,
    pointer: Pointer<'w, 's>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Query<'w, 's, &'static GlobalTransform, With<Draws>>,
    party: Res<'w, paragon_core::game::party::PartyData>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
}

/// The drag box's outline on the screen.
pub(crate) type DragOutlines<'w, 's> = Query<'w, 's, (&'static mut Node, &'static mut Visibility), With<DragOutline>>;

/// Part of `GameModeExplore::Update` (0x00712F90), its call of `UpdateDragSelect` (0x00712450): input 0x30
/// `DragSelect` or 0x31 `InclusiveDragSelect` down (through the input modes, `Input::IsDown` 0x00892340), the cursor's
/// axis pair (0x2B) and the active members' whole pixels (the camera's slot +0x48, none behind it) handed to core's
/// rule with the world, and its box drawn. Outside explore and combat the box is hidden (`GameModeExplore::Leave`
/// 0x00711480, 0x0071160B), the drag's state left as it is.
pub(crate) fn drag_box(
    frame: Option<DragFrame>,
    mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    mut outlines: DragOutlines,
    mut commands: Commands,
) {
    use paragon_core::input::tables::NumberedInput;

    let (Some(f), Some(mode)) = (frame, mode) else {
        return;
    };
    if !mode.mode().is_explore_or_combat() {
        if let Ok((_, mut shown)) = outlines.single_mut() {
            shown.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let (x, y) = f.inputs.axis_pair(NumberedInput::CursorPosition);
    let inclusive = f.inputs.is_down(NumberedInput::InclusiveDragSelect);
    let held = inclusive || f.inputs.is_down(NumberedInput::DragSelect);
    let camera = f.cameras.iter().find(|(c, _)| c.is_active);
    let pixels: Vec<(u32, [i32; 2])> = f
        .party
        .membership
        .active()
        .iter()
        .filter_map(|&id| {
            let (camera, eye) = camera?;
            let place = f.creatures.get(f.objects.entity(id)?).ok()?;
            let point = f
                .pointer
                .pixel(camera.world_to_viewport(eye, place.translation()).ok()?);
            Some((id, point.as_ivec2().to_array()))
        })
        .collect();
    let scale = f.pointer.scale_factor();
    commands.queue(move |world: &mut World| {
        let corners = world.resource_scope(|world, mut drag: Mut<DragBox>| {
            let project = |id| pixels.iter().find(|(m, _)| *m == id).map(|&(_, p)| p);
            drag.0
                .update_drag_select(RulesWorld::from_ecs_mut(world), held, [x, y], inclusive, project)
        });
        let mut outlines = world.query_filtered::<(&mut Node, &mut Visibility), With<DragOutline>>();
        let Ok((mut node, mut visibility)) = outlines.single_mut(world) else {
            return;
        };
        if let Some(([lx, ly], [hx, hy])) = corners {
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
    });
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

    /// #253: the interface's press is the interface's release too, per button (clicks.rs).
    #[test]
    fn the_interface_takes_the_press_it_took() {
        let mut gui = crate::ui::hud::GuiTaken::default();
        assert!(!gui.took_press(MouseButton::Left));
        gui.1[0] = true;
        assert!(gui.took_press(MouseButton::Left));
        assert!(!gui.took_press(MouseButton::Right));
    }
}
