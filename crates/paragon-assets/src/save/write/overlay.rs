use super::{IdAlloc, NO_OBJECT};
use crate::save::NO_STRREF;

pub(super) fn overlay_opt<T: PartialEq>(has_base: bool, base: Option<&T>, val: T, default: &T) -> Option<T> {
    if has_base && base.is_none() && &val == default {
        None
    } else {
        Some(val)
    }
}

pub(super) fn overlay_str(has_base: bool, base: Option<&String>, val: &str) -> Option<String> {
    if has_base && base.is_none() && val.is_empty() {
        None
    } else {
        Some(val.to_owned())
    }
}

pub(super) fn overlay_no_strref(base: Option<u32>, val: Option<u32>) -> Option<u32> {
    if val.is_none() && base == Some(NO_STRREF) {
        Some(NO_STRREF)
    } else {
        val
    }
}

pub(super) fn overlay_no_object(has_base: bool, base: Option<u32>, val: Option<u32>) -> Option<u32> {
    let val = val.filter(|&id| id != 0);
    if has_base && base.is_none() && val.is_none() {
        None
    } else {
        Some(val.unwrap_or(NO_OBJECT))
    }
}

pub(super) fn overlay_id(
    has_base: bool,
    base: Option<u32>,
    val: u32,
    alloc: &mut IdAlloc,
    allocate_zero: bool,
) -> Option<u32> {
    if has_base && base.is_none() && val == 0 {
        None
    } else if val == 0 && allocate_zero {
        Some(alloc.next())
    } else {
        Some(val)
    }
}
