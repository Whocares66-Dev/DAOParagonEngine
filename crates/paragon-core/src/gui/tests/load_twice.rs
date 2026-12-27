//! A load of one save and then of another in one session leaves the interface as a fresh session's load of the second:
//! what the interface keeps between frames is the game's that the rules told it of, and a load's new game tells it
//! anew. The host's frame is played here as the app plays it, from what the rules told: the party made and the alerts
//! (ui/approval.rs's `refresh`), the selection's changes and the runs of `ShowResponses` (ui/gui/tree_refresh.rs), the
//! minimap's batch (ui/map.rs) and the lists filed (drive_movies.rs).

use super::*;
use crate::gui::panels::map::{AreaMap, Built, MINIMAP_RADIUS, SharedMapBatches, update_shared_map_creatures};
use crate::gui::tree::Tree;
use crate::gui::tree::observer::TokenObserver;

/// A frame's time, past the minimap's period, so each frame builds its batch.
const FRAME: f32 = 0.1;

/// The paths the HUD's and the conversation's movies observe that this test covers.
const OBSERVED: [&str; 5] = [
    "Party.Alerts",
    "Party.UberAlerts",
    "Conversation.Responses",
    "Conversation.ResponsesReady",
    "Party.Alerts.0.Type",
];

/// A 400 by 400 map, one world unit a pixel.
fn map() -> AreaMap {
    AreaMap {
        right: 400.0,
        top: 400.0,
        width: 1.0,
        height: 1.0,
        pixels: (400.0, 400.0),
        ..AreaMap::default()
    }
}

/// A save's world: the hero at `at` in area `tag`, a hostile it perceives 100 units east. A world made is a party made
/// (`CCPlayer::CreateParty` 0x0069D200), under the same id in every world made so (a save's party id is the game's).
fn save(tag: &str, at: (f32, f32)) -> World {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, tag, tag, w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    w.place_mut(hero).unwrap().position = Vec3::new(at.0, at.1, 0.0);
    // The load's restore of the selection (`RestoreSelection` 0x00638560's `SetSelection`).
    crate::game::party::selection::set_selection(&mut w, hero, false);
    let foe = w.add(
        ObjectType::Creature,
        "foe",
        "foe",
        area,
        Vec3::new(at.0 + 100.0, at.1, 0.0),
    );
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    w.creature_data_mut(hero).perception.insert(foe);
    w.tracking_mut().tracked = vec![foe];
    w
}

/// One session of the interface: the tree and the minimap's batches the host keeps across loads.
#[derive(Default)]
struct Session {
    tree: Tree,
    batches: SharedMapBatches,
}

impl Session {
    /// One frame of the host over the world played.
    fn frame(&mut self, w: &mut World) {
        let made = !w.take_told::<PartyMade>().is_empty();
        self.tree.set_party(w.party(), made);
        for n in w.take_told::<LevelUpNotice>() {
            self.tree.alerts.set_level_up(n.creature, n.set);
        }
        if !w.take_told::<ItemsReceived>().is_empty() {
            self.tree.alerts.add_items_received();
        }
        for b in w.take_told::<QuestBanner>() {
            self.tree.alerts.uber_quest_alert(&b.resref, &b.name, b.priority);
        }
        self.tree.take_selection_changes(w);
        for _ in w.take_told::<ResponsesShown>() {
            self.tree.responses_shown();
        }
        let pivot = w.place(w.hero()).map_or((0.0, 0.0), |h| (h.position.x, h.position.y));
        let mut icons = std::collections::HashMap::new();
        if let Some(built) = self.batches.update(FRAME, true, |step| {
            update_shared_map_creatures(w, &map(), (pivot, 0.0), step, 1.0, MINIMAP_RADIUS, &mut icons)
        }) {
            self.tree.mapview.minimap_batch = built;
            for (id, at) in icons {
                w.map_icon_mut(id).unwrap().0 = at;
            }
        }
        self.tree.file_lists();
    }

    /// A save loaded and its first frames played: the HUD's movies made again by the load, each observer new.
    fn load(&mut self, mut w: World) -> World {
        self.frame(&mut w);
        self.frame(&mut w);
        w
    }

    /// What the interface shows of the game: the party's alerts, the minimap's batch (its number aside, a count of the
    /// session's builds) and what a movie made now is told of each observed path.
    fn shown(&self) -> impl PartialEq + std::fmt::Debug {
        let Built {
            ids, positions, flags, ..
        } = self.tree.mapview.minimap_batch.clone();
        let told: Vec<_> = OBSERVED
            .iter()
            .map(|path| {
                let mut o = TokenObserver::new(*path, 0.0);
                o.update(self.tree.walk(path), FRAME);
                o.told().map(str::to_owned)
            })
            .collect();
        (
            self.tree.party,
            self.tree.alerts.list.clone(),
            self.tree.alerts.uber.clone(),
            self.tree.alerts.level_up.clone(),
            (self.tree.last_controlled, self.tree.selected_char),
            (ids, positions, flags),
            told,
        )
    }
}

/// Save A's game, played: an item received, a quest's banner and a level-up mark raised, a follower picked for the
/// screens, and a conversation's replies offered (each run of `ShowResponses` told), none of it taken down; then save B
/// loaded over it, the same party id
/// (`GameModeLoading::UpdateGameLoad` 0x006C76F0 makes the party under the save's id). The interface shows B as a
/// session that loaded B alone does: B's party's alert container is built empty (`CCParty::CCParty` 0x0063A3C0,
/// `Notifications::Notifications` 0x00629520), the minimap's batch is B's and sent (`UpdateSharedMapCreatures`
/// 0x00610D50 sends each period's), the screens' creature is B's controlled one (its restored selection's
/// `CCParty::OnSelectionChanged` 0x00637220), and the replies' observers read B's. B's own alert, raised after its load, is
/// shown in both.
#[test]
fn a_load_after_a_load_shows_what_a_fresh_sessions_load_shows() {
    let mut played = Session::default();
    // Within the 10 m snap distance, a leaked icon from A would still be moving toward B after two frames.
    let mut a = played.load(save("a", (296.0, 250.0)));
    let hero = a.hero();
    a.tell(ItemsReceived);
    a.tell(QuestBanner {
        resref: "quest_a".into(),
        name: "A's quest".into(),
        priority: 0,
    });
    a.tell(LevelUpNotice {
        creature: hero,
        set: true,
    });
    a.tell(ResponsesShown);
    played.tree.set_selected_char(Some(a.party()));
    played.frame(&mut a);
    played.tree.conversation = Some(views::ConversationView {
        responses: vec![("Yes".into(), 0), ("No".into(), 0)],
        ..views::ConversationView::default()
    });
    a.tell(ResponsesShown);
    played.frame(&mut a);
    assert_eq!(played.tree.alerts.list.len(), 2, "A's items received and level-up mark");
    assert_eq!(played.tree.alerts.uber.len(), 1, "A's quest banner");
    // The load of B ends the conversation (the dialogue mode is the loaded game's, none).
    played.tree.conversation = None;
    let b_at = (300.0, 250.0);
    let mut b = played.load(save("b", b_at));
    assert_eq!(b.map_icon(b.hero()).unwrap().0, Some(b_at));
    assert_eq!(b.party(), a.party(), "B's party has the id of A's");

    let mut fresh = Session::default();
    let mut b_alone = fresh.load(save("b", b_at));
    assert_eq!(
        played.shown(),
        fresh.shown(),
        "B loaded after A shows what B loaded alone shows"
    );
    assert!(
        !played.tree.mapview.minimap_batch.ids.is_empty(),
        "the minimap's batch is B's"
    );

    // What B raises after its load is shown alike.
    for (session, w) in [(&mut played, &mut b), (&mut fresh, &mut b_alone)] {
        w.tell(ItemsReceived);
        session.frame(w);
    }
    assert_eq!(played.shown(), fresh.shown(), "B's own alert");
    assert_eq!(played.tree.alerts.list.len(), 1);
}
