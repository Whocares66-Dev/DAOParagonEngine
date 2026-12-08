/// While the GUI mode has the map screen up, when the highlight key is pressed the engine shall call the map's
/// `Map.ShowAllLabels` with "1", and with "0" when the key is let go.
/// [GameModeGUI::HandleMessage_ShowAllGuiLabelsMessage 0x007182E0; the key's two messages, Input::RegisterActions]
#[test]
fn the_held_highlight_key_shows_every_label_of_the_map() {
    let call = |show| {
        let c = super::show_all_labels(show);
        (c.movie, c.object, c.method, c.argument)
    };
    let on = (
        "map".to_owned(),
        "Map".to_owned(),
        "ShowAllLabels".to_owned(),
        Some("1".to_owned()),
    );
    assert_eq!(call(true), on);
    assert_eq!(call(false).3, Some("0".to_owned()));
}
