use super::Variable;
use crate::gff3::{self, NO_STRREF};
use crate::template::VarEntry;

/// A String's text, as `CResGFF::ReadFieldCExoString` (0x00A371F0) reads one: "" where the struct has none, or has the
/// label as another type (a ResRef among them).
pub(super) fn text(s: &gff3::Struct<'_>, label: &str) -> String {
    s.string(label)
        .map_or_else(String::new, |b| String::from_utf8_lossy(b).into_owned())
}

/// CResGFF::ReadFieldBYTE (0x00A36E90). Keep absence until the object's current value is known.
pub(super) fn flag(s: &gff3::Struct<'_>, label: &str) -> Option<bool> {
    s.u8(label).map(|value| value != 0)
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
