use super::*;

const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<SubmissionInstruction id="dadefaultsub">
<SubmissionGroup id="shadows">
    requires shadows enabled
    shadows partitiongroup 0
    include shadowcaster 0 in part0, class opaque in part0
    select part0
    keep copy
    render with pass 1
    sort by material
</SubmissionGroup>
<SubmissionGroup id="opaque">
    exclude attribute hidden, class transparent
    include class opaque, class character # comment ignored
    trigger beginframe
    trigger endframe
    sort by distance farthest
    force semantic DepthOnly
</SubmissionGroup>
<SubmissionGroup id="rest">
    include all
    effect da_bloom.brightpass
    requires fbeffects
    speedtree renderAllFadedTrees
</SubmissionGroup>
</SubmissionInstruction>"#;

#[test]
fn reads_program_and_classifies_nodes() {
    let program = read(SAMPLE.as_bytes()).unwrap();
    assert_eq!(program.id, "dadefaultsub");
    assert_eq!(program.groups.len(), 3);

    // Shadows group: unnamed class created by `requires` + `shadows`, then `part0`.
    let shadows = &program.groups[0];
    assert_eq!(shadows.id, "shadows");
    assert_eq!(shadows.classes.len(), 2);
    assert_eq!(shadows.classes[0].gate, Gate::ShadowsEnabled);
    assert_eq!(shadows.classes[0].operations_at(OperationWhen::Before).len(), 1);
    assert_eq!(shadows.classes[0].operations_at(OperationWhen::After).len(), 1);
    assert_eq!(shadows.classes[1].name, "part0");
    assert!(shadows.classes[1].keep_copy);
    assert_eq!(shadows.classes[1].mode, RenderMode::Pass);
    assert_eq!(shadows.classes[1].pass, 1);

    // ParseMaterialCategory (0x004F6660) gives opaque bit 2 and character bit 10.
    let opaque = &program.groups[1];
    assert_eq!(opaque.exclusions.len(), 2);
    assert_eq!(opaque.classes[0].includes.len(), 1);
    assert_eq!(opaque.classes[0].includes[0].categories, 0x404);
    assert_eq!(opaque.classes[0].operations_at(OperationWhen::Before).len(), 2);
    assert_eq!(opaque.classes[0].operations_at(OperationWhen::After).len(), 1);
    assert_eq!(opaque.classes[0].operations_at(OperationWhen::PerObject).len(), 1);

    // Node in shadow partition 0 and opaque: kept as copy in shadows/part0, then claimed by opaque/0.
    let node = Node {
        categories: 4,
        partitions: 1,
        ..Node::default()
    };
    assert_eq!(
        program.classify(&node),
        vec![Placement { group: 0, cls: 1 }, Placement { group: 1, cls: 0 }]
    );

    // Hidden node is excluded from opaque, so it falls through to rest.
    let hidden = Node {
        categories: 4,
        attributes: 0x400, // ParseNodeFlagName (0x00472670)
        ..Node::default()
    };
    assert_eq!(
        program.classify(&hidden),
        vec![Placement { group: 0, cls: 1 }, Placement { group: 2, cls: 0 }]
    );

    // Node with no material is accepted by no class.
    let no_mat = Node {
        has_material: false,
        ..Node::default()
    };
    assert!(program.classify(&no_mat).is_empty());
}

#[test]
fn refuses_malformed_programs_and_falls_back() {
    // Line longer than 255 characters.
    let long_line = format!(
        "<SubmissionInstruction><SubmissionGroup>{}</SubmissionGroup></SubmissionInstruction>",
        "a".repeat(256)
    );
    assert_eq!(read_str(&long_line), None);

    // Unknown category name.
    assert_eq!(
        read_str(
            "<SubmissionInstruction><SubmissionGroup>include class bogus</SubmissionGroup></SubmissionInstruction>"
        ),
        None
    );

    // ParseTrigger (0x00473360) rejects the unknown-event sentinel.
    assert_eq!(
        read_str("<SubmissionInstruction><SubmissionGroup>trigger unknown</SubmissionGroup></SubmissionInstruction>"),
        None
    );

    // Mismatched tags.
    assert_eq!(
        read_str("<SubmissionInstruction><SubmissionGroup></Wrong></SubmissionInstruction>"),
        None
    );

    // Fallback on None or bad text.
    let loaded = read_or_fallback(None);
    assert!(loaded.fell_back);
    assert_eq!(loaded.program.groups.len(), 1);
    assert_eq!(
        loaded.program.classify(&Node::default()),
        vec![Placement { group: 0, cls: 0 }]
    );
}

#[test]
fn follows_comma_continuations_and_ignores_trailing_trigger_words() {
    let program = read_str(
        r#"<SubmissionInstruction><SubmissionGroup>
        InClUdE all in Main, , material A&amp;B in MAIN
        ExCePt attribute hidden, class transparent
        trigger endframe, unknown words
        EfFeCt bloom.first, bloom.second
        </SubmissionGroup></SubmissionInstruction>"#,
    )
    .unwrap();
    let group = &program.groups[0];
    assert_eq!(group.exclusions.len(), 2);
    let [class] = &group.classes[..] else {
        panic!("expected one class");
    };
    assert_eq!(class.name, "Main");
    assert_eq!(class.includes.len(), 2);
    assert_eq!(class.includes[1].name, "A&B");
    assert_eq!(class.operations.len(), 3);
    assert_eq!(class.operations[0].op_type, OperationType::EventTrigger);
    assert_eq!(class.operations[1].second, "first");
    assert_eq!(class.operations[2].second, "second");
}

#[test]
fn trigger_events_and_categories_match_engine_tables() {
    let trigger_event = |name| crate::frame_effect::event_named(name) as i32;
    assert_eq!(trigger_event("start"), 0);
    assert_eq!(trigger_event("STATICGEOM_START"), 5);
    assert_eq!(trigger_event("staticgeomend"), 6);
    assert_eq!(trigger_event("userdefined"), 10);

    assert_eq!(category_mask("transparent"), Some(1));
    assert_eq!(category_mask("LOWLOD"), Some(1u64 << 37));
    assert_eq!(category_mask("missing"), None);
    assert_eq!(attribute_bit("invisiblecaster"), Some(0x10000));
    assert_eq!(attribute_bit("missing"), None);
}

/// ParseFBEffectEvent (0x00455980) returns 0xB, which ParseTrigger (0x00473360) checks explicitly.
#[test]
fn unknown_trigger_returns_the_engine_sentinel() {
    assert_eq!(crate::frame_effect::event_named("unknown") as i32, 11);
}
