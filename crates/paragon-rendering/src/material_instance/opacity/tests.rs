use super::*;

#[test]
fn apply_cutoff_to_mesh_0x00466930() {
    for (cutoff, mesh) in [
        // 0x0046696D-0x00466975: 1 or more returns at once, the mesh shown and its material untouched.
        (CUTOFF_FULL, CutoffToMesh::Kept),
        (2.0, CutoffToMesh::Kept),
        // 0x0046697D-0x004669A3: 0 or less hides the mesh and writes no opacity.
        (CUTOFF_HIDDEN, CutoffToMesh::Hidden),
        (-0.5, CutoffToMesh::Hidden),
        // 0x004669A6: between 0 and 1 the mesh is faded to the cutoff itself.
        (0.5, CutoffToMesh::Faded(0.5)),
        (0.999, CutoffToMesh::Faded(0.999)),
        (0.001, CutoffToMesh::Faded(0.001)),
    ] {
        assert_eq!(apply_cutoff_to_mesh(cutoff), mesh, "{cutoff}");
    }
}

#[test]
fn set_model_opacity_0x005cc7d0() {
    for (opacity, fade) in [
        // 0x005CC804-0x005CC829: within 0.001 of 1, either side, a tile's fade ends; from 1.001 too.
        (1.0, ModelOpacity::Ended),
        (1.0005, ModelOpacity::Ended),
        (0.9995, ModelOpacity::Ended),
        // The JNP at 0x005CC829 ends only on a strict less than 0.001: 0.998 and 1.002 fade, to themselves,
        // unclamped, and so do 0 and a value past 1 (0x005CC894 hands the opacity as given to
        // `SetMaterialOpacity`).
        (0.0, ModelOpacity::Faded(0.0)),
        (0.5, ModelOpacity::Faded(0.5)),
        (0.998, ModelOpacity::Faded(0.998)),
        (1.002, ModelOpacity::Faded(1.002)),
        (2.0, ModelOpacity::Faded(2.0)),
    ] {
        assert_eq!(set_model_opacity(opacity), fade, "{opacity}");
    }
    // The FCOMP at 0x005CC81E is unordered on a NaN: the JNP does not take the end, so it fades.
    assert!(matches!(set_model_opacity(f32::NAN), ModelOpacity::Faded(x) if x.is_nan()));
}

/// A tile's end is not a model's: 2 ends a model's fade (0x00A61346) but fades a tile's, and 0.9995 fades a model
/// but ends a tile.
#[test]
fn a_tile_ends_near_one_where_a_model_ends_from_one_up() {
    assert_eq!(apply_model_opacity(2.0), ModelOpacity::Ended);
    assert_eq!(set_model_opacity(2.0), ModelOpacity::Faded(2.0));
    assert_eq!(apply_model_opacity(0.9995), ModelOpacity::Faded(0.9995));
    assert_eq!(set_model_opacity(0.9995), ModelOpacity::Ended);
}

#[test]
fn chunk_tile_bounds_and_fade_follow_0x005cbd00_and_0x005cd180() {
    let mut active = 0usize;
    let mut tile = TileFadeState::fine_only([10.0, 20.0, 0.0], 5.0);
    // 5 / 0.777 < 80 -> clamped to 80 m; hysteresis = 5 * 0.1 = 0.5 m.
    assert_eq!(tile.bounds.switch_distance, 80.0);
    assert!((tile.bounds.hysteresis - 0.5).abs() < 1e-6);
    assert_eq!(TileBounds::of([0.0; 3], 200.0).hysteresis, 10.0);

    // Initial update near the tile settles on fine detail 0 without starting a fade.
    assert_eq!(
        tile.update(0.016, [10.0, 20.0, 0.0], &mut active),
        TileStep::Settled { active_detail: 0 }
    );
    assert_eq!(active, 0);
    // Within switch + hysteresis (80.5 m), stays on detail 0.
    assert_eq!(tile.update(0.016, [90.4, 20.0, 0.0], &mut active), TileStep::Unchanged);

    // Beyond 80.5 m, switches 0 -> 1 and begins a 0.1 s fade because detail 1 has no model.
    assert_eq!(
        tile.update(0.016, [91.0, 20.0, 0.0], &mut active),
        TileStep::StartedFade
    );
    assert_eq!((active, tile.fade_duration), (1, TILE_FADE_SECONDS));

    // First half (f = 0.25): incoming t = 0.5 (biased), outgoing previous = 1.0 (unbiased).
    assert_eq!(
        tile.update(0.025, [91.0, 20.0, 0.0], &mut active),
        TileStep::CrossFade {
            current: (1, 0.5, true),
            previous: (0, 1.0, false),
        }
    );
    // Second half (f = 0.75): incoming t = 1.0, outgoing previous = 0.5.
    match tile.update(0.05, [91.0, 20.0, 0.0], &mut active) {
        TileStep::CrossFade { current, previous } => {
            assert_eq!(current, (1, 1.0, true));
            assert_eq!((previous.0, previous.2), (0, false));
            assert!((previous.1 - 0.5).abs() < 1e-5, "{previous:?}");
        }
        other => panic!("expected CrossFade, got {other:?}"),
    }
    // Completion (f = 1.0): settles on detail 1 and decrements active count.
    assert_eq!(
        tile.update(0.03, [91.0, 20.0, 0.0], &mut active),
        TileStep::Settled { active_detail: 1 }
    );
    assert_eq!(active, 0);

    // Must cross inside switch - hysteresis (79.5 m) to switch back 1 -> 0.
    assert_eq!(tile.update(0.016, [89.8, 20.0, 0.0], &mut active), TileStep::Unchanged);
    assert_eq!(
        tile.update(0.016, [89.0, 20.0, 0.0], &mut active),
        TileStep::Settled { active_detail: 0 }
    );

    // Crowded fades (> 5 active) use 0.0001 s.
    let mut crowded = MAX_SMOOTH_TILE_FADES;
    let mut extra = TileFadeState::fine_only([0.0; 3], 0.0);
    assert_eq!(extra.bounds.switch_distance, 80.0);
    let _ = extra.update(0.016, [0.0; 3], &mut crowded);
    assert_eq!(
        extra.update(0.016, [100.0, 0.0, 0.0], &mut crowded),
        TileStep::StartedFade
    );
    assert_eq!(extra.fade_duration, TILE_FADE_CROWDED_SECONDS);
}
