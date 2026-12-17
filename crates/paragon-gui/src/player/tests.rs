use super::*;

/// ResizeView (0x005111B0) leaves a full-size viewport unscaled. Below 1024 by
/// 768 the limiting side is the width through 4:3, then the height. These are
/// the drawing factors Ruffle needs after rounding the scale and its reciprocal.
#[test]
fn resize_view_0x005111b0_scales_the_viewport_to_fit_the_stage() {
    for (view, expected) in [
        ((1024, 768), 1.0),
        ((1920, 1080), 1.0),
        ((1280, 1024), 1.0),
        ((800, 600), 0.78125),
        ((640, 600), 0.625),
        ((1000, 900), f32::from_bits(0x3F79_FFFF)),
        ((800, 900), 0.78125),
        ((1280, 720), f32::from_bits(0x3F6F_FFFF)),
        ((1024, 700), f32::from_bits(0x3F69_5556)),
        ((900, 600), 0.78125),
        // Pillarboxed movie rectangles.
        ((1066, 600), 0.78125),
        ((1365, 768), 1.0),
    ] {
        assert_eq!(view_scale(view), f64::from(expected), "{view:?}");
    }
}

pub(super) fn load_screen(name: &str) -> Option<Gui> {
    use crate::gfx;
    use ruffle_render::backend::null::NullRenderer;

    let game_dir = std::env::var("PARAGON_GAME").ok()?;
    let index = std::sync::Arc::new(
        paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None).expect("open install"),
    );
    let mut atlases = paragon_assets::atlas::Atlases::new(index.clone());
    let raw = index.read(&format!("{name}.gfx")).expect("read screen");
    let (swf, _) = gfx::to_swf(&raw, &mut |n| atlases.image(n)).expect("convert screen");
    let own = gfx::stage_size(&swf).unwrap_or((1024, 768));
    let view = (1280, 720);
    let files = Box::new(move |url: &str| {
        let file = url.rsplit('/').next().unwrap_or("");
        let bytes = index.read(&file.replace(".swf", ".gfx")).ok()?;
        gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| s)
    });
    let init = [
        ("_root.Filename".to_owned(), Init::Str(name.to_owned())),
        ("_root.OriginalStageWidth".to_owned(), Init::Int(own.0 as i32)),
        ("_root.OriginalStageHeight".to_owned(), Init::Int(own.1 as i32)),
    ];
    let renderer = NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: view_scale(view),
    });
    let mut gui = Gui::new(
        Box::new(renderer),
        &swf,
        &format!("{name}.swf"),
        view,
        files,
        None,
        &init,
    )
    .expect("build screen player");
    for _ in 0..20 {
        gui.tick(16.7);
        if gui.is_ready() {
            break;
        }
    }
    assert!(gui.is_ready(), "{name} should become ready after preload ticks");
    gui.invoke("_root", "StartSceneFromGame", &[]);
    gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
    Some(gui)
}

#[test]
fn item_upgrade_binds_the_description_before_the_first_item_update() {
    let Some(mut gui) = load_screen("itemupgrade") else {
        return;
    };
    let panel = "_root.ScrollingDescription_mc.Scrollable_mc";
    assert!(gui.resolves(panel));
    assert_eq!(
        gui.get_variable("ItemUpgrade.mcDescription._target"),
        gui.get_variable(&format!("{panel}._target"))
    );
    gui.invoke("ItemUpgrade", "UpdateDescriptionText", &[]);
    assert_eq!(
        gui.get_variable(&format!("{panel}.TextField.text")),
        ExternalValue::String(String::new())
    );
}

#[test]
fn chanters_initial_layout_reads_the_placed_clips() {
    let Some(mut gui) = load_screen("chanters") else { return };
    for path in ["Chanters.nPrintyOrigY", "Chanters.nQuestNameOrigHeight"] {
        assert!(
            matches!(gui.get_variable(path), ExternalValue::Number(v) if v.is_finite()),
            "{path}"
        );
    }
}

#[test]
fn character_record_binds_the_page_button() {
    let Some(mut gui) = load_screen("characterrecord") else {
        return;
    };
    assert!(gui.resolves("CharacterRecord.mcPageFlipButton"));
}
