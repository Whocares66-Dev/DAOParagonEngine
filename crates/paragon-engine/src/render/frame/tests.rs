use super::*;
use crate::render::frame_draw::SEMANTICS;
use crate::scripting::rules;
use paragon_assets::read_frame_effects;
use paragon_assets::{BindSubject, FrameEffectInstruction};
use paragon_core::rendering::frame_effects::effect_file::{FloatResource, Source, Step, Surface, Texture};
use paragon_core::rendering::frame_effects::effect_file::{Runtime, parse_size};

/// Programs compiled from effect files' texts, given by name to core's lists.
struct Compiled(Vec<Arc<Program>>);

impl EffectFiles for Compiled {
    fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
        self.0.iter().find(|p| p.id.eq_ignore_ascii_case(name)).cloned()
    }
}

const BLOOM: &str = r#"<Effect id="da_bloom" layer="10" minlod="0">
    <resources>
        <target id="BackBufferCopy" width="BACKBUFFER_WIDTH" height="BACKBUFFER_HEIGHT" format="A8R8G8B8" shared="true"/>
        <target id="Downsampled16" width="BACKBUFFER_WIDTH/2" height="BACKBUFFER_HEIGHT/2" format="A8R8G8B8" shared="true"/>
        <target id="LightMask" width="BACKBUFFER_WIDTH/2" height="BACKBUFFER_HEIGHT/2" format="A8R8G8B8" shared="true"/>
        <float id="Brightness" value="0.5" range="-1.0 1.0"/>
        <float id="Contrast" value="0.5" range="0 20"/>
        <float id="GlowIntensity" value="0.25" range="0.0 5.0"/>
        <float id="HBlurWidth" value="2" range="0 50"/>
        <runtime id="WindowWidth" value="backbuffer_width"/>
    </resources>
    <implementation>
        <stage id="default" event="EndFrame">
            <filter id="CreateParams" material="DABloom">
                fBrightness = Brightness
                fContrast = Contrast
                Decal0 = BackBufferCopy
                bind LightMask at 0
                run semantic GenerateAppliedLightMask
            </filter>
            <filter id="Blur" material="GaussianBlur">
                bind Downsampled16 at 0
                fBlurWidth = HBlurWidth
                fWindowWidth = WindowWidth
                Decal0 = LightMask
                run semantic HBlurBloom
            </filter>
            <filter id="Final" material="DABloom">
                bind BACKBUFFER at 0
                fGlowIntensity = GlowIntensity
                LightMaskDecal = LightMask
                run semantic FinalComp
            </filter>
            <filter id="Finish">
                copy BACKBUFFER to BackBufferCopy
            </filter>
        </stage>
    </implementation>
</Effect>"#;

fn program(text: &str) -> Arc<Program> {
    Arc::new(compile(&read_frame_effects(text.as_bytes()).expect("read")[0]))
}

fn named(id: &str, layer: u32, min_lod: i32, available: bool) -> Arc<Program> {
    Arc::new(Program {
        id: id.to_owned(),
        layer,
        min_lod,
        available,
        floats: vec![FloatResource {
            name: "Value".to_owned(),
            value: 1.0,
        }],
        vectors: Vec::new(),
        runtimes: Vec::new(),
        requires: Vec::new(),
        targets: Vec::new(),
        steps: Vec::new(),
    })
}

#[test]
fn a_file_makes_steps_in_order() {
    let bloom = program(BLOOM);
    assert_eq!(bloom.targets.len(), 3);
    let target = |name: &str| Surface::Target(name.into());
    let names: Vec<&str> = bloom
        .steps
        .iter()
        .map(|s| match s {
            Step::Draw(d) => SEMANTICS[d.semantic].name,
            Step::Copy { .. } => "copy",
        })
        .collect();
    assert_eq!(names, ["GenerateAppliedLightMask", "HBlurBloom", "FinalComp", "copy"]);
    let Step::Draw(mask) = &bloom.steps[0] else { panic!() };
    assert_eq!(mask.into, target("LightMask"));
    assert_eq!(mask.inputs[0], Texture::Target("BackBufferCopy".into()));
    assert_eq!(mask.values, [Source::Float(0), Source::Float(1)]);
    let Step::Draw(blur) = &bloom.steps[1] else { panic!() };
    assert_eq!(blur.into, target("Downsampled16"));
    assert_eq!(blur.values[1], Source::Runtime(Runtime::BackBufferWidth));
    let Step::Draw(comp) = &bloom.steps[2] else { panic!() };
    assert_eq!(comp.into, Surface::BackBuffer);
    assert_eq!(
        bloom.steps[3],
        Step::Copy {
            source: Surface::BackBuffer,
            destination: target("BackBufferCopy"),
        }
    );
}

/// An effect whose one filter copies the back buffer to `into`, with `Copied` its one target.
fn copying_to(into: &str) -> Arc<Program> {
    program(&copying_text(into))
}

/// The text of an effect that copies the back buffer into `into`.
fn copying_text(into: &str) -> String {
    format!(
        r#"<Effect id="da_copy" layer="1" minlod="0">
            <resources>
                <target id="Copied" width="BACKBUFFER_WIDTH" height="BACKBUFFER_HEIGHT" format="A8R8G8B8" shared="true"/>
            </resources>
            <implementation>
                <stage id="default" event="EndFrame">
                    <filter id="Copy">
                        copy BACKBUFFER to {into}
                    </filter>
                </stage>
            </implementation>
        </Effect>"#
    )
}

/// FBICopyBackbufferToTarget::Execute 0x0045D7B0 copies nothing without a target (its flag at +4 clear), but no
/// copy is ever made without one: FBParseCopy (0x00460A40) builds it only for a target it found (0x0045D780 is
/// called past the FindResource test), and refuses the line otherwise, so the effect is not read at all.
#[test]
fn fbi_copy_backbuffer_to_target_execute_0x0045d7b0_copies_nothing_without_a_target() {
    assert!(
        read_frame_effects(copying_text("Missing").as_bytes())
            .expect("read")
            .is_empty()
    );
    assert_eq!(
        read_frame_effects(copying_text("Copied").as_bytes())
            .expect("read")
            .len(),
        1
    );
}

/// FBICopyBackbufferToTarget::Execute 0x0045D7B0: a copy with its target copies the back buffer into that target's
/// surface (driver slot 0xCC, the whole surface).
#[test]
fn fbi_copy_backbuffer_to_target_execute_0x0045d7b0_copies_the_back_buffer_into_its_target() {
    let mut effects = FrameEffects::default();
    effects.load_named_by_material("da_copy", &mut Compiled(vec![copying_to("Copied")]));
    let plan = effects.plan();
    assert_eq!(plan.steps.len(), 1);
    let PlannedStep::Copy { source, destination } = &plan.steps[0] else {
        panic!("a copy")
    };
    assert_eq!(*source, Surface::BackBuffer);
    assert_eq!(*destination, Surface::Target("Copied".into()));
    assert!(plan.targets.iter().any(|t| t.name.as_ref() == "Copied"));
}

fn frame_buffer_effects_option(value: &str) -> paragon_core::gui::panels::options::Options {
    paragon_core::gui::panels::options::Options::from_texts(
        Some(&format!("[VideoOptions]\nEnableFrameBufferEffects={value}\n")),
        None,
    )
}

/// CClientOptions::ApplyChangedOptions 0x005E1370: a changed EnableFrameBufferEffects stores the option's byte
/// (+0x4C0, 0x005E1A1E) as the switch 0x00C1E8B5 (0x005E1A23): turned off clears it, turned on sets it.
#[test]
fn client_options_apply_changed_options_0x005e1370_stores_a_changed_frame_effects_option_as_the_switch() {
    let mut effects = FrameEffects::default();
    assert!(effects.frame_effects_enabled());
    assert!(apply_changed_options(
        &mut effects,
        None,
        &frame_buffer_effects_option("0")
    ));
    assert!(!effects.frame_effects_enabled(), "turned off: the switch cleared");
    assert!(apply_changed_options(
        &mut effects,
        None,
        &frame_buffer_effects_option("1")
    ));
    assert!(effects.frame_effects_enabled(), "turned on: the switch set");
}

/// ApplyChangedOptions 0x005E1A12: an unchanged EnableFrameBufferEffects jumps over the store, so the switch stays.
#[test]
fn client_options_apply_changed_options_0x005e1370_leaves_the_switch_for_an_unchanged_frame_effects_option() {
    let mut effects = FrameEffects::default();
    assert!(apply_changed_options(
        &mut effects,
        None,
        &frame_buffer_effects_option("0")
    ));
    assert!(
        !apply_changed_options(&mut effects, None, &frame_buffer_effects_option("0")),
        "unchanged: no store"
    );
    assert!(!effects.frame_effects_enabled());
}

/// ApplyChangedOptions 0x005E1370: a changed GraphicsDetailLevel goes through SetGraphicsDetailLevel (0x005E1B77),
/// which stores the level (0x00458ED3, 0x00BF22C8) an effect's `minlod` is held against; an unchanged one
/// (0x005E1B65) and a changed switch leave the level.
#[test]
fn client_options_apply_changed_options_0x005e1370_gives_the_frame_effects_a_changed_level() {
    let options = |effects: &str, level: &str| {
        paragon_core::gui::panels::options::Options::from_texts(
            Some(&format!(
                "[VideoOptions]\nEnableFrameBufferEffects={effects}\nGraphicsDetailLevel={level}\n"
            )),
            None,
        )
    };
    let mut effects = FrameEffects::default();
    let mut maps = ShadowMaps::at_start(&options("1", "3"));
    apply_changed_options(&mut effects, Some(&mut maps), &options("1", "2"));
    assert_eq!(maps.detail(), effects.detail());
    assert_eq!(effects.detail(), 2);
    assert!(apply_changed_options(&mut effects, None, &options("1", "3")));
    assert_eq!(effects.detail(), 3, "the level changed: stored");
    assert!(effects.frame_effects_enabled(), "the switch unchanged");
    assert!(
        !apply_changed_options(&mut effects, None, &options("1", "3")),
        "unchanged: no store"
    );
    assert!(apply_changed_options(&mut effects, None, &options("0", "3")));
    assert_eq!(effects.detail(), 3, "only the switch changed: the level stays");
    assert!(apply_changed_options(&mut effects, Some(&mut maps), &options("0", "0")));
    assert_eq!(maps.detail(), 0);
    assert!(!maps.enabled());
    assert_eq!(effects.detail(), 0);
    assert!(!effects.frame_effects_enabled());
}

/// The source the bloom's blur takes for fWindowWidth, its WindowWidth resource's attributes and kind as given.
fn window_width_source(attributes: &str, kind: Option<FrameEffectResourceKind>) -> Source {
    let text = BLOOM.replace(r#"value="backbuffer_width""#, attributes);
    let mut file = read_frame_effects(text.as_bytes()).expect("read").remove(0);
    if let Some(kind) = kind {
        let resource = file.resources.iter_mut().find(|r| r.id == "WindowWidth");
        resource.expect("resource").kind = kind;
    }
    let program = compile(&file);
    let Step::Draw(blur) = &program.steps[1] else { panic!() };
    blur.values[1].clone()
}

/// A parameter bound to a runtime resource takes the value its last `value` names, and none where the word is
/// unknown (kind 4, 0x0045DF94).
#[test]
fn a_parameter_takes_its_runtime_resources_last_value() {
    assert_eq!(
        window_width_source(r#"value="effect_time""#, None),
        Source::Runtime(Runtime::EffectTime)
    );
    assert_eq!(
        window_width_source(r#"value="backbuffer_width" expose="true" range="0 1""#, None),
        Source::Runtime(Runtime::BackBufferWidth)
    );
    assert_eq!(window_width_source(r#"value="frame_time""#, None), Source::Literal(0.0));
}

/// The kind is the runtime resource's own (+0x2C of the object the method is called on, 0x0045DF7C): a resource of
/// another kind with the same word is no runtime source.
#[test]
fn only_a_runtime_resource_names_a_runtime_value() {
    let words = r#"value="backbuffer_width""#;
    assert_eq!(
        window_width_source(words, None),
        Source::Runtime(Runtime::BackBufferWidth)
    );
    assert_eq!(
        window_width_source(words, Some(FrameEffectResourceKind::BackBuffer)),
        Source::Literal(0.0)
    );
    assert_eq!(
        window_width_source(words, Some(FrameEffectResourceKind::RenderTarget)),
        Source::Literal(0.0)
    );
}

/// A file's float resource starts its instance at the value its attributes give, in the file's order (compile, then
/// the instance made).
#[test]
fn a_files_float_starts_at_its_clamped_value() {
    let p = program(
        r#"<Effect id="x" layer="0" minlod="0">
            <resources>
                <float id="Clamped" range="0 2" value="9"/>
                <float id="Kept" value="9" range="0 2"/>
            </resources>
            <implementation></implementation>
        </Effect>"#,
    );
    let mut effects = FrameEffects::default();
    effects.load_named_by_material("x", &mut Compiled(vec![p]));
    let i = effects.loaded_effect("x").expect("made");
    assert_eq!(i.float("Clamped"), Some(2.0));
    assert_eq!(i.float("Kept"), Some(9.0));
}

/// The file a colour curve is loaded from (SetAreaColorCurve 0x00458990 for an area's, Startup 0x00458B10 for the
/// default), by the curve's name and the files the install has.
#[test]
fn set_area_color_curve_0x00458990_and_startup_0x00458b10_load_the_curves_file() {
    let rows: [(&str, &str, &[&str], &str); 4] = [
        // SetAreaColorCurve 0x00458990: a curve the install has is loaded under the area's own name (0x004589BB).
        (
            "the area's own",
            "cc_lothering",
            &["cc_lothering.dds"],
            "cc_lothering.dds",
        ),
        // TextureManager::Load 0x00845D80 loads `default_missing` (0x00C39DA0, at 0x008461CA) for a name it does
        // not find, and that, not the default curve, fills the area's slot (GetColorCurveTextureRef 0x004560D0
        // takes the default only empty).
        (
            "an area's the install lacks",
            "cc_lothering",
            &["default_missing.dds", "da_defaultcc.dds"],
            "default_missing.dds",
        ),
        // Startup 0x00458B10: the default curve is da_defaultcc (0x00AE74EC at 0x00458CDA), loaded under its own
        // name by Load 0x00458D04 where the install has it.
        (
            "the default",
            DEFAULT_COLOR_CURVE,
            &["da_defaultcc.dds"],
            "da_defaultcc.dds",
        ),
        // Load 0x00845D80 answers a missing da_defaultcc with default_missing (0x00C39DA0, at 0x008461CA): the
        // default slot 0x00C1EB20 is never left empty.
        (
            "a missing default",
            DEFAULT_COLOR_CURVE,
            &["default_missing.dds"],
            "default_missing.dds",
        ),
    ];
    for (case, name, files, loaded) in rows {
        let has = |f: &str| files.contains(&f);
        assert_eq!(texture_manager_load_file(name, has).as_deref(), Some(loaded), "{case}");
    }
}

/// A curve's texture is drawn at the picture's own size, whatever it is.
#[test]
fn set_area_color_curve_0x00458990_and_startup_0x00458b10_take_a_curve_whatever_its_size() {
    // Nothing between Load (0x004589C1) and the store (0x004589DB) checks the texture's size: a curve not 256 wide
    // is drawn at its own size. Nothing between Load 0x00458D04 and the store 0x00458D14 checks the default curve's
    // size.
    for (width, height) in [(4, 1), (2, 2)] {
        let picture = paragon_assets::Picture {
            width,
            height,
            rgba: vec![9; (width * height * 4) as usize],
        };
        let image = crate::render::stored_image(&picture);
        assert_eq!((image.width(), image.height()), (width, height));
    }
}

/// The renderer's start: da_distortion by its material, da_copybackbuffer by its `requires`, both on, the first
/// list in layer order; da_distortion has no EndFrame step and adds no target to the plan.
#[test]
fn what_the_renderer_loads_at_its_start() {
    let mut effects = FrameEffects::default();
    let copy = Program {
        steps: vec![Step::Copy {
            source: Surface::BackBuffer,
            destination: Surface::Target("BackBufferCopy".into()),
        }],
        targets: vec![TargetSize {
            name: "BackBufferCopy".into(),
            width: "BACKBUFFER_WIDTH".to_owned(),
            height: "BACKBUFFER_HEIGHT".to_owned(),
            shared: true,
            own_texture: true,
        }],
        ..Arc::into_inner(named("da_copybackbuffer", 1, 0, false)).expect("one holder")
    };
    let distortion = Program {
        requires: vec!["da_copybackbuffer".to_owned()],
        targets: vec![TargetSize {
            name: "DistortionMask".into(),
            width: "BACKBUFFER_WIDTH".to_owned(),
            height: "BACKBUFFER_HEIGHT".to_owned(),
            shared: true,
            own_texture: true,
        }],
        ..Arc::into_inner(named("da_distortion", 3, 0, false)).expect("one holder")
    };
    let mut files = Compiled(vec![Arc::new(copy), Arc::new(distortion)]);
    effects.load_named_by_material("da_distortion", &mut files);
    effects.load_named_by_material("da_distortion", &mut files);
    assert_eq!(effects.running_names(), ["da_copybackbuffer", "da_distortion"]);
    let plan = effects.plan();
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(plan.targets.len(), 1);
    assert_eq!(plan.targets[0].name.as_ref(), "BackBufferCopy");
}

/// An effect `id` of one render target T, sized 4 by 4 with the extra attributes `attributes`, that copies the back
/// buffer into T at EndFrame.
fn target_effect(id: &str, attributes: &str) -> Arc<Program> {
    Arc::new(compile(&target_effect_file(id, "T", attributes)))
}

/// The file of an effect `id` of one render target `target`, sized 4 by 4 with the extra attributes `attributes`,
/// that copies the back buffer into it at EndFrame.
fn target_effect_file(id: &str, target: &str, attributes: &str) -> FrameEffectFile {
    let text = format!(
        r#"<Effect id="{id}" layer="0" minlod="0">
            <resources>
                <target id="{target}" width="4" height="4" {attributes}/>
            </resources>
            <implementation>
                <stage id="s" event="EndFrame">
                    <filter id="f">
                        copy backbuffer to {target}
                    </filter>
                </stage>
            </implementation>
        </Effect>"#
    );
    read_frame_effects(text.as_bytes()).expect("read").remove(0)
}

/// The attributes of a shared target with a format.
const SHARED_MADE: &str = r#"format="A8R8G8B8" shared="true""#;

/// Create 0x00461C00, as the file's builder calls it: a target not created (0x00461C64) leaves +0x28 clear, and
/// OnEndElement 0x00469CC0 goes to error state 10 (0x00469E22, 0x00469E2C), which reads nothing more. The refused
/// target's effect and those after it are not there, whichever is asked for, and the ones before it are.
#[test]
fn create_0x00461c00_a_target_refused_ends_its_file() {
    let file = || {
        vec![
            target_effect_file("a", "One", r#"format="A8R8G8B8""#),
            target_effect_file("b", "Two", ""),
            target_effect_file("c", "Three", SHARED_MADE),
        ]
    };
    for asked in ["a", "b", "c"] {
        let mut shared = SharedTargets::default();
        let read = file_read(asked, file(), &mut shared).expect("the first effect is there");
        assert_eq!(read.id, "a", "{asked}");
        assert!(!shared.is_registered("Three"));
    }
    // With the refused target first nothing of the file is there.
    let mut shared = SharedTargets::default();
    let refused_first = vec![
        target_effect_file("b", "Two", ""),
        target_effect_file("a", "One", SHARED_MADE),
    ];
    assert!(file_read("a", refused_first, &mut shared).is_none());
    assert!(!shared.is_registered("One"));
}

/// Create 0x00461C00: every shared target made while a file is read is registered at once (RegisterSharedTarget
/// 0x00458E50 at 0x00461DCD), in every effect of the file and not only the one asked for, so a shared target with
/// nothing to make, in a later effect or a later file, is created by adopting it (0x00461C54) and its effect is
/// there.
#[test]
fn create_0x00461c00_a_file_registers_the_shared_targets_of_all_its_effects() {
    let mut shared = SharedTargets::default();
    let bare = r#"shared="true""#;
    // Alone, the bare shared target is refused.
    assert!(
        file_read(
            "b",
            vec![target_effect_file("b", "S", bare)],
            &mut SharedTargets::default()
        )
        .is_none()
    );
    let file = vec![
        target_effect_file("a", "S", SHARED_MADE),
        target_effect_file("b", "S", bare),
    ];
    let read = file_read("b", file, &mut shared).expect("adopted");
    assert_eq!(read.id, "b");
    assert!(shared.is_registered("S"));
    // A later file's.
    let later = file_read("c", vec![target_effect_file("c", "S", bare)], &mut shared).expect("adopted");
    assert_eq!(later.id, "c");
    assert!(later.targets[0].shared && !later.targets[0].own_texture);
    assert_eq!(later.targets[0].name.as_ref(), "S");
}

/// Three loads, of `a`, `a` and `b`: an area's list made of them, current.
fn three_loads(effects: &mut FrameEffects, files: &mut Compiled) {
    let none: &[(String, f32)] = &[];
    effects.load_area("area", [("a", none), ("a", none), ("b", none)], None, files);
    effects.set_scene_active("area");
}

/// Create 0x00461C00: an unshared target makes a new texture at each load (CreateRenderTarget at 0x00461D03, named
/// with "_FBE" 0x00AE7BC4 and the count 0x00C1EDAC) and is never registered (0x00461DC6), so two loads of one
/// effect and a load of another effect naming the same target draw into three textures, each load's own steps
/// naming its own. `shared` other than "true" leaves a target unshared.
#[test]
fn create_0x00461c00_gives_each_load_its_own_unshared_target() {
    let mut effects = FrameEffects::default();
    let mut files = Compiled(vec![
        target_effect("a", r#"format="A8R8G8B8""#),
        target_effect("b", r#"format="A8R8G8B8" shared="yes""#),
    ]);
    three_loads(&mut effects, &mut files);
    let plan = effects.plan();
    let names: Vec<Arc<str>> = plan.targets.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names.len(), 3);
    for name in &names {
        assert!(
            name.starts_with(&format!("T{}", paragon_core::rendering::frame_target::ANONYMOUS_SUFFIX)),
            "{name}"
        );
    }
    assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
    let into: Vec<Surface> = names.iter().map(|n| Surface::Target(n.clone())).collect();
    assert_eq!(copied_into(&plan).into_iter().cloned().collect::<Vec<_>>(), into);
    // The program read keeps the file's name for the next load.
    assert_eq!(files.0[0].targets[0].name.as_ref(), "T");
}

/// Create 0x00461C00: a shared target is the one registered under its name (adopted at 0x00461C54) at every load,
/// so two loads of an effect and another effect naming it draw into the one target of that name.
#[test]
fn create_0x00461c00_keeps_one_shared_target_across_loads() {
    let mut effects = FrameEffects::default();
    let mut files = Compiled(vec![target_effect("a", SHARED_MADE), target_effect("b", SHARED_MADE)]);
    three_loads(&mut effects, &mut files);
    let plan = effects.plan();
    let names: Vec<&str> = plan.targets.iter().map(|t| t.name.as_ref()).collect();
    assert_eq!(names, ["T"]);
    assert_eq!(copied_into(&plan), [&Surface::Target("T".into()); 3]);
}

/// An effect "e" whose resources are `lines`.
fn resource_file(lines: &str) -> String {
    format!(
        r#"<Effect id="e" layer="0" minlod="0">
            <resources>
                {lines}
            </resources>
            <implementation>
                <stage id="s" event="EndFrame">
                    <filter id="f">
                    </filter>
                </stage>
            </implementation>
        </Effect>"#
    )
}

/// The effect `lines` make, or None where it does not load.
fn read_resources(lines: &str) -> Option<FrameEffectFile> {
    read_frame_effects(resource_file(lines).as_bytes())
        .ok()
        .and_then(|effects| effects.into_iter().next())
}

/// StartResourceElement 0x00469980: a resource whose first attribute is not `id` (0x004699D8) pushes the error
/// state (0x004699E4-0x00469A01), and the effect does not load; `id` matches in any case.
#[test]
fn start_resource_element_0x00469980_needs_id_first() {
    assert!(read_resources(r#"<float id="F" value="1"/>"#).is_some());
    assert!(read_resources(r#"<float ID="F" value="1"/>"#).is_some());
    for line in [
        r#"<float value="1" id="F"/>"#,
        r#"<target width="4" id="T" format="A8R8G8B8"/>"#,
        r#"<float name="F"/>"#,
        "<float/>",
    ] {
        assert!(read_resources(line).is_none(), "{line}");
    }
}

/// StartResourceElement 0x00469980: the element's name, in any case, picks the kind CreateFrameBufferResource
/// 0x00461990 makes under the id (target 0, float 3, vector4f 4, runtime 5, backbuffer 1).
#[test]
fn start_resource_element_0x00469980_makes_the_kind_its_element_names() {
    let file = read_resources(
        r#"<TARGET id="T" format="A8R8G8B8"/>
        <Float id="F" value="1"/>
        <vector4F id="V" value="1 2 3 4"/>
        <Runtime id="R" value="backbuffer_width"/>
        <BackBuffer id="B" index="1"/>"#,
    )
    .expect("loads");
    let kinds: Vec<(&str, FrameEffectResourceKind)> = file.resources.iter().map(|r| (r.id.as_str(), r.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("T", FrameEffectResourceKind::RenderTarget),
            ("F", FrameEffectResourceKind::Float),
            ("V", FrameEffectResourceKind::Vector4f),
            ("R", FrameEffectResourceKind::Runtime),
            ("B", FrameEffectResourceKind::BackBuffer),
        ]
    );
}

/// StartResourceElement 0x00469980: any other element in the resources pushes the error state (0x00469B87), and the
/// effect does not load.
#[test]
fn start_resource_element_0x00469980_refuses_an_unknown_element() {
    for line in [
        r#"<texture id="X"/>"#,
        r#"<integer id="X" value="1"/>"#,
        r#"<targets id="X"/>"#,
    ] {
        assert!(read_resources(line).is_none(), "{line}");
    }
}

/// StartResourceElement 0x00469980: every attribute after the id goes to the resource, in order (vtable slot 0 at
/// 0x00469A43-0x00469A5E), and the id is none of them: a float's value and a target's size and sharing come from
/// them.
#[test]
fn start_resource_element_0x00469980_gives_the_resource_the_attributes_after_its_id() {
    let file = read_resources(
        r#"<target id="T" width="8" height="2" format="A8R8G8B8" shared="true"/>
        <float id="F" value="0.25" range="0 1"/>"#,
    )
    .expect("loads");
    let names: Vec<Vec<&str>> = file
        .resources
        .iter()
        .map(|r| r.attributes.iter().map(|(n, _)| n.as_str()).collect())
        .collect();
    assert_eq!(
        names,
        [vec!["width", "height", "format", "shared"], vec!["value", "range"]]
    );
    let program = compile(&file);
    assert_eq!(
        program.targets,
        [TargetSize {
            name: "T".into(),
            width: "8".to_owned(),
            height: "2".to_owned(),
            shared: true,
            own_texture: true,
        }]
    );
    assert_eq!(program.floats[0].value, 0.25);
}

/// StartResourceElement 0x00469980: `requires` in any case with `effectid` second (0x00469AE6) and a value queues
/// the effect it names (QueueFBEffectRequest 0x00457AA0), and makes no resource.
#[test]
fn start_resource_element_0x00469980_queues_a_required_effect() {
    let file = read_resources(
        r#"<requires id="r" effectid="da_copybackbuffer"/>
        <REQUIRES id="s" EffectId="da_other"/>"#,
    )
    .expect("loads");
    assert!(
        file.requirements
            .iter()
            .map(|r| (r.id.as_str(), r.effect_id.as_str()))
            .eq([("r", "da_copybackbuffer"), ("s", "da_other")])
    );
    assert!(file.resources.is_empty());
    assert_eq!(compile(&file).requires, ["da_copybackbuffer", "da_other"]);
}

/// StartResourceElement 0x00469980: a `requires` whose second attribute is not `effectid` pushes the error state
/// (0x00469B52), and the effect does not load.
#[test]
fn start_resource_element_0x00469980_refuses_a_requires_without_effectid_second() {
    for line in [
        r#"<requires id="r" effect="da_copybackbuffer"/>"#,
        r#"<requires id="r" layer="1" effectid="da_copybackbuffer"/>"#,
        r#"<requires effectid="da_copybackbuffer" id="r"/>"#,
    ] {
        assert!(read_resources(line).is_none(), "{line}");
    }
}

/// StartResourceElement 0x00469980: CreateFrameBufferResource 0x00461990 makes a back buffer resource at index 1,
/// so one with no `index` is at 1; one given keeps its own.
#[test]
fn start_resource_element_0x00469980_makes_a_back_buffer_at_index_1() {
    let file = read_resources(r#"<backbuffer id="B"/><backbuffer id="C" index="2"/>"#).expect("loads");
    let indices: Vec<i32> = file.resources.iter().map(|r| r.index).collect();
    assert_eq!(indices, [1, 2]);
}

/// The copies a plan makes, as their destinations.
fn copied_into(plan: &paragon_core::rendering::frame_effects::FramePlan) -> Vec<&Surface> {
    plan.steps
        .iter()
        .map(|s| match s {
            PlannedStep::Copy { destination, .. } => destination,
            PlannedStep::Draw(_) => panic!("a copy was planned"),
        })
        .collect()
}

/// An effect of two targets and a float whose filters, one a list of `lines`, each draw GenerateAppliedLightMask
/// (its first input is the texture parameter Decal0).
fn binding(filters: &[&str]) -> Arc<Program> {
    program(&binding_text(filters))
}

/// The text of [`binding`]'s effect.
fn binding_text(filters: &[&str]) -> String {
    let filters: String = filters
        .iter()
        .map(|lines| {
            format!(
                r#"<filter id="f" material="DABloom">
                {lines}
                run semantic GenerateAppliedLightMask
            </filter>"#
            )
        })
        .collect();
    format!(
        r#"<Effect id="da_binding" layer="1" minlod="0">
    <resources>
        <target id="One" width="4" height="4" format="A8R8G8B8" shared="true"/>
        <target id="Two" width="4" height="4" format="A8R8G8B8" shared="true"/>
        <float id="Weight" value="0.5" range="0 1"/>
    </resources>
    <implementation>
        <stage id="default" event="EndFrame">
            {filters}
        </stage>
    </implementation>
</Effect>"#
    )
}

/// Each draw's first input, in order.
fn decals(program: &Program) -> Vec<Texture> {
    program
        .steps
        .iter()
        .map(|s| match s {
            Step::Draw(d) => d.inputs[0].clone(),
            Step::Copy { .. } => panic!("a draw was planned"),
        })
        .collect()
}

/// An effect of two render targets (kind 0), A and B, a back buffer resource (kind 1), Depth, and a float, F, whose
/// one EndFrame filter holds `line`.
fn copy_file(line: &str) -> String {
    format!(
        r#"<Effect id="c" layer="0" minlod="0">
            <resources>
                <target id="A" width="64" height="64" format="A8R8G8B8" shared="true"/>
                <target id="B" width="64" height="64" format="A8R8G8B8" shared="true"/>
                <backbuffer id="Depth" index="1"/>
                <float id="F" value="0.5" range="0 1"/>
            </resources>
            <implementation>
                <stage id="s" event="EndFrame">
                    <filter id="f">
                        {line}
                    </filter>
                </stage>
            </implementation>
        </Effect>"#
    )
}

/// The instructions [`copy_file`]'s effect holding `line` reads.
fn instructions(line: &str) -> Vec<FrameEffectInstruction> {
    read_frame_effects(copy_file(line).as_bytes())
        .expect("read")
        .into_iter()
        .flat_map(|e| e.stages)
        .flat_map(|s| s.filters)
        .flat_map(|f| f.instructions)
        .collect()
}

/// The copies `line` adds to its filter: FBParseCopy 0x00460A40 adds one, or nothing on a line it refuses.
fn copies(line: &str) -> Vec<FrameEffectInstruction> {
    instructions(line)
        .into_iter()
        .filter(|i| matches!(i, FrameEffectInstruction::Copy { .. }))
        .collect()
}

/// The one copy `line` adds: its source, destination, filter and whether it reads the back buffer.
fn the_copy(line: &str) -> (String, String, i32, bool) {
    match copies(line).as_slice() {
        [
            FrameEffectInstruction::Copy {
                source,
                destination,
                filter,
                from_back_buffer,
            },
        ] => (source.clone(), destination.clone(), *filter, *from_back_buffer),
        other => panic!("{line}: one copy, not {other:?}"),
    }
}

/// FBParseCopy 0x00460A40: `copy A to B` between two render targets (kind 0, 0x00460C2E, 0x00460C32) adds a copy of
/// target A into target B (FBICopyTargetToTarget 0x0045D6F0), and the program copies A into B.
#[test]
fn fb_parse_copy_0x00460a40_copies_a_target_into_a_target() {
    let (source, destination, _, from_back_buffer) = the_copy("copy A to B");
    assert_eq!(
        (source.as_str(), destination.as_str(), from_back_buffer),
        ("A", "B", false)
    );
    assert_eq!(
        program(&copy_file("copy A to B")).steps,
        vec![Step::Copy {
            source: Surface::Target("A".into()),
            destination: Surface::Target("B".into()),
        }]
    );
}

/// FBParseCopy 0x00460A40: a "to" after the source is skipped, in any case (_wcsicmp 0x00460AB8), so the
/// destination is the first other word and `to` may be left out. A line that ends at the "to" adds nothing
/// (0x00460AD7).
#[test]
fn fb_parse_copy_0x00460a40_skips_the_to_before_the_destination() {
    for line in ["copy A to B", "copy A TO B", "copy A To B", "copy A B"] {
        let (source, destination, ..) = the_copy(line);
        assert_eq!((source.as_str(), destination.as_str()), ("A", "B"), "{line}");
    }
    assert!(copies("copy A to").is_empty());
}

/// FBParseCopy 0x00460A40: the filter is 5 (0x00460AA6) unless `filter point` (6, 0x00460B37) or `filter linear`
/// (7, 0x00460B51) follows the destination, in any case. Any other word after `filter` leaves 5, and a first word
/// that is not `filter` leaves 5 whatever follows (0x00460B69-0x00460B71).
#[test]
fn fb_parse_copy_0x00460a40_reads_the_filter_word_after_filter() {
    for (line, filter) in [
        ("copy A to B", 5),
        ("copy A to B filter point", 6),
        ("copy A to B FILTER Point", 6),
        ("copy A to B filter linear", 7),
        ("copy A to B Filter LINEAR", 7),
        ("copy A to B filter none", 5),
        ("copy A to B filter", 5),
        ("copy A to B nearest filter point", 5),
        ("copy A to B point", 5),
    ] {
        assert_eq!(the_copy(line).2, filter, "{line}");
    }
}

/// FBParseCopy 0x00460A40: a source of "backbuffer" in any case (EqualsNoCase 0x00460B92) copies the back buffer
/// into a render target or a back buffer resource (kind 0 or 1, 0x00460BB4-0x00460BBB; FBICopyBackbufferToTarget
/// 0x0045D780), whatever the filter word; into a target, the program copies the back buffer into it.
#[test]
fn fb_parse_copy_0x00460a40_copies_the_back_buffer_into_a_target_or_a_back_buffer_resource() {
    for (line, into) in [
        ("copy BACKBUFFER to A", "A"),
        ("copy backbuffer to A filter linear", "A"),
        ("copy BackBuffer to Depth", "Depth"),
    ] {
        let (_, destination, _, from_back_buffer) = the_copy(line);
        assert!(from_back_buffer, "{line}");
        assert_eq!(destination, into, "{line}");
    }
    assert_eq!(
        program(&copy_file("copy BACKBUFFER to A filter point")).steps,
        vec![Step::Copy {
            source: Surface::BackBuffer,
            destination: Surface::Target("A".into()),
        }]
    );
}

/// FBParseCopy (0x00460A40) requires exact target names, except for the backbuffer keyword.
#[test]
fn copy_rejects_missing_and_wrong_kind_resources() {
    for line in [
        "copy BACKBUFFER to Missing",
        "copy BACKBUFFER to F",
        "copy A to Missing",
        "copy Missing to B",
        "copy Depth to B",
        "copy A to Depth",
        "copy F to B",
        "copy A to F",
        "copy a to B",
        "copy A to b",
        "copy BACKBUFFER to a",
    ] {
        assert!(copies(line).is_empty(), "{line}");
    }
    assert!(the_copy("copy bAcKbUfFeR to B").3);
}

/// The binds `line` adds to its filter, as (subject, resource, slot, viewport mode): FBParseBind 0x00460CE0 adds one, or
/// nothing on a line it refuses.
fn binds(line: &str) -> Vec<(BindSubject, String, i32, u32)> {
    instructions(line)
        .into_iter()
        .filter_map(|i| match i {
            FrameEffectInstruction::Bind {
                subject,
                resource,
                index,
                viewport,
            } => Some((subject, resource, index, viewport as u32)),
            _ => None,
        })
        .collect()
}

/// The one bind `line` adds.
fn the_bind(line: &str) -> (BindSubject, String, i32, u32) {
    match binds(line).as_slice() {
        [one] => one.clone(),
        other => panic!("{line}: one bind, not {other:?}"),
    }
}

/// The surfaces the draws of a DABloom filter of `copy_file`'s effect holding `lines` go into.
fn drawn_into(lines: &str) -> Vec<Surface> {
    let text = copy_file(lines).replace(r#"<filter id="f">"#, r#"<filter id="f" material="DABloom">"#);
    program(&text)
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Draw(d) => Some(d.into.clone()),
            Step::Copy { .. } => None,
        })
        .collect()
}

/// FBParseBind 0x00460CE0: `bind A` of a render target (kind 0, 0x00460D8C) adds a bind of A at slot 0 with
/// viewport mode 0 (FBIBindTarget 0x0045E190 at 0x00460FAA), and the filter's draws after it go into A.
#[test]
fn fb_parse_bind_0x00460ce0_binds_a_target_at_slot_0() {
    assert_eq!(the_bind("bind A"), (BindSubject::Resource, "A".into(), 0, 0));
    assert_eq!(
        drawn_into("run semantic GenerateAppliedLightMask\nbind A\nrun semantic GenerateAppliedLightMask"),
        vec![Surface::BackBuffer, Surface::Target("A".into())]
    );
}

/// FBParseBind 0x00460CE0: `at N` after a target sets the slot to _wtoi(N) (0x00460E6D), so a word that is no
/// number is slot 0; "at" matches in any case (0x00460E31). After the slot the state is 3 (0x00460E77), which
/// compares each word to "viewport" alone (0x00460E81), so a second `at N` leaves the slot as it is.
#[test]
fn fb_parse_bind_0x00460ce0_reads_the_slot_after_at() {
    for (line, slot) in [
        ("bind A at 3", 3),
        ("bind A AT 2", 2),
        ("bind A at x", 0),
        ("bind A at 2 at 4", 2),
    ] {
        assert_eq!(the_bind(line), (BindSubject::Resource, "A".into(), slot, 0), "{line}");
    }
}

/// FBParseBind 0x00460CE0: a back buffer resource (kind 1) binds at its own index (+0x2C, 0x00460DA2), here 1, and
/// goes to state 3 (0x00460DA5), which compares each word to "viewport" alone (0x00460E81): an `at N` after it
/// leaves the slot as it is, and `viewport stored` sets mode 2.
#[test]
fn fb_parse_bind_0x00460ce0_binds_a_back_buffer_resource_at_its_own_index() {
    assert_eq!(the_bind("bind Depth"), (BindSubject::Resource, "Depth".into(), 1, 0));
    assert_eq!(
        the_bind("bind Depth at 0"),
        (BindSubject::Resource, "Depth".into(), 1, 0)
    );
    assert_eq!(
        the_bind("bind Depth viewport stored"),
        (BindSubject::Resource, "Depth".into(), 1, 2)
    );
}

/// At 0x00460CE0 a float ends the bind immediately, and an absent subject produces no bind.
#[test]
fn bind_requires_a_valid_subject() {
    for line in [
        "bind F",
        "bind F at 0",
        "bind F A",
        "bind",
        "bind Missing",
        "bind Missing at 0",
        "bind at 1",
        "bind viewport viewport stored",
    ] {
        assert!(binds(line).is_empty(), "{line}");
    }
}

/// FBParseBind 0x00460CE0: `bind backbuffer` adds a back buffer bind with the line's viewport mode and no slot
/// (FBIBindBackBuffer 0x0045E820 at 0x0046101C): whatever `at N` says, the draws after it go into the back buffer.
#[test]
fn fb_parse_bind_0x00460ce0_binds_the_back_buffer_whatever_the_slot() {
    assert_eq!(the_bind("bind BACKBUFFER").0, BindSubject::BackBuffer);
    let (subject, _, _, viewport) = the_bind("bind backbuffer at 0 viewport recalculate");
    assert_eq!((subject, viewport), (BindSubject::BackBuffer, 1));
    for rebind in ["bind BACKBUFFER", "bind BACKBUFFER at 0", "bind BACKBUFFER at 1"] {
        assert_eq!(
            drawn_into(&format!(
                "bind A\nrun semantic GenerateAppliedLightMask\n{rebind}\nrun semantic GenerateAppliedLightMask"
            )),
            vec![Surface::Target("A".into()), Surface::BackBuffer],
            "{rebind}"
        );
    }
}

/// FBParseBind 0x00460CE0: `bind null [at N]` adds an unbind of slot N, or 0 (FBIBindTarget with no target,
/// 0x00460FED-0x00460FF4), with viewport mode 0 whatever the line says (PUSH 0x0 at 0x00460FED).
#[test]
fn fb_parse_bind_0x00460ce0_unbinds_a_slot_for_null() {
    assert_eq!(the_bind("bind null"), (BindSubject::Unbind, String::new(), 0, 0));
    assert_eq!(the_bind("bind NULL at 1"), (BindSubject::Unbind, String::new(), 1, 0));
    assert_eq!(
        the_bind("bind null at 1 viewport stored"),
        (BindSubject::Unbind, String::new(), 1, 0)
    );
}

/// FBParseBind 0x00460CE0: before the subject, a word that is neither a resource nor a keyword is passed over
/// (state 0 stays 0, 0x00460E04).
#[test]
fn fb_parse_bind_0x00460ce0_passes_over_unknown_words_before_the_subject() {
    assert_eq!(
        the_bind("bind Missing A at 1"),
        (BindSubject::Resource, "A".into(), 1, 0)
    );
    assert_eq!(the_bind("bind to the backbuffer").0, BindSubject::BackBuffer);
}

/// FBParseBind 0x00460CE0: `viewport original|recalculate|stored` give modes 0, 1 and 2 (0x00460EAF-0x00460EF5),
/// any other word 0, and the reading stops after the mode's word (state 8, 0x00460EFD). After `at N` one "viewport"
/// leads to the mode (0x00460E93); after a target's name, or before any resource, a first "viewport" leads only to
/// state 6 (0x00460E5B, 0x00460DD3), which needs another before the mode is read (0x00460EAA).
#[test]
fn fb_parse_bind_0x00460ce0_reads_the_viewport_mode() {
    for (line, mode) in [
        ("bind A at 0 viewport original", 0),
        ("bind A at 0 viewport recalculate", 1),
        ("bind A at 0 viewport stored", 2),
        ("bind A at 0 VIEWPORT Stored", 2),
        ("bind A at 0 viewport bogus", 0),
        ("bind A at 0 viewport recalculate viewport stored", 1),
        ("bind A viewport stored", 0),
        ("bind A viewport viewport stored", 2),
    ] {
        assert_eq!(the_bind(line), (BindSubject::Resource, "A".into(), 0, mode), "{line}");
    }
    assert_eq!(
        the_bind("bind backbuffer viewport viewport stored"),
        (BindSubject::BackBuffer, String::new(), 0, 2)
    );
}

/// FBParseBind 0x00460CE0: resource names are matched exactly (FindResource 0x004602D0 at 0x00460D7E), the keywords
/// in any case (_wcsicmp 0x008E687B).
#[test]
fn fb_parse_bind_0x00460ce0_names_resources_exactly() {
    assert!(binds("bind a").is_empty());
    assert_eq!(the_bind("bind BackBuffer").0, BindSubject::BackBuffer);
    assert_eq!(the_bind("bind Null").0, BindSubject::Unbind);
    assert_eq!(the_bind("bind A At 1").2, 1);
}

/// The dumps `line` adds to its filter, as (target, path): FBParseDump 0x00461190 adds one, or nothing on a line it
/// refuses.
fn dumps(line: &str) -> Vec<(String, String)> {
    instructions(line)
        .into_iter()
        .filter_map(|i| match i {
            FrameEffectInstruction::Dump { target, path } => Some((target, path)),
            _ => None,
        })
        .collect()
}

fn dump_of(target: &str, path: &str) -> Vec<(String, String)> {
    vec![(target.to_owned(), path.to_owned())]
}

/// FBParseDump (0x00461190) takes a target and at most one path, defaulting to the target name plus .dds.
#[test]
fn dump_requires_a_render_target_and_reads_only_the_first_path() {
    for (line, target, path) in [
        ("dump A Shots/One.DDS", "A", "Shots/One.DDS"),
        ("dump\tB\tb.tga", "B", "b.tga"),
        ("dump A", "A", "A.dds"),
        ("dump B", "B", "B.dds"),
        ("dump A a.dds B b.dds", "A", "a.dds"),
        ("dump A F", "A", "F"),
    ] {
        assert_eq!(dumps(line), dump_of(target, path), "{line}");
    }
    for line in ["dump Depth", "dump Depth d.dds", "dump F", "dump F f.dds", "dump"] {
        assert!(dumps(line).is_empty(), "{line}");
    }
}

/// BindTargetToFilter (0x0045D2F0) assigns the first binding to all runs, including earlier ones.
#[test]
fn the_first_texture_target_applies_to_every_run_in_the_filter() {
    for (lines, count) in [
        ("Decal0 = One", 1),
        ("Decal0 = One\n Decal0 = Two", 1),
        (
            "run semantic GenerateAppliedLightMask\n Decal0 = One\n run semantic GenerateAppliedLightMask\n Decal0 = Two",
            3,
        ),
    ] {
        assert_eq!(
            decals(&binding(&[lines])),
            vec![Texture::Target("One".into()); count],
            "{lines}"
        );
    }
}

/// 0x0045D33E: only a render target (kind 0) is bound; a float leaves the parameter unbound. A name of no resource
/// is no binding at all: FBParseAssignment refuses the line (its lookup fails, 0x0046085D), so the effect is not
/// read.
#[test]
fn a_name_of_no_target_binds_nothing() {
    let program = binding(&["Decal0 = Weight"]);
    assert_eq!(decals(&program), [Texture::None]);
    assert!(
        read_frame_effects(binding_text(&["Decal0 = Nothing"]).as_bytes())
            .expect("read")
            .is_empty()
    );
}

/// GetTextureParameter 0x0045D150 reads the filter's own parameters: a parameter bound in one filter is unbound in
/// the next, which binds its own.
#[test]
fn each_filter_binds_its_own_texture_parameters() {
    let program = binding(&["Decal0 = One", "Decal0 = Two", ""]);
    assert_eq!(
        decals(&program),
        [
            Texture::Target("One".into()),
            Texture::Target("Two".into()),
            Texture::None
        ]
    );
}

/// Each step's draw: its semantic's name and the surface it is drawn into.
fn draws(program: &Program) -> Vec<(&'static str, Surface)> {
    program
        .steps
        .iter()
        .map(|s| match s {
            Step::Draw(d) => (SEMANTICS[d.semantic].name, d.into.clone()),
            Step::Copy { .. } => panic!("a draw was planned"),
        })
        .collect()
}

/// FBIRunSemantic::Execute (0x0045D890) draws valid semantics into the last bound target.
#[test]
fn only_valid_runs_draw_and_each_uses_the_current_target() {
    for (lines, targets) in [
        ("bind One at 0", &["One"][..]),
        (
            "bind One at 0\n run semantic NoSuchSemantic\n bind Two at 0\n run semantic NoSuchSemantic",
            &["Two"],
        ),
        (
            "bind One at 0\n run semantic GenerateAppliedLightMask\n run semantic GenerateAppliedLightMask\n bind Two at 0",
            &["One", "One", "Two"],
        ),
    ] {
        let expected: Vec<_> = targets
            .iter()
            .map(|&name| ("GenerateAppliedLightMask", Surface::Target(name.into())))
            .collect();
        assert_eq!(draws(&binding(&[lines])), expected, "{lines}");
    }
}

/// An effect whose targets are given by `targets`, the lines of its resources, and one filter (a stage with none is
/// refused, 0x00469D88).
fn sized(targets: &str) -> Arc<Program> {
    program(&format!(
        r#"<Effect id="da_sized" layer="1" minlod="0">
    <resources>
        {targets}
    </resources>
    <implementation>
        <stage id="default" event="EndFrame">
            <filter id="f" material="DABloom">
                run semantic GenerateAppliedLightMask
            </filter>
        </stage>
    </implementation>
</Effect>"#
    ))
}

/// ReadBackBufferSize 0x0045D9D0: a target with no width or height is the back buffer's size in that dimension
/// (0x0045DA03-0x0045DA0C); a size given is its own.
#[test]
fn a_target_with_no_size_is_the_back_buffers() {
    let program = sized(
        r#"<target id="Bare" format="A8R8G8B8"/>
        <target id="Wide" width="64" format="A8R8G8B8"/>
        <target id="Tall" height="32" format="A8R8G8B8"/>"#,
    );
    let sizes: Vec<(u32, u32)> = program
        .targets
        .iter()
        .map(|t| (parse_size(&t.width, 800, 600), parse_size(&t.height, 800, 600)))
        .collect();
    assert_eq!(sizes, [(800, 600), (64, 600), (800, 32)]);
}

/// An app with the frame effects, one effect in the first list, both frame systems and a real clock stepping `step`
/// seconds a frame.
fn frame_app(step: f32) -> App {
    let mut app = App::new();
    let mut world = paragon_core::world::World::default();
    world
        .frame_effects_mut()
        .load_named_by_material("x", &mut Compiled(vec![named("x", 0, 0, false)]));
    let mut real = Time::<Real>::default();
    real.update_with_duration(std::time::Duration::ZERO);
    real.update_with_duration(std::time::Duration::from_secs_f32(step));
    rules::rules_into(app.world_mut(), world);
    app.insert_resource(real)
        .init_resource::<Time<Virtual>>()
        .add_systems(Update, (cache_frame_parameters, tick));
    app
}

fn scene_camera(app: &mut App, far: f32) -> Entity {
    app.world_mut()
        .spawn((
            Projection::Perspective(PerspectiveProjection {
                near: 0.5,
                far,
                ..default()
            }),
            GameFrameEffects,
        ))
        .id()
}

fn effects(app: &App) -> &FrameEffects {
    rules::rules(app.world()).frame_effects()
}

/// The `scene_focalplane` an effect is given now.
fn focal_plane(app: &App) -> f32 {
    effects(app).focal_plane()
}

/// x's effect time now.
fn time(app: &App) -> f32 {
    effects(app).loaded_effect("x").expect("x").time()
}

/// When a frame's clocks are stepped, the frame effects shall hold the scene camera's far plane as their focal
/// plane.
/// 0x00455D6F-0x00455D71: each frame, `scene_focalplane` is the scene camera's far plane as it is that frame.
#[test]
fn renderer_cache_frame_parameters_0x00455d50_gives_the_effects_the_scene_cameras_far_plane() {
    let mut app = frame_app(0.25);
    let camera = scene_camera(&mut app, 300.0);
    app.update();
    assert_eq!(focal_plane(&app), 300.0);
    let mut projection = app.world_mut().get_mut::<Projection>(camera).expect("camera");
    if let Projection::Perspective(p) = projection.as_mut() {
        p.far = 500.0;
    }
    app.update();
    assert_eq!(focal_plane(&app), 500.0);
}

/// 0x00455D66: with no scene camera, `scene_focalplane` is not written: the last camera's far plane stands.
#[test]
fn renderer_cache_frame_parameters_0x00455d50_keeps_the_focal_plane_with_no_camera() {
    let mut app = frame_app(0.25);
    let camera = scene_camera(&mut app, 300.0);
    app.update();
    app.world_mut().despawn(camera);
    app.update();
    app.update();
    assert_eq!(focal_plane(&app), 300.0);
}

/// 0x00455D7D-0x00455D80 and 0x00455D8D-0x00455D90: the effect delta time is the frame's real time with a camera
/// and without, and an effect's own time advances by it (0x0045EEE0).
#[test]
fn renderer_cache_frame_parameters_0x00455d50_steps_the_effects_by_the_frame_time_with_and_without_a_camera() {
    let mut app = frame_app(0.25);
    app.update();
    assert_eq!(time(&app), 0.25);
    let camera = scene_camera(&mut app, 300.0);
    app.update();
    assert_eq!(time(&app), 0.5);
    app.world_mut().despawn(camera);
    app.update();
    assert_eq!(time(&app), 0.75);
}

/// `CClientExoApp::SetWorldClocksStopped` (0x005D5540) pauses application time, whereas `GameModeCutscene::Enter`
/// (0x00692980) clears `applicationTimePaused` so the application time continues advancing during a cutscene even if
/// the game was paused when the cutscene began. An effect's own time is not the application time: it adds the frame's
/// seconds each frame, paused or not (`FBEclipseResource::OnEvent` 0x0045EEE0 reads `frameSeconds`, which
/// `AdvanceApplicationTime` 0x0052AE80 sets ahead of its pause test).
#[test]
fn tick_pauses_application_time_on_world_pause_but_runs_during_cutscene_hold() {
    let application_time = |app: &App| effects(app).application_time();
    let mut app = frame_app(0.25);
    app.update();
    assert_eq!(application_time(&app), 0.25);
    assert_eq!(time(&app), 0.25);

    // Pausing outside a cutscene stops application time (`world_clocks_stopped() && !world_held()`).
    app.world_mut()
        .resource_mut::<paragon_core::world::state::timer::WorldClock>()
        .set_world_clocks_stopped(true);
    app.update();
    assert_eq!(application_time(&app), 0.25, "paused world freezes application time");
    assert_eq!(time(&app), 0.5, "an effect's own time runs through the pause");

    // Entering a cutscene while paused sets `world_held()` and clears `applicationTimePaused`.
    app.world_mut()
        .resource_mut::<paragon_core::world::state::timer::WorldClock>()
        .set_held(true);
    app.update();
    assert_eq!(
        application_time(&app),
        0.5,
        "cutscene hold keeps application time running even while paused"
    );

    // Leaving the cutscene clears `world_clocks_stopped()` too (matching `SetWorldClocksStopped(false)`).
    app.world_mut()
        .resource_mut::<paragon_core::world::state::timer::WorldClock>()
        .set_held(false);
    app.update();
    assert_eq!(application_time(&app), 0.75);
}

#[test]
fn curve_white_follows_each_channels_filtered_white_point() {
    let picture = paragon_assets::Picture {
        width: 4,
        height: 1,
        rgba: [0, 0, 255, 0, 254, 128, 255, 0, 255, 254, 255, 0, 255, 255, 255, 0].into(),
    };
    assert_eq!(curve_white(&picture), Vec3::new(0.5, 0.75, 0.125));
}

#[test]
fn curve_white_samples_the_middle_and_keeps_full_range_without_white() {
    let picture = paragon_assets::Picture {
        width: 2,
        height: 2,
        rgba: [0, 255, 0, 255, 255, 255, 240, 255, 0, 0, 0, 255, 254, 255, 250, 255].into(),
    };
    assert_eq!(
        curve_white(&picture),
        Vec3::new(0.75, 0.25 + 0.5 * (127.0 / 127.5), 1.0)
    );
    assert_eq!(ColourCurve::default().white, Vec3::ONE);
}

#[test]
fn curve_in_frame_space_prelinearizes_white_and_dequantizes_to_fp16() {
    use bevy::render::render_resource::TextureFormat;

    let picture = paragon_assets::Picture {
        width: 4,
        height: 1,
        rgba: [0, 0, 255, 0, 254, 128, 255, 0, 255, 254, 255, 0, 255, 255, 255, 0].into(),
    };
    let (hdr_white, hdr_image) = curve_in_frame_space(&picture);
    assert!(
        hdr_white.abs_diff_eq(
            crate::render::frame_space::srgb_to_linear_rgb(Vec3::new(0.5, 0.75, 0.125)),
            1e-6
        ),
        "{hdr_white}"
    );
    assert_eq!(hdr_image.texture_descriptor.format, TextureFormat::Rgba16Float);

    // A jagged +1/+3/+1/+3 quantized 256-entry curve smooths its second derivative while staying
    // within +-1.5/255 of the authored bytes and preserving exact black/white endpoints.
    let raw: Vec<f32> = (0..256)
        .map(|i| {
            let v = (i as f32 * 2.2 + if i % 2 == 0 { -0.6 } else { 0.6 }).clamp(0.0, 255.0);
            if i == 0 { 0.0 } else { v.round() }
        })
        .collect();
    let smoothed = dequantize_curve_channel(&raw);
    assert_eq!(smoothed[0], 0.0);
    assert_eq!(smoothed[255], 255.0);
    for (r, s) in raw.iter().zip(&smoothed) {
        assert!((s - r).abs() <= 1.5 + 1e-5, "raw={r}, smoothed={s}");
        if *r == 0.0 || *r == 255.0 {
            assert_eq!(*s, *r);
        }
    }
    let rms_d2 = |v: &[f32]| -> f32 {
        let slice = &v[10..100];
        let sum: f32 = slice.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).powi(2)).sum();
        (sum / (slice.len() - 2) as f32).sqrt()
    };
    assert!(
        rms_d2(&smoothed) < rms_d2(&raw) * 0.1,
        "raw d2={} vs smoothed d2={}",
        rms_d2(&raw),
        rms_d2(&smoothed)
    );

    // An already-linear curve (`da_defaultcc`) stays exact.
    let linear: Vec<f32> = (0..256).map(|i| i as f32).collect();
    let linear_out = dequantize_curve_channel(&linear);
    for (a, b) in linear.iter().zip(&linear_out) {
        assert!((a - b).abs() < 1e-5, "{a} vs {b}");
    }
}

#[test]
fn cache_frame_parameters_only_dirties_frame_effects_when_planes_change() {
    let mut app = App::new();
    app.init_resource::<FrameEffects>()
        .add_systems(Update, cache_frame_parameters);
    let camera = scene_camera(&mut app, 300.0);

    app.update();
    assert_eq!(app.world().resource::<FrameEffects>().focal_plane(), 300.0);
    let changed_after_first = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();

    // Unchanged near/far planes must not dirty FrameEffects.
    app.update();
    assert_eq!(
        app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
        changed_after_first
    );

    // Changing far plane updates and dirties FrameEffects.
    if let Projection::Perspective(p) = app.world_mut().get_mut::<Projection>(camera).unwrap().as_mut() {
        p.far = 450.0;
    }
    app.update();
    assert_eq!(app.world().resource::<FrameEffects>().focal_plane(), 450.0);
    assert_ne!(
        app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
        changed_after_first
    );
}

#[test]
fn follow_curve_does_not_dirty_colour_curves_when_unchanged() {
    let mut app = App::new();
    app.init_resource::<FrameEffects>()
        .init_resource::<ColourCurves>()
        .init_resource::<Assets<Image>>()
        .add_systems(Update, follow_curve);

    app.update();
    let changed = app.world().get_resource_ref::<ColourCurves>().unwrap().last_changed();

    app.update();
    assert_eq!(
        app.world().get_resource_ref::<ColourCurves>().unwrap().last_changed(),
        changed
    );
}

#[test]
fn follow_curve_reloads_area_curve_when_install_switches() {
    let base = std::env::temp_dir().join(format!("paragon_curve_switch_{}", std::process::id()));
    let dir_a = base.join("a");
    let dir_b = base.join("b");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(dir_a.join("packages/core/data")).unwrap();
    std::fs::create_dir_all(dir_b.join("packages/core/override")).unwrap();

    // Minimal 2x1 uncompressed 32-bit BGRA DDS in the second install only.
    let mut dds = vec![0u8; 128];
    dds[..4].copy_from_slice(b"DDS ");
    for (offset, value) in [
        (4, 124u32),
        (12, 1),
        (16, 2),
        (28, 1),
        (76, 32),
        (80, 0x41),
        (88, 32),
        (92, 0x00ff_0000),
        (96, 0x0000_ff00),
        (100, 0x0000_00ff),
        (104, 0xff00_0000),
    ] {
        dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    dds.extend_from_slice(&[0, 0, 0, 255, 255, 255, 255, 255]);
    std::fs::write(dir_b.join("packages/core/override/cc_test.dds"), &dds).unwrap();

    let first = Arc::new(paragon_assets::Index::build(&dir_a, None, None).unwrap());
    let second = Arc::new(paragon_assets::Index::build(&dir_b, None, None).unwrap());

    let mut effects = FrameEffects::default();
    let row = AreaRow {
        curve: "cc_test".into(),
        grade: Grade {
            brightness: Some(1.0),
            contrast: Some(1.0),
            hue: Some(0.0),
            saturation: Some(1.0),
        },
    };
    effects.load_area(
        "area",
        std::iter::empty::<(&str, &[(String, f32)])>(),
        Some(&row),
        &mut Compiled(Vec::new()),
    );
    effects.set_scene_active("area");
    assert_eq!(effects.curve(), Some("cc_test"));

    let mut app = App::new();
    app.insert_resource(effects)
        .init_resource::<ColourCurves>()
        .init_resource::<Assets<Image>>()
        .insert_resource(crate::world::level::Install(first))
        .add_systems(Update, follow_curve);

    // First install lacks cc_test.dds: caches the miss once without retrying every frame.
    app.update();
    assert!(matches!(
        &app.world().resource::<ColourCurves>().area,
        Some((name, None)) if name == "cc_test"
    ));
    let steady = app.world().get_resource_ref::<ColourCurves>().unwrap().last_changed();
    app.update();
    assert_eq!(
        app.world().get_resource_ref::<ColourCurves>().unwrap().last_changed(),
        steady
    );

    // Swapping Install (campaign switch) invalidates the cached curve and resolves cc_test.dds from the new install.
    app.world_mut().insert_resource(crate::world::level::Install(second));
    app.update();
    assert!(matches!(
        &app.world().resource::<ColourCurves>().area,
        Some((name, Some(_))) if name == "cc_test"
    ));
    assert_ne!(
        app.world().get_resource_ref::<ColourCurves>().unwrap().last_changed(),
        steady
    );

    let _ = std::fs::remove_dir_all(&base);
}
