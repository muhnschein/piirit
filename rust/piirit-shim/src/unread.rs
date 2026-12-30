//! Where a chat's unread messages stand on opening. Core sorts an arrival by when it was sent, so
//! one can land above messages already read; core's own answer stops at first read one.

use std::sync::Arc;

use deltachat_jsonrpc::RpcClient;

use crate::chat::fetch_messages;
use crate::models::MessageListItem;

/// Messages looked through from the newest up; more unread than that: core's answer.
pub(crate) const REACH: usize = 200;

/// Messages per read.
const STEP: usize = 50;

/// Message as far as unread goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Fresh,
    /// Somebody's, read.
    Read,
    /// Own: sent after what stands above came, unless that one's id is higher (ids go by arrival).
    Own,
    /// Core's notice: says nothing of what reader has read.
    Other,
}

impl Kind {
    pub(crate) fn of(row: &MessageListItem) -> Self {
        // DC_STATE_IN_FRESH, DC_STATE_IN_SEEN.
        match row.state {
            10 if !row.is_outgoing => Self::Fresh,
            16 if !row.is_outgoing && !row.is_info => Self::Read,
            _ if row.is_outgoing && !row.is_info => Self::Own,
            _ => Self::Other,
        }
    }
}

#[derive(Default)]
pub(crate) struct Mark {
    /// Oldest unread; 0 none. Line stands above it.
    pub first: u32,
    /// Unread above somebody's read one, or above an own one that was here before; oldest first.
    pub late: Vec<u32>,
    /// Unread besides those.
    pub others: usize,
}

impl Mark {
    /// Newest first, up to the `fresh`th unread; `None` if fewer are there.
    fn from(newest_first: &[(u32, Kind)], fresh: usize) -> Option<Self> {
        let mut mark = Self::default();
        let (mut left, mut read_below) = (fresh, false);
        let mut own_below = u32::MAX;
        for (id, kind) in newest_first {
            match kind {
                Kind::Fresh => {
                    mark.first = *id;
                    if read_below || *id > own_below {
                        mark.late.insert(0, *id);
                    }
                    left = left.saturating_sub(1);
                    if left == 0 {
                        mark.others = fresh.saturating_sub(mark.late.len());
                        return Some(mark);
                    }
                }
                Kind::Read => read_below = true,
                Kind::Own => own_below = own_below.min(*id),
                Kind::Other => {}
            }
        }
        None
    }
}

/// `rows`: chat's newest [`REACH`], newest first; kind known where row is loaded.
pub(crate) async fn mark(
    rpc: &Arc<RpcClient>,
    account_id: u32,
    chat_id: u32,
    rows: Vec<(u32, Option<Kind>)>,
) -> Mark {
    // Core's own notices in a new chat stay unread till seen, but nobody wrote: not fresh.
    let fresh: usize = rpc
        .call("get_fresh_msg_cnt", (account_id, chat_id))
        .await
        .unwrap_or_default();
    if fresh == 0 {
        return Mark::default();
    }
    if fresh <= REACH {
        let mut known: Vec<(u32, Kind)> = Vec::new();
        for step in rows.chunks(STEP) {
            let missing: Vec<u32> = step
                .iter()
                .filter(|(_, kind)| kind.is_none())
                .map(|(id, _)| *id)
                .collect();
            let read = fetch_messages(rpc, account_id, &missing)
                .await
                .unwrap_or_default();
            known.extend(step.iter().map(|(id, kind)| {
                let kind = kind.or_else(|| {
                    let row = read.iter().find(|row| row.message_id == *id)?;
                    Some(Kind::of(row))
                });
                (*id, kind.unwrap_or(Kind::Other))
            }));
            if let Some(mark) = Mark::from(&known, fresh) {
                return mark;
            }
        }
    }
    let first = rpc
        .call::<_, Option<u32>>("get_first_unread_message_of_chat", (account_id, chat_id))
        .await
        .ok()
        .flatten();
    Mark {
        first: first.unwrap_or_default(),
        late: Vec::new(),
        others: fresh,
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Mark, MessageListItem};

    fn of(newest_first: &[Kind], fresh: usize) -> Option<(u32, Vec<u32>, usize)> {
        // Newest of ten is 10.
        let rows: Vec<(u32, Kind)> = (1..=10).rev().zip(newest_first.iter().copied()).collect();
        Mark::from(&rows, fresh).map(|mark| (mark.first, mark.late, mark.others))
    }

    #[test]
    fn unread_at_the_end_is_not_late() {
        use Kind::{Fresh, Other, Read};
        assert_eq!(
            of(&[Fresh, Other, Fresh, Read, Read], 2),
            Some((8, vec![], 2))
        );
    }

    #[test]
    fn unread_above_a_read_one_is_late() {
        use Kind::{Fresh, Other, Read};
        assert_eq!(
            of(&[Fresh, Read, Other, Fresh, Read, Fresh], 3),
            Some((5, vec![5, 7], 1))
        );
    }

    #[test]
    fn unread_above_an_own_one_is_late_if_it_came_after_it() {
        use Kind::{Fresh, Other, Own};
        // Answered from another device or by a forward: 9 came, then own 10.
        assert_eq!(of(&[Own, Fresh, Fresh], 2), Some((8, vec![], 2)));
        let mark = |rows: &[(u32, Kind)], fresh| {
            Mark::from(rows, fresh).map(|mark| (mark.first, mark.late, mark.others))
        };
        // 11 landed above own 9 and 10; 8 was unread before both.
        let rows = [(10, Own), (9, Own), (11, Fresh), (8, Fresh)];
        assert_eq!(mark(&rows, 2), Some((8, vec![11], 1)));
        // Own ones out of order: 10 came after own 9.
        let rows = [(9, Own), (12, Own), (10, Fresh)];
        assert_eq!(mark(&rows, 1), Some((10, vec![10], 0)));
        // Own 12 went out after 10 came.
        let rows = [(12, Own), (9, Own), (10, Fresh)];
        assert_eq!(mark(&rows, 1), Some((10, vec![10], 0)));
        // Two unread out of order, a notice below: nothing came late.
        let rows = [(9, Other), (10, Fresh), (11, Fresh)];
        assert_eq!(mark(&rows, 2), Some((11, vec![], 2)));
    }

    #[test]
    fn a_notice_of_what_the_user_did_is_no_own_message() {
        let mut row = MessageListItem {
            is_outgoing: true,
            state: 26,
            ..MessageListItem::default()
        };
        assert_eq!(Kind::of(&row), Kind::Own);
        row.is_info = true;
        assert_eq!(Kind::of(&row), Kind::Other);
    }

    #[test]
    fn unread_further_up_than_looked_is_not_guessed() {
        assert_eq!(of(&[Kind::Fresh, Kind::Read], 2), None);
    }
}
