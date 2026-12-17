use super::*;

/// A channel chasing `target` from 0, having last stepped `last_step` over `last_dt`.
fn channel(target: f32, last_step: f32, last_dt: f32) -> Channel {
    Channel {
        target,
        current: 0.0,
        last_step,
        last_dt,
    }
}

// ClothWindChannel::Advance 0x00586270. At 0x0058627C the cap applies only to ordered dt > 0.05.
// Zero limit bypasses history writes even when history is already present (0x005862B0).
#[test]
fn elapsed_cap_and_unlimited_response() {
    for (dt, response, expected) in [(0.03, 2., 0.06), (0.05, 2., 0.1), (0.2, 2., 0.1), (0.05, 10., 0.5)] {
        let mut c = channel(1., 5., 0.5);
        c.advance(dt, response, 0.);
        assert_eq!(c.current, expected, "dt {dt}");
        assert_eq!((c.last_step, c.last_dt), (5., 0.5));
    }
    for limit in [0., 7.] {
        let mut c = channel(1., 0., 0.);
        c.advance(f32::NAN, 2., limit);
        assert!(c.current.is_nan());
        if limit != 0. {
            assert!(c.last_dt.is_nan());
        }
    }
}

// 0x00586291–0x0058629E stores the step as a float after the x87 product.
#[test]
fn the_step_uses_the_clamped_frame_and_current_difference() {
    let mut c = Channel {
        target: 1.1,
        current: 0.3,
        ..Default::default()
    };
    c.advance(0.03, 7.3, 0.);
    assert_eq!(c.current, 0.4752);
}

// 0x005862DA–0x005863AE. Only growing magnitudes with two positive time deltas are
// limited. The lower clamp runs before the upper one, even for a negative limit.
#[test]
fn rate_limit_and_history_depend_on_step_growth_and_elapsed_time() {
    for (target, last_step, last_dt, dt, limit, expected) in [
        (1., 10., 0.05, 0.05, 2., 0.5),
        (1., 0.5, 0.05, 0.05, 2., 0.5),
        (1., -0.5, 0.05, 0.05, 2., 0.5),
        (1., 0., 0.05, -0.01, 2., -0.099_999_994),
        (1., 0., 0., 0.05, 2., 0.5),
        (1., 0.01, 0.05, 0.05, 2., 0.1),
        (-1., 0.01, 0.05, 0.05, 2., -0.1),
        (1., 0.01, 0.05, 0.05, -2., -0.1),
        (-1., 0.01, 0.05, 0.05, -2., -0.1),
        (1., 0.01, 0.05, 0.05, f32::NAN, 0.5),
    ] {
        let mut c = channel(target, last_step, last_dt);
        c.advance(dt, 10., limit);
        assert_eq!(
            c.current, expected,
            "target={target}, prior={last_step}, dt={dt}, limit={limit}"
        );
        assert_eq!((c.last_step, c.last_dt), (expected, dt));
    }
}

// 0x00586270 with Redcliffe's response and limit. The recorded first dt enables the next clamp.
#[test]
fn a_limit_holds_a_growing_step_to_its_rate() {
    let mut c = channel(100., 0., 0.);
    c.advance(0.05, 10., 7.);
    assert_eq!(c.current, 50.);
    c.target = 1000.;
    c.advance(0.05, 10., 7.);
    assert_eq!(c.current, 50.35);
}
