//! Message info page: when sent and received, error, who read it and when.

use std::cell::RefCell;
use std::collections::BTreeMap;

use qmetaobject::*;

use crate::contacts::contact_row;
use crate::core::{connection, reconcile_rows};
use crate::json;
use crate::models::{ReaderItem, ReaderListModel};

/// Facts about one message, current while open.
///
/// ```qml
/// MessageInfo { id: info; account_id: 1; message_id: 12 }
/// Repeater { model: info.readers }
/// ```
#[derive(QObject, Default)]
pub struct MessageInfo {
    base: qt_base_class!(trait QObject),

    /// Account. Set reloads.
    pub account_id: qt_property!(u32; WRITE set_account_id NOTIFY source_changed),
    /// Message. Set reloads.
    pub message_id: qt_property!(u32; WRITE set_message_id NOTIFY source_changed),
    /// In a channel: readers neither asked for nor told, as reference clients. Set first.
    pub channel: qt_property!(bool; WRITE set_channel NOTIFY source_changed),
    /// Account, message or channel changed.
    pub source_changed: qt_signal!(),

    /// Answer in.
    pub loaded: qt_property!(bool; NOTIFY loaded_changed),
    /// Unix seconds.
    pub sent: qt_property!(i64; NOTIFY loaded_changed),
    /// Unix seconds; 0 for own messages and mini apps.
    pub received: qt_property!(i64; NOTIFY loaded_changed),
    /// Core's words for what went wrong; empty if nothing.
    pub failure: qt_property!(QString; NOTIFY loaded_changed),
    /// Who read own message, earliest first. Others' message: core knows none.
    pub readers: qt_property!(RefCell<ReaderListModel>; CONST),
    /// Length of `readers`.
    pub reader_count: qt_property!(u32; NOTIFY loaded_changed),
    /// Emitted per answer.
    pub loaded_changed: qt_signal!(),

    /// Failure; core's message.
    pub error: qt_signal!(message: QString),
    /// Ask core again.
    pub reload: qt_method!(fn(&mut self)),
    /// Apply event for this message.
    pub handle_event:
        qt_method!(fn(&mut self, context_id: u32, kind: QString, payload_json: QString)),

    /// Stale-answer guard.
    generation: u64,
}

impl MessageInfo {
    /// Set account; reload.
    pub fn set_account_id(&mut self, account_id: u32) {
        if self.account_id != account_id {
            self.account_id = account_id;
            self.source_changed();
            self.reload();
        }
    }

    /// Set message; reload.
    pub fn set_message_id(&mut self, message_id: u32) {
        if self.message_id != message_id {
            self.message_id = message_id;
            self.source_changed();
            self.reload();
        }
    }

    /// Set whether in a channel; reload.
    pub fn set_channel(&mut self, channel: bool) {
        if self.channel != channel {
            self.channel = channel;
            self.source_changed();
            self.reload();
        }
    }

    /// This message changed or was read, or a reader was renamed.
    pub fn handle_event(&mut self, context_id: u32, kind: QString, payload_json: QString) {
        if context_id != self.account_id {
            return;
        }
        let payload: serde_json::Value =
            serde_json::from_str(&payload_json.to_string()).unwrap_or_default();
        let ours = json::u32_opt(&payload, "msgId") == Some(self.message_id);
        let concerns = match kind.to_string().as_str() {
            // `MsgRead` tells of the first reader alone.
            "MsgReadCountChanged" => ours && !self.channel,
            "MsgDelivered" | "MsgFailed" | "MsgsChanged" => ours,
            // Facts stay; core would answer any reload with an error.
            "MsgDeleted" if ours => {
                self.generation = self.generation.wrapping_add(1);
                self.message_id = 0;
                false
            }
            // Also each time a contact writes (last seen): only those listed.
            "ContactsChanged" => json::u32_opt(&payload, "contactId").map_or(true, |contact_id| {
                self.readers
                    .borrow()
                    .iter()
                    .any(|row| row.contact_id == contact_id)
            }),
            // Dropped events: may be wrong, nothing will say.
            "EventChannelOverflow" => true,
            _ => false,
        };
        if concerns {
            self.reload();
        }
    }

    /// Ask core about the message.
    pub fn reload(&mut self) {
        let (account_id, message_id) = (self.account_id, self.message_id);
        if account_id == 0 || message_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let channel = self.channel;
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<Answer, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            if this.borrow().generation != generation {
                return;
            }
            match result {
                Ok(answer) => {
                    this.borrow_mut().take(&answer);
                    this.borrow().loaded_changed();
                }
                Err(err) => this.borrow().error(err.into()),
            }
        });
        runtime.spawn(async move {
            let asked = async {
                let params = (account_id, message_id);
                let message = rpc.call("get_message", params).await?;
                let receipts: Vec<serde_json::Value> = if channel {
                    Vec::new()
                } else {
                    rpc.call("get_message_read_receipts", params).await?
                };
                let ids: Vec<u32> = receipts
                    .iter()
                    .map(|receipt| json::u32_at(receipt, "contactId"))
                    .collect();
                let contacts = if ids.is_empty() {
                    BTreeMap::new()
                } else {
                    rpc.call("get_contacts_by_ids", (account_id, ids)).await?
                };
                Ok(Answer {
                    message,
                    receipts,
                    contacts,
                })
            };
            done(
                asked
                    .await
                    .map_err(|err: deltachat_jsonrpc::RpcError| err.to_string()),
            );
        });
    }

    /// Answer into properties.
    fn take(&mut self, answer: &Answer) {
        let message = &answer.message;
        self.sent = json::i64_at(message, "timestamp");
        self.received = received(message);
        self.failure = json::str_at(message, "error").into();
        let rows = readers(&answer.receipts, &answer.contacts);
        self.reader_count = u32::try_from(rows.len()).unwrap_or(u32::MAX);
        self.loaded = true;
        reconcile_rows(&mut self.readers.borrow_mut(), rows, |row| row.contact_id);
    }
}

/// Core's three answers.
struct Answer {
    message: serde_json::Value,
    receipts: Vec<serde_json::Value>,
    contacts: BTreeMap<u32, serde_json::Value>,
}

/// When an incoming message came. Mini app: core has its last update there, own ones too.
fn received(message: &serde_json::Value) -> i64 {
    if json::u32_opt(message, "fromId") == Some(1) || json::str_at(message, "viewType") == "Webxdc"
    {
        0
    } else {
        json::i64_at(message, "receivedTimestamp")
    }
}

/// Rows, earliest reader first.
fn readers(
    receipts: &[serde_json::Value],
    contacts: &BTreeMap<u32, serde_json::Value>,
) -> Vec<ReaderItem> {
    let mut rows: Vec<ReaderItem> = receipts
        .iter()
        .filter_map(|receipt| {
            let contact = contact_row(contacts.get(&json::u32_at(receipt, "contactId"))?);
            Some(ReaderItem {
                contact_id: contact.contact_id,
                display_name: contact.display_name,
                color: contact.color,
                avatar_path: contact.avatar_path,
                read_at: json::i64_at(receipt, "timestamp"),
            })
        })
        .collect();
    rows.sort_by_key(|row| row.read_at);
    rows
}

#[cfg(test)]
mod tests {
    use super::received;
    use serde_json::json;

    #[test]
    fn a_mini_apps_last_update_is_not_when_it_was_received() {
        let message = |from, kind| json!({"fromId": from, "viewType": kind, "receivedTimestamp": 1_700_000_005});
        assert_eq!(received(&message(10, "Text")), 1_700_000_005);
        assert_eq!(received(&message(10, "Webxdc")), 0);
        assert_eq!(received(&message(1, "Text")), 0);
    }
}
