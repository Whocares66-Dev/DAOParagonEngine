use super::*;

/// An empty movie whose own frame is `w` by `h` pixels: the header, the frame rectangle (16 bits a field), a
/// ShowFrame and the End.
fn empty_swf(w: u32, h: u32) -> Vec<u8> {
    const BITS: u32 = 16;
    const TWIPS: u32 = 20;
    let mut bits: Vec<bool> = (0..5).rev().map(|i| BITS >> i & 1 == 1).collect();
    for v in [0, w * TWIPS, 0, h * TWIPS] {
        bits.extend((0..BITS).rev().map(|i| v >> i & 1 == 1));
    }
    let mut swf = b"FWS\x08\0\0\0\0".to_vec();
    swf.extend(bits.chunks(8).map(|c| {
        c.iter()
            .enumerate()
            .fold(0u8, |b, (i, &on)| b | u8::from(on) << (7 - i))
    }));
    swf.extend_from_slice(&[0, 30, 1, 0]); // 30 frames a second, one frame
    swf.extend_from_slice(&[0x40, 0x00, 0, 0]); // ShowFrame (1), End (0)
    let len = swf.len() as u32;
    swf[4..8].copy_from_slice(&len.to_le_bytes());
    swf
}

fn gui(own: (u32, u32), view: (u32, u32)) -> Gui {
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: view_scale(view),
    });
    Gui::new(
        Box::new(renderer),
        &empty_swf(own.0, own.1),
        "test",
        view,
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap()
}

/// The hit test's point is the viewport's mapped through the view (`GFxMovieRoot::HitTest` 0x00950870), as a mouse
/// event's is: a 1024 by 768 movie in a 1920 by 1200 view is centred, so the viewport's (448, 216) is the stage's
/// corner and the tutorial box's arrow at (1891, 905) is the stage's (1443, 689) (#447: the raw point missed every
/// movie's shapes).
#[test]
fn a_viewport_point_is_the_centred_stage_point() {
    let mut g = gui((1024, 768), (1920, 1200));
    assert_eq!(g.viewport_to_stage(448.0, 216.0), (0.0, 0.0));
    assert_eq!(g.viewport_to_stage(1891.0, 905.0), (1443.0, 689.0));
}

/// `ScaleformManager::CreateMovieView` 0x00514940: a new view's background alpha is set to 0 (slot 0x84 given 0.0,
/// 0x00514A91), so only what the movie draws shows over the game, not its stage colour.
#[test]
fn create_movie_view_0x00514940_makes_the_background_transparent() {
    let mut g = gui((1024, 768), (1280, 1024));
    let alpha = g.with_player(|p| p.background_color().map(|c| c.a));
    assert_eq!(alpha, Some(0));
}

/// `ScaleformManager::CreateMovieView` 0x00514940: the view is made with its first frame not run (the definition's
/// slot 0x44 given 0, 0x00514A57); the first frame runs at the first advance.
#[test]
fn create_movie_view_0x00514940_runs_no_frame_at_creation() {
    let mut g = gui((1024, 768), (1280, 1024));
    assert!(!g.is_ready(), "nothing run as the view is made");
    g.tick(0.0);
    assert!(g.is_ready(), "the first advance runs the first frame");
}

/// `GFxMovieRoot::SetVariable` 0x0095A3B0 sets a variable on a clip that resolves: `_root.Filename`, the engine's
/// record name every movie is given at its start, takes (a clip reads as null through the external interface, and
/// every set on a clip's variable was refused as unresolved); a path under no clip does not.
#[test]
fn set_variable_0x0095a3b0_takes_on_the_root_clip() {
    let mut g = gui((1024, 768), (1280, 1024));
    g.tick(0.0);
    assert!(g.resolves("_root"));
    assert!(g.set_variable_took("_root.Filename", ExternalValue::String("navbar".into())));
    assert_eq!(g.get_variable("_root.Filename"), ExternalValue::String("navbar".into()));
    assert!(!g.resolves("_root.NoSuchClip"));
    assert!(!g.set_variable_took("_root.NoSuchClip._visible", ExternalValue::Bool(false)));
}

/// Under 1024 by 768 the view's scale makes the stage 1024 by 768 (`view_scale`): the viewport's middle is the
/// stage's.
#[test]
fn a_small_view_scales_its_point() {
    let mut g = gui((1024, 768), (800, 600));
    assert_eq!(g.viewport_to_stage(400.0, 300.0), (512.0, 384.0));
    assert_eq!(g.viewport_to_stage(0.0, 0.0), (0.0, 0.0));
}
