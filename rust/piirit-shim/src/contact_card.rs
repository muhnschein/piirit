//! Contact as a vCard file, for sending.
//!
//! Core writes the card (`make_vcard`: name, address, key, picture); sent as any file, core
//! types `.vcf` as `Vcard` (pinned: deltachat-jsonrpc/tests/real_server.rs). File is a capture:
//! chat page discards it once sent (`capture.rs`).

use qmetaobject::*;

use crate::capture;
use crate::core::connection;

/// Makes one contact's vCard file.
///
/// ```qml
/// ContactCard { account_id: 1; onReady: page.attach(path) }
/// // card.make(contactId)
/// ```
#[derive(QObject, Default)]
pub struct ContactCard {
    base: qt_base_class!(trait QObject),

    /// Profile the contact belongs to.
    pub account_id: qt_property!(u32),
    /// Ask core for contact's vCard; answers `ready` or `error`.
    pub make: qt_method!(fn(&mut self, contact_id: u32)),
    /// Card written; `path` is a capture.
    pub ready: qt_signal!(path: QString),
    /// Core refused, or file not written.
    pub error: qt_signal!(message: QString),
}

impl ContactCard {
    /// Make contact's vCard; see `make` property.
    pub fn make(&mut self, contact_id: u32) {
        let account_id = self.account_id;
        if account_id == 0 || contact_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<String, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(path) => this.borrow().ready(path.into()),
                Err(err) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            let card = rpc
                .call::<_, String>("make_vcard", (account_id, vec![contact_id]))
                .await
                .map_err(|err| err.to_string());
            done(card.and_then(|card| write_card(&card)));
        });
    }
}

/// Card into captures dir. Name says nothing of contact: reader's nickname for them would
/// travel as file name.
fn write_card(card: &str) -> Result<String, String> {
    let path = capture::new_capture("contact", "vcf")?;
    std::fs::write(&path, card)
        .map_err(|err| format!("cannot write contact card {}: {err}", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}
