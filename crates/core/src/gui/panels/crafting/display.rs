/// An icon's name: the text before its last '.', all of it where there is none.
fn icon_name(icon: &str) -> &str {
    icon.rsplit_once('.').map_or(icon, |(name, _)| name)
}

/// The worksheet table of bitm_base, whose `DefaultIcon` `ReadDisplay` reads (the table id pushed at 0x00753473 for
/// `CRules::GetString` 0x00A2CC40).
pub const BITM_BASE_TABLE: i32 = 6;

/// The fields of an item template (.uti) that `ItemTemplate::ReadDisplay` (0x007532E0) reads, each `None` where the
/// template lacks it: Icon, BaseItem, the text of LocalizedName and of Description, AbilityID.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateFields {
    pub icon: Option<String>,
    pub base_item: Option<i32>,
    pub localized_name: Option<String>,
    pub description: Option<String>,
    pub ability_id: Option<i32>,
}

/// What `ReadDisplay` writes back to its caller: a name, an icon, a description and an ability.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemDisplay {
    pub name: String,
    pub icon: String,
    pub description: String,
    pub ability: i32,
}

/// `ItemTemplate::ReadDisplay` (0x007532E0): with no template loaded (0x0075338C) nothing is written. Else the icon is
/// always written (0x0075347F); the name, the description and the ability only where the template has
/// LocalizedName (0x0075351B), Description (0x007535BE) and AbilityID (0x007535F0); the caller's values stay otherwise.
/// A nonempty Icon is cut at its last '.' (0x00753411, 0x00753420). Otherwise use bitm_base's DefaultIcon for
/// BaseItem (0 where absent, 0x0075344A), or an empty string if the table gives nothing.
pub fn read_display(
    template: Option<&TemplateFields>,
    default_icon: impl FnOnce(i32) -> Option<String>,
    out: &mut ItemDisplay,
) {
    let Some(t) = template else {
        return;
    };
    match t.icon.as_deref().filter(|icon| !icon.is_empty()) {
        Some(icon) => icon_name(icon).clone_into(&mut out.icon),
        None => out.icon = default_icon(t.base_item.unwrap_or(0)).unwrap_or_default(),
    }
    if let Some(name) = &t.localized_name {
        out.name.clone_from(name);
    }
    if let Some(description) = &t.description {
        out.description.clone_from(description);
    }
    if let Some(ability) = t.ability_id {
        out.ability = ability;
    }
}

#[cfg(test)]
mod tests;
