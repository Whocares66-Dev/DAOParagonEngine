//! Tests for the particle pools' quad budget (`ParticleVertexPool`).

use super::{MOST_QUADS_A_DRAW, POOL_QUADS, QuadBudget};

/// The budget (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570): over the pool, the next frame's share
/// falls, at least a quad each; a refusal past its end.
#[test]
fn the_quad_budget_thins_a_frame_late() {
    let mut budget = QuadBudget::default();
    assert_eq!(budget.allocate(1, 257), None);
    for _ in 0..19 {
        assert_eq!(budget.allocate(1, 256), Some(256));
    }
    assert_eq!(budget.allocate(1, 256), None, "past the 5000 quads");
    budget.next_frame();
    assert_eq!(budget.percentage[1], 5000 * 100 / (256 * 20));
    assert_eq!(budget.allocate(1, 256), Some(256 * 97 / 100));
    assert_eq!(budget.allocate(1, 1), Some(1));
    budget.next_frame();
    assert_eq!(budget.percentage[1], 100);
}

/// `Unlock` 0x00562500: asked past the pool (`JA` at 0x00562536), the share is size * 100 / asked, rounded down
/// (0x00562543-0x00562548).
#[test]
fn unlock_over_the_pool_shares_its_size_over_the_asks_rounded_down() {
    let mut budget = QuadBudget::default();
    for _ in 0..65 {
        budget.allocate(0, 256);
    }
    budget.next_frame();
    assert_eq!(budget.percentage[0], POOL_QUADS[0] * 100 / (65 * 256));
    assert_eq!(budget.percentage[0], 98);
}

/// `Unlock` 0x00562538: asks up to the pool's size, exactly its size, or none at all, give the whole share.
#[test]
fn unlock_at_or_under_the_pool_gives_the_whole_share() {
    let mut budget = QuadBudget::default();
    for _ in 0..19 {
        budget.allocate(1, 256);
    }
    budget.allocate(1, POOL_QUADS[1] - 19 * 256);
    budget.next_frame();
    assert_eq!(budget.percentage[1], 100, "exactly the pool");
    for _ in 0..20 {
        budget.allocate(1, 256);
    }
    budget.next_frame();
    assert!(budget.percentage[1] < 100);
    budget.next_frame();
    assert_eq!(budget.percentage[1], 100, "a frame of no asks");
}

/// `Unlock` reads the whole frame's asks (+0x34), refused ones too, before `Reset` 0x00562560 clears them; the next
/// frame's grants take the share, and its own asks alone make the share after it.
#[test]
fn unlock_counts_the_frames_refused_asks_and_reset_begins_them_again() {
    let mut budget = QuadBudget::default();
    for _ in 0..19 {
        assert_eq!(budget.allocate(1, 256), Some(256));
    }
    // Refused past the pool's end, but asked (Allocate adds the ask at 0x00562570 before its end test).
    assert_eq!(budget.allocate(1, 256), None);
    assert_eq!(budget.allocate(1, 256), None);
    // Over the most a draw: refused before it is counted.
    assert_eq!(budget.allocate(1, MOST_QUADS_A_DRAW + 1), None);
    assert_eq!(
        budget.percentage[1], 100,
        "this frame's grants keep the last frame's share"
    );
    budget.next_frame();
    assert_eq!(budget.percentage[1], POOL_QUADS[1] * 100 / (21 * 256));
    assert_eq!(budget.allocate(1, 100), Some(100 * budget.percentage[1] / 100));
    budget.next_frame();
    assert_eq!(budget.percentage[1], 100, "the last frame's asks were begun again");
}

/// `Allocate` 0x00562570: an ask over the most a draw (+0x40) is refused before it is counted (`JA` at 0x005625A0);
/// an ask of exactly the most goes on.
#[test]
fn allocate_refuses_an_ask_over_the_most_a_draw_uncounted() {
    let mut budget = QuadBudget::default();
    assert_eq!(budget.allocate(0, MOST_QUADS_A_DRAW + 1), None);
    assert_eq!((budget.requested[0], budget.used[0]), (0, 0));
    assert_eq!(budget.allocate(0, MOST_QUADS_A_DRAW), Some(MOST_QUADS_A_DRAW));
    assert_eq!(budget.requested[0], MOST_QUADS_A_DRAW);
}

/// `Allocate` adds every ask within the most a draw to the frame's asks (+0x34, 0x005625B3), the ones it then
/// refuses past the pool's end as well, the asked count and not the grant.
#[test]
fn allocate_counts_every_ask_granted_or_refused() {
    let mut budget = QuadBudget::default();
    budget.percentage[0] = 50;
    assert_eq!(budget.allocate(0, 10), Some(5));
    assert_eq!(budget.requested[0], 10, "the ask, not the grant");
    budget.used[0] = POOL_QUADS[0];
    assert_eq!(budget.allocate(0, 7), None);
    assert_eq!(budget.requested[0], 17);
}

/// `Allocate`'s grant is ask * share / 100 rounded down (0x005625B6-0x005625C3), at least 1
/// (0x005625C6-0x005625D2).
#[test]
fn allocate_grants_the_share_rounded_down_and_at_least_one() {
    let mut budget = QuadBudget::default();
    budget.percentage[0] = 33;
    assert_eq!(budget.allocate(0, 10), Some(3));
    assert_eq!(budget.allocate(0, 2), Some(1), "0.66 is 0, raised to 1");
    budget.percentage[0] = 0;
    assert_eq!(budget.allocate(0, 200), Some(1));
    budget.percentage[0] = 100;
    assert_eq!(budget.allocate(0, 37), Some(37));
}

/// `Allocate` refuses a grant that would pass the pool's size (+0x3C, `JBE` at 0x005625DA), its used count left; a
/// grant that fills the pool exactly goes through.
#[test]
fn allocate_refuses_past_the_pools_end_and_grants_up_to_it() {
    let mut budget = QuadBudget::default();
    budget.used[1] = POOL_QUADS[1] - 10;
    assert_eq!(budget.allocate(1, 11), None);
    assert_eq!(budget.used[1], POOL_QUADS[1] - 10, "used is left");
    assert_eq!(budget.allocate(1, 10), Some(10));
    assert_eq!(budget.used[1], POOL_QUADS[1]);
    assert_eq!(
        budget.allocate(1, 1),
        None,
        "a grant of at least 1 cannot fit a full pool"
    );
}

/// `Allocate` adds a grant to the used quads (+0x44, 0x0056261C), the grant and not the ask.
#[test]
fn allocate_adds_the_grant_to_the_used_quads() {
    let mut budget = QuadBudget::default();
    budget.percentage[0] = 50;
    assert_eq!(budget.allocate(0, 100), Some(50));
    assert_eq!(budget.allocate(0, 1), Some(1));
    assert_eq!(budget.used[0], 51);
}

/// The 32-byte pool (0x00C31A74) and the 68-byte tangent pool (0x00C31A70) each keep their own asks, share and used
/// count: one spent leaves the other granting.
#[test]
fn each_pool_allocates_from_its_own_counts() {
    let mut budget = QuadBudget::default();
    budget.used[1] = POOL_QUADS[1];
    budget.percentage[0] = 50;
    assert_eq!(budget.allocate(1, 4), None);
    assert_eq!(budget.allocate(0, 4), Some(2));
    assert_eq!(budget.requested, [4, 4]);
    assert_eq!(budget.used, [2, POOL_QUADS[1]]);
}

/// Each pool's share comes from its own size and asks.
#[test]
fn unlock_shares_each_pool_by_its_own_asks() {
    let mut budget = QuadBudget::default();
    for _ in 0..21 {
        budget.allocate(1, 256);
        budget.allocate(0, 256);
    }
    budget.next_frame();
    assert_eq!(budget.percentage[0], 100, "21 * 256 is within 0x3FFF");
    assert_eq!(budget.percentage[1], POOL_QUADS[1] * 100 / (21 * 256));
}

/// `Reset` 0x00562560 zeroes the used quads (+0x44, 0x00562562): a pool spent to its end grants from its start
/// again. The pool is spent by its used count, not by a refused ask: `Allocate` (0x00562570) counts every ask
/// before it tests the pool's end, so a refused one would lower the next frame's share.
#[test]
fn reset_lets_a_spent_pool_grant_its_whole_size_again() {
    let mut budget = QuadBudget::default();
    for _ in 0..19 {
        assert_eq!(budget.allocate(1, 256), Some(256));
    }
    let rest = POOL_QUADS[1] - 19 * 256;
    assert_eq!(budget.allocate(1, rest), Some(rest));
    assert_eq!(budget.used[1], POOL_QUADS[1], "the pool is spent");
    budget.next_frame();
    assert_eq!(budget.percentage[1], 100);
    for _ in 0..19 {
        assert_eq!(budget.allocate(1, 256), Some(256));
    }
    assert_eq!(budget.allocate(1, rest), Some(rest));
    assert_eq!(budget.allocate(1, 1), None);
}

/// `Reset` zeroes the asked quads (+0x34, 0x00562565): the share after the next frame is from that frame's asks
/// alone.
#[test]
fn reset_makes_the_next_share_from_the_next_frames_asks_alone() {
    let mut budget = QuadBudget::default();
    for _ in 0..20 {
        budget.allocate(1, 256);
    }
    budget.next_frame();
    assert!(budget.percentage[1] < 100);
    // 4000 asked: within the pool alone, past it were the last frame's 5120 still counted.
    for _ in 0..40 {
        budget.allocate(1, 100);
    }
    budget.next_frame();
    assert_eq!(budget.percentage[1], 100);
}

/// `Reset` leaves the share (+0x38): the grants after it take the share `Unlock` set.
#[test]
fn reset_keeps_the_share_unlock_set() {
    let mut budget = QuadBudget::default();
    for _ in 0..20 {
        budget.allocate(1, 256);
    }
    budget.next_frame();
    let share = POOL_QUADS[1] * 100 / (20 * 256);
    assert_eq!(budget.percentage[1], share);
    assert_eq!(budget.allocate(1, 100), Some(100 * share / 100));
    assert_eq!(budget.allocate(1, 200), Some(200 * share / 100));
}
