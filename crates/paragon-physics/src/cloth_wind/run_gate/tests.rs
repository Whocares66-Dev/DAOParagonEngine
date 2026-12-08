use super::*;

/// shown, its bounding sphere is in the camera's frustum and the camera is not far.
/// [ObjectNodeCloth::Update 0x00563950: the leave at 0x00563AC3, the gate at 0x00563B6A-0x00563B93;
/// IGenericMeshFrustumCuller::TestNode 0x00A24930 writes the view gate]
#[test]
fn a_cloth_steps_only_while_on_shown_in_view_and_near() {
    for shown in [false, true] {
        for in_view in [false, true] {
            for far in [false, true] {
                let case = format!("shown {shown}, in view {in_view}, far {far}");
                assert!(!cloth_runs(false, shown, in_view, far), "{case}");
                assert_eq!(
                    cloth_runs(true, shown, in_view, far),
                    shown && in_view && !far,
                    "{case}"
                );
            }
        }
    }
}

/// `GetBoundingSphere` (0x00830780): the radius is the box's half diagonal, so a box of 6 by 8 by 0 has one of 5.
#[test]
fn the_radius_is_the_boxs_half_diagonal() {
    assert_eq!(
        bounding_sphere_radius(Vec3::new(-3.0, 0.0, 2.0), Vec3::new(3.0, 8.0, 2.0)),
        5.0
    );
}

/// The run gate (0x00563A5E): `TEST AH, 0x41` takes equal as near and an unordered compare (a NaN distance) too;
/// the squares are summed above float precision and only the sum is rounded (0x00563A2E-0x00563A56).
#[test]
fn the_run_gate_takes_equal_and_nan_as_near_and_sums_before_rounding() {
    let limit = RUN_DISTANCE_SQUARED.sqrt();
    assert!(is_near(Vec3::new(limit, 0.0, 0.0)));
    assert!(!is_near(Vec3::new(limit + 0.01, 0.0, 0.0)));
    assert!(is_near(Vec3::new(f32::NAN, 0.0, 0.0)));
    // A square of 0.0175 is under half a float's step at 10000 and is lost alone; two of them together pass it.
    assert!(is_near(Vec3::new(limit, 0.0175, 0.0)));
    assert!(!is_near(Vec3::new(limit, 0.0175, 0.0175)));
}

/// `GetBoundingSphere` (0x00830780): the centre is the middle of the box, not the mean.
#[test]
fn the_centre_is_the_middle_of_the_box() {
    assert_eq!(
        bounding_sphere_centre(Vec3::new(-1.0, 0.0, 2.0), Vec3::new(3.0, 4.0, 2.0)),
        Vec3::new(1.0, 2.0, 2.0)
    );
}
