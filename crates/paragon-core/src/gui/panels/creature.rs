//! A creature as the screens read it below its token: the portraits and the quickbar (`Party.Members.<n>`,
//! `GUI.SelectedChar`), the character sheet and the inventory's paperdoll (`GUI.SelectedChar`), the tactics screen. The
//! token's members are what `CCCreature::InitMembers` (0x006B4DB4) and the stats' registration (0x0071AB10) file: its
//! name, portrait, attributes (`Attributes.<property>`, an indexed list of `CCCreatureAttribute`, each with `Current`,
//! `Total`, `Base` and `Modifier`), equipment, effect list, quick slots and tactics.
//!
//! The screens' creature (`GUI.SelectedChar`) is a member of the party, or in camp a follower outside it
//! ([`Tree::outsider`]); its quick slots answer only for it, the quickbar being the selected creature's.

use crate::gui::tree::Tree;
use crate::gui::views::{Member, Slot, number};

impl Tree {
    /// `OnSelectionChanged` (0x0063743A) can select a summon before the next party refresh.
    /// Its portrait lives in `Party.Summons`, outside the numbered member slots.
    pub(crate) fn screens_member(&self) -> Option<&Member> {
        self.members
            .get(self.selected)
            .or_else(|| {
                let id = self.selected_char.unwrap_or(self.last_controlled);
                self.summons.iter().flatten().find(|m| m.id == id)
            })
            .or(self.outsider.as_ref())
    }

    /// The Character Record checkbox changes only a live creature's existing party data.
    pub fn set_auto_level(&mut self, world: &mut crate::world::World, value: &str) {
        let Some(id) = self.screens_creature() else { return };
        let Ok(setting @ (0 | 1)) = value.trim().parse::<i32>() else {
            return;
        };
        if !crate::gui::quickbar::has_party_data(world, id) || !matches!(world.interface().auto_level_up_of(id), 0 | 1)
        {
            return;
        }
        world.interface_mut().auto_level_up.insert(id, setting);
        for member in self.creature_views_mut().filter(|m| m.id == id) {
            member.auto_level = setting;
        }
    }

    /// A path below the screens' creature, a member of the party or the one outside it.
    pub(crate) fn selected_member(&self, rest: &[&str]) -> Option<String> {
        self.member_fields(self.screens_member()?, true, rest)
    }

    /// A member's path below `Party.Members.<i>`: nothing for no such member (so the interface hides it).
    pub(crate) fn member(&self, i: usize, rest: &[&str]) -> Option<String> {
        self.member_fields(self.members.get(i)?, i == self.selected, rest)
    }

    /// A creature's path below its token; `selected` where it is the creature whose quickbar `Stats.QuickSlots` gives.
    pub(crate) fn member_fields(&self, m: &Member, selected: bool, rest: &[&str]) -> Option<String> {
        use super::openers::{flag, index};
        match rest {
            [] | ["ID"] => Some(m.id.to_string()),
            ["Name"] => Some(m.name.clone()),
            ["Tactics", rest @ ..] => crate::ai::tactics::screen::attribute(m.tactics.as_ref()?, rest),
            ["Portrait"] => m.portrait.clone(),
            ["PortraitProperties", "PortraitTint"] => Some(m.portrait_tint.to_string()),
            // The effect bar's list (`CCCreature::RefreshEffectList` 0x006B9470): a list's own text is empty; it tells
            // its observers when the icons change (lists.rs), and the movie then reads `GetNumMembers` and the members.
            ["EffectList"] => Some(String::new()),
            ["EffectList", n, field] => {
                let icon = m.effects.get(index(n)?)?;
                match *field {
                    "AbilityID" => Some(icon.ability.to_string()),
                    "IsConsideredHostile" => Some(flag(icon.hostile)),
                    "RemainingPercent" => Some(number(icon.remaining_percent)),
                    "RemainingTime" => Some(icon.remaining_ms.to_string()),
                    _ => None,
                }
            }
            // Both read the stored flag in Eluvian (a point set without SetCanLevelUp shows neither; after it, both 1).
            ["PortraitLevelUp" | "CanLevelUp"] => Some(flag(m.portrait_level_up)),
            ["UserSelected"] => Some(flag(self.selection.contains(&m.id))),
            ["CurrentAction"] => Some(m.action.0.clone()),
            ["CurrentActionIcon"] => Some(m.action.1.clone()),
            ["PendingAction"] => Some(m.pending.0.clone()),
            ["PendingActionIcon"] => Some(m.pending.1.clone()),
            ["Attributes", n, which] => {
                let p = n.parse::<i32>().ok()?;
                Self::member_attribute(m, p, which)
            }
            ["HeroicStats", n, which] => {
                let offset = n.parse::<i32>().ok().filter(|&v| v >= 0)?;
                Self::member_attribute(m, crate::world::properties::set::HEROIC_FIRST + offset, which)
            }
            ["HeroicPartyStats", n, which] => {
                let offset = n.parse::<i32>().ok().filter(|&v| v >= 0)?;
                Self::member_attribute(m, crate::world::properties::set::PARTY_FIRST + offset, which)
            }
            ["Equipment", n] => m.equipment.get(&n.parse::<i32>().ok()?).map(|i| i.id.to_string()),
            ["Equipment", n, field @ ..] => m.equipment.get(&n.parse::<i32>().ok()?)?.field(field),
            // +0x634 (`LoadEquipmentLayout` 0x006A3EB0).
            ["EquipmentLayout"] => Some(m.equipment_layout.to_string()),
            // The script's switch (+0x5F4), 1 unless a script turned it off.
            ["CanChangeEquipment"] => Some(flag(!m.equipment_locked)),
            ["Paralyzed"] => Some(flag(m.paralyzed)),
            ["Poisoned"] => Some(flag(m.poisoned)),
            // +0x644: the table row's `EnableWeaponSets != 0`.
            ["CanSwitchWeaponSets"] => Some(flag(m.can_switch_weapon_sets)),
            ["ActiveWeaponSet"] => Some(m.weapon_set.to_string()),
            ["InCombat"] => Some(flag(m.in_combat)),
            ["AbilityUpkeepCost"] => Some(number(m.ability_upkeep_cost)),
            ["Stats", "AutoLevelUp"] => Some(m.auto_level.to_string()),
            ["Stats", "Race"] => Some(m.race.to_string()),
            ["Stats", "RaceName"] => Some(m.race_name.clone()),
            ["Stats", "ClassHasMana"] => Some(flag(m.class_has_mana)),
            ["Stats", "ClassName"] => Some(m.class_name.clone()),
            // The member's own bar lock (its party data's +0, LockQuickslotBar's flag; 0x0071AB10 registers it).
            ["Stats", "QuickbarLocked"] => Some(flag(m.quickbar_locked)),
            ["Stats", "QuickSlots", n] => {
                let s = if selected { self.quick_slot(index(n)?) } else { None };
                Some(s.map_or(0, |s| s.ability).to_string())
            }
            ["Stats", "QuickSlots", n, tail @ ..] if selected => Self::slot(self.quick_slot(index(n)?)?, tail),
            _ => None,
        }
    }

    /// Slot `n` of the selected creature's `Stats.QuickSlots`: its bar's, or the open radial sub-wheel's.
    pub fn quick_slot(&self, n: usize) -> Option<&Slot> {
        self.controller.radial_slot(n).unwrap_or_else(|| self.slots.get(n))
    }

    /// A creature attribute mirror read (`Attributes.<id>`, `HeroicStats.<offset>`, `HeroicPartyStats.<offset>`).
    /// An attribute the creature does not have reads 0.
    pub(crate) fn member_attribute(m: &Member, p: i32, which: &str) -> Option<String> {
        let (current, total) = m.attributes.get(&p).copied().unwrap_or((0.0, 0.0));
        let (base, modifier) = m.bases.get(&p).copied().unwrap_or((total, 0.0));
        match which {
            "Current" => Some(number(current)),
            "Total" => Some(number(total)),
            "Base" => Some(number(base)),
            "Modifier" => Some(number(modifier)),
            _ => None,
        }
    }

    /// What a quickbar slot's ability answers, below `...QuickSlots.<n>`.
    pub(crate) fn slot(s: &Slot, rest: &[&str]) -> Option<String> {
        use super::openers::flag;
        let column = |name: &str| s.columns.get(name).copied().map(number);
        match rest {
            ["AbilityTemplate", "ID"] => Some(s.ability.to_string()),
            ["AbilityTemplate", "Name"] => Some(s.name.clone()),
            ["AbilityTemplate", "Icon"] => Some(if s.icon.is_empty() {
                s.source.as_ref().map_or_default(|i| i.icon.clone())
            } else {
                s.icon.clone()
            }),
            ["AbilityTemplate", "AbilityType"] => column("AbilityType"),
            ["AbilityTemplate", "UseType"] => column("UseType"),
            ["AbilityTemplate", "NameStrRef"] => column("NameStrRef"),
            ["AbilityTemplate", "DescStrRef"] => column("DescStrRef"),
            ["AbilityTemplate", "TooltipStrRef"] => column("TooltipStrRef"),
            ["AbilityTemplate", "Cost"] => column("Cost"),
            ["AbilityTemplate", "CostUpkeep"] => column("CostUpkeep"),
            ["AbilityTemplate", "Cooldown"] => column("Cooldown"),
            ["AbilityTemplate", "Conditions"] => column("Conditions"),
            ["AbilityTemplate", "ConditionMode"] => column("ConditionMode"),
            ["AbilityTemplate", "Speed"] => column("Speed"),
            ["AbilityTemplate", "PrereqLevel"] => column("PrereqLevel"),
            ["AbilityTemplate", "PrereqAttributeID"] => column("PrereqAttributeID"),
            ["AbilityTemplate", "PrereqAttributeValue"] => column("PrereqAttributeValue"),
            ["AbilityTemplate", "RequiresCombatTraining"] => column("RequiresCombatTraining"),
            ["Conditions"] => column("Conditions"),
            ["ConditionMode"] => column("ConditionMode"),
            // IsWarning (+0x98) and Warning are written by nothing in the exe: the constructor's 0.
            ["IsWarning" | "Warning"] => Some("0".into()),
            ["PendingActivation"] => Some(flag(s.pending)),
            ["Status"] => Some(s.status.to_string()),
            ["Error"] => Some((s.error as u32).to_string()),
            ["IsError"] => Some(flag(s.unusable)),
            ["CooldownPercentage"] => Some(number(s.cooling)),
            ["ItemIcon"] => Some(s.icon.clone()),
            ["SourceItem"] => Some(s.source.as_ref().map_or(-1, |i| i64::from(i.id)).to_string()),
            ["SourceItem", field @ ..] => s.source.as_ref()?.field(field),
            ["SourceItemTag"] => Some(s.source.as_ref().map_or_default(|i| i.tag.clone())),
            ["SourceItemName"] => Some(s.source.as_ref().map_or_default(|i| i.name.clone())),
            ["RefTemplate"] => Some(s.ref_template.clone()),
            _ => None,
        }
    }

    /// How many icons the screens' creature's effect list holds.
    pub(crate) fn effect_count(&self) -> usize {
        self.screens_member().map_or(0, |m| m.effects.len())
    }
}
