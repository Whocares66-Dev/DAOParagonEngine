//! `CCPlayer`'s making of the hero and the party, and the time played. To go to `game/party/`.

use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;
use crate::world::{ActiveHero, ActiveParty, World};

impl World {
    /// The seconds played in this playthrough (GetPlayTime, the saves' `SavegamePlayerTimePlayed`): counted on the
    /// frame clock (`ForScript_GetPlayTime` 0x0069D340 reads `g_eclipseGame`+0xB4's total), which the game's pause does
    /// not stop and no cap shortens, from the sample of the last reset or load.
    pub fn play_time(&self) -> f64 {
        let clock = self.clock();
        clock.frame_clock() - clock.play_zero
    }

    /// `CCPlayer::ResetPlayTime` (0x0069D2B0): the total played back to 0 (+0x88) at 0x0069D2B3, and the frame clock's
    /// whole seconds kept as the last sample (+0x84, the clock `g_eclipseGame`+0xB4 truncated by `_ftol2_sse` at
    /// 0x0069D2CF). GetPlayTime (0x0069D340) adds the whole seconds the clock has moved since its last sample, so what
    /// it reads after is the clock's whole seconds less the sample's: `play_zero` stands where the play time's
    /// truncation gives that.
    pub fn reset_play_time(&mut self) {
        let clock = self.clock_mut();
        clock.play_zero = clock.frame_clock().trunc();
    }

    /// Part of `CCPlayer::CreateHero` (0x0069D910) (the world's new creature) as far as the world holds it, before its
    /// template is laid over: a new creature (`CCCreature(-1, 1, 1)`, the next free id), made the hero, with CharType 1
    /// (`SetIsPlayerCharacter(true)` 0x0069E480, the call at 0x0069DA05). Its template (default_player, or the save
    /// record's resref) is the host's to load.
    pub(crate) fn create_hero(&mut self) -> u32 {
        let hero = self.add(
            ObjectType::Creature,
            "player",
            "default_player",
            OBJECT_INVALID,
            Vec3::ZERO,
        );
        self.0.resource_mut::<ActiveHero>().0 = hero;
        // A new creature has no tactics (the constructor leaves +0xC00 null); its join to the pool gives it them.
        if let Some(c) = self.creature_mut(hero) {
            c.profile.char_type = 1;
        }
        // The player's own group, GROUP_PC (0): the template's GroupId, which `ReadFields` reads over the constructor's
        // -1.
        if let Some(h) = self.standing_mut(hero) {
            h.allegiance.group = 0;
        }
        // Its party data, which its join to the pool (`AddToPool` 0x0063A020, CALL at 0x0063A11C) makes where it has
        // none.
        crate::gui::quickbar::ensure_party_data(self, hero);
        hero
    }

    /// `CCPlayer::CreateParty` (0x0069D200): a new `CCParty` (0x4B0 bytes, its constructor 0x0063A3C0, a new object id)
    /// at the player's +0x58, as the constructor starts every party: what Paragon keeps of it, its state (`PartyData`'s
    /// default is the constructor's), its inventory (+0x20C, the new object's own, with no recipes), its tracking
    /// (+0x414..+0x430) and the plot manager it makes afresh (`EnsurePlotManager` 0x0062EBC0: +0x210 is 0 from the
    /// constructor), and the player's MapZoom 1.0 and LegendVisible false (the Set calls through slot 0x54 after it).
    pub(crate) fn create_party(&mut self) {
        let party = self.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        self.0.resource_mut::<ActiveParty>().0 = party;
        *self.party_state_mut() = crate::game::party::PartyData::default();
        self.tracking_mut().survival = Default::default();
        self.tracking_mut().tracked.clear();
        self.plots_mut().manager.reset();
        // The alert container (+0x330) is built empty (`Notifications::Notifications` 0x00629520, the CALL at
        // 0x0063A81E): an alert raised before this went into the old party's container, so what the host has not taken
        // yet is not the new party's. What the host already took, `Tree::set_party` empties, told of the new party
        // here: its object id may be the old party's (a save's load makes it under the save's).
        self.tell(crate::gui::PartyMade);
        self.forget_told::<crate::gui::ApprovalNotice>();
        self.forget_told::<crate::gui::LevelUpNotice>();
        self.forget_told::<crate::gui::AlertRequest>();
        self.forget_told::<crate::gui::ItemsReceived>();
        self.forget_told::<crate::gui::QuestNotice>();
        self.forget_told::<crate::gui::QuestBanner>();
        self.forget_told::<crate::world::codex::CodexUpdate>();
        // `push 0x3f800000` for MapZoom's Set, `push 0` for LegendVisible's (0x0069D200).
        self.interface_mut().map_zoom = 1.0;
        self.interface_mut().legend_visible = false;
    }
}

#[cfg(test)]
mod party_tests {
    use super::*;

    /// `CCPlayer::CreateParty` (0x0069D200) makes a new `CCParty` (0x0063A3C0), whose alert container is built empty
    /// (0x00629520 at 0x0063A81E): the host is told of each party made, once, with nothing of the alerts raised before
    /// it, and is told so whatever the new party's id comes to be (a load's is the save's, the old party's own).
    #[test]
    fn create_party_0x0069d200_tells_the_host_a_party_was_made() {
        /// An id a save might hold for its party, free in a world just made.
        const SAVED: u32 = 0x40;
        let mut w = World::default();
        assert_eq!(
            w.take_told::<crate::gui::PartyMade>().len(),
            1,
            "the world's first party"
        );
        w.tell(crate::gui::ItemsReceived);
        w.create_party();
        assert_eq!(w.take_told::<crate::gui::PartyMade>().len(), 1, "the party made since");
        assert!(
            w.take_told::<crate::gui::ItemsReceived>().is_empty(),
            "the old party's alert is not the new one's"
        );
        // A load's renumbering to the id the save holds tells nothing more: it is the same party.
        let made = w.party();
        w.rekey(made, SAVED);
        assert_eq!(w.party(), SAVED);
        assert!(w.take_told::<crate::gui::PartyMade>().is_empty());
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;

    /// `ResetPlayTime` (0x0069D2B0) clears the total played (+0x88, 0x0069D2B3) and samples the clock (+0x84,
    /// 0x0069D2D4): whatever was played before, the play time reads 0 straight after.
    #[test]
    fn reset_play_time_0x0069d2b0_reads_zero_whatever_was_played() {
        let mut w = World::default();
        w.tick(30.0);
        assert_eq!(w.play_time() as i32, 30);
        w.reset_play_time();
        assert_eq!(w.play_time() as i32, 0);
    }

    /// The sample is the clock truncated to whole seconds (`_ftol2_sse` at 0x0069D2CF), so the play time after counts
    /// the clock's whole seconds crossed, not the seconds elapsed: reset at 10.7, 10.9 is still 0, 11.1 is 1, 12.2 is
    /// 2.
    #[test]
    fn reset_play_time_0x0069d2b0_counts_whole_seconds_crossed_from_the_sample() {
        let mut w = World::default();
        w.tick(10.7);
        w.reset_play_time();
        w.tick(10.9);
        assert_eq!(w.play_time() as i32, 0);
        w.tick(11.1);
        assert_eq!(w.play_time() as i32, 1, "0.4 s elapsed, but a whole second crossed");
        w.tick(12.2);
        assert_eq!(w.play_time() as i32, 2);
    }

    /// The clock sampled is the frame's (`g_eclipseGame`+0xB4, slot +0x14 at 0x0069D2CD), not the world timer: held
    /// after the reset, the world's time stands but the play time goes on.
    #[test]
    fn reset_play_time_0x0069d2b0_counts_on_while_the_world_is_held() {
        let mut w = World::default();
        w.tick(10.7);
        w.reset_play_time();
        w.set_held(true);
        w.tick(13.1);
        assert_eq!(w.clock().now, 10.7, "the world's time stands");
        assert_eq!(w.play_time() as i32, 3);
    }

    /// Reset while the world is held, and after it has been held a while: the sample is the frame clock's whole seconds
    /// (10.7 + 2.5 held = 13.2, so 13), not the world's stood time's, and the count goes on from there held or let go.
    #[test]
    fn reset_play_time_0x0069d2b0_samples_the_frame_clock_when_held() {
        let mut w = World::default();
        w.tick(10.7);
        w.set_held(true);
        w.tick(13.2);
        w.reset_play_time();
        assert_eq!(w.play_time() as i32, 0);
        w.tick(13.9);
        assert_eq!(w.play_time() as i32, 0, "13.9 is still in the sampled second 13");
        w.tick(14.1);
        assert_eq!(w.play_time() as i32, 1);
        w.set_held(false);
        w.tick(16.05);
        assert_eq!(
            w.play_time() as i32,
            3,
            "let go, the frame clock's 16 less the sample's 13"
        );
    }

    /// While the game is paused, the time played shall count on with the frame clock, and a long frame shall count
    /// whole: GetPlayTime reads the frame clock's total (`g_eclipseGame`+0xB4), which nothing pauses and no cap
    /// shortens, not the world timer. [`ForScript_GetPlayTime` 0x0069D340; `EclipseGame::FrameStep` 0x004025C0;
    /// `ITimer::Update` 0x004CB160]
    #[test]
    fn get_play_time_0x0069d340_counts_on_with_the_frame_clock_under_a_pause_and_a_long_frame() {
        let mut w = World::default();
        w.set_frame_clock(10.7);
        w.tick(10.7);
        w.reset_play_time();
        assert!(w.set_paused(true, false));
        // Paused: the host's world clock stands, its frame clock runs on.
        w.set_frame_clock(13.1);
        w.tick(10.7);
        assert_eq!(w.play_time() as i32, 3);
        assert!(w.set_paused(false, false));
        // A stall of four seconds in one frame: the world's step is capped at a tenth, the frame clock's is not.
        w.set_frame_clock(17.1);
        w.tick(10.8);
        assert_eq!(w.play_time() as i32, 7);
    }

    /// `ForScript_GetPlayTime` (0x0069D340) adds trunc(clock) less the last sample and keeps the new one (0x0069D35A..
    /// 0x0069D368): the additions telescope, so reads in between change nothing a later read answers. Read at every
    /// tick or only at the end, the answer at 12.6 after a reset at 10.7 is the same 2.
    #[test]
    fn get_play_time_0x0069d340_reads_in_between_change_nothing() {
        let mut often = World::default();
        let mut once = World::default();
        for w in [&mut often, &mut once] {
            w.tick(10.7);
            w.reset_play_time();
        }
        for t in [10.9, 11.05, 11.8, 12.3, 12.6] {
            often.tick(t);
            let _ = often.play_time() as i32;
            assert_eq!(
                often.play_time() as i32,
                often.play_time() as i32,
                "two reads at one clock agree"
            );
        }
        once.tick(12.6);
        assert_eq!(often.play_time() as i32, 2);
        assert_eq!(once.play_time() as i32, 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CCParty::CCParty` (0x0063A3C0): a new party's own state is the constructor's, whatever the old party held; each
    /// assert names its reading.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_state_is_the_constructors() {
        let mut w = World::default();
        let hero = w.hero();
        let p = w.party_state_mut();
        p.run = false;
        p.inventory_full = true;
        p.auto_level_default = true;
        p.quickbar_locked = true;
        p.hold = true;
        p.quickbar_expand = 5.0;
        p.leader = hero;
        p.names.first = "A".into();
        p.names.last = "B".into();
        p.names.dog = "C".into();
        p.follow.swapped = true;
        p.follow.since_flip = 3.0;
        p.stored_items.insert(5, Default::default());
        w.create_party();
        let p = w.party_state();
        assert!(p.run, "0x0063A8A6: a new party runs (+0x4A8 = 1)");
        assert!(!p.inventory_full, "0x0063A8AD: its pack-full flag (+0x4A9) is clear");
        assert!(
            !p.auto_level_default && !p.quickbar_locked && !p.hold && p.quickbar_expand == 0.0,
            "0x0063A464-0x0063A4C9: AutoLevelDefault, QuickbarLocked and HoldPositions false, QuickbarExpandValue 0.0"
        );
        assert_eq!(
            p.leader, OBJECT_INVALID,
            "0x0063A902-0x0063A90A: its leader (+0x1E8) is -1"
        );
        assert_eq!(
            p.names,
            crate::game::party::names::PartyNames::default(),
            "0x0063A87E-0x0063A89E: its first, last and dog names are empty"
        );
        assert!(
            !p.follow.swapped && p.follow.since_flip == 0.0,
            "0x0063A877, 0x0063A6CC: the follow's sides not swapped (+0x450 = 1), its flip clock (+0x228) 0"
        );
        assert!(
            p.stored_items.is_empty(),
            "0x0063A841-0x0063A869: its PartyStoredItem map (+0x434) is empty"
        );
    }

    /// 0x0063A5F2-0x0063A717: a new party's selection, active list, pool and non-party followers are empty.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_lists_are_empty() {
        let mut w = World::default();
        let dog = w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO);
        crate::game::party::membership::add_non_party_follower(
            &mut crate::scripting::delivery::functions(&mut w).game,
            dog,
        );
        assert!(!w.party_state().membership.active().is_empty());
        w.create_party();
        let p = w.party_state();
        assert!(p.selection.ids().is_empty());
        assert!(p.membership.active().is_empty());
        assert!(p.membership.pool().is_empty());
        assert!(p.membership.non_party().is_empty());
    }

    /// 0x0063A904: the party's group id (+0x1E4) is 0, which a creature joining the active party of a new party takes.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_group_is_0() {
        assert_eq!(crate::game::party::membership::PARTY_GROUP, 0);
        let mut w = World::default();
        w.create_party();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.standing_mut(c).unwrap().allegiance.group = 3;
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        assert_eq!(crate::game::combat::perception::group(&w, c), 0);
    }

    /// 0x0063A995: a new party's Inventory is new: an empty purse, an empty backpack and no recipes.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_inventory_is_empty() {
        let mut w = World::default();
        let old = w.party();
        w.set_money(old, 40);
        w.party_recipes_mut().push(9);
        w.create_party();
        let party = w.party();
        assert_eq!(w.money(party), 0);
        assert!(w.holdings(party).unwrap().inventory.is_empty());
        assert!(w.party_recipes().is_empty());
    }

    /// 0x0063A81E: a new party's alert container (+0x330) is built empty (`Notifications::Notifications` 0x00629520),
    /// so an alert raised before the party was made, which went into the old party's container, does not reach the new
    /// one.
    #[test]
    fn ccparty_0x0063a3c0_alerts_raised_before_a_new_party_do_not_reach_it() {
        let mut w = World::default();
        w.tell(crate::gui::ApprovalNotice { follower: 7, amount: 5 });
        w.tell(crate::gui::LevelUpNotice { creature: 7, set: true });
        w.tell(crate::gui::AlertRequest::Money(5));
        w.tell(crate::gui::ItemsReceived);
        w.tell(crate::gui::QuestNotice::default());
        w.tell(crate::gui::QuestBanner::default());
        w.tell(crate::world::codex::CodexUpdate {
            resref: "c".into(),
            was_locked: true,
            name: 1,
            alert: None,
        });
        w.create_party();
        assert!(crate::gui::interface_queues::take_approval_notices(&mut w).is_empty());
        assert!(crate::gui::interface_queues::take_level_up_notices(&mut w).is_empty());
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
        assert!(!crate::gui::interface_queues::take_items_alert(&mut w));
        assert!(w.told::<crate::gui::QuestNotice>().is_empty());
        assert!(w.told::<crate::gui::QuestBanner>().is_empty());
        assert!(w.told::<crate::world::codex::CodexUpdate>().is_empty());
    }

    /// ScriptBackend::ForScript_GetPlayTime 0x0069D340 after a load: the load's `ResetPlayTime` (0x0069D2B0) samples
    /// the clock's whole seconds, so the time played is the save's total plus the whole seconds the clock has passed
    /// since, not the truncated difference: loaded at 120.4 s, 121.2 s is 1 whole second on (121 - 120), where the
    /// difference of 0.8 s would have given none.
    #[test]
    fn get_play_time_0x0069d340_counts_the_clocks_whole_seconds_from_the_load() {
        /// Fixture: the world's clock when the save is loaded.
        const LOADED_AT: f64 = 120.4;
        /// Fixture: a second later, in the next whole second.
        const LATER: f64 = 121.2;
        /// Fixture: the save's time played, seconds.
        const PLAYED: f64 = 100.0;
        /// Fixture: the save's world day and time of day.
        const DAY_AND_TIME: (i32, i32) = (450_280, 5_610_030);
        let mut w = crate::world::World::default().with_clock(|c| c.now = LOADED_AT);
        w.set_clocks(DAY_AND_TIME.0, DAY_AND_TIME.1, PLAYED);
        assert_eq!(w.play_time().floor(), PLAYED);
        w.clock_mut().now = LATER;
        assert_eq!(w.play_time().floor(), PLAYED + 1.0);
    }
}
