//! The interface's contract, the movies' side, asked at its boundary: what a movie is told of the values it watches
//! (the area page's part 5, property 3) and which movies get the pointer (property 10's first half). The rest of the
//! contract is core's (`paragon_core::gui`'s contract tests).

use crate::pointer::{self, MovieInfo, Pointer, STATE_SHOWN};
use crate::tokens::{Pending, ROUNDS, deliver_tokens};

/// Property 3 (0x00519AA0, 0x00519B00): the values pending for a movie arrive as ids and strings in the order first queued,
/// a later value for an id replacing it where it stands; what the callbacks queue comes in the next round, at most
/// eleven rounds a delivery, and the rest is dropped.
#[test]
fn pending_values_arrive_in_order_in_rounds_of_what_the_callbacks_queue() {
    let mut pending = Pending::default();
    pending.queue_token_value(7, "a".into());
    pending.queue_token_value(3, "b".into());
    pending.queue_token_value(7, "c".into());
    let mut rounds: Vec<(Vec<i64>, Vec<String>)> = Vec::new();
    let delivered = deliver_tokens(&mut pending, |ids, values, queue| {
        rounds.push((ids.to_vec(), values.to_vec()));
        // Every callback queues one more value under a new id.
        queue.queue_token_value(100 + rounds.len() as i64, "more".into());
    });
    assert_eq!(rounds[0], (vec![7, 3], vec!["c".to_owned(), "b".to_owned()]));
    assert_eq!(rounds[1], (vec![101], vec!["more".to_owned()]));
    assert_eq!(rounds.len(), ROUNDS, "at most eleven rounds");
    assert_eq!(ROUNDS, 11);
    assert_eq!(delivered, 2 + ROUNDS - 1);
    assert!(pending.is_empty(), "what is left after the last round is dropped");
}

/// Property 10 (0x00515680): the movies under the pointer get the move from the top layer down, enabled until a modal one
/// has been passed and disabled below it; `MouseOverInterface` (0x00511420) is true while one is under the pointer.
#[test]
fn the_movies_under_a_modal_one_get_the_mouse_disabled() {
    let mut p = Pointer::default();
    let infos = [
        MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        },
        MovieInfo {
            flags: pointer::FLAG_MODAL,
            state: STATE_SHOWN,
        },
        MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        },
    ];
    let calls = p.send_mouse_moves((10, 10), vec![0, 1, 2], &infos, [false; 3]);
    let enabled: Vec<(usize, bool)> = calls
        .iter()
        .filter_map(|c| match c {
            pointer::Call::Move { movie, to } => Some((*movie, *to != pointer::OFF_SCREEN)),
            _ => None,
        })
        .collect();
    assert_eq!(enabled, [(2, true), (1, true), (0, false)]);
    assert!(p.over_interface(true));
}
