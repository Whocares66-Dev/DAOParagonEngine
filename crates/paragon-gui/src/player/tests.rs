use super::*;

/// The factor Ruffle is given for the engine's scale `s` (the viewport's Scale divides what is drawn).
fn factor_of(s: f64) -> f64 {
    1.0 / s
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// `ResizeView` 0x005111B0: at 1024 by 768 and over (0x00511252-0x00511260) the scale stays 1.
#[test]
fn resize_view_0x005111b0_keeps_scale_one_from_1024_by_768_up() {
    assert_eq!(view_scale((1024, 768)), 1.0);
    assert_eq!(view_scale((1920, 1080)), 1.0);
    assert_eq!(view_scale((1280, 1024)), 1.0);
}

/// `ResizeView` 0x005111B0: under 1024 by 768 with width / height at most 4/3, the scale is 1024 / width
/// (0x005112A5), 4/3 itself included (the jump at 0x00511297 is taken on equal).
#[test]
fn resize_view_0x005111b0_scales_a_narrow_small_view_by_its_width() {
    assert!(close(view_scale((800, 600)), factor_of(1024.0 / 800.0)));
    assert!(close(view_scale((640, 600)), factor_of(1024.0 / 640.0)));
    assert!(close(view_scale((1000, 900)), factor_of(1024.0 / 1000.0)));
    // Tall enough but too narrow: still worked from the width.
    assert!(close(view_scale((800, 900)), factor_of(1024.0 / 800.0)));
}

/// `ResizeView` 0x005111B0: under 1024 by 768 with width / height over 4/3, the scale is 768 / height (0x0051129B).
#[test]
fn resize_view_0x005111b0_scales_a_wide_small_view_by_its_height() {
    // Seen in the game at 1280 by 720: drawn at 0.9375.
    assert!(close(view_scale((1280, 720)), 0.9375));
    assert!(close(view_scale((1024, 700)), factor_of(768.0 / 700.0)));
    assert!(close(view_scale((900, 600)), factor_of(768.0 / 600.0)));
}

/// `ResizeView` 0x005111B0 works the scale from the view's rectangle, the pillarbox's when there is one: a 16:9
/// rectangle 1066 by 600 is wider than 4/3 and is worked from its height, where its 1200 by 600 window would be
/// too.
#[test]
fn resize_view_0x005111b0_works_a_pillarboxed_view_from_its_own_size() {
    assert!(close(view_scale((1066, 600)), factor_of(768.0 / 600.0)));
    // A rectangle 1365 by 768 is no smaller than 1024 by 768: scale 1.
    assert_eq!(view_scale((1365, 768)), 1.0);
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
