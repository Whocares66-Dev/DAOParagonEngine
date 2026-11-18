//! The script command's requirements of the maths commands: Abs and Fabs, the x87 functions (Cos 0x0064EC30 to Sqrt
//! 0x0064EFA0, Pow 0x0064EF00), the vectors' (IsVectorEmpty 0x0064F010 to VectorToAngle 0x0064F310) and the distance
//! between two locations (0x00655B70), each pushing its result in place of the cells it pops, the cells beneath kept
//! ([`pushed`]). A cell of another type is the dispatch's (`dispatch::a_cell_of_the_wrong_type_ends_the_run`).

use super::*;
use crate::math::angle::{DEGREES_PER_RADIAN, RADIANS_PER_DEGREE};
use crate::scripting::commands::names::{
    ABS, ACOS, ANGLE_TO_VECTOR, ASIN, ATAN, COS, FABS, GET_DISTANCE_BETWEEN_LOCATIONS, GET_VECTOR_MAGNITUDE,
    GET_VECTOR_NORMALIZE, IS_VECTOR_EMPTY, LOG, POW, SIN, SQRT, TAN, VECTOR_TO_ANGLE,
};

/// Floats the x87 functions are asked at: small, large, negative, the edges of a float's range.
const SAMPLES: [f32; 14] = [
    0.0, 0.1, 0.5, 1.0, 1.5, 2.0, 3.0, 10.0, 45.0, 90.0, 1000.5, -0.3, -2.5, 1.0e-30,
];

/// The one float a command pushed.
fn float_pushed(command: u16, cells: &[Value]) -> f32 {
    match one_pushed(command, cells) {
        F(f) => f,
        other => panic!("command {command} pushed {other:?}"),
    }
}

/// The vector a command pushed.
fn vector_pushed(command: u16, cells: &[Value]) -> [f32; 3] {
    match pushed(command, cells).as_slice() {
        [F(x), F(y), F(z)] => [*x, *y, *z],
        other => panic!("command {command} pushed {other:?}"),
    }
}

/// A vector's cells as a script pushes them, z on top.
fn vector(x: f32, y: f32, z: f32) -> [Value; 3] {
    [F(z), F(y), F(x)]
}

/// An int case: given, pushed.
struct IntCase {
    case: &'static str,
    given: i32,
    pushed: i32,
}

/// When a script calls Abs, the script command shall immediately push the int with its sign dropped, i32::MIN wrapping to
/// itself. [ABS 0x0064EB80: `(x ^ x>>31) - x>>31` at 0x0064EBA7, 0x0064EBA9]
#[test]
fn abs_drops_the_sign_wrapping_the_least_int() {
    #[rustfmt::skip]
    let cases = [
        IntCase { case: "0", given: 0, pushed: 0 },
        IntCase { case: "7", given: 7, pushed: 7 },
        IntCase { case: "the greatest", given: i32::MAX, pushed: i32::MAX },
        IntCase { case: "-1", given: -1, pushed: 1 },
        IntCase { case: "-7", given: -7, pushed: 7 },
        IntCase { case: "-the greatest", given: -i32::MAX, pushed: i32::MAX },
        IntCase { case: "the least", given: i32::MIN, pushed: i32::MIN },
    ];
    for IntCase { case, given, pushed } in cases {
        assert_eq!(one_pushed(ABS, &[I(given)]), I(pushed), "{case}");
    }
}

/// When a script calls Fabs, the script command shall immediately push the float with its sign bit cleared, -0.0 and
/// -infinity included. [FABS 0x0064EBD0: the x87 FABS at 0x0064EBFB]
#[test]
fn fabs_clears_the_sign_bit() {
    let cases = [
        (0.0, 0.0),
        (2.5, 2.5),
        (f32::MAX, f32::MAX),
        (-2.5, 2.5),
        (-f32::MAX, f32::MAX),
        (-f32::MIN_POSITIVE, f32::MIN_POSITIVE),
        (-0.0, 0.0),
        (f32::NEG_INFINITY, f32::INFINITY),
    ];
    for (given, expected) in cases {
        assert_eq!(
            float_pushed(FABS, &[F(given)]).to_bits(),
            f32::to_bits(expected),
            "{given}"
        );
    }
    assert!(
        float_pushed(FABS, &[F(-f32::NAN)]).is_sign_positive(),
        "a NaN's sign cleared"
    );
}

/// When a script calls Cos, Sin, Tan or Acos, the script command shall immediately push the function of the float in
/// radians taken in double and rounded once to a float, NaN off Acos's domain. [COS 0x0064EC30, SIN 0x0064EC90, TAN
/// 0x0064ECF0, ACOS 0x0064ED50: FLD float then `_CIcos`, `_CIsin`, `_CItan`, `_CIacos` 0x008E5ED0, FSTP float]
#[test]
fn the_trigonometric_commands_take_radians_in_double() {
    let functions: [(u16, fn(f64) -> f64); 4] = [(COS, f64::cos), (SIN, f64::sin), (TAN, f64::tan), (ACOS, f64::acos)];
    for (command, f) in functions {
        for x in SAMPLES.iter().copied().chain(SAMPLES.iter().map(|x| -x)) {
            let expected = f(f64::from(x)) as f32;
            let got = float_pushed(command, &[F(x)]);
            assert!(
                got.to_bits() == expected.to_bits() || got.is_nan() && expected.is_nan(),
                "command {command} of {x}"
            );
        }
    }
    // The landmarks: Cos(pi) is -1, Sin(pi/2) 1, Acos(-1) pi, and Cos of 90 is of 90 radians.
    assert_eq!(float_pushed(COS, &[F(std::f32::consts::PI)]), -1.0);
    assert_eq!(float_pushed(SIN, &[F(std::f32::consts::FRAC_PI_2)]), 1.0);
    assert_eq!(float_pushed(ACOS, &[F(-1.0)]), std::f32::consts::PI);
    assert!((float_pushed(COS, &[F(90.0)]) + 0.448_073_6).abs() < 1e-6);
    assert!(float_pushed(ACOS, &[F(1.5)]).is_nan(), "off the domain, not clamped");
}

/// When a script calls Asin or Atan, the script command shall immediately push the function, in radians, of the float read
/// as degrees, the product with the exe's factor rounded to a float first, NaN off Asin's domain. [ASIN 0x0064EDB0: `FMUL
/// double` at 0x0064EDD4, FSTP float at 0x0064EDDA, `_CIasin` 0x008E8AC0; ATAN 0x0064EE20: 0x0064EE44, 0x0064EE4A,
/// `_CIatan` 0x008E9FD0; the factor 0x00AF14C0]
#[test]
fn asin_and_atan_read_their_argument_as_degrees() {
    let functions: [(u16, fn(f64) -> f64); 2] = [(ASIN, f64::asin), (ATAN, f64::atan)];
    for (command, f) in functions {
        for x in SAMPLES.iter().copied().chain(SAMPLES.iter().map(|x| -x)) {
            let radians = (f64::from(x) * RADIANS_PER_DEGREE) as f32;
            let expected = f(f64::from(radians)) as f32;
            let got = float_pushed(command, &[F(x)]);
            assert!(
                got.to_bits() == expected.to_bits() || got.is_nan() && expected.is_nan(),
                "command {command} of {x}"
            );
        }
    }
    // Atan(45) is about 0.6658, not pi/4 and not 1; past about 57.3 Asin has no answer.
    assert!((float_pushed(ATAN, &[F(45.0)]) - 0.665_773_8).abs() < 1e-6);
    assert!(float_pushed(ASIN, &[F(60.0)]).is_nan());
}

/// When a script calls Log or Sqrt, the script command shall immediately push +0.0 for an argument of 0 or below or a NaN,
/// else the natural log or the root taken in double and rounded once. [LOG 0x0064EE90: `FCOM`, `TEST AH,0x41` at 0x0064EEC1,
/// `_CIlog` at 0x0064EEC6; SQRT 0x0064EFA0: 0x0064EFCC, `_CIsqrt` at 0x0064EFD3]
#[test]
fn log_and_sqrt_answer_zero_off_their_domain() {
    let functions: [(u16, fn(f64) -> f64); 2] = [(LOG, f64::ln), (SQRT, f64::sqrt)];
    let positives = [
        1.0,
        std::f32::consts::E,
        100.0,
        0.5,
        4.0,
        0.25,
        2.0,
        9.0,
        f32::MAX,
        f32::MIN_POSITIVE,
        1.0e-45,
        f32::INFINITY,
    ];
    for (command, f) in functions {
        for x in positives {
            let expected = f(f64::from(x)) as f32;
            assert_eq!(
                float_pushed(command, &[F(x)]).to_bits(),
                expected.to_bits(),
                "command {command} of {x}"
            );
        }
        for x in [0.0, -0.0, -1.0, -4.0, f32::NEG_INFINITY, f32::NAN, -f32::NAN] {
            assert_eq!(
                float_pushed(command, &[F(x)]).to_bits(),
                0.0f32.to_bits(),
                "command {command} of {x}"
            );
        }
    }
}

/// A power's case: the base (popped first), the exponent, the float pushed.
struct Power {
    case: &'static str,
    base: f32,
    exponent: f32,
    pushed: f32,
}

/// When a script calls Pow, the script command shall immediately raise the first float popped to the second in double,
/// rounded once, a zero base with a negative or NaN exponent giving +0.0. [POW 0x0064EF00: the pops 0x0064EF0E, 0x0064EF2D;
/// `FUCOM`, `JP` at 0x0064EF4B; `FCOM ST2 / TEST AH,1` at 0x0064EF4D; `_CIpow` 0x0064EF60, FSTP float at 0x0064EF65]
#[test]
fn pow_raises_the_first_popped_to_the_second() {
    let double = |b: f32, e: f32| f64::from(b).powf(f64::from(e)) as f32;
    let cases = vec![
        Power {
            case: "3^2",
            base: 3.0,
            exponent: 2.0,
            pushed: 9.0,
        },
        Power {
            case: "2^3",
            base: 2.0,
            exponent: 3.0,
            pushed: 8.0,
        },
        Power {
            case: "2^-1",
            base: 2.0,
            exponent: -1.0,
            pushed: 0.5,
        },
        Power {
            case: "5^2",
            base: 5.0,
            exponent: 2.0,
            pushed: 25.0,
        },
        Power {
            case: "1.1^7.3",
            base: 1.1,
            exponent: 7.3,
            pushed: double(1.1, 7.3),
        },
        Power {
            case: "10^-2.5",
            base: 10.0,
            exponent: -2.5,
            pushed: double(10.0, -2.5),
        },
        Power {
            case: "0^-1",
            base: 0.0,
            exponent: -1.0,
            pushed: 0.0,
        },
        Power {
            case: "-0^-3",
            base: -0.0,
            exponent: -3.0,
            pushed: 0.0,
        },
        Power {
            case: "0^-0.5",
            base: 0.0,
            exponent: -0.5,
            pushed: 0.0,
        },
        Power {
            case: "0^NaN",
            base: 0.0,
            exponent: f32::NAN,
            pushed: 0.0,
        },
        Power {
            case: "-0^NaN",
            base: -0.0,
            exponent: f32::NAN,
            pushed: 0.0,
        },
        Power {
            case: "0^0",
            base: 0.0,
            exponent: 0.0,
            pushed: 1.0,
        },
        Power {
            case: "0^2",
            base: 0.0,
            exponent: 2.0,
            pushed: 0.0,
        },
        Power {
            case: "-0^0",
            base: -0.0,
            exponent: 0.0,
            pushed: 1.0,
        },
    ];
    for Power {
        case,
        base,
        exponent,
        pushed,
    } in cases
    {
        assert_eq!(
            float_pushed(POW, &[F(base), F(exponent)]).to_bits(),
            pushed.to_bits(),
            "{case}"
        );
    }
    for exponent in [-1.0, f32::NAN, 2.0] {
        assert!(
            float_pushed(POW, &[F(f32::NAN), F(exponent)]).is_nan(),
            "a NaN base goes to the CRT: NaN^{exponent}"
        );
    }
}

/// When a script calls IsVectorEmpty, the script command shall immediately push 1 where every component equals 0, -0.0
/// included, and 0 where any is else, a NaN or an infinity among them. [ISVECTOREMPTY 0x0064F010: `FCOM`, `TEST AH,0x44 /
/// JP` at 0x0064F050, 0x0064F05B, 0x0064F066; StackPushInteger at 0x0064F078]
#[test]
fn is_vector_empty_is_1_for_the_zero_vector_alone() {
    let zeros = [
        [0.0, 0.0, 0.0],
        [-0.0, 0.0, 0.0],
        [0.0, -0.0, 0.0],
        [0.0, 0.0, -0.0],
        [-0.0, -0.0, -0.0],
    ];
    for [x, y, z] in zeros {
        assert_eq!(one_pushed(IS_VECTOR_EMPTY, &vector(x, y, z)), I(1), "({x}, {y}, {z})");
    }
    for c in [
        1.0e-30,
        -1.0e-30,
        1.0,
        -2.0,
        f32::MAX,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        for [x, y, z] in [[c, 0.0, 0.0], [0.0, c, 0.0], [0.0, 0.0, c]] {
            assert_eq!(one_pushed(IS_VECTOR_EMPTY, &vector(x, y, z)), I(0), "({x}, {y}, {z})");
        }
    }
}

/// When a script calls GetVectorMagnitude, the script command shall immediately push the root of x*x + y*y then + z*z in
/// double, the sum stored as a float before the root and the root rounded to a float. [GETVECTORMAGNITUDE 0x0064F120:
/// `FADDP` at 0x0064F16C and 0x0064F170, the store at 0x0064F172, `_CIsqrt` at 0x0064F17A, 0x0064F17F]
#[test]
fn get_vector_magnitude_rounds_the_sum_then_the_root() {
    let samples = [
        [3.0f32, 4.0, 0.0],
        [1.0, 2.0, 2.0],
        [0.0, 0.0, 0.0],
        [-3.0, 0.0, -4.0],
        [0.0, -7.0, 0.0],
        [1.0, 1.0, 1.0],
        [0.1, 0.2, 0.3],
        [1.0e7, 1.0, 3.0],
        [12.345, -6.789, 0.001],
        [16_777_215.0, 16_777_213.0, 0.5],
        [1.0e-3, 2.5e3, -7.0e-4],
        [3.3e18, 1.1e18, 2.2e18],
        [1.0e20, 0.0, 0.0],
        [0.0, 0.0, -1.0e20],
        [1.0e-30, 0.0, 0.0],
        [1.0e-30, 1.0e-30, 1.0e-30],
        [0.0, f32::NEG_INFINITY, 0.0],
    ];
    for [x, y, z] in samples {
        let (dx, dy, dz) = (f64::from(x), f64::from(y), f64::from(z));
        let squared = ((dx * dx + dy * dy) + dz * dz) as f32;
        let expected = f64::from(squared).sqrt() as f32;
        assert_eq!(
            float_pushed(GET_VECTOR_MAGNITUDE, &vector(x, y, z)).to_bits(),
            expected.to_bits(),
            "({x}, {y}, {z})"
        );
    }
    assert_eq!(
        float_pushed(GET_VECTOR_MAGNITUDE, &vector(1.0e20, 0.0, 0.0)),
        f32::INFINITY,
        "the sum past a float"
    );
    assert!(float_pushed(GET_VECTOR_MAGNITUDE, &vector(1.0, 2.0, f32::NAN)).is_nan());
}

/// When a script calls GetVectorNormalize, the script command shall immediately push the zero vector where any component
/// equals 0, else `Vector3::Normalized`'s unit vector, (1, 0, 0) for one too short. [GETVECTORNORMALIZE 0x0064F1B0: the
/// tests at 0x0064F1FA, 0x0064F205, 0x0064F210; Normalized 0x00451A30 called at 0x0064F21B]
#[test]
fn get_vector_normalize_is_zero_for_any_zero_component() {
    let k = 1.0f32 / 13.0;
    let third = 1.0f32 / 3.0;
    let tiny = 1.0e-4;
    assert!(3.0 * tiny * tiny <= crate::math::NO_DIRECTION_SQUARED);
    #[rustfmt::skip]
    let cases = [
        ([3.0, 4.0, 12.0], [k * 3.0, k * 4.0, k * 12.0]),
        ([-3.0, 4.0, -12.0], [k * -3.0, k * 4.0, k * -12.0]),
        ([2.0, 2.0, 1.0], [third * 2.0, third * 2.0, third]),
        ([3.0, 4.0, 0.0], [0.0; 3]),
        ([0.0, 1.0, 1.0], [0.0; 3]),
        ([1.0, 0.0, 1.0], [0.0; 3]),
        ([0.0, 0.0, 0.0], [0.0; 3]),
        ([-0.0, 1.0, 1.0], [0.0; 3]),
        ([1.0, -0.0, 1.0], [0.0; 3]),
        ([1.0, 1.0, -0.0], [0.0; 3]),
        ([tiny, tiny, tiny], [1.0, 0.0, 0.0]),
        ([-tiny, tiny, -tiny], [1.0, 0.0, 0.0]),
    ];
    for ([x, y, z], expected) in cases {
        assert_eq!(
            vector_pushed(GET_VECTOR_NORMALIZE, &vector(x, y, z)),
            expected,
            "({x}, {y}, {z})"
        );
    }
    for [x, y, z] in [[f32::NAN, 1.0, 1.0], [1.0, f32::NAN, 1.0], [1.0, 1.0, f32::NAN]] {
        let v = vector_pushed(GET_VECTOR_NORMALIZE, &vector(x, y, z));
        assert!(v.iter().all(|c| c.is_nan()), "a NaN is not zero: {v:?}");
    }
}

/// When a script calls AngleToVector, the script command shall immediately push (sin a, cos a, 0) of a, the degrees times
/// the exe's factor negated and rounded to a float: counter-clockwise from +Y. [ANGLETOVECTOR 0x0064F260: the store at
/// 0x0064F2B4, FSINCOS, FLDZ at 0x0064F2E5]
#[test]
fn angle_to_vector_turns_counter_clockwise_from_plus_y() {
    for degrees in [0.0f32, 10.0, 33.3, 45.0, 90.0, 91.7, 180.0, -90.0, 270.0, 359.9, -12.5] {
        let a = f64::from((-f64::from(degrees) * RADIANS_PER_DEGREE) as f32);
        let expected = [a.sin() as f32, a.cos() as f32, 0.0];
        let got = vector_pushed(ANGLE_TO_VECTOR, &[F(degrees)]);
        assert_eq!(got.map(f32::to_bits), expected.map(f32::to_bits), "{degrees}");
    }
    // The landmarks: 90 points along -X, 0 along +Y.
    assert!((vector_pushed(ANGLE_TO_VECTOR, &[F(90.0)])[0] + 1.0).abs() < 1e-6);
    assert_eq!(vector_pushed(ANGLE_TO_VECTOR, &[F(0.0)]), [-0.0, 1.0, 0.0]);
}

/// When a script calls VectorToAngle, the script command shall immediately push atan2(-x, y) of the normalized vector, in
/// degrees, -180 to 180 from +Y, each step rounded to a float, -90 for a vector too short. [VECTORTOANGLE 0x0064F310;
/// `Vector3::ToAngle` 0x004EE570: `FCHS` at 0x004EE576, 0x004EE580; DEGREES_PER_RADIAN 0x00AF0E50; Normalized 0x00451A30]
#[test]
fn vector_to_angle_is_the_bearing_from_plus_y() {
    let samples = [
        [0.0f32, 1.0, 0.0],
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [-0.0, -1.0, 0.0],
        [0.3, 0.7, 0.0],
        [-1.7, 2.9, 0.4],
        [12.345, -6.789, 1.0],
        [-0.001, -5.0, 0.0],
        [7.0, 0.01, -3.0],
        [-123.4, 56.7, 8.9],
        [-1.0, 0.0, 5.0],
        [-2.0, 2.0, 100.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0e-4, 0.0],
    ];
    for [x, y, z] in samples {
        let n = Vec3::new(x, y, z).normalized();
        let radians = f64::from(-n.x).atan2(f64::from(n.y)) as f32;
        let expected = (f64::from(radians) * DEGREES_PER_RADIAN) as f32;
        assert_eq!(
            float_pushed(VECTOR_TO_ANGLE, &vector(x, y, z)).to_bits(),
            expected.to_bits(),
            "({x}, {y}, {z})"
        );
    }
    // The landmarks: -X is 90, +X -90, straight back -180 for +0.0 and 180 for -0.0.
    assert!((float_pushed(VECTOR_TO_ANGLE, &vector(-1.0, 0.0, 0.0)) - 90.0).abs() < 1e-3);
    assert!((float_pushed(VECTOR_TO_ANGLE, &vector(0.0, -1.0, 0.0)) + 180.0).abs() < 1e-3);
    assert!((float_pushed(VECTOR_TO_ANGLE, &vector(-0.0, -1.0, 0.0)) - 180.0).abs() < 1e-3);
}

/// A location's cell, kept in `w`, in `area` at `position`.
fn location(w: &mut World, area: u32, position: Vec3) -> Value {
    let l = crate::game::commands::Location {
        area,
        position,
        ..Default::default()
    };
    Value::Engine(Engine {
        kind: crate::game::commands::LOCATION,
        id: w.keep(EngineData::Location(l)),
    })
}

/// Two locations' areas and positions, and the distance.
struct Apart {
    case: &'static str,
    a: (u32, Vec3),
    b: (u32, Vec3),
    distance: f32,
}

/// When a script asks the distance between two locations, the script command shall immediately push the 3-D distance,
/// the squares' sum rounded to a float before the root, in either order, and -1.0 for two areas. [GETDISTANCEBETWEEN-
/// LOCATIONS 0x00655B70: the areas compared at 0x00655BC7, SUBPS 0x00655BFE, 0x00655C22, 0x00655C2F; -1.0 at 0x00AE2E00]
#[test]
fn the_distance_between_locations_is_3d_in_one_area() {
    #[rustfmt::skip]
    let cases = [
        Apart { case: "3, 4, 12 apart", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (5, Vec3::new(4.0, 6.0, 15.0)), distance: 13.0 },
        Apart { case: "one place", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (5, Vec3::new(1.0, 2.0, 3.0)), distance: 0.0 },
        Apart { case: "straight down", a: (0, Vec3::ZERO), b: (0, Vec3::new(0.0, 0.0, -2.0)), distance: 2.0 },
        Apart { case: "two areas, one place", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (6, Vec3::new(1.0, 2.0, 3.0)), distance: -1.0 },
        Apart { case: "two areas apart", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (6, Vec3::new(4.0, 6.0, 15.0)), distance: -1.0 },
    ];
    for Apart { case, a, b, distance } in cases {
        for (first, second) in [(a, b), (b, a)] {
            let mut w = world();
            let cells = [location(&mut w, first.0, first.1), location(&mut w, second.0, second.1)];
            let ran = call(&mut w, OBJECT_INVALID, GET_DISTANCE_BETWEEN_LOCATIONS, &cells);
            assert_eq!(ran.stack, [F(distance)], "{case}");
        }
    }
    for (a, b) in [
        (Vec3::new(0.1, 0.2, 0.3), Vec3::new(7.7, -1.3, 2.2)),
        (Vec3::new(1.0e3, 3.0, 0.5), Vec3::ZERO),
    ] {
        let d = b - a;
        let sum = (f64::from(d.x) * f64::from(d.x) + f64::from(d.y) * f64::from(d.y) + f64::from(d.z) * f64::from(d.z))
            as f32;
        let mut w = world();
        let cells = [location(&mut w, 1, a), location(&mut w, 1, b)];
        let ran = call(&mut w, OBJECT_INVALID, GET_DISTANCE_BETWEEN_LOCATIONS, &cells);
        assert_eq!(ran.stack, [F(f64::from(sum).sqrt() as f32)], "{a:?} {b:?}");
    }
}
