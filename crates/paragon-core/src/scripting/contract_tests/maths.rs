//! The script command's requirements of the maths commands: Abs and Fabs, the x87 functions (Cos 0x0064EC30 to Sqrt
//! 0x0064EFA0, Pow 0x0064EF00), the vectors' (IsVectorEmpty 0x0064F010 to VectorToAngle 0x0064F310) and the distance
//! between two locations (0x00655B70), each pushing its result in place of the cells it pops, the cells beneath kept
//! ([`pushed`]). A cell of another type is the dispatch's (`dispatch::a_cell_of_the_wrong_type_ends_the_run`).

use super::*;
use crate::scripting::commands::names::{
    ABS, ACOS, ANGLE_TO_VECTOR, ASIN, ATAN, COS, FABS, GET_DISTANCE_BETWEEN_LOCATIONS, GET_VECTOR_MAGNITUDE,
    GET_VECTOR_NORMALIZE, IS_VECTOR_EMPTY, LOG, POW, SIN, SQRT, TAN, VECTOR_TO_ANGLE,
};

/// Reference binary32 results for the x87 commands, rounded at each store cited below.
/// The inputs include both signs of zero. NaN payloads are unspecified.
fn check_float(command: u16, x: f32, bits: u32) {
    let got = float_pushed(command, &[F(x)]);
    if f32::from_bits(bits).is_nan() {
        assert!(got.is_nan(), "command {command} of {x}: {got}");
    } else {
        assert_eq!(got.to_bits(), bits, "command {command} of {x}: {got}");
    }
}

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

/// When a script calls Abs, the script command shall immediately push the int with its sign dropped, i32::MIN wrapping
/// to itself. [ABS 0x0064EB80: `(x ^ x>>31) - x>>31` at 0x0064EBA7, 0x0064EBA9]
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
    // input, cos, sin, tan, acos
    #[rustfmt::skip]
    let cases = [
        (0.0, [0x3F800000, 0x00000000, 0x00000000, 0x3FC90FDB]),
        (0.1, [0x3F7EB898, 0x3DCC7577, 0x3DCD7C44, 0x3FBC3D91]),
        (0.5, [0x3F60A940, 0x3EF57744, 0x3F0BDA7B, 0x3F860A92]),
        (1.0, [0x3F0A5140, 0x3F576AA4, 0x3FC75923, 0x00000000]),
        (1.5, [0x3D90DEAA, 0x3F7F5BD5, 0x41619F6B, 0x7FC00000]),
        (2.0, [0xBED51133, 0x3F68C7B7, 0xC00BD7B1, 0x7FC00000]),
        (3.0, [0xBF7D7026, 0x3E1081C3, 0xBE11F7B9, 0x7FC00000]),
        (10.0, [0xBF56CD64, 0xBF0B44F8, 0x3F25FAFA, 0x7FC00000]),
        (45.0, [0x3F067B80, 0x3F59D4D0, 0x3FCF54CB, 0x7FC00000]),
        (90.0, [0xBEE569E8, 0x3F64DCF7, 0xBFFF62BA, 0x7FC00000]),
        (1000.5, [0x3DC6DFFC, 0x3F7ECA46, 0x4123FCF9, 0x7FC00000]),
        (-0.3, [0x3F7490EF, 0xBE974E6D, 0xBE9E6153, 0x3FF01006]),
        (-2.5, [0xBF4D17BF, 0xBF193578, 0x3F3F3CDA, 0x7FC00000]),
        (1e-30, [0x3F800000, 0x0DA24260, 0x0DA24260, 0x3FC90FDB]),
        (-0.0, [0x3F800000, 0x80000000, 0x80000000, 0x3FC90FDB]),
        (-0.1, [0x3F7EB898, 0xBDCC7577, 0xBDCD7C44, 0x3FD5E224]),
        (-0.5, [0x3F60A940, 0xBEF57744, 0xBF0BDA7B, 0x40060A92]),
        (-1.0, [0x3F0A5140, 0xBF576AA4, 0xBFC75923, 0x40490FDB]),
        (-1.5, [0x3D90DEAA, 0xBF7F5BD5, 0xC1619F6B, 0x7FC00000]),
        (-2.0, [0xBED51133, 0xBF68C7B7, 0x400BD7B1, 0x7FC00000]),
        (-3.0, [0xBF7D7026, 0xBE1081C3, 0x3E11F7B9, 0x7FC00000]),
        (-10.0, [0xBF56CD64, 0x3F0B44F8, 0xBF25FAFA, 0x7FC00000]),
        (-45.0, [0x3F067B80, 0xBF59D4D0, 0xBFCF54CB, 0x7FC00000]),
        (-90.0, [0xBEE569E8, 0xBF64DCF7, 0x3FFF62BA, 0x7FC00000]),
        (-1000.5, [0x3DC6DFFC, 0xBF7ECA46, 0xC123FCF9, 0x7FC00000]),
        (0.3, [0x3F7490EF, 0x3E974E6D, 0x3E9E6153, 0x3FA20FAF]),
        (2.5, [0xBF4D17BF, 0x3F193578, 0xBF3F3CDA, 0x7FC00000]),
        (-1e-30, [0x3F800000, 0x8DA24260, 0x8DA24260, 0x3FC90FDB]),
];
    for (x, expected) in cases {
        for (command, bits) in [COS, SIN, TAN, ACOS].into_iter().zip(expected) {
            check_float(command, x, bits);
        }
    }
    // The landmarks: Cos(pi) is -1, Sin(pi/2) 1, Acos(-1) pi, and Cos of 90 is of 90 radians.
    assert_eq!(float_pushed(COS, &[F(std::f32::consts::PI)]), -1.0);
    assert_eq!(float_pushed(SIN, &[F(std::f32::consts::FRAC_PI_2)]), 1.0);
    assert_eq!(float_pushed(ACOS, &[F(-1.0)]), std::f32::consts::PI);
    assert!((float_pushed(COS, &[F(90.0)]) + 0.448_073_6).abs() < 1e-6);
    assert!(float_pushed(ACOS, &[F(1.5)]).is_nan(), "off the domain, not clamped");
}

/// When a script calls Asin or Atan, the script command shall immediately push the function, in radians, of the float
/// read as degrees, the product with the exe's factor rounded to a float first, NaN off Asin's domain. [ASIN
/// 0x0064EDB0: `FMUL double` at 0x0064EDD4, FSTP float at 0x0064EDDA, `_CIasin` 0x008E8AC0; ATAN 0x0064EE20:
/// 0x0064EE44, 0x0064EE4A, `_CIatan` 0x008E9FD0; the factor 0x00AF14C0]
#[test]
fn asin_and_atan_read_their_argument_as_degrees() {
    // input, asin, atan
    #[rustfmt::skip]
    let cases = [
        (0.0, [0x00000000, 0x00000000]),
        (0.1, [0x3AE4C385, 0x3AE4C36E]),
        (0.5, [0x3C0EFAA5, 0x3C0EF940]),
        (1.0, [0x3C8EFC0A, 0x3C8EF677]),
        (1.5, [0x3CD67D8B, 0x3CD66ABB]),
        (2.0, [0x3D0F019E, 0x3D0EEB53]),
        (3.0, [0x3D569063, 0x3D56452E]),
        (10.0, [0x3E33A441, 0x3E30F078]),
        (45.0, [0x3F67412C, 0x3F2A7020]),
        (90.0, [0x7FC00000, 0x3F807F49]),
        (1000.5, [0x7FC00000, 0x3FC1BD5F]),
        (-0.3, [0xBBAB92D1, 0xBBAB9237]),
        (-2.5, [0xBD32C742, 0xBD329BB9]),
        (1e-30, [0x0AB53EC6, 0x0AB53EC6]),
        (-0.0, [0x80000000, 0x80000000]),
        (-0.1, [0xBAE4C385, 0xBAE4C36E]),
        (-0.5, [0xBC0EFAA5, 0xBC0EF940]),
        (-1.0, [0xBC8EFC0A, 0xBC8EF677]),
        (-1.5, [0xBCD67D8B, 0xBCD66ABB]),
        (-2.0, [0xBD0F019E, 0xBD0EEB53]),
        (-3.0, [0xBD569063, 0xBD56452E]),
        (-10.0, [0xBE33A441, 0xBE30F078]),
        (-45.0, [0xBF67412C, 0xBF2A7020]),
        (-90.0, [0x7FC00000, 0xBF807F49]),
        (-1000.5, [0x7FC00000, 0xBFC1BD5F]),
        (0.3, [0x3BAB92D1, 0x3BAB9237]),
        (2.5, [0x3D32C742, 0x3D329BB9]),
        (-1e-30, [0x8AB53EC6, 0x8AB53EC6]),
];
    for (x, expected) in cases {
        for (command, bits) in [ASIN, ATAN].into_iter().zip(expected) {
            check_float(command, x, bits);
        }
    }
    // Atan(45) is about 0.6658, not pi/4 and not 1; past about 57.3 Asin has no answer.
    assert!((float_pushed(ATAN, &[F(45.0)]) - 0.665_773_8).abs() < 1e-6);
    assert!(float_pushed(ASIN, &[F(60.0)]).is_nan());
}

/// When a script calls Log or Sqrt, the script command shall immediately push +0.0 for an argument of 0 or below or a
/// NaN, else the natural log or the root taken in double and rounded once. [LOG 0x0064EE90: `FCOM`, `TEST AH,0x41` at
/// 0x0064EEC1, `_CIlog` at 0x0064EEC6; SQRT 0x0064EFA0: 0x0064EFCC, `_CIsqrt` at 0x0064EFD3]
#[test]
fn log_and_sqrt_answer_zero_off_their_domain() {
    // input, log, square root
    #[rustfmt::skip]
    let positives = [
        (1.0, 0x00000000, 0x3F800000),
        (std::f32::consts::E, 0x3F7FFFFF, 0x3FD3094C),
        (100.0, 0x40935D8E, 0x41200000),
        (0.5, 0xBF317218, 0x3F3504F3),
        (4.0, 0x3FB17218, 0x40000000),
        (0.25, 0xBFB17218, 0x3F000000),
        (2.0, 0x3F317218, 0x3FB504F3),
        (9.0, 0x400C9F54, 0x40400000),
        (f32::MAX, 0x42B17218, 0x5F7FFFFF),
        (f32::MIN_POSITIVE, 0xC2AEAC50, 0x20000000),
        (1.0e-45, 0xC2CE8ED0, 0x1A3504F3),
        (f32::INFINITY, 0x7F800000, 0x7F800000),
];
    for (x, log, root) in positives {
        check_float(LOG, x, log);
        check_float(SQRT, x, root);
    }
    for command in [LOG, SQRT] {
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
/// rounded once, a zero base with a negative or NaN exponent giving +0.0. [POW 0x0064EF00: the pops 0x0064EF0E,
/// 0x0064EF2D; `FUCOM`, `JP` at 0x0064EF4B; `FCOM ST2 / TEST AH,1` at 0x0064EF4D; `_CIpow` 0x0064EF60, FSTP float at
/// 0x0064EF65]
#[test]
fn pow_raises_the_first_popped_to_the_second() {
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
            pushed: 2.0052414,
        },
        Power {
            case: "10^-2.5",
            base: 10.0,
            exponent: -2.5,
            pushed: 0.0031622776,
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
/// included, and 0 where any is else, a NaN or an infinity among them. [ISVECTOREMPTY 0x0064F010: `FCOM`, `TEST AH,0x44
/// / JP` at 0x0064F050, 0x0064F05B, 0x0064F066; StackPushInteger at 0x0064F078]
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

/// When a script calls GetVectorMagnitude, the script command shall immediately push the root of x*x + y*y then + z*z,
/// each product, sum and the root a float's: the game thread's x87 rounds each to 24 bits (no D3DCREATE_FPU_PRESERVE,
/// 0x00865610), so at 2^24 the 0.140625 of y*y is lost before z*z is added. [GETVECTORMAGNITUDE 0x0064F120: `FADDP` at
/// 0x0064F16C and 0x0064F170, the store at 0x0064F172, `_CIsqrt` at 0x0064F17A, 0x0064F17F]
#[test]
fn get_vector_magnitude_rounds_the_sum_then_the_root() {
    for ([x, y, z], expected) in [
        ([3.0, 4.0, 0.0], 5.0),
        ([1.0, 2.0, 2.0], 3.0),
        ([0.0, 0.0, 0.0], 0.0),
        ([-3.0, 0.0, -4.0], 5.0),
        ([0.0, -7.0, 0.0], 7.0),
        ([1.0, 1.0, 1.0], 1.7320508),
        ([0.1, 0.2, 0.3], 0.37416577),
        ([10000000.0, 1.0, 3.0], 1e+07),
        ([12.345, -6.789, 0.001], 14.088633),
        ([16777215.0, 16777213.0, 0.5], 23726564.0),
        ([0.001, 2500.0, -0.0007], 2.5e+03),
        ([3.3e+18, 1.1e+18, 2.2e+18], 4.115823e+18),
        ([1e+20, 0.0, 0.0], f32::INFINITY),
        ([0.0, 0.0, -1e+20], f32::INFINITY),
        ([1e-30, 0.0, 0.0], 0.0),
        ([1e-30, 1e-30, 1e-30], 0.0),
        ([0.0, -f32::INFINITY, 0.0], f32::INFINITY),
    ] {
        assert_eq!(
            float_pushed(GET_VECTOR_MAGNITUDE, &vector(x, y, z)).to_bits(),
            f32::to_bits(expected),
            "({x},{y},{z})"
        );
    }
    assert!(float_pushed(GET_VECTOR_MAGNITUDE, &vector(1.0, 2.0, f32::NAN)).is_nan());
    assert_eq!(
        float_pushed(GET_VECTOR_MAGNITUDE, &vector(4096.0, 0.375, 2.625)).to_bits(),
        0x4580_0001
    );
}

/// When a script calls GetVectorNormalize, the script command shall immediately push the zero vector where any
/// component equals 0, else `Vector3::Normalized`'s unit vector, (1, 0, 0) for one too short. [GETVECTORNORMALIZE
/// 0x0064F1B0: the tests at 0x0064F1FA, 0x0064F205, 0x0064F210; Normalized 0x00451A30 called at 0x0064F21B]
#[test]
fn get_vector_normalize_is_zero_for_any_zero_component() {
    let k = 1.0f32 / 13.0;
    let third = 1.0f32 / 3.0;
    let tiny = 1.0e-4;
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

/// When a script calls AngleToVector, the script command shall immediately push (sin a, cos a, 0) of a, the degrees
/// times the exe's factor negated and rounded to a float: counter-clockwise from +Y. [ANGLETOVECTOR 0x0064F260: the
/// store at 0x0064F2B4, FSINCOS, FLDZ at 0x0064F2E5]
#[test]
fn angle_to_vector_turns_counter_clockwise_from_plus_y() {
    for (degrees, expected) in [
        (0.0, [-0.0, 1.0, 0.0]),
        (10.0, [-0.17364806, 0.9848078, 0.0]),
        (33.3, [-0.54902244, 0.8358076, 0.0]),
        (45.0, [-0.70710635, 0.7071072, 0.0]),
        (90.0, [-1.0, 1.1483816e-06, 0.0]),
        (91.7, [-0.9995599, -0.029664977, 0.0]),
        (180.0, [-2.2967631e-06, -1.0, 0.0]),
        (-90.0, [1.0, 1.1483816e-06, 0.0]),
        (270.0, [1.0, -3.3259353e-06, 0.0]),
        (359.9, [0.0017502934, 0.99999845, 0.0]),
        (-12.5, [0.21643946, 0.97629607, 0.0]),
    ] {
        let got = vector_pushed(ANGLE_TO_VECTOR, &[F(degrees)]);
        assert_eq!(got.map(f32::to_bits), expected.map(f32::to_bits), "{degrees}");
    }
}

/// When a script calls VectorToAngle, the script command shall immediately push atan2(-x, y) of the normalized vector,
/// in degrees, -180 to 180 from +Y, each step rounded to a float, -90 for a vector too short. [VECTORTOANGLE
/// 0x0064F310; `Vector3::ToAngle` 0x004EE570: `FCHS` at 0x004EE576, 0x004EE580; DEGREES_PER_RADIAN 0x00AF0E50;
/// Normalized 0x00451A30]
#[test]
fn vector_to_angle_is_the_bearing_from_plus_y() {
    for ([x, y, z], expected) in [
        ([0.0, 1.0, 0.0], -0.0),
        ([-1.0, 0.0, 0.0], 90.00008),
        ([1.0, 0.0, 0.0], -90.00008),
        ([-1.0, -1.0, 0.0], 135.0001),
        ([1.0, -1.0, 0.0], -135.0001),
        ([0.0, -1.0, 0.0], -180.00015),
        ([-0.0, -1.0, 0.0], 180.00015),
        ([0.3, 0.7, 0.0], -23.19861),
        ([-1.7, 2.9, 0.4], 30.379152),
        ([12.345, -6.789, 1.0], -118.80822),
        ([-0.001, -5.0, 0.0], 179.9887),
        ([7.0, 0.01, -3.0], -89.91822),
        ([-123.4, 56.7, 8.9], 65.32215),
        ([-1.0, 0.0, 5.0], 90.00008),
        ([-2.0, 2.0, 100.0], 45.00004),
        ([0.0, 0.0, 0.0], -90.00008),
        ([0.0, 0.0001, 0.0], -90.00008),
    ] {
        assert_eq!(
            float_pushed(VECTOR_TO_ANGLE, &vector(x, y, z)).to_bits(),
            f32::to_bits(expected),
            "({x},{y},{z})"
        );
    }
}

/// A location's cell, kept in `w`, in `area` at `position`.
fn location(area: u32, position: Vec3) -> Value {
    let l = crate::game::commands::Location {
        area,
        position,
        ..Default::default()
    };
    Value::Engine(Engine::new(crate::game::commands::LOCATION, EngineData::Location(l)))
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
/// LOCATIONS 0x00655B70: the areas compared at 0x00655BC7, SUBPS 0x00655BFE, 0x00655C22, 0x00655C2F; -1.0 at
/// 0x00AE2E00]
#[test]
fn the_distance_between_locations_is_3d_in_one_area() {
    #[rustfmt::skip]
    let cases = [
        Apart { case: "3, 4, 12 apart", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (5, Vec3::new(4.0, 6.0, 15.0)), distance: 13.0 },
        Apart { case: "one place", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (5, Vec3::new(1.0, 2.0, 3.0)), distance: 0.0 },
        Apart { case: "straight down", a: (0, Vec3::ZERO), b: (0, Vec3::new(0.0, 0.0, -2.0)), distance: 2.0 },
        Apart { case: "two areas, one place", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (6, Vec3::new(1.0, 2.0, 3.0)), distance: -1.0 },
        Apart { case: "two areas apart", a: (5, Vec3::new(1.0, 2.0, 3.0)), b: (6, Vec3::new(4.0, 6.0, 15.0)), distance: -1.0 },
        Apart { case: "fractional coordinates", a: (1,Vec3::new(0.1,0.2,0.3)), b:(1,Vec3::new(7.7,-1.3,2.2)), distance: 7.9762144 },
        Apart { case: "uneven components", a: (1,Vec3::new(1.0e3,3.0,0.5)), b:(1,Vec3::ZERO), distance: 1000.00464 },
    ];
    for Apart { case, a, b, distance } in cases {
        for (first, second) in [(a, b), (b, a)] {
            let mut w = world();
            let cells = [location(first.0, first.1), location(second.0, second.1)];
            let ran = call(&mut w, OBJECT_INVALID, GET_DISTANCE_BETWEEN_LOCATIONS, &cells);
            assert_eq!(ran.stack, [F(distance)], "{case}");
        }
    }
}
