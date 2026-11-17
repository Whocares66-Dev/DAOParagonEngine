//! The paths below the party, a member, a quickbar slot and the journal.

use crate::gui::tree::Tree;
use crate::gui::views::Member;
use crate::gui::views::Slot;
use crate::gui::views::number;

impl Tree {
    /// The world's party object as the tree reads it. A party other than the one the alerts belong to is a new one, made
    /// by `CCParty::CCParty` (0x0063A3C0), whose alert container is built empty (`Notifications::Notifications`
    /// 0x00629520, the CALL at 0x0063A81E on +0x330): no alert, no uber alert, no level-up mark and nothing notified.
    pub fn set_party(&mut self, party: u32) {
        if self.party != party {
            self.party = party;
            self.alerts = Default::default();
        }
    }

    /// A tactics row's `ItemName` (or `ItemIcon`) as the refresh last set it ([`Tree::tactic_items`]): blank but for a Use
    /// Item row with an item's resref.
    fn tactic_item(&self, e: &crate::game::combat::tactics::Tactic, name: bool) -> String {
        if e.command != crate::game::combat::tactics::TACTIC_USE_ITEM || e.item_resref.is_empty() {
            return String::new();
        }
        self.tactic_items
            .get(&e.item_resref.to_ascii_lowercase())
            .map(|(n, i)| if name { n.clone() } else { i.clone() })
            .unwrap_or_default()
    }

    /// A path below `Journal`: the quests, the groups, the codex, the conversation history.
    pub(super) fn journal_path(&self, rest: &[&str]) -> Option<String> {
        let j = &self.journal;
        let list = |name: &str| match name {
            "PlotList" => Some(&j.plots),
            "CompletedPlots" => Some(&j.completed),
            _ => None,
        };
        match rest {
            // A list's notice is its contents' digest: the screen rebuilds when it changes.
            [name @ ("PlotList" | "CompletedPlots")] => Some(
                list(name)?
                    .iter()
                    .map(|q| {
                        format!(
                            "{}{}{}{}",
                            q.resref,
                            u8::from(q.completed),
                            q.description.len(),
                            u8::from(q.updated)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            [name @ ("PlotList" | "CompletedPlots"), n, tail @ ..] => {
                list(name)?.get(n.parse::<usize>().ok()?)?.field(tail)
            }
            ["PlotGroups", n, tail @ ..] => {
                let g = j.groups.get(n.parse::<usize>().ok()?)?;
                match tail {
                    ["ResRef"] => Some(g.resref.clone()),
                    ["Name"] => Some(g.name.clone()),
                    ["Priority"] => Some(g.priority.to_string()),
                    ["ExpandedInCurrentQuests"] | ["ExpandedInCompletedQuests"] => Some("0".into()),
                    _ => None,
                }
            }
            ["ActivePlot", tail @ ..] => {
                let q = j.plots.iter().find(|q| q.resref == j.active)?;
                q.field(tail)
            }
            ["CodexUpdated"] => Some(u8::from(j.codex.iter().flat_map(|g| &g.entries).any(|e| e.updated)).to_string()),
            ["CodexGroups"] => Some(j.codex.iter().map(|g| g.name.clone()).collect::<Vec<_>>().join(",")),
            ["CodexGroups", n, tail @ ..] => {
                let g = j.codex.get(n.parse::<usize>().ok()?)?;
                match tail {
                    ["CodexGroup"] => Some(g.group.to_string()),
                    ["Name"] => Some(g.name.clone()),
                    ["Updated"] => Some(u8::from(g.entries.iter().any(|e| e.updated)).to_string()),
                    ["CodexList", m, rest @ ..] => {
                        let e = g.entries.get(m.parse::<usize>().ok()?)?;
                        match rest {
                            ["ResRef"] => Some(e.resref.clone()),
                            ["Name"] => Some(e.name.clone()),
                            ["Locked"] => Some(u8::from(e.locked).to_string()),
                            ["Updated"] => Some(u8::from(e.updated).to_string()),
                            ["Index"] => Some(e.index.to_string()),
                            ["Descriptions", k] => e.descriptions.get(k.parse::<usize>().ok()?).cloned(),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            // The conversation history (the journal's `Conversations`, +0x188, newest first; DAOLib dev/PLOTS.md, "The
            // conversation history"): the list's notice is its contents' digest. Each line's `Speaker` and `Line` are unsigned
            // int attributes holding string ids and `Player` a bool (`ConversationLine::ConversationLine` 0x006ECFE0), which the
            // movie reads as they are and turns into text itself.
            ["Conversations"] => Some(
                j.conversations
                    .iter()
                    .map(|r| {
                        r.iter()
                            .map(|[s, l, p]| format!("{s}:{l}:{p}"))
                            .collect::<Vec<_>>()
                            .join(";")
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ["Conversations", n, "ConversationLines", m, field] => {
                let record = j.conversations.get(n.parse::<usize>().ok()?)?;
                let [speaker, line, player] = *record.get(m.parse::<usize>().ok()?)?;
                match *field {
                    "Speaker" => Some(speaker.to_string()),
                    "Line" => Some(line.to_string()),
                    "Player" => Some(u8::from(player != 0).to_string()),
                    _ => None,
                }
            }
            // The area map's plot givers and destinations (the list's notice is its digest; each member's path is read by the
            // movie as `SharedMap` reads it: a destination's name and place through its `Object`).
            ["PlotGivers"] => Some(self.mapview.digest(self.mapview.givers.iter())),
            ["PlotGivers", n, tail @ ..] => self.mapview.givers.get(n.parse::<usize>().ok()?)?.field(tail),
            ["PlotDestinations"] => Some(self.mapview.digest(self.mapview.destinations.iter().map(|d| &d.object))),
            ["PlotDestinations", n, tail @ ..] => {
                let d = self.mapview.destinations.get(n.parse::<usize>().ok()?)?;
                match tail {
                    ["Object", rest @ ..] => d.object.field(rest),
                    ["Tooltip"] => Some(d.tooltip.clone()),
                    ["ActiveQuest"] => Some(u8::from(d.active).to_string()),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn party(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Members", n, tail @ ..] => {
                let i: usize = n.parse().ok()?;
                self.member(i, tail)
            }
            ["Hero", "ID"] => Some(self.hero.to_string()),
            ["CapturedOnDeath"] => Some(u8::from(self.captured).to_string()),
            ["BackpackSort"] => Some(self.sort.to_string()),
            ["InCamp"] => Some(u8::from(self.in_camp).to_string()),
            ["MemberSelected", n] => {
                let m = self.members.get(n.parse::<usize>().ok()?)?;
                Some(u8::from(self.selection.contains(&m.id)).to_string())
            }
            ["Money", "Total"] => Some(self.money.to_string()),
            // The coins `Money::UpdateDenominations` (0x007C9F50) keeps of the total.
            ["Money", "Gold"] => Some(
                crate::game::items::money::update_denominations(self.money)
                    .gold
                    .to_string(),
            ),
            ["Money", "Silver"] => Some(
                crate::game::items::money::update_denominations(self.money)
                    .silver
                    .to_string(),
            ),
            ["Money", "Copper"] => Some(
                crate::game::items::money::update_denominations(self.money)
                    .copper
                    .to_string(),
            ),
            ["BackpackSize"] => Some(self.backpack.0.to_string()),
            ["BackpackMaxSize"] => Some(self.backpack.1.to_string()),
            ["SelectableMemberCount"] => Some(self.selectable_members.to_string()),
            ["SelectedCount"] => Some(self.selected_count.to_string()),
            ["QuickbarLocked"] => Some(u8::from(self.quickbar_locked).to_string()),
            ["QuickbarExpandValue"] => Some(self.quickbar_expand.to_string()),
            ["HoldPositions"] => Some(u8::from(self.hold).to_string()),
            ["PartyPickerGUIStatus"] => Some(self.picker_status.to_string()),
            ["Approval", ..] | ["Alerts", ..] | ["UberAlerts", ..] => {
                crate::gui::panels::approval::get(&self.approvals, &self.alerts, rest)
            }
            _ => None,
        }
    }

    /// A path below the screens' creature, a member of the party or the one outside it.
    pub(super) fn selected_member(&self, rest: &[&str]) -> Option<String> {
        match self.members.get(self.selected) {
            Some(_) => self.member(self.selected, rest),
            None => self.member_fields(self.outsider.as_ref()?, true, rest),
        }
    }

    /// A member's path below `Party.Members.<i>`: nothing for no such member (so the interface hides it).
    pub(super) fn member(&self, i: usize, rest: &[&str]) -> Option<String> {
        self.member_fields(self.members.get(i)?, i == self.selected, rest)
    }

    /// A creature's path below its token; `selected` where it is the member whose quickbar `Stats.QuickSlots` gives.
    pub(super) fn member_fields(&self, m: &Member, selected: bool, rest: &[&str]) -> Option<String> {
        match rest {
            [] | ["ID"] => Some(m.id.to_string()),
            ["Name"] => Some(m.name.clone()),
            ["Tactics", rest @ ..] => {
                crate::gui::panels::tactics::get(m.id, m.tactics.as_ref()?, rest, &|e, name| self.tactic_item(e, name))
            }
            ["Portrait"] => m.portrait.clone(),
            ["PortraitProperties", "PortraitTint"] => Some(m.portrait_tint.to_string()),
            // The list's own notice, as a container's is (the movie observes it and then pulls the members): its string form,
            // which changes when an icon comes or goes (`CCCreature::RefreshEffectList` 0x006B9470, run
            // when the creature's effects change, 0x006BBCB0, empties the list, makes an `EffectGUIInfo` for each ability not
            // yet in it and notifies through the list's slot 0x24; the movie reads `GetNumMembers` and the members after it).
            ["EffectList"] => Some(
                m.effects
                    .iter()
                    .map(|i| format!("{}:{}", i.ability, i.hostile))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ["EffectList", n, field] => {
                let icon = m.effects.get(n.parse::<usize>().ok()?)?;
                match *field {
                    "AbilityID" => Some(icon.ability.to_string()),
                    "IsConsideredHostile" => Some(u8::from(icon.hostile).to_string()),
                    "RemainingPercent" => Some(number(icon.remaining_percent)),
                    "RemainingTime" => Some(icon.remaining_ms.to_string()),
                    _ => None,
                }
            }
            // Both read the stored flag in Eluvian (a point set without SetCanLevelUp shows neither; after it, both 1).
            ["PortraitLevelUp" | "CanLevelUp"] => Some(u8::from(m.portrait_level_up).to_string()),
            ["UserSelected"] => Some(u8::from(self.selection.contains(&m.id)).to_string()),
            ["CurrentAction"] => Some(m.action.0.clone()),
            ["CurrentActionIcon"] => Some(m.action.1.clone()),
            ["PendingAction"] => Some(m.pending.0.clone()),
            ["PendingActionIcon"] => Some(m.pending.1.clone()),
            ["Attributes", n, which] => {
                // An attribute the creature does not have reads 0.
                let p = n.parse::<i32>().ok()?;
                let (current, total) = m.attributes.get(&p).copied().unwrap_or((0.0, 0.0));
                let (base, modifier) = m.bases.get(&p).copied().unwrap_or((total, 0.0));
                match *which {
                    "Current" => Some(number(current)),
                    "Total" => Some(number(total)),
                    "Base" => Some(number(base)),
                    "Modifier" => Some(number(modifier)),
                    _ => None,
                }
            }
            ["Equipment", n] => m.equipment.get(&n.parse::<i32>().ok()?).map(|i| i.id.to_string()),
            ["Equipment", n, field @ ..] => m.equipment.get(&n.parse::<i32>().ok()?)?.field(field),
            // +0x634 (`LoadEquipmentLayout` 0x006A3EB0).
            ["EquipmentLayout"] => Some(m.equipment_layout.to_string()),
            // The script's switch (+0x5F4), 1 unless a script turned it off.
            ["CanChangeEquipment"] => Some(u8::from(!m.equipment_locked).to_string()),
            // +0x644: the table row's `EnableWeaponSets != 0`.
            ["CanSwitchWeaponSets"] => Some(u8::from(m.can_switch_weapon_sets).to_string()),
            ["ActiveWeaponSet"] => Some(m.weapon_set.to_string()),
            ["InCombat"] => Some(u8::from(m.in_combat).to_string()),
            ["AbilityUpkeepCost"] => Some(number(m.ability_upkeep_cost)),
            ["Stats", "AutoLevelUp"] => Some(u8::from(m.auto_level).to_string()),
            ["Stats", "Race"] => Some(m.race.to_string()),
            ["Stats", "RaceName"] => Some(m.race_name.clone()),
            ["HeroicStats", _, "Total"] | ["HeroicPartyStats", _, "Total"] => Some("0".into()),
            ["Stats", "ClassHasMana"] => Some(u8::from(m.class_has_mana).to_string()),
            ["Stats", "ClassName"] => Some(m.class_name.clone()),
            // The member's own bar lock (its party data's +0, LockQuickslotBar's flag; 0x0071AB10 registers it).
            ["Stats", "QuickbarLocked"] => Some(u8::from(m.quickbar_locked).to_string()),
            ["Stats", "QuickSlots", n] => {
                let s = self.slots.get(n.parse::<usize>().ok()?).filter(|_| selected);
                Some(s.map_or(0, |s| s.ability).to_string())
            }
            ["Stats", "QuickSlots", n, tail @ ..] if selected => {
                let s = self.slots.get(n.parse::<usize>().ok()?)?;
                self.slot(s, tail)
            }
            _ => None,
        }
    }

    /// What a quickbar slot's ability answers, below `...QuickSlots.<n>`.
    pub(super) fn slot(&self, s: &Slot, rest: &[&str]) -> Option<String> {
        let column = |name: &str| s.columns.get(name).copied().map(number);
        match rest {
            ["AbilityTemplate", "ID"] => Some(s.ability.to_string()),
            ["AbilityTemplate", "Name"] => Some(s.name.clone()),
            ["AbilityTemplate", "AbilityType"] => column("AbilityType"),
            ["AbilityTemplate", "UseType"] => column("UseType"),
            ["AbilityTemplate", "NameStrRef"] => column("NameStrRef"),
            ["AbilityTemplate", "DescStrRef"] => column("DescStrRef"),
            ["AbilityTemplate", "TooltipStrRef"] => column("TooltipStrRef"),
            ["AbilityTemplate", "Cost"] => column("Cost"),
            ["AbilityTemplate", "CostUpkeep"] => column("CostUpkeep"),
            ["AbilityTemplate", "Cooldown"] => column("Cooldown"),
            ["IsWarning"] | ["PendingActivation"] => Some("0".into()),
            ["Status"] => Some(s.status.to_string()),
            ["Error"] => Some((s.error as u32).to_string()),
            ["IsError"] => Some(u8::from(s.unusable).to_string()),
            ["CooldownPercentage"] => Some(number(s.cooling)),
            ["ItemIcon"] => Some(s.icon.clone()),
            ["SourceItem"] => Some(s.source.as_ref().map_or(-1, |i| i64::from(i.id)).to_string()),
            ["SourceItem", field @ ..] => s.source.as_ref()?.field(field),
            ["SourceItemTag"] => Some(s.source.as_ref().map(|i| i.tag.clone()).unwrap_or_default()),
            ["SourceItemName"] => Some(s.source.as_ref().map(|i| i.name.clone()).unwrap_or_default()),
            ["RefTemplate"] => Some(s.ref_template.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tree::tests_support::named_tree;

    /// `CCParty::CCParty` 0x0063A3C0 builds a new party's alert container empty (`Notifications::Notifications` 0x00629520 at
    /// 0x0063A81E): the old party's alerts, uber alerts and level-up marks are not the new one's. The same party keeps them.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_alerts_are_empty() {
        use crate::gui::panels::approval::AlertView;
        let mut tree = Tree::default();
        tree.set_party(5);
        tree.alerts.list.push(AlertView::default());
        tree.alerts.uber.push_back(AlertView::default());
        tree.alerts.level_up.push(9);
        tree.set_party(5);
        assert_eq!(tree.alerts.list.len(), 1, "the same party keeps its alerts");
        tree.set_party(6);
        assert!(tree.alerts.list.is_empty());
        assert!(tree.alerts.uber.is_empty());
        assert!(tree.alerts.level_up.is_empty());
    }

    /// ExpandDesignerTag (0x0051D620): with no party (GetParty 0x005D57C0 null) every tag, a known one too, is copied back
    /// as it came (0x0051D667), before the switch.
    #[test]
    fn expand_designer_tag_0x0051d620_with_no_party_gives_every_tag_back() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        t.partyless = true;
        let words = |id: u32| Some(format!("#{id}"));
        let text = "<FirstName/> <LastName/> <FullName/> <DogName/> <InventoryKey/> <LeftClickDefault/> <Nope/>";
        assert_eq!(t.replace_designer_tags(text, &[], words), text);
    }
}
