//! The token values a movie has waiting, and how `GuiMovie::DeliverTokens` 0x00519B00 gives them: the pending ids and values
//! (+0xA4 and +0xB4), delivered in rounds.
//!
//! A round gives the movie the ids and values from the first one not yet given to the last queued (`BatchTokenReplacementCallbackIDs`
//! and `BatchTokenReplacementValues`) and invokes `PerformBatchTokenReplacements`. The callbacks that runs may queue more
//! (an observer added by the movie queues its first value): the count of pending ids is read again (0x00519D23) and when it
//! differs from the one before the round (0x00519D85) another round gives the new tail. At most 11 rounds (0x00519D7B, the
//! round counter above 10 stops). Both vectors are emptied at the end, delivered or not (0x00519B6B skips the rounds and goes
//! to the clearing when nothing is pending).
//!
//! Containers: the two exe vectors are parallel and read by index, in the order queued, which is the order the movie is told
//! (seen), so two `Vec`s in order. A later value for an id already pending replaces it where it stands
//! (`QueueTokenValue` 0x00519AA0), so it does not grow the count.

/// The label an observer added by id is registered under: "_cb" and the id (`AddTokenObserverWithID` 0x0051A4A0, at 0x0051A550).
pub fn batch_label(id: i64) -> String {
    format!("_cb{id}")
}

/// The pending token values of a movie.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Pending {
    ids: Vec<i64>,
    values: Vec<String>,
}

impl Pending {
    /// `QueueTokenValue` 0x00519AA0: a value waits for its id; a later one for an id already waiting replaces it.
    pub fn queue_token_value(&mut self, id: i64, value: String) {
        match self.ids.iter().position(|i| *i == id) {
            Some(at) => self.values[at] = value,
            None => {
                self.ids.push(id);
                self.values.push(value);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

/// The round counter above which a delivery stops (`DeliverTokens` 0x00519B00 compares it with 10): the rounds run are those counted 0 to 10.
const LAST_ROUND: usize = 10;

/// The most rounds one delivery runs.
pub const ROUNDS: usize = LAST_ROUND + 1;

/// `DeliverTokens` 0x00519B00 past its loading gate ([`crate::pointer::runs_in_load`]): the rounds, each given the ids and values
/// of its slice and a handle on the pending queue for what the callbacks queue; the queue is empty at the end. Returns how many
/// values were delivered.
pub fn deliver_tokens(pending: &mut Pending, mut round: impl FnMut(&[i64], &[String], &mut Pending)) -> usize {
    let mut delivered = 0;
    let mut start = 0;
    let mut count = pending.len();
    if count > 0 {
        for rounds in 1..=ROUNDS {
            let (ids, values) = (
                pending.ids[start..count].to_vec(),
                pending.values[start..count].to_vec(),
            );
            delivered += ids.len();
            round(&ids, &values, pending);
            let now = pending.len();
            if rounds == ROUNDS || now == count {
                break;
            }
            start = count;
            count = now;
        }
    }
    *pending = Pending::default();
    delivered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pending ids and values, in order, as one delivery round gives them.
    fn given(pending: &mut Pending) -> (Vec<i64>, Vec<String>) {
        let mut seen = (Vec::new(), Vec::new());
        deliver_tokens(pending, |ids, values, _| {
            seen.0.extend_from_slice(ids);
            seen.1.extend_from_slice(values);
        });
        seen
    }

    #[test]
    fn a_new_id_appends_its_value_after_those_queued() {
        let mut pending = Pending::default();
        pending.queue_token_value(7, "a".into());
        pending.queue_token_value(3, "b".into());
        assert_eq!(pending.len(), 2);
        assert_eq!(
            given(&mut pending),
            (vec![7, 3], vec!["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn a_pending_id_has_its_value_overwritten_without_growing() {
        let mut pending = Pending::default();
        pending.queue_token_value(5, "old".into());
        pending.queue_token_value(5, "new".into());
        assert_eq!(pending.len(), 1);
        assert_eq!(given(&mut pending), (vec![5], vec!["new".to_string()]));
    }

    #[test]
    fn an_overwrite_keeps_the_order_first_queued() {
        let mut pending = Pending::default();
        pending.queue_token_value(1, "a".into());
        pending.queue_token_value(2, "b".into());
        pending.queue_token_value(3, "c".into());
        pending.queue_token_value(1, "z".into());
        assert_eq!(pending.len(), 3);
        assert_eq!(
            given(&mut pending),
            (vec![1, 2, 3], vec!["z".to_string(), "b".to_string(), "c".to_string()])
        );
    }

    /// A callback that queues a new value for an id already pending overwrites it in place, so the count does not
    /// change and no further round runs (`DeliverTokens` 0x00519B00 compares the counts).
    #[test]
    fn an_overwrite_during_delivery_runs_no_further_round() {
        let mut pending = Pending::default();
        pending.queue_token_value(4, "a".into());
        let mut rounds = 0;
        let delivered = deliver_tokens(&mut pending, |_, _, pending| {
            rounds += 1;
            pending.queue_token_value(4, "b".into());
        });
        assert_eq!((rounds, delivered), (1, 1));
        assert!(pending.is_empty());
    }

    /// Nothing pending: no round runs (0x00519B6B) and the queue is left empty.
    #[test]
    fn nothing_pending_runs_no_round() {
        let mut pending = Pending::default();
        let delivered = deliver_tokens(&mut pending, |_, _, _| panic!("no round"));
        assert_eq!(delivered, 0);
        assert!(pending.is_empty());
    }

    /// A round is given the ids and their values one for one, in the order queued (0x00519C7B-0x00519CD9).
    #[test]
    fn a_round_gives_ids_and_values_one_for_one_in_order() {
        let mut pending = Pending::default();
        pending.queue_token_value(9, "x".into());
        pending.queue_token_value(2, "y".into());
        pending.queue_token_value(5, "z".into());
        let mut seen = Vec::new();
        deliver_tokens(&mut pending, |ids, values, _| {
            assert_eq!(ids.len(), values.len());
            seen.extend(ids.iter().copied().zip(values.iter().cloned()));
        });
        assert_eq!(
            seen,
            vec![(9, "x".to_string()), (2, "y".to_string()), (5, "z".to_string())]
        );
    }

    /// The first round gives every pending value, from the first (start 0, 0x00519B44-0x00519B4C), in one round.
    #[test]
    fn the_first_round_gives_all_pending_from_the_first() {
        let mut pending = Pending::default();
        for id in 0..4 {
            pending.queue_token_value(id, id.to_string());
        }
        let mut rounds = Vec::new();
        let delivered = deliver_tokens(&mut pending, |ids, _, _| rounds.push(ids.to_vec()));
        assert_eq!(rounds, vec![vec![0, 1, 2, 3]]);
        assert_eq!(delivered, 4);
    }

    /// Ids a round's callbacks queue are given in another round, only the new tail (0x00519D1F, 0x00519D85).
    #[test]
    fn ids_queued_by_a_round_are_given_alone_in_the_next() {
        let mut pending = Pending::default();
        pending.queue_token_value(1, "a".into());
        pending.queue_token_value(2, "b".into());
        let mut rounds = Vec::new();
        let delivered = deliver_tokens(&mut pending, |ids, values, pending| {
            rounds.push((ids.to_vec(), values.to_vec()));
            if rounds.len() == 1 {
                pending.queue_token_value(3, "c".into());
                pending.queue_token_value(4, "d".into());
            }
        });
        assert_eq!(
            rounds,
            vec![
                (vec![1, 2], vec!["a".to_string(), "b".to_string()]),
                (vec![3, 4], vec!["c".to_string(), "d".to_string()]),
            ]
        );
        assert_eq!(delivered, 4);
        assert!(pending.is_empty());
    }

    /// A round after which the count is unchanged ends the delivery (0x00519D81-0x00519D85).
    #[test]
    fn an_unchanged_count_ends_the_delivery() {
        let mut pending = Pending::default();
        pending.queue_token_value(1, "a".into());
        let mut rounds = 0;
        deliver_tokens(&mut pending, |_, _, pending| {
            rounds += 1;
            if rounds == 1 {
                pending.queue_token_value(2, "b".into());
            }
        });
        assert_eq!(rounds, 2);
    }

    /// At most ROUNDS rounds (the counter above 10 stops, 0x00519D7B); what the last round queues is never given, and the
    /// queue is emptied regardless (0x00519D8F-0x00519DA4).
    #[test]
    fn a_delivery_runs_at_most_eleven_rounds_and_empties_the_queue() {
        assert_eq!(ROUNDS, 11);
        let mut pending = Pending::default();
        pending.queue_token_value(0, "0".into());
        let mut rounds = 0;
        let mut given = Vec::new();
        let delivered = deliver_tokens(&mut pending, |ids, _, pending| {
            rounds += 1;
            given.extend_from_slice(ids);
            pending.queue_token_value(rounds as i64, rounds.to_string());
        });
        assert_eq!(rounds, ROUNDS);
        assert_eq!(delivered, ROUNDS);
        assert_eq!(given, (0..ROUNDS as i64).collect::<Vec<_>>());
        assert!(!given.contains(&(ROUNDS as i64)));
        assert!(pending.is_empty());
    }

    /// The pending ids and values are emptied at the end of a delivery (0x00519D97, 0x00519DA4): a value queued after it is
    /// the only one the next gives.
    #[test]
    fn the_queue_is_empty_after_a_delivery() {
        let mut pending = Pending::default();
        pending.queue_token_value(1, "a".into());
        deliver_tokens(&mut pending, |_, _, _| {});
        assert!(pending.is_empty());
        pending.queue_token_value(2, "b".into());
        assert_eq!(given(&mut pending), (vec![2], vec!["b".to_string()]));
    }
}
