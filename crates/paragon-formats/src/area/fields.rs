use super::Variable;
use crate::gff3::{self, NO_STRREF, Type};
use crate::template::VarEntry;

/// A String's or a ResRef's text; "" where the struct has neither.
pub(super) fn text(s: &gff3::Struct<'_>, label: &str) -> String {
    s.text(label).unwrap_or_default()
}

/// A ResRef's text alone.
pub(super) fn resref(s: &gff3::Struct<'_>, label: &str) -> Option<String> {
    s.resref(label).map(|b| String::from_utf8_lossy(b).into_owned())
}

/// A Byte or an Int tested against 0; none where the struct has neither.
pub(super) fn flag(s: &gff3::Struct<'_>, label: &str) -> Option<bool> {
    let field = s.field(label)?;
    match Type::of(field.kind)? {
        Type::Byte => Some(field.data as u8 != 0),
        Type::Int => Some(field.data != 0),
        _ => None,
    }
}

/// A LocString's string reference; [`NO_STRREF`] where the struct has none.
pub(super) fn strref(s: &gff3::Struct<'_>, label: &str) -> u32 {
    s.loc_strref(label).unwrap_or(NO_STRREF)
}

/// A LocString's first inline string (`ReadFieldCExoLocString` 0x00A37300), where present.
pub(super) fn loc_text(s: &gff3::Struct<'_>, label: &str) -> Option<String> {
    s.loc(label)?
        .strings
        .first()
        .map(|(_, own)| own.iter().copied().map(char::from).collect())
}

/// A VarTable's variables, an entry whose Type sets nothing left out.
pub(super) fn variables(s: &gff3::Struct<'_>) -> Vec<Variable> {
    s.map_list("VarTable", |entry| {
        let entry = VarEntry::of(entry);
        let kind = entry.var_type()?;
        let value = entry.value()?;
        Some(Variable {
            name: entry.name().unwrap_or_default(),
            kind,
            value,
        })
    })
    .flatten()
    .collect()
}
