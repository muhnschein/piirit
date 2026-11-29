//! Chat's pinned messages, for bar over messages: one shown at a time, as reference clients.
//!
//! Core lists them oldest first (`get_pinned_messages`). Bar opens on newest; tap goes to
//! shown message, bar moves to next older, wraps to newest (core's `src/pinned_messages.rs`).
//! Text: core's one-line summary (`get_message_summary_text`).

use qmetaobject::*;

use crate::core::connection;
use crate::json;

/// Summary cut near this length; label clips rest.
const SUMMARY_CHARS: u32 = 100;

/// Message bar shows after list changed, as deltachat-desktop: newest newly pinned, else same
/// one while still pinned, else newest. 0: none pinned.
pub(crate) fn shown_after(before: &[u32], shown: u32, now: &[u32]) -> u32 {
    if let Some(new) = now.iter().rev().find(|id| !before.contains(id)) {
        return *new;
    }
    if now.contains(&shown) {
        return shown;
    }
    now.last().copied().unwrap_or(0)
}

/// Next older than `shown`; oldest or unknown wraps to newest. 0: none pinned.
pub(crate) fn next_older(ids: &[u32], shown: u32) -> u32 {
    let older = ids
        .iter()
        .position(|id| *id == shown)
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| ids.get(index));
    older.or(ids.last()).copied().unwrap_or(0)
}

/// Pinned messages of one chat.
///
/// ```qml
/// PinnedMessages { id: pins; account_id: 1; chat_id: 7 }
/// PinnedBar { count: pins.count; position: pins.position; text: pins.text }
/// ```
#[derive(QObject, Default)]
pub struct PinnedMessages {
    base: qt_base_class!(trait QObject),

    /// Account. Set reloads.
    pub account_id: qt_property!(u32; WRITE set_account_id NOTIFY source_changed),
    /// Chat. Set reloads.
    pub chat_id: qt_property!(u32; WRITE set_chat_id NOTIFY source_changed),
    /// Account or chat changed.
    pub source_changed: qt_signal!(),

    /// How many pinned; 0 hides bar.
    pub count: qt_property!(u32; NOTIFY changed),
    /// Shown one's place, 1 oldest; 0 none.
    pub position: qt_property!(u32; NOTIFY changed),
    /// Shown message; 0 none.
    pub message_id: qt_property!(u32; NOTIFY changed),
    /// Shown message's one-line summary.
    pub text: qt_property!(QString; NOTIFY changed),
    /// Bar content changed; all four at once.
    pub changed: qt_signal!(),

    /// Read list again (core back up).
    pub reload: qt_method!(fn(&mut self)),
    /// Core event; other accounts' and chats' ignored.
    pub handle_event:
        qt_method!(fn(&mut self, context_id: u32, kind: QString, payload_json: QString)),
    /// Move to next older pinned message, newest after oldest.
    pub show_next: qt_method!(fn(&mut self)),

    /// Pinned ids, oldest first.
    ids: Vec<u32>,
    /// Message wanted on bar; bar follows once its text is in.
    shown: u32,
    /// Stale list answers dropped.
    list_generation: u64,
    /// Stale text answers dropped.
    text_generation: u64,
}

impl PinnedMessages {
    /// Set account; reload.
    pub fn set_account_id(&mut self, account_id: u32) {
        if self.account_id != account_id {
            self.account_id = account_id;
            self.source_changed();
            self.reload();
        }
    }

    /// Set chat; reload.
    pub fn set_chat_id(&mut self, chat_id: u32) {
        if self.chat_id != chat_id {
            self.chat_id = chat_id;
            self.source_changed();
            self.reload();
        }
    }

    /// Ask core for list.
    pub fn reload(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        self.list_generation = self.list_generation.wrapping_add(1);
        let generation = self.list_generation;
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |ids: Option<Vec<u32>>| {
            let Some(this) = ptr.as_pinned() else { return };
            if this.borrow().list_generation != generation {
                return;
            }
            // Unreadable: bar stays as is.
            if let Some(ids) = ids {
                this.borrow_mut().listed(ids);
            }
        });
        runtime.spawn(async move {
            done(
                rpc.call::<_, Vec<u32>>("get_pinned_messages", (account_id, chat_id))
                    .await
                    .ok(),
            );
        });
    }

    fn listed(&mut self, ids: Vec<u32>) {
        self.shown = shown_after(&self.ids, self.shown, &ids);
        self.ids = ids;
        self.load_text();
    }

    /// Ask core for shown message's summary; bar changes when it lands. None pinned: now.
    fn load_text(&mut self) {
        self.text_generation = self.text_generation.wrapping_add(1);
        let (account_id, shown) = (self.account_id, self.shown);
        if shown == 0 {
            self.publish(QString::default());
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let generation = self.text_generation;
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |text: String| {
            let Some(this) = ptr.as_pinned() else { return };
            if this.borrow().text_generation != generation {
                return;
            }
            this.borrow_mut().publish(text.into());
        });
        runtime.spawn(async move {
            // No "Forwarded" (sender not shown either); type emoji stands for missing picture.
            let text = rpc
                .call::<_, String>(
                    "get_message_summary_text",
                    (account_id, shown, false, true, SUMMARY_CHARS),
                )
                .await
                .unwrap_or_default();
            done(text);
        });
    }

    fn publish(&mut self, text: QString) {
        self.count = u32::try_from(self.ids.len()).unwrap_or(u32::MAX);
        self.position = self
            .ids
            .iter()
            .position(|id| *id == self.shown)
            .and_then(|index| u32::try_from(index).ok())
            .map_or(0, |index| index.saturating_add(1));
        self.message_id = self.shown;
        self.text = text;
        self.changed();
    }

    /// Apply core event.
    pub fn handle_event(&mut self, context_id: u32, kind: QString, payload_json: QString) {
        if context_id != self.account_id || self.chat_id == 0 {
            return;
        }
        let Some(payload) = json::chat_event(&payload_json.to_string(), self.chat_id) else {
            return;
        };
        match kind.to_string().as_str() {
            // Dropped events: list may be wrong.
            "PinnedMessagesChanged" | "EventChannelOverflow" => self.reload(),
            // Shown message edited.
            "MsgsChanged" => {
                if self.shown != 0 && json::u32_opt(&payload, "msgId") == Some(self.shown) {
                    self.load_text();
                }
            }
            _ => {}
        }
    }

    /// See `show_next` property.
    pub fn show_next(&mut self) {
        let next = next_older(&self.ids, self.shown);
        if next != self.shown {
            self.shown = next;
            self.load_text();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{next_older, shown_after};

    #[test]
    fn the_bar_opens_on_the_newest_and_follows_a_new_pin() {
        assert_eq!(shown_after(&[], 0, &[3, 7, 9]), 9);
        // Older message pinned later: shown, though not newest.
        assert_eq!(shown_after(&[7, 9], 9, &[3, 7, 9]), 3);
        // Several new at once: newest of them.
        assert_eq!(shown_after(&[7], 7, &[3, 7, 9]), 9);
    }

    #[test]
    fn the_bar_keeps_its_message_while_pinned_else_shows_the_newest() {
        assert_eq!(shown_after(&[3, 7, 9], 3, &[3, 7]), 3);
        assert_eq!(shown_after(&[3, 7, 9], 7, &[3, 9]), 9);
        assert_eq!(shown_after(&[3], 3, &[]), 0);
    }

    #[test]
    fn next_goes_older_and_wraps_to_the_newest() {
        assert_eq!(next_older(&[3, 7, 9], 9), 7);
        assert_eq!(next_older(&[3, 7, 9], 7), 3);
        assert_eq!(next_older(&[3, 7, 9], 3), 9);
        assert_eq!(next_older(&[3], 3), 3);
        assert_eq!(next_older(&[], 0), 0);
        // Shown one unpinned meanwhile.
        assert_eq!(next_older(&[3, 9], 7), 9);
    }
}
