//! Reactions page: who reacted to one message, with what.
//!
//! Chat rows carry counts only (`MessageListItem::reactions`); names are asked for here.

use std::cell::RefCell;
use std::collections::BTreeMap;

use qmetaobject::*;

use crate::chat::reactions_json;
use crate::contacts::contact_row;
use crate::core::{connection, reconcile_rows};
use crate::json;
use crate::models::{ReactorItem, ReactorListModel};

/// Reactions to one message, current while open.
///
/// ```qml
/// MessageReactions { id: reactions; account_id: 1; message_id: 12 }
/// Repeater { model: reactions.people }
/// ```
#[derive(QObject, Default)]
pub struct MessageReactions {
    base: qt_base_class!(trait QObject),

    /// Account. Set reloads.
    pub account_id: qt_property!(u32; WRITE set_account_id NOTIFY source_changed),
    /// Message. Set reloads.
    pub message_id: qt_property!(u32; WRITE set_message_id NOTIFY source_changed),
    /// Account or message changed.
    pub source_changed: qt_signal!(),

    /// Answer in.
    pub loaded: qt_property!(bool; NOTIFY loaded_changed),
    /// All reactions, one per person.
    pub count: qt_property!(u32; NOTIFY loaded_changed),
    /// As `MessageListItem::reactions`.
    pub chips: qt_property!(QString; NOTIFY loaded_changed),
    /// Who, in order of `chips`. Joined channel: reader alone, core knows no other.
    pub people: qt_property!(RefCell<ReactorListModel>; CONST),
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

impl MessageReactions {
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

    /// Reaction on this message, or someone listed renamed.
    pub fn handle_event(&mut self, context_id: u32, kind: QString, payload_json: QString) {
        if context_id != self.account_id {
            return;
        }
        let payload: serde_json::Value =
            serde_json::from_str(&payload_json.to_string()).unwrap_or_default();
        // Deleted: nobody left, nothing to tap.
        if kind.to_string() == "MsgDeleted"
            && json::u32_opt(&payload, "msgId") == Some(self.message_id)
        {
            self.generation = self.generation.wrapping_add(1);
            self.take(&serde_json::Value::Null, &Contacts::new());
            self.loaded_changed();
            return;
        }
        let concerns = match kind.to_string().as_str() {
            "ReactionsChanged" => json::u32_opt(&payload, "msgId") == Some(self.message_id),
            // Also each time a contact writes (last seen): only those listed.
            "ContactsChanged" => json::u32_opt(&payload, "contactId").map_or(true, |contact_id| {
                self.people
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

    /// Ask core who reacted.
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
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(
            move |result: Result<(serde_json::Value, Contacts), String>| {
                let Some(this) = ptr.as_pinned() else { return };
                if this.borrow().generation != generation {
                    return;
                }
                match result {
                    Ok((reactions, contacts)) => {
                        this.borrow_mut().take(&reactions, &contacts);
                        this.borrow().loaded_changed();
                    }
                    Err(err) => this.borrow().error(err.into()),
                }
            },
        );
        runtime.spawn(async move {
            let asked = async {
                let reactions: serde_json::Value = rpc
                    .call("get_message_reactions", (account_id, message_id))
                    .await?;
                let ids: Vec<u32> = given(&reactions)
                    .into_iter()
                    .map(|(contact_id, _)| contact_id)
                    .collect();
                let contacts = if ids.is_empty() {
                    Contacts::new()
                } else {
                    rpc.call("get_contacts_by_ids", (account_id, ids)).await?
                };
                Ok((reactions, contacts))
            };
            done(
                asked
                    .await
                    .map_err(|err: deltachat_jsonrpc::RpcError| err.to_string()),
            );
        });
    }

    /// Answer into properties.
    fn take(&mut self, reactions: &serde_json::Value, contacts: &Contacts) {
        // As a message carries them.
        self.chips = reactions_json(&serde_json::json!({ "reactions": reactions })).into();
        self.count = reactions
            .get("reactions")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .map(|reaction| json::u32_at(reaction, "count"))
            .fold(0, u32::saturating_add);
        self.loaded = true;
        reconcile_rows(
            &mut self.people.borrow_mut(),
            people(reactions, contacts),
            |row| row.contact_id,
        );
    }
}

/// `get_contacts_by_ids` answer.
type Contacts = BTreeMap<u32, serde_json::Value>;

/// Contact and their emoji, as core maps them: a list each, but one reaction per person.
fn given(reactions: &serde_json::Value) -> Vec<(u32, String)> {
    reactions
        .get("reactionsByContact")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(contact_id, emoji)| {
            let emoji = emoji.get(0)?.as_str().filter(|emoji| !emoji.is_empty())?;
            Some((contact_id.parse().ok()?, emoji.to_owned()))
        })
        .collect()
}

/// Rows: most frequent emoji first, as chips; reader first in theirs, then by name.
fn people(reactions: &serde_json::Value, contacts: &Contacts) -> Vec<ReactorItem> {
    let order: Vec<&str> = reactions
        .get("reactions")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .map(|reaction| json::str_at(reaction, "emoji"))
        .collect();
    let mut rows: Vec<ReactorItem> = given(reactions)
        .into_iter()
        .filter_map(|(contact_id, emoji)| {
            let contact = contact_row(contacts.get(&contact_id)?);
            Some(ReactorItem {
                contact_id,
                display_name: contact.display_name,
                is_self: contact.is_self,
                color: contact.color,
                avatar_path: contact.avatar_path,
                emoji: emoji.into(),
            })
        })
        .collect();
    rows.sort_by_cached_key(|row| {
        let emoji = row.emoji.to_string();
        (
            order
                .iter()
                .position(|one| *one == emoji)
                .unwrap_or(order.len()),
            !row.is_self,
            row.display_name.to_string().to_lowercase(),
        )
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::{people, Contacts};
    use serde_json::json;

    fn contacts(names: &[(u32, &str)]) -> Contacts {
        names
            .iter()
            .map(|(id, name)| (*id, json!({"id": id, "displayName": name})))
            .collect()
    }

    fn listed(reactions: &serde_json::Value, contacts: &Contacts) -> Vec<String> {
        people(reactions, contacts)
            .iter()
            .map(|row| format!("{} {}", row.display_name, row.emoji))
            .collect()
    }

    #[test]
    fn people_follow_the_chips_reader_first_then_by_name() {
        let reactions = json!({
            "reactions": [{"emoji": "👍", "count": 3}, {"emoji": "❤️", "count": 1}],
            "reactionsByContact": {"1": ["👍"], "10": ["❤️"], "11": ["👍"], "12": ["👍"]},
        });
        let contacts = contacts(&[(1, "Me"), (10, "Ada"), (11, "bob"), (12, "Alice")]);
        assert_eq!(
            listed(&reactions, &contacts),
            ["Me 👍", "Alice 👍", "bob 👍", "Ada ❤️"]
        );
    }

    #[test]
    fn nobody_is_made_up() {
        // None at all, core's null; emptied list; contact core no longer has.
        let nobody: [String; 0] = [];
        assert_eq!(listed(&json!(null), &Contacts::new()), nobody);
        let gone = json!({
            "reactions": [{"emoji": "👍", "count": 1}],
            "reactionsByContact": {"10": [], "11": ["👍"]},
        });
        assert_eq!(listed(&gone, &contacts(&[(10, "Ada")])), nobody);
    }
}
