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
