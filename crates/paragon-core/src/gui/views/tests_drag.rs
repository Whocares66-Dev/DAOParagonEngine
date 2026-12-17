use super::super::{ExternalDrag, StartDraggingCall, drag_data_default, handle_message_start_dragging_message};

/// DragData 0x0060DD80 registers eight empty strings and nine zero-valued fields.
/// Names are case sensitive (Crc32Wide 0x004CA9A0).
#[test]
fn drag_data_defaults_by_field() {
    for (field, expected) in [
        ("DragImage", Some("")),
        ("ItemTag", Some("")),
        ("RefTemplate", Some("")),
        ("DragSource", Some("")),
        ("OnPickupCallback", Some("")),
        ("OnValidDropCallback", Some("")),
        ("OnInvalidDropCallback", Some("")),
        ("DragAbortAttribute", Some("")),
        ("AbilityID", Some("0")),
        ("ObjectID", Some("0")),
        ("StackSize", Some("0")),
        ("InfiniteStock", Some("0")),
        ("OwnedByStore", Some("0")),
        ("OwnedByBook", Some("0")),
        ("OwnedByInventory", Some("0")),
        ("OwnedByQuickbar", Some("0")),
        ("Indestructible", Some("0")),
        ("itemtag", None),
        ("ITEMTAG", None),
        ("StackSize ", None),
        ("Stacksize", None),
        ("AbilityId", None),
        ("", None),
        ("DragData", None),
        ("Dragging", None),
        ("Owned", None),
        ("NoSuchField", None),
    ] {
        assert_eq!(drag_data_default(field), expected, "{field:?}");
    }
}

/// StartDraggingMessage 0x0060F3D0 presses the left button, moves, steps at zero
/// and invokes Tooltips.StartDragging with the two message floats widened to doubles.
#[test]
fn start_dragging_calls_tooltips_in_order() {
    for (at, args) in [
        ((1.0, 2.0), [1.0, 2.0]),
        ((12.5, -3.0), [12.5, -3.0]),
        ((0.1, 0.0), [0.100_000_001_490_116_12, 0.0]),
    ] {
        assert_eq!(
            handle_message_start_dragging_message(at),
            [
                StartDraggingCall::Press(0),
                StartDraggingCall::Move,
                StartDraggingCall::Step(0.0),
                StartDraggingCall::Invoke(args),
            ],
            "{at:?}"
        );
    }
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

/// StopDraggingMessage 0x0060F5E0 clears GUI.Dragging and tells the current front movie,
/// falling back to the one recorded when the drag began.
#[test]
fn stop_dragging_tells_the_front_movie_or_the_recorded_one() {
    for (began, cancelled, front, told) in [
        (Some("inventory"), false, Some("chargen"), Some("chargen")),
        (Some("inventory"), false, None, Some("inventory")),
        (Some("inventory"), true, None, Some("inventory")),
        (None, true, None, None),
        (None, false, None, None),
    ] {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        assert!(d.active);
        d.settle(began.map(Into::into));
        assert!(d.tell_tooltips);
        d.stop(cancelled);
        assert!(!d.active && d.ending && !d.beginning);
        d.settle(front.map(Into::into));
        assert_eq!(d.end.as_deref(), told, "began={began:?}, front={front:?}");
        assert_eq!(d.end_value, cancelled);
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
