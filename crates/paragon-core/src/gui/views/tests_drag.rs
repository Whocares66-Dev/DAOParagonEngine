use super::super::{
    ExternalDrag, START_DRAGGING_BUTTON, StartDraggingCall, drag_data_default, handle_message_start_dragging_message,
};

/// A drag's fields read empty or zero until a movie fills them, as the constructor leaves them (0x0060DD80).
#[test]
fn a_drag_data_field_starts_empty_or_zero() {
    assert_eq!(drag_data_default("ItemTag"), Some(""));
    assert_eq!(drag_data_default("StackSize"), Some("0"));
    assert_eq!(drag_data_default("NoSuchField"), None);
}

/// `DragData::DragData` (0x0060DD80) makes its eight string attributes each from an empty wstring (0x004C0D90, then
/// the ECString attribute 0x00403280): every one reads empty.
#[test]
fn drag_data_0x0060dd80_starts_its_eight_strings_empty() {
    for field in [
        "DragImage",
        "ItemTag",
        "RefTemplate",
        "DragSource",
        "OnPickupCallback",
        "OnValidDropCallback",
        "OnInvalidDropCallback",
        "DragAbortAttribute",
    ] {
        assert_eq!(drag_data_default(field), Some(""), "{field}");
    }
}

/// 0x0060DD80 makes AbilityID and ObjectID as unsigned attributes from 0 (0x004A9730) and StackSize as an int
/// attribute from 0 (0x00403510).
#[test]
fn drag_data_0x0060dd80_starts_its_ids_and_stack_size_at_zero() {
    for field in ["AbilityID", "ObjectID", "StackSize"] {
        assert_eq!(drag_data_default(field), Some("0"), "{field}");
    }
}

/// 0x0060DD80 makes its six bool attributes from false (0x00478190 with BL 0), which a movie reads as "0".
#[test]
fn drag_data_0x0060dd80_starts_its_six_flags_false() {
    for field in [
        "InfiniteStock",
        "OwnedByStore",
        "OwnedByBook",
        "OwnedByInventory",
        "OwnedByQuickbar",
        "Indestructible",
    ] {
        assert_eq!(drag_data_default(field), Some("0"), "{field}");
    }
}

/// 0x0060DD80 files each attribute under the CRC-32 of its exact UTF-16 name (Crc32Wide 0x004CA9A0 folds no case):
/// another case, a near name or a name the constructor never made finds nothing.
#[test]
fn drag_data_0x0060dd80_files_only_its_seventeen_names_exactly() {
    for field in [
        "itemtag",
        "ITEMTAG",
        "StackSize ",
        "Stacksize",
        "AbilityId",
        "",
        "DragData",
        "Dragging",
        "Owned",
    ] {
        assert_eq!(drag_data_default(field), None, "{field:?}");
    }
}

/// Deleting a DragData through its second base (0x0060E690) or its third (0x0060E6A0), both to 0x0060E820, or
/// through its interface's thunk 0x0060E6B0, destroys every attribute and its SmartObject base (~DragData
/// 0x0060E6C0, 0x005C5B30): nothing of one drag outlives it, so the next drag's fields read as the constructor
/// leaves them (0x0060DD80), however many drags came before.
#[test]
fn a_deleted_drag_leaves_no_field_to_the_next() {
    let strings = [
        "DragImage",
        "ItemTag",
        "RefTemplate",
        "DragSource",
        "OnPickupCallback",
        "OnValidDropCallback",
        "OnInvalidDropCallback",
        "DragAbortAttribute",
    ];
    let numbers = [
        "AbilityID",
        "ObjectID",
        "StackSize",
        "InfiniteStock",
        "OwnedByStore",
        "OwnedByBook",
        "OwnedByInventory",
        "OwnedByQuickbar",
        "Indestructible",
    ];
    for _drag in 0..2 {
        for field in strings {
            assert_eq!(drag_data_default(field), Some(""), "{field}");
        }
        for field in numbers {
            assert_eq!(drag_data_default(field), Some("0"), "{field}");
        }
    }
}

/// 0x0060F3D0 gives a loaded Tooltips four calls in this order: a press of the left button to the view (event type
/// 2, button 0, 0x0060F4F6), a move to the same point (0x0060F51E), a zero-time step (0x0060F532), then the invoke
/// (0x0060F56E).
#[test]
fn handle_message_start_dragging_message_presses_moves_steps_then_invokes() {
    let calls = handle_message_start_dragging_message((1.0, 2.0));
    assert_eq!(calls[0], StartDraggingCall::Press(START_DRAGGING_BUTTON));
    assert_eq!(START_DRAGGING_BUTTON, 0);
    assert_eq!(calls[1], StartDraggingCall::Move);
    assert_eq!(calls[2], StartDraggingCall::Step(0.0));
    assert!(matches!(calls[3], StartDraggingCall::Invoke(_)));
    assert_eq!(calls.len(), 4);
}

/// 0x0060F3D0 invokes `Tooltips.StartDragging` with the message's +4 then +8 floats, each widened to a double
/// (0x0060F53E-0x0060F554): the float's own value, not the decimal's nearest double.
#[test]
fn handle_message_start_dragging_message_invokes_with_the_two_floats_widened() {
    let calls = handle_message_start_dragging_message((12.5, -3.0));
    assert_eq!(calls[3], StartDraggingCall::Invoke([12.5, -3.0]));
    let calls = handle_message_start_dragging_message((0.1, 0.0));
    assert_eq!(calls[3], StartDraggingCall::Invoke([f64::from(0.1_f32), 0.0]));
    assert_ne!(calls[3], StartDraggingCall::Invoke([0.1, 0.0]));
}

/// The floats a message leaves in the drag (`drag_message`) are the ones the invoke is made with, in the message's
/// order.
#[test]
fn handle_message_start_dragging_message_invokes_with_what_the_message_held() {
    let mut tree = crate::gui::tree::Tree::default();
    tree.drag_message("GUI.StartDragging 7 9.25");
    let calls = handle_message_start_dragging_message(tree.drag.at);
    assert_eq!(calls[3], StartDraggingCall::Invoke([7.0, 9.25]));
}

/// A drag ends by telling the movie it began over (0x0060F5E0), whether or not the pointer is over it still, and a
/// drag that began with no movie up and ends with none tells no one.
#[test]
fn a_drag_ends_by_telling_the_movie_it_began_in() {
    let mut d = ExternalDrag::default();
    d.start((0.0, 0.0));
    assert!(d.active);
    d.settle(Some("inventory".into()));
    assert!(d.tell_tooltips);
    d.stop(false);
    assert!(!d.active);
    d.settle(None);
    assert_eq!(d.end.as_deref(), Some("inventory"));
    let mut empty = ExternalDrag::default();
    empty.start((0.0, 0.0));
    empty.settle(None);
    empty.stop(false);
    empty.settle(None);
    assert_eq!(empty.end, None);
}

/// `HandleMessage_StopDraggingMessage` 0x0060F5E0 sets `GUI.Dragging` false (slot +0x54 of +0x194 called with 0,
/// 0x0060F616), whatever the message's bool.
#[test]
fn handle_message_stop_dragging_message_clears_the_dragging_attribute() {
    for value in [false, true] {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        d.settle(Some("inventory".into()));
        d.stop(value);
        assert!(!d.active);
        assert!(d.ending);
        assert!(!d.beginning);
    }
}

/// `HandleMessage_StopDraggingMessage` 0x0060F5E0 tells the front movie (the manager's list not empty and its last
/// not null, 0x0060F628-0x0060F63C) ahead of the one recorded when the drag began (+0x234, 0x0060F63E); with
/// neither a front movie nor a recorded one it tells no one (0x0060F646 jumps past the call).
#[test]
fn handle_message_stop_dragging_message_tells_the_front_movie_then_the_recorded_one() {
    // (case, the movie the drag began in, the message's bool, the movie in front at the end, who is told)
    for (case, began, value, front, told) in [
        (
            "the front movie first",
            Some("inventory"),
            false,
            Some("chargen"),
            Some("chargen"),
        ),
        (
            "the recorded movie when none is in front",
            Some("inventory"),
            true,
            None,
            Some("inventory"),
        ),
        ("no one without a movie", None, true, None, None),
    ] {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        d.settle(began.map(Into::into));
        d.stop(value);
        d.settle(front.map(Into::into));
        assert_eq!(d.end.as_deref(), told, "{case}");
    }
}

/// 0x0060F5E0 hands the message's bool (its +4) to `StopExternalDrag` as the one argument (0x0060F648-0x0060F669).
#[test]
fn handle_message_stop_dragging_message_keeps_the_messages_bool() {
    let mut d = ExternalDrag::default();
    d.start((0.0, 0.0));
    d.stop(true);
    assert!(d.end_value);
    d.start((0.0, 0.0));
    d.stop(false);
    assert!(!d.end_value);
}

/// 0x0060F5E0 clears the record (+0x234, 0x0060F6B1): a second stop with no movie in front tells no one.
#[test]
fn handle_message_stop_dragging_message_clears_the_record() {
    let mut d = ExternalDrag::default();
    d.start((0.0, 0.0));
    d.settle(Some("inventory".into()));
    d.stop(false);
    d.settle(None);
    assert_eq!(d.from, None);
    d.end = None;
    d.stop(false);
    d.settle(None);
    assert_eq!(d.end, None);
}
