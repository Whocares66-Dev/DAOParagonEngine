use super::*;

/// `ItemTemplate::ReadDisplay` (0x007532E0) cuts an Icon at its last '.' (0x00753409, 0x00753411, 0x00753420),
/// whatever the extension is, and keeps one without a dot whole (rfind's npos).
#[test]
fn read_display_0x007532e0_cuts_an_icon_at_its_last_dot() {
    assert_eq!(icon_name("it_sword.dds"), "it_sword");
    assert_eq!(icon_name("it_sword.tga"), "it_sword");
    assert_eq!(icon_name("it.sword.dds"), "it.sword");
    assert_eq!(icon_name("it_sword"), "it_sword");
}

fn fields() -> TemplateFields {
    TemplateFields {
        icon: Some("it_sword.dds".into()),
        base_item: Some(3),
        localized_name: Some("Longsword".into()),
        description: Some("A blade.".into()),
        ability_id: Some(7),
    }
}

fn callers() -> ItemDisplay {
    ItemDisplay {
        name: "old name".into(),
        icon: "old icon".into(),
        description: "old text".into(),
        ability: 9,
    }
}

fn no_default(_: i32) -> Option<String> {
    None
}

/// `ItemTemplate::ReadDisplay` 0x007532E0 writes nothing with no template loaded (0x0075338C). A present Icon is
/// cut before its last '.' (0x00753411, 0x00753420), and bitm_base is not asked. An absent or empty Icon
/// (0x007533FD, 0x00753404, 0x00753475) gives bitm_base's DefaultIcon of the BaseItem, 0 for a template without it
/// (ReadFieldINT's default, 0x0075344A); the icon is written even when it comes out empty (0x0075347F).
#[test]
fn read_display_0x007532e0_writes_the_templates_icon_or_bitm_bases() {
    let mut out = callers();
    read_display(None, |_| Some("bitm".into()), &mut out);
    assert_eq!(out, callers());

    for (icon, expected) in [("it.sword.tga", "it.sword"), ("it_sword", "it_sword")] {
        let mut out = callers();
        let t = TemplateFields {
            icon: Some(icon.into()),
            ..fields()
        };
        let mut asked = false;
        read_display(
            Some(&t),
            |_| {
                asked = true;
                None
            },
            &mut out,
        );
        assert_eq!(out.icon, expected);
        assert!(!asked);
    }

    for icon in [None, Some(String::new())] {
        let mut out = callers();
        let t = TemplateFields { icon, ..fields() };
        let mut asked = None;
        read_display(
            Some(&t),
            |b| {
                asked = Some(b);
                Some("bitm_icon".into())
            },
            &mut out,
        );
        assert_eq!(out.icon, "bitm_icon");
        assert_eq!(asked, Some(3));
    }

    let t = TemplateFields {
        icon: None,
        base_item: None,
        ..fields()
    };
    let mut asked = None;
    let mut out = callers();
    read_display(
        Some(&t),
        |b| {
            asked = Some(b);
            None
        },
        &mut out,
    );
    assert_eq!(asked, Some(0));
    assert_eq!(out.icon, "");
}

/// `ItemTemplate::ReadDisplay` 0x007532E0 writes the name (0x0075351B), the description (0x007535BE) and the
/// ability (0x007535F0) only where the template has LocalizedName, Description and AbilityID, the caller's values
/// staying otherwise; the flag is the field's presence, not its text: a present LocString whose text comes out
/// empty (`LocString::GetText` 0x004D1EB0) still replaces the caller's.
#[test]
fn read_display_0x007532e0_writes_a_text_or_the_ability_only_where_present() {
    let mut out = callers();
    read_display(Some(&fields()), no_default, &mut out);
    assert_eq!(
        (out.name.as_str(), out.description.as_str(), out.ability),
        ("Longsword", "A blade.", 7)
    );

    let mut out = callers();
    let t = TemplateFields {
        localized_name: None,
        description: None,
        ability_id: None,
        ..fields()
    };
    read_display(Some(&t), no_default, &mut out);
    assert_eq!(
        (out.name.as_str(), out.description.as_str(), out.ability),
        ("old name", "old text", 9)
    );

    let mut out = callers();
    let t = TemplateFields {
        localized_name: Some(String::new()),
        description: Some(String::new()),
        ..fields()
    };
    read_display(Some(&t), no_default, &mut out);
    assert_eq!((out.name.as_str(), out.description.as_str()), ("", ""));
}
