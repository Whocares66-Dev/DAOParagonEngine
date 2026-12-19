/// `GuiFSCommand::FormatFloat` (0x0051D4B0): the movies' "<decimals> <number>". The text is cut at its first space
/// (`find(' ', 0)`, 0x0051D514): before it the decimals, read by `String::WideToLong` (`wcstoul` base 0, 0x0051D565)
/// and handed on as an int, after it the number; with no space `find` gives npos, so both halves are the whole text
/// (`substr(0, npos)` and `substr(npos + 1 = 0, npos)`). The answer is `FormatNumber`'s text in a fresh string, so
/// empty where `FormatNumber` refuses the number (0x0051D575); it goes back to the movie as a string (type 5,
/// 0x0051D593).
pub fn format_float(args: &str) -> String {
    let (decimals, number) = args.split_once(' ').unwrap_or((args, args));
    format_number(crate::scripting::strings::wcstoul(decimals) as i32, number)
}

/// The default separators for the movies' `FormatFloat`.
pub(super) fn format_number(decimals: i32, text: &str) -> String {
    format_localized_number(decimals, text, [',', '.'])
}

/// The movies' `FormatFloat` ("<decimals> <number>", `GuiFSCommand::FormatFloat` 0x0051D4B0 →
/// `DateTimeLocalization::FormatNumber` 0x00620680): the number's text through Win32 `GetNumberFormatW` with
/// `NumDigits` the decimals, the thousands grouped by 3 with the locale's separator, a leading zero and a leading
/// minus. The system rounds the decimal text half away from zero, so 44.5 at no decimals is "45".
/// The separators are the first characters of the locale's ThousandSeparator and DecimalSeparator cells.
/// Text `GetNumberFormatW` refuses gives an empty answer (the output left as it was). The rounding and sign follow
/// Win32 KERNEL32 `GetNumberFormatW` (called at 0x0062080F), which drops the leading minus whenever every emitted
/// digit after rounding is zero.
pub fn format_localized_number(decimals: i32, text: &str, [thousands, decimal]: [char; 2]) -> String {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |t| (true, t));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let all_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !all_digits(whole) || !all_digits(fraction) {
        return String::new();
    }
    let decimals = decimals.max(0) as usize;
    let whole = whole.trim_start_matches('0');
    let (fraction, discarded) = fraction.split_at(fraction.len().min(decimals));
    let digits = whole.bytes().chain(fraction.bytes());

    // Round the magnitude half up. The trailing nines become zero, and the digit before them is incremented.
    let carry = discarded.as_bytes().first().filter(|&&digit| digit >= b'5').map(|_| {
        let nines = digits.clone().rev().take_while(|&digit| digit == b'9').count();
        whole.len() + fraction.len() - nines
    });
    let leading = match carry {
        Some(0) => Some(b'1'),
        _ if whole.is_empty() => Some(b'0'),
        _ => None,
    };
    let rounded = digits.enumerate().map(|(i, digit)| match carry {
        Some(at) if i >= at => b'0',
        Some(at) if i + 1 == at => digit + 1,
        _ => digit,
    });
    let non_zero = leading.into_iter().chain(rounded.clone()).any(|digit| digit != b'0');
    let negative = negative && non_zero;
    let whole_len = whole.len() + usize::from(leading.is_some());
    let commas = (whole_len - 1) / 3;
    let mut out =
        String::with_capacity(usize::from(negative) + whole_len + commas + usize::from(decimals > 0) + decimals);
    if negative {
        out.push('-');
    }
    let zeros = std::iter::repeat_n(b'0', decimals - fraction.len());
    for (i, digit) in leading.into_iter().chain(rounded).chain(zeros).enumerate() {
        if i == whole_len && decimal != '\0' {
            out.push(decimal);
        } else if thousands != '\0' && i > 0 && i < whole_len && (whole_len - i).is_multiple_of(3) {
            out.push(thousands);
        }
        out.push(char::from(digit));
    }
    out
}
