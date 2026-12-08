use super::*;

/// The names 0x00895F10 registers, in its order of calls, each with the id stored to [ESP+0x8] before it.
const REGISTERED: [(u8, &str); 76] = [
    (0, "AccelerateCharacterLateral"),
    (1, "AccelerateCharacterForward"),
    (2, "MoveCharacterForward"),
    (3, "MoveCharacterBackward"),
    (4, "MoveCharacterLeft"),
    (5, "MoveCharacterRight"),
    (6, "LookAndRunForward"),
    (7, "ControlCameraYaw"),
    (8, "ControlCameraZoom"),
    (9, "ControlCameraIncreasePitch"),
    (10, "ControlCameraDecreasePitch"),
    (11, "CameraControlMode_Yaw"),
    (12, "CameraControlMode_Pitch"),
    (13, "CameraControlMode_Zoom"),
    (14, "CameraControlMode"),
    (15, "CameraControlMode_SuppressZoom"),
    (16, "CameraPanMode"),
    (17, "CameraPanMode_Horizontal"),
    (18, "CameraPanMode_Vertical"),
    (19, "ControlCameraUp"),
    (20, "ControlCameraDown"),
    (21, "ControlCameraLeft"),
    (22, "ControlCameraRight"),
    (23, "ControlCameraZoomIn"),
    (24, "ControlCameraZoomOut"),
    (25, "FreeLookMode"),
    (26, "MoveCameraLeft"),
    (27, "MoveCameraRight"),
    (28, "FlyCam_Yaw"),
    (29, "FlyCam_Pitch"),
    (30, "FlyCam_MoveLeft"),
    (31, "FlyCam_MoveRight"),
    (32, "FlyCam_MoveForward"),
    (33, "FlyCam_MoveBackward"),
    (34, "FlyCam_MoveFast"),
    (35, "FlyCam_MoveSlow"),
    (36, "FlyCam_PanMode"),
    (37, "FlyCam_DollyMode"),
    (38, "FlyCam_LookMode"),
    (39, "FlyCam_YawRatio"),
    (40, "FlyCam_PitchRatio"),
    (41, "FlyCam_PanRatio"),
    (42, "FlyCam_ElevateRatio"),
    (43, "CursorPosition"),
    (44, "ObjectGlowEnabled"),
    (45, "DisplayHealthBarFloaties"),
    (46, "SelectionModifier"),
    (47, "ForceSelfTarget"),
    (48, "DragSelect"),
    (49, "InclusiveDragSelect"),
    (50, "ShowSecondaryInteraction"),
    (51, "AnalogScrollValue"),
    (52, "ConversationRadialSelectX"),
    (53, "ConversationRadialSelectY"),
    (57, "DisableMovement"),
    (54, "GUILeftCursorButton"),
    (55, "GUIMiddleCursorButton"),
    (56, "GUIRightCursorButton"),
    (58, "RadialPartySelectMode"),
    (59, "RadialPartySelectX"),
    (60, "RadialPartySelectY"),
    (61, "RadialTargetMode"),
    (62, "RadialTargetingXAxis"),
    (63, "RadialTargetingYAxis"),
    (64, "SelectionFilterNeutral"),
    (65, "SelectionFilterPlayer"),
    (66, "SelectionFilterParty"),
    (67, "SelectionFilterHostile"),
    (68, "SelectionFilterObjects"),
    (69, "EnableAutoTarget"),
    (70, "LinearAnalogTargetMode"),
    (71, "LinearAnalogTargetX"),
    (72, "LinearAnalogTargetY"),
    (73, "Pre_PerformAction"),
    (74, "Pre_PerformAbility"),
    (75, "Pre_Selection"),
];

/// 0x00895F10: 76 inputs, ids 0 to 0x4B, each id once; `ALL` holds each at its id.
#[test]
fn register_input_names_0x00895f10_registers_ids_0_to_75() {
    assert_eq!(NumberedInput::ALL.len(), 76);
    for (i, input) in NumberedInput::ALL.into_iter().enumerate() {
        assert_eq!(input as usize, i);
    }
    let mut ids: Vec<u8> = REGISTERED.iter().map(|(id, _)| *id).collect();
    ids.sort_unstable();
    assert_eq!(ids, (0..76).collect::<Vec<u8>>());
}

/// 0x00895F10: each id has the name the exe registers for it.
#[test]
fn register_input_names_0x00895f10_gives_each_id_its_name() {
    for (id, name) in REGISTERED {
        assert_eq!(NumberedInput::ALL[id as usize].name(), name, "id {id}");
    }
}

/// 0x00896DB5..0x00896E8A: DisableMovement is registered before the GUI cursor buttons but is id 0x39; the
/// buttons are 0x36, 0x37 and 0x38.
#[test]
fn register_input_names_0x00895f10_disable_movement_is_id_57_after_the_cursor_buttons() {
    assert_eq!(NumberedInput::DisableMovement as u8, 57);
    assert_eq!(NumberedInput::GUILeftCursorButton as u8, 54);
    assert_eq!(NumberedInput::GUIMiddleCursorButton as u8, 55);
    assert_eq!(NumberedInput::GUIRightCursorButton as u8, 56);
    assert_eq!(NumberedInput::ALL[57].name(), "DisableMovement");
    assert_eq!(NumberedInput::ALL[54].name(), "GUILeftCursorButton");
}

/// `RegisterInputName` 0x00895EB0 fills id-to-name and name-to-id: no name is shared, so a name finds its id back.
#[test]
fn register_input_names_0x00895f10_each_name_finds_its_id_back() {
    for input in NumberedInput::ALL {
        let found: Vec<NumberedInput> = NumberedInput::ALL
            .into_iter()
            .filter(|i| i.name() == input.name())
            .collect();
        assert_eq!(found, vec![input]);
    }
}

/// 0x004C4140: names are stored as written: case and underscores kept, a differently cased name matches none.
#[test]
fn register_input_names_0x00895f10_names_are_kept_exactly() {
    assert_eq!(NumberedInput::CameraControlModeYaw.name(), "CameraControlMode_Yaw");
    assert_eq!(NumberedInput::PreSelection.name(), "Pre_Selection");
    assert_eq!(NumberedInput::FlyCamYaw.name(), "FlyCam_Yaw");
    assert!(
        NumberedInput::ALL
            .into_iter()
            .all(|i| i.name() != "flycam_yaw" && i.name() != "FlyCamYaw")
    );
    assert!(
        NumberedInput::ALL
            .into_iter()
            .all(|i| i.name().trim() == i.name() && !i.name().is_empty())
    );
}
