/// A float as C's `%.9g` writes it (the shim's `snprintf`): nine significant digits, which give a float back whole,
/// the trailing zeros dropped, the exponent's form below 1e-4 and from 1e9.
pub(super) fn g9(value: f32) -> String {
    /// `%.9g`'s precision.
    const DIGITS: i32 = 9;
    let v = f64::from(value);
    if v.is_nan() {
        return if v.is_sign_negative() { "-nan" } else { "nan" }.to_owned();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() { "-inf" } else { "inf" }.to_owned();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let scientific = format!("{v:.prec$e}", prec = (DIGITS - 1) as usize);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trimmed = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s.to_owned()
        }
    };
    if (-4..DIGITS).contains(&exponent) {
        let fixed = format!("{v:.prec$}", prec = (DIGITS - 1 - exponent) as usize);
        trimmed(&fixed)
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trimmed(mantissa), exponent.abs())
    }
}

/// Floats as the shim joins them: each `%.9g`, separated by spaces.
pub(super) fn joined(values: impl IntoIterator<Item = f32>) -> String {
    let mut text = String::new();
    for v in values {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&g9(v));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::g9;

    #[test]
    fn floats_are_written_as_printf_g9() {
        assert_eq!(g9(0.0), "0");
        assert_eq!(g9(-0.0), "-0");
        assert_eq!(g9(1.0), "1");
        assert_eq!(g9(1.5), "1.5");
        assert_eq!(g9(-2.25), "-2.25");
        assert_eq!(g9(0.1), "0.100000001");
        assert_eq!(g9(10000.0), "10000");
        assert_eq!(g9(123_456_790.0), "123456792");
        assert_eq!(g9(1e9), "1e+09");
        assert_eq!(g9(0.0001), "9.99999975e-05");
        assert_eq!(g9(0.001), "0.00100000005");
        assert_eq!(g9(1e-5), "9.99999975e-06");
        assert_eq!(g9(f32::INFINITY), "inf");
    }
}
