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
