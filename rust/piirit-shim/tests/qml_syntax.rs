//! QML rules host Qt can't check: syntax newer than Sailfish Qt 5.6, row heights.
//! Text scan: host Qt 5.15 accepts newer syntax, only warns. Device handlers never fire.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use std::fs;
use std::path::{Path, PathBuf};

/// `text` between characters: scanners here stop at one.
fn cut(text: &str, range: impl std::slice::SliceIndex<str, Output = str>) -> &str {
    text.get(range).expect("cut inside a character")
}

/// Element declaring `marker`, to next blank line.
/// Whole-file `contains` can't tell which element a string is from: once two carry it, the
/// check can no longer fail.
fn block_of(text: &str, marker: &str) -> String {
    text.lines()
        .skip_while(|line| !line.contains(marker))
        .take_while(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn qml_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "qml") {
                out.push(path);
            }
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml");
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort();
    files
}

#[test]
fn qml_avoids_qt_5_15_only_signal_handler_syntax() {
    let files = qml_files();
    assert!(!files.is_empty(), "found no .qml files to check");

    let mut offenders = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read qml");
        for (number, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("function on") {
                offenders.push(format!("{}:{}: {trimmed}", file.display(), number + 1));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "`function onFoo() {{ ... }}` inside Connections is Qt 5.15+ syntax. \
         Sailfish runs Qt 5.6, where it is not an error but is never connected, \
         so the handler silently never runs. Use `onFoo: {{ ... }}` with the \
         shim's snake_case parameter names instead.\n  {}",
        offenders.join("\n  ")
    );
}

/// `Connections` in Qt 5.6 takes no handler of a private (`_foo`) property: `on_FooChanged`
/// there fails the whole file, on device a page that won't open. Qt 5.15 takes it.
#[test]
fn no_handler_names_a_private_property() {
    let mut offenders = Vec::new();
    for file in &qml_files() {
        let text = fs::read_to_string(file).expect("read qml");
        for (number, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("on_") {
                offenders.push(format!(
                    "{}:{}: {}",
                    file.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "bind the private property to one of your own and handle that one's change:\n  {}",
        offenders.join("\n  ")
    );
}

/// Platform enum property bound by name, never number.
///
/// Qt's QML compiler checks a literal on an enum property against key names; "2" is none,
/// so the file fails to compile. For a window-created component that is the whole window:
/// white screen (as with `urgency: 2` on a Nemo notification). Host runs miss it: QML stubs
/// can declare an enum but not a property of one, so theirs are `int`s.
///
/// Properties below are enum-typed on device; a name is listed only once the tree binds it.
#[test]
fn platform_enum_properties_are_bound_by_name() {
    const ENUM_PROPERTIES: &[(&str, &str)] = &[
        (
            "urgency",
            "Nemo.Notifications' Notification.urgency (enum Urgency)",
        ),
        ("bus", "Nemo.DBus' DBusInterface.bus (enum BusType)"),
        (
            "truncationMode",
            "Silica's truncationMode (enum TruncationMode.Mode)",
        ),
        (
            "horizontalAlignment",
            "QtQuick's horizontalAlignment (enum HAlignment)",
        ),
        ("wrapMode", "QtQuick's wrapMode (enum WrapMode)"),
        ("textFormat", "QtQuick's textFormat (enum TextFormat)"),
    ];
    let files = qml_files();
    assert!(!files.is_empty(), "found no .qml files to check");

    let mut offenders = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read qml");
        for (number, line) in without_comments_or_strings(&text).lines().enumerate() {
            let Some((name, value)) = line.trim().split_once(':') else {
                continue;
            };
            let value = value.trim().trim_end_matches(';').trim();
            let numeric = !value.is_empty()
                && value
                    .trim_start_matches('-')
                    .chars()
                    .all(|c| c.is_ascii_digit());
            if let Some((_, what)) = ENUM_PROPERTIES.iter().find(|(key, _)| *key == name.trim()) {
                if numeric {
                    offenders.push(format!(
                        "{}:{}: {} -- {what}",
                        file.display(),
                        number + 1,
                        line.trim()
                    ));
                }
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "an enum property bound to a number: Qt 5.6 refuses the file \
         (\"Invalid property assignment: unknown enumeration\"), and the \
         host stubs cannot tell. Use the enum's name.\n  {}",
        offenders.join("\n  ")
    );
}

/// Wrapping `Label` row takes height from it; constant height overlaps neighbours.
///
/// Scan, not measurement: `tests/qml_conversation_list.rs` loads the list, but a collapsed
/// row still passes its scrolling assertions.
#[test]
fn wrapping_list_rows_size_to_their_text() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components/ConversationList.qml");
    let text = fs::read_to_string(&path).expect("read ConversationList.qml");

    // Whole binding: it wraps. First line alone misjudges height.
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("contentHeight:"))
        .expect("ConversationList.qml states a row's contentHeight");
    let mut height = lines[start].trim().to_owned();
    for line in &lines[start + 1..] {
        let trimmed = line.trim();
        if !trimmed.starts_with(['+', '-', '*', '/', '?', ':', '&', '|']) {
            break;
        }
        height.push(' ');
        height.push_str(trimmed);
    }
    assert!(
        height.contains("body.height"),
        "the message row's contentHeight does not follow the delegate it \
         holds; what the delegate itself measures is in \
         tests/qml_conversation.rs: {height:?}"
    );
}

/// Delegate's `model.<role>` must exist on model: rename = blank row, uncaught.
#[test]
// Long for its table: one row per page with a model.
#[allow(clippy::too_many_lines)]
fn delegates_bind_only_roles_their_models_have() {
    /// Roles a file reads.
    fn bound_roles(text: &str) -> Vec<String> {
        text.split("model.")
            .skip(1)
            .map(|tail| {
                tail.chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect::<String>()
            })
            .filter(|role| !role.is_empty())
            .collect()
    }

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cases: [(&str, Vec<String>); 18] = [
        (
            "qml/components/ConversationList.qml",
            names_of::<piirit_shim::MessageListItem>(),
        ),
        // Media pages: message rows.
        (
            "qml/components/ChatMediaView.qml",
            names_of::<piirit_shim::MessageListItem>(),
        ),
        (
            "qml/pages/GalleryPage.qml",
            names_of::<piirit_shim::MessageListItem>(),
        ),
        // Chats; own profile in header.
        (
            "qml/pages/ChatListPage.qml",
            [
                names_of::<piirit_shim::ChatListItem>(),
                names_of::<piirit_shim::AccountItem>(),
            ]
            .concat(),
        ),
        // One chat list per profile: people as JSON, `modelData`.
        (
            "qml/cover/CoverPage.qml",
            names_of::<piirit_shim::AccountItem>(),
        ),
        // Chats and profiles.
        (
            "qml/pages/ChatPickerPage.qml",
            [
                names_of::<piirit_shim::ChatListItem>(),
                names_of::<piirit_shim::AccountItem>(),
            ]
            .concat(),
        ),
        (
            "qml/pages/ProfilesPage.qml",
            names_of::<piirit_shim::AccountItem>(),
        ),
        (
            "qml/pages/NewChatPage.qml",
            names_of::<piirit_shim::ContactItem>(),
        ),
        (
            "qml/pages/MembersPage.qml",
            names_of::<piirit_shim::ContactItem>(),
        ),
        (
            "qml/pages/MessageInfoPage.qml",
            names_of::<piirit_shim::ReaderItem>(),
        ),
        (
            "qml/pages/ReactionsPage.qml",
            names_of::<piirit_shim::ReactorItem>(),
        ),
        (
            "qml/pages/AddMembersPage.qml",
            names_of::<piirit_shim::ContactItem>(),
        ),
        (
            "qml/pages/CommonChatsPage.qml",
            names_of::<piirit_shim::ChatListItem>(),
        ),
        (
            "qml/pages/ContactPage.qml",
            [
                names_of::<piirit_shim::ContactItem>(),
                names_of::<piirit_shim::ChatListItem>(),
            ]
            .concat(),
        ),
        // Block list, picker: contacts.
        (
            "qml/pages/BlockedContactsPage.qml",
            names_of::<piirit_shim::ContactItem>(),
        ),
        (
            "qml/pages/BlockContactPage.qml",
            names_of::<piirit_shim::ContactItem>(),
        ),
        (
            "qml/components/SearchResultsList.qml",
            names_of::<piirit_shim::SearchItem>(),
        ),
        // Profile relay rows: one transport each.
        (
            "qml/pages/ProfilePage.qml",
            names_of::<piirit_shim::TransportItem>(),
        ),
    ];

    for (file, roles) in cases {
        let text =
            fs::read_to_string(root.join(file)).unwrap_or_else(|err| panic!("read {file}: {err}"));
        let bound = bound_roles(&text);
        assert!(
            !bound.is_empty(),
            "{file} binds nothing from its model any more"
        );
        for role in &bound {
            assert!(
                roles.contains(role),
                "{file} binds model.{role}, which its model does not have: {roles:?}"
            );
        }
    }
}

/// New-group rows: `modelData.<name>` from `ContactList.picked_rows`; names must still be
/// a contact's. Page binds no roles, so is not in the case list above; without this it would
/// bind anything.
#[test]
fn the_new_group_page_reads_only_what_a_contact_row_carries() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages/NewGroupPage.qml");
    let text = fs::read_to_string(&path).expect("read NewGroupPage.qml");
    let names = names_of::<piirit_shim::ContactItem>();
    let bound: Vec<String> = text
        .split("modelData.")
        .skip(1)
        .map(|tail| {
            tail.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<String>()
        })
        .filter(|name| !name.is_empty())
        .collect();
    assert!(
        !bound.is_empty(),
        "the new group page draws no member rows any more"
    );
    for name in &bound {
        assert!(
            names.contains(name),
            "NewGroupPage.qml reads modelData.{name}, which a contact does \
             not carry: {names:?}"
        );
    }
}

/// New chat contact list must clip: anchored under search field, rows draw over it else.
#[test]
fn the_new_chat_list_clips_away_from_its_search_field() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages/NewChatPage.qml");
    let text = fs::read_to_string(&path).expect("read NewChatPage.qml");
    assert!(
        block_of(&text, "id: listView").contains("clip: true"),
        "NewChatPage.qml's contact list does not clip, so its rows run \
         over the search field above it"
    );
}

/// Every row on a page with search field marks search (Marks.js): one list without
/// marks reads as different app. Rows: `match:`, set or not, whatever they list.
#[test]
fn every_searchable_list_marks_what_was_found() {
    const ROWS: [&str; 2] = ["ContactRow {", "ChatListDelegate {"];
    let mut searchable = 0;
    let mut offenders = Vec::new();
    for file in qml_files() {
        let text = fs::read_to_string(&file).expect("read qml");
        if !text.contains("SearchField {") {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        for (number, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if !ROWS.contains(&trimmed) {
                continue;
            }
            searchable += 1;
            // Element body: to `}` at element's own indent.
            let indent = line.len() - line.trim_start().len();
            let marks = lines[number + 1..]
                .iter()
                .take_while(|next| {
                    !(next.trim() == "}" && next.len() - next.trim_start().len() == indent)
                })
                .any(|next| next.trim_start().starts_with("match:"));
            if !marks {
                offenders.push(format!("{}:{}: {trimmed}", file.display(), number + 1));
            }
        }
    }
    assert!(
        searchable >= 5,
        "found only {searchable} rows on searchable pages; scan lost them"
    );
    assert!(
        offenders.is_empty(),
        "these rows sit under a search field but do not mark what it found \
         (`match:`):\n  {}",
        offenders.join("\n  ")
    );
}

/// Silica's `ValueButton` (`ComboBox` is one) has no height while a page covers its own: page
/// measured by its column comes back at the top (#113). See components/PageColumn.qml.
#[test]
fn a_page_of_value_buttons_keeps_its_place_under_another_page() {
    let holds = |text: &str| {
        [
            "ComboBox {",
            "ValueButton {",
            "QuickActionSetting {",
            "TranscriptionWhen {",
            "ChatNotifications {",
            "DisappearingMessages {",
        ]
        .iter()
        .any(|kind| text.lines().any(|line| line.trim() == *kind))
    };
    let mut kept = 0;
    for file in qml_files() {
        let text = fs::read_to_string(&file).expect("read QML");
        if !holds(&text) {
            continue;
        }
        assert!(
            !text.contains("contentHeight: column.height"),
            "{}: use PageColumn and its pageHeight",
            file.display()
        );
        kept += usize::from(text.contains("contentHeight: column.pageHeight"));
    }
    assert!(kept >= 9, "rule found only {kept} pages; names changed?");
}

/// Time label positions off row, not off label its width decides.
/// `SearchResultRow` had a cycle (title width minus time label's; time label anchored to
/// title): on device title kept natural width, long names ran off edge.
/// `ChatListDelegate` is the working shape (time label off `root.width`, name width off
/// its `x`). Offscreen engine hides it: scan, not measure.
#[test]
fn a_time_label_does_not_depend_on_the_label_it_sizes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    for (file, time_id, sized_id) in [
        ("SearchResultRow.qml", "id: timeLabel", "titleLabel"),
        ("ChatListDelegate.qml", "id: timeLabelItem", "nameLabel"),
    ] {
        let text =
            fs::read_to_string(root.join(file)).unwrap_or_else(|err| panic!("read {file}: {err}"));
        let block = block_of(&text, time_id);
        assert!(
            !block.is_empty(),
            "{file} has no {time_id} any more; this check is measuring nothing"
        );
        assert!(
            !block.contains(sized_id),
            "{file}'s time label positions itself off {sized_id}, whose width \
             is decided by this label -- that is the loop that put a long \
             title off the side of the screen. Place it off the row instead, \
             as ChatListDelegate does. Block was:\n{block}"
        );
    }
}

/// Roles a model row exposes to QML.
fn names_of<T: qmetaobject::listmodel::SimpleListItem>() -> Vec<String> {
    T::names().iter().map(ToString::to_string).collect()
}

/// List draws delegates outside its box unless clipped; both list pages sit above translucent
/// things (message field, error banner) content would show through.
#[test]
fn list_pages_clip_and_leave_room_for_what_sits_below_them() {
    for (page, list) in [
        ("ConversationPage.qml", "../components/ConversationList.qml"),
        ("ChatListPage.qml", "ChatListPage.qml"),
    ] {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages");
        let text =
            fs::read_to_string(dir.join(page)).unwrap_or_else(|err| panic!("read {page}: {err}"));
        let list_text =
            fs::read_to_string(dir.join(list)).unwrap_or_else(|err| panic!("read {list}: {err}"));
        assert!(
            list_text.contains("clip: true"),
            "{list} does not clip, so its rows draw over what is below them"
        );
        // Scoped to list block: jump button anchors to same thing, so whole-file search matches
        // whatever list does.
        let list_block = block_of(&text, "id: listView");
        assert!(
            list_block.contains("bottom: banner.top"),
            "{page}'s list runs under the banner instead of stopping at it"
        );
        // Losing core is a state, not an event: page opened later missed the transition, so
        // banner reads status. Both states: a page knowing only "stopped" says "restart
        // Piirit" during a reconnect already under way.
        for state in ["reconnecting", "stopped"] {
            assert!(
                text.contains(&format!("core.status === \"{state}\"")),
                "{page} does not read the core's {state} state, so it waits \
                 for a transition it may never see"
            );
        }
        assert!(
            text.contains("page.coreStatusMessage.length > 0"),
            "{page}'s banner does not prefer the core's own state over the \
             last error, so a dead core hides behind whatever failed first"
        );
    }
}

/// Placeholder says "empty" only after model answered.
///
/// Empty model means nothing there or no answer yet; count alone flashed "No contacts" while
/// loading. Every count-reading placeholder also reads whether count is an answer.
/// Profiles page exempt: its list is core's account list, read before chat list is shown.
/// One line at a time: wrapped binding escapes.
#[test]
fn no_list_says_it_is_empty_before_it_has_been_answered() {
    let mut checked = 0;
    let mut offenders = Vec::new();
    for file in qml_files() {
        if file.ends_with("ProfilesPage.qml") {
            continue;
        }
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        let lines: Vec<&str> = code.lines().collect();
        for (start, line) in lines.iter().enumerate() {
            if !line.contains("ViewPlaceholder {") {
                continue;
            }
            // Placeholder's own `enabled`, not nested one.
            let (mut opened, mut closed) = (0, 0);
            for (number, inner) in lines.iter().enumerate().skip(start) {
                let binding = inner.trim();
                if opened == closed + 1
                    && binding.starts_with("enabled:")
                    && binding.contains("count")
                {
                    checked += 1;
                    if !binding.to_lowercase().contains("loaded") {
                        offenders.push(format!("{}:{}: {binding}", file.display(), number + 1));
                    }
                }
                opened += inner.matches('{').count();
                closed += inner.matches('}').count();
                if closed >= opened {
                    break;
                }
            }
        }
    }
    // Else passes by finding nothing.
    assert!(
        checked >= 10,
        "only {checked} placeholders read a count; there should be ten -- \
         the chat list and its search, the forwarding picker, the \
         conversation, a chat's media twice, and four contact lists"
    );
    assert!(
        offenders.is_empty(),
        "these say a list is empty before the core has answered, so the \
         placeholder flashes over rows about to arrive; read a flag set \
         once the model has answered, as NewChatPage's `contactsLoaded` \
         is:\n  {}",
        offenders.join("\n  ")
    );
}

/// Copy says so. Reply bar and jump button are the tested components, not one-off items.
#[test]
fn the_conversation_page_uses_the_pieces_that_are_tested() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages/ConversationPage.qml");
    let text = fs::read_to_string(&path).expect("read ConversationPage.qml");

    for piece in [
        "ReplyBar {",
        "JumpButton {",
        "Banner {",
        "PinnedBar {",
        "SharingBar {",
        "AttachmentBar {",
    ] {
        assert!(
            text.contains(piece),
            "the page does not use {piece} -- what a test measures is then not what runs"
        );
    }
    assert!(
        text.contains("Clipboard.text = body") && text.contains("page.say("),
        "copying a message does not say that it happened"
    );
    // Right inset must match left, or send sits nearer edge. Scoped to row: jump button has
    // same inset, so whole-file search can't fail.
    assert!(
        block_of(&text, "id: inputRow").contains("rightMargin: Theme.horizontalPageMargin"),
        "the send button is flush against the edge of the screen"
    );
    // Flush draft and pending deletes on leave (timers not fired).
    // `qml_delete_run.rs` covers list end; loading list alone can't prove page asks.
    assert!(
        block_of(&text, "PageStatus.Deactivating").contains("listView.flushDeletes()"),
        "leaving the chat does not send the deletes still waiting, so a \
         reader who asked for a message to go and then left keeps it"
    );
    // Both delete ends, neither loadable headless: menu leads to page asking which kind;
    // its answer picks which of core's two calls. One call for both would delete from
    // everyone's phone what reader meant for own, or the reverse. Irreversible.
    let choosing = block_of(&text, "onDeleteChoiceRequested");
    assert!(
        choosing.contains("DeleteMessageDialog.qml") && choosing.contains("confirmDelete"),
        "the conversation does not ask which kind of delete a message is, \
         or never tells the list what was answered"
    );
    let deleting = block_of(&text, "onDeleteRequested");
    assert!(
        deleting.contains("messages.delete_message_for_all(messageId)")
            && deleting.contains("messages.delete_message(messageId)"),
        "the conversation does not make both of the core's deletions, so \
         one of the two answers the reader can give is not the one acted on"
    );
    // Attach bar's Contact: picker for this profile, its card onto the strip like any picked
    // file. Picker is loaded in `qml_attach_contact.rs`; that page opens it, `qml_attach_bar.rs`.
    let contact = block_of(&text, "function pickContact");
    assert!(
        contact.contains("AttachContactPage.qml")
            && contact.contains("accountId: page.accountId")
            && contact.contains("picker.picked.connect(page.attach)"),
        "the attach bar's Contact does not open the contact picker for this profile, or the \
         picked contact's card never reaches the attachment bar"
    );
    // Attach bar's press, in text only: a test can't raise `pressed` (MouseArea has a property of
    // that name). Moves and letting go: `qml_attach_bar.rs`.
    let finger = fs::read_to_string(path.with_file_name("../components/AttachFinger.qml"))
        .expect("read AttachFinger.qml");
    assert!(
        finger.contains("onPressed: area.bar.press(area.at())")
            && text.contains("onPressed: page.commitWord()"),
        "the plus does not hand a press to the attach bar, or a word being typed is not put in first"
    );
    // Save, Unsave, Show in chat: list only asks (`qml_save_message.rs`), model acts
    // (`save_message.rs`); the page joins them, and says which chat is Saved Messages.
    assert!(
        text.contains("onSaveMessageRequested: messages.save_message(messageId)")
            && text.contains("onUnsaveMessageRequested: messages.unsave_message(messageId)")
            && text.contains("onOriginalRequested: messages.show_quoted(originalId)")
            && text.contains("selfTalk: messages.is_self_talk"),
        "the message menu's Save, Unsave or Show in chat does not reach the model, or the list \
         is not told when it shows Saved Messages"
    );
    // Return = line break only, as in reference clients; sending is the button's. Tests strip
    // `EnterKey.` lines (common::qml_tree_without_enter_key), so shipped file must carry none.
    assert!(
        !text.contains("EnterKey."),
        "the message field gives the return key a job of its own, when it \
         is only ever a line break"
    );
}

/// Remote text must say plain: default `Text.AutoText` sniffs markup, so a body of
/// `<img src="https://tracker/p.gif">` fetches it on draw (network must not watch). Also
/// mismeasures: hidden bubble-sizing copies measure rendered width.
///
/// `PageHeader`, `SectionHeader`, `ViewPlaceholder` have no `textFormat`: remote string in
/// one is an offender outright (conversation header once carried chat name so).
/// `ConversationHeader` replaces it.
#[test]
fn text_from_the_other_end_is_pinned_to_plain() {
    // Bindings core fills from message, contact or chat: remote input.
    const REMOTE: [&str; 31] = [
        "model.",
        "root.caption",
        "root.messageText",
        // Search-marked name, preview (Marks.js).
        "root.marked",
        "root.quoteText",
        "root.quoteAuthor",
        "root.senderName",
        "root.chatName",
        "root.preview",
        "root.previewSender",
        "root.fileName",
        "root.filePath",
        "root.author",
        "root.body",
        "root.text",
        "root.title",
        "root.subtitle",
        "root.displayName",
        "root.address",
        "root.initial",
        "root.vcardName",
        "root.vcardAddr",
        "root.webxdcName",
        "root.webxdcDocument",
        "root.webxdcSummary",
        "root.genericText",
        "page.chatName",
        "page.fileName",
        "page.fileMime",
        "page.senderName",
        "page.myInvite",
    ];

    /// Element a line sits in: nearest `Foo {` above.
    fn element_of(lines: &[&str], index: usize) -> String {
        lines[..index]
            .iter()
            .rev()
            .find_map(|line| {
                let trimmed = line.trim();
                let name = trimmed.strip_suffix('{')?.trim();
                (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '.'))
                    .then(|| name.to_owned())
            })
            .unwrap_or_default()
    }

    let mut offenders = Vec::new();
    for file in qml_files() {
        let text = fs::read_to_string(&file).expect("read qml");
        let lines: Vec<&str> = text.lines().collect();
        for (number, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            let is_text = trimmed.starts_with("text:");
            let is_title = trimmed.starts_with("title:");
            if !is_text && !is_title {
                continue;
            }
            // Only own-text elements. MenuItem label is translated literal.
            let element = element_of(&lines, number);
            let renders = (element == "Label" || element == "Text") && is_text;
            let unpinnable = matches!(
                element.as_str(),
                "PageHeader" | "SectionHeader" | "ViewPlaceholder"
            );
            if !renders && !unpinnable {
                continue;
            }
            // Binding continues while lines indented past `text:`.
            let indent = line.len() - trimmed.len();
            let mut value = trimmed.to_owned();
            for next in &lines[number + 1..] {
                let next_indent = next.len() - next.trim_start().len();
                if next.trim().is_empty() || next_indent <= indent {
                    break;
                }
                value.push(' ');
                value.push_str(next.trim());
            }
            if !REMOTE.iter().any(|name| value.contains(name)) {
                continue;
            }
            if unpinnable {
                offenders.push(format!(
                    "{}:{}: {trimmed} ({element} cannot be told this is plain text; \
                     draw it in a Label of your own, as ConversationHeader does)",
                    file.display(),
                    number + 1
                ));
                continue;
            }
            // `textFormat` sits in same element block, from `{` above.
            let start = number.saturating_sub(16);
            let block = lines[start..=number].join("\n");
            if !block.contains("textFormat:") {
                offenders.push(format!("{}:{}: {trimmed}", file.display(), number + 1));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "these show text the other end chose without saying it is plain, so \
         Qt decides for itself whether it is markup:\n  {}",
        offenders.join("\n  ")
    );
}

/// Binding from `lines[at]` on, continuation lines (indented past it) joined.
fn binding(lines: &[&str], at: usize) -> String {
    let indent = lines[at].len() - lines[at].trim_start().len();
    let mut value = lines[at].trim().to_owned();
    for next in &lines[at + 1..] {
        if next.trim().is_empty() || next.len() - next.trim_start().len() <= indent {
            break;
        }
        value.push(' ');
        value.push_str(next.trim());
    }
    value
}

/// Identifiers and words of `text`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
}

/// `value` without what it only compares (`a === name ? …`: name not drawn).
fn uncompared(value: &str) -> String {
    const COMPARES: [&str; 4] = ["===", "!==", "==", "!="];
    let tokens: Vec<&str> = value.split_whitespace().collect();
    let compares = |at: Option<usize>| {
        at.and_then(|at| tokens.get(at))
            .is_some_and(|token| COMPARES.contains(token))
    };
    tokens
        .iter()
        .enumerate()
        .filter(|(at, _)| !compares(Some(at + 1)) && !compares(at.checked_sub(1)))
        .map(|(_, token)| *token)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Shim's rendering holds `<tt>`, which `StyledText` skips: drawn only with code coloured.
#[test]
fn every_rendered_message_marks_its_code() {
    let mut drawn = 0;
    let mut offenders = Vec::new();
    for file in qml_files() {
        let text = fs::read_to_string(&file).expect("read qml");
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            // Property's own definition, hand-over to row, test for empty.
            if !(line.contains(".styled_text") || line.contains(".styledText"))
                || line.starts_with("styledText:")
                || line.contains(".length")
            {
                continue;
            }
            drawn += 1;
            if !line.contains("Code.coloured(") {
                offenders.push(format!("{}:{}: {line}", file.display(), index + 1));
            }
        }
    }
    assert!(drawn >= 2, "bubble and message page draw it: {drawn}");
    assert!(
        offenders.is_empty(),
        "inline code not marked: {offenders:#?}"
    );
}

/// Every label drawing someone's name draws its emoji as Twemoji (Emoji.js `inText` or
/// `drawn`): Sailfish's font has few, so a name shows boxes on one page, pictures on next.
/// Label's text binding must name a property its file builds from `Emoji.`.
#[test]
fn every_name_draws_its_emoji_as_pictures() {
    // Bindings naming a peer, chat or contact.
    const NAMES: [&str; 11] = [
        "peer_name",
        "senderName",
        "quoteAuthor",
        "chatName",
        "displayName",
        "contactName",
        "vcardName",
        "sender_name",
        "groupName",
        "ownName",
        // Viewer's top line: sender, day.
        "caption",
    ];
    let mut names = 0;
    let mut offenders = Vec::new();
    for file in qml_files() {
        let text = fs::read_to_string(&file).expect("read qml");
        let lines: Vec<&str> = text.lines().collect();
        // `readonly property string x: …` definitions, name and value.
        let properties: Vec<(&str, String)> = (0..lines.len())
            .filter_map(|at| {
                let rest = lines[at].trim().strip_prefix("readonly property string ")?;
                let (name, _) = rest.split_once(':')?;
                Some((name.trim(), binding(&lines, at)))
            })
            .collect();
        // Built from Emoji.js, or from one that is; names held under another name (e.g.
        // `plain`) too.
        let mut pictured: Vec<&str> = Vec::new();
        loop {
            let more: Vec<&str> = properties
                .iter()
                .filter(|(name, value)| {
                    !pictured.contains(name)
                        && (value.contains("Emoji.")
                            || words(value).any(|word| pictured.contains(&word)))
                })
                .map(|(name, _)| *name)
                .collect();
            if more.is_empty() {
                break;
            }
            pictured.extend(more);
        }
        let mut held: Vec<&str> = NAMES.to_vec();
        held.extend(
            properties
                .iter()
                .filter(|(name, value)| {
                    !pictured.contains(name) && words(value).any(|word| NAMES.contains(&word))
                })
                .map(|(name, _)| *name),
        );
        for (number, line) in lines.iter().enumerate() {
            if !line.trim_start().starts_with("text:") {
                continue;
            }
            let value = binding(&lines, number);
            let drawn = uncompared(&value);
            if !words(&drawn).any(|word| held.contains(&word)) {
                continue;
            }
            // Own-text elements only; nearest `Foo {` above (capitalised: `anchors {` is a group).
            let element = lines[..number]
                .iter()
                .rev()
                .filter_map(|above| above.trim().strip_suffix('{').map(str::trim))
                .find(|name| name.starts_with(char::is_uppercase))
                .unwrap_or_default();
            // `NameLabel` takes `name:`; `text:` on it skips its pictures.
            if !matches!(element, "Label" | "Text" | "NameLabel") {
                continue;
            }
            names += 1;
            if !words(&value).any(|word| pictured.contains(&word)) {
                offenders.push(format!("{}:{}: {value}", file.display(), number + 1));
            }
        }
    }
    assert!(names >= 8, "found only {names} name labels; scan lost them");
    assert!(
        offenders.is_empty(),
        "these draw a name without its emoji as pictures (Emoji.js `inText`):\n  {}",
        offenders.join("\n  ")
    );
}

/// dconf keys named only in `Settings.qml`; all app's own but platform's few it reads.
/// Second naming file = second definition, drift.
#[test]
fn only_the_settings_object_names_the_dconf_keys() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml");
    let mut elsewhere = Vec::new();
    let mut keys = std::collections::BTreeSet::new();
    for file in qml_files() {
        let text = fs::read_to_string(&file).expect("read qml");
        let named: Vec<String> = text
            .lines()
            .filter_map(|line| line.trim().strip_prefix("key: \""))
            .filter_map(|rest| rest.split('"').next())
            .map(str::to_owned)
            .collect();
        if named.is_empty() {
            continue;
        }
        if file == root.join("components/Settings.qml") {
            keys.extend(named);
        } else {
            elsewhere.push(file.display().to_string());
        }
    }
    assert!(
        elsewhere.is_empty(),
        "these name a dconf key outside components/Settings.qml, which is \
         the one place the keys are defined:\n  {}",
        elsewhere.join("\n  ")
    );
    assert!(
        keys.len() >= 5,
        "Settings.qml names fewer keys than the settings it exists for -- \
         Markdown, clean links, the download limit, notification detail, \
         and whether webxdc apps are offered: {keys:?}"
    );
    let foreign: Vec<&String> = keys
        .iter()
        .filter(|key| !key.starts_with("/apps/harbour-piirit/"))
        .filter(|key| !PLATFORM_KEYS_READ.contains(&key.as_str()))
        .collect();
    assert!(
        foreign.is_empty(),
        "a key is outside the app's own dconf path, and not one of the platform's \
         it reads: {foreign:?}"
    );

    // Platform keys: read, never written (read-only properties, nothing sets object).
    let settings = fs::read_to_string(root.join("components/Settings.qml")).expect("read");
    for key in PLATFORM_KEYS_READ {
        assert!(
            settings.contains(&format!("key: \"{key}\"")),
            "{key} is listed as read but Settings.qml no longer names it"
        );
    }
    assert!(
        settings.contains("readonly property var backLensLabels: backLensLabelsValue.value"),
        "the platform's lens labels are not a read-only property"
    );
    let writers: Vec<String> = qml_files()
        .into_iter()
        .filter(|file| {
            let text = fs::read_to_string(file).expect("read qml");
            text.contains("backLensLabelsValue.value =")
                || text.contains("backLensLabelsConfig.value =")
                || text.contains("alias backLensLabels")
        })
        .map(|file| file.display().to_string())
        .collect();
    assert!(
        writers.is_empty(),
        "these could write the platform camera's own key: {writers:?}"
    );
}

/// Platform keys outside app path: read only; lens labels for camera.
const PLATFORM_KEYS_READ: [&str; 1] = ["/apps/jolla-camera/backCameraLabels"];

/// File reading its directory's singleton imports it: `import "."`.
///
/// Qt 5.6 reads `qmldir` only for an import naming the dir; implicit own-dir import skips
/// it. Without the line, `Settings` beside `Settings.qml` is the plain type: reads throw,
/// bindings keep defaults, writes miss dconf. Host Qt 5.15 gives singleton anyway: quick
/// actions settings passed all tests and did nothing on phone.
#[test]
fn a_singleton_read_beside_it_is_imported_by_its_directory() {
    let mut offenders = Vec::new();
    let mut checked = 0;
    for file in qml_files() {
        let dir = file.parent().expect("a file is in a directory");
        let Ok(qmldir) = fs::read_to_string(dir.join("qmldir")) else {
            continue;
        };
        let text = fs::read_to_string(&file).expect("read qml");
        let imports_itself = text.lines().any(|line| line.trim() == "import \".\"");
        let used = tokens(&without_comments_or_strings(&text));
        for line in qmldir.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let ["singleton", name, _, source] = words.as_slice() else {
                continue;
            };
            if dir.join(source) == file {
                continue;
            }
            checked += 1;
            if used.iter().any(|token| token == name) && !imports_itself {
                offenders.push(format!("{} reads {name}", file.display()));
            }
        }
    }
    assert!(
        checked > 0,
        "found no file beside a singleton to check; has the qmldir moved?"
    );
    assert!(
        offenders.is_empty(),
        "these read a singleton declared in their own directory's qmldir \
         without `import \".\"`, which on Qt 5.6 leaves the name the plain \
         type:\n  {}",
        offenders.join("\n  ")
    );
}

/// No deletion wait on the row it was asked on.
///
/// `ListItem.remorseAction` puts wait in row; deleting from a list destroys rows, so a run
/// of deletes lost most of itself. Action lives in list (`components/PendingRemoval.qml`);
/// look is still Silica's `RemorseItem`, raised by row with no-op callback
/// (`every_pending_removal_is_drawn_by_the_platform`). Bans shortcut, not widget.
#[test]
fn no_wait_before_a_deletion_lives_on_the_row_it_was_asked_on() {
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        for (number, line) in code.lines().enumerate() {
            if line.contains("remorseAction(") {
                offenders.push(format!("{}:{}", file.display(), number + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "these put the wait before a deletion on the row it was asked \
         for on, which the deletion itself destroys; use a \
         PendingRemoval beside the list instead:\n  {}",
        offenders.join("\n  ")
    );
}

/// Wait drawn by platform: Silica's `RemorseItem` (bar, seconds, "Tap to cancel").
/// Hand-made stand-in looks wrong on phone.
#[test]
fn every_pending_removal_is_drawn_by_the_platform() {
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        if !code.contains("PendingRemoval {") {
            continue;
        }
        if !code.contains("RemorseItem {") || !code.contains(".execute(") {
            offenders.push(file.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "these hold a wait before a deletion and draw it themselves; \
         raise Silica's own RemorseItem over the row instead, so it looks \
         like every other countdown on the phone:\n  {}",
        offenders.join("\n  ")
    );
}

/// Drawn countdown uses list's number, never own.
///
/// Row's `RemorseItem` and list's delete are two clocks: must end together. Else countdown
/// ran out, platform put message back while list still waited. Only
/// `PendingRemoval.countdownFor(id)` (what is left of that id's wait) may go to `execute`.
/// Counted (as many `countdownFor(` as `.execute(`): call wraps.
#[test]
fn the_drawn_countdown_is_asked_for_rather_than_chosen() {
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        if !code.contains("PendingRemoval {") {
            continue;
        }
        let raised = code.matches(".execute(").count();
        let asked = code.matches("countdownFor(").count();
        if raised != asked {
            offenders.push(format!(
                "{}: {raised} countdown(s) raised, {asked} asked for",
                file.display()
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "these raise a countdown with a length of their own choosing; \
         pass PendingRemoval.countdownFor(id) instead, so what is drawn \
         and what is deleted end together:\n  {}",
        offenders.join("\n  ")
    );
}

/// Waiting row is faded, not hidden.
///
/// Hiding takes children's `visible`; row parts measure `visible ? implicitHeight : 0`, so
/// row collapses and its replacement draws over neighbours (three "Deleting" stacked on
/// phone). `opacity` keeps height; `enabled` stops taps on unseen controls.
///
/// One line at a time: wrapped binding escapes. Five files: counted by
/// `every_pending_removal_is_emptied_on_the_way_out`.
#[test]
fn a_row_waiting_to_go_is_faded_rather_than_hidden() {
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        if !code.contains("PendingRemoval {") {
            continue;
        }
        for (number, line) in code.lines().enumerate() {
            let line = line.trim();
            let hides =
                line.contains('!') && (line.contains("doomed") || line.contains(".pending("));
            if line.starts_with("visible:") && hides {
                offenders.push(format!("{}:{}: {line}", file.display(), number + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "these hide a row's content while it waits to go, which collapses \
         the row and draws what replaces it over the neighbours; fade it \
         with `opacity` and take its taps with `enabled` \
         instead:\n  {}",
        offenders.join("\n  ")
    );
}

/// Every wait emptied when its holder is left.
///
/// Unemptied wait = deletion reader asked for, never got (left within the wait). Pages
/// flush on deactivate, as `ConversationPage` writes its draft.
/// `ConversationList` offers `flushDeletes()`; checked by
/// `the_conversation_page_uses_the_pieces_that_are_tested`.
#[test]
fn every_pending_removal_is_emptied_on_the_way_out() {
    let pages = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages");
    let mut holders = 0;
    let mut offenders = Vec::new();
    for file in qml_files() {
        let text = fs::read_to_string(&file).expect("read qml");
        if !without_comments_or_strings(&text).contains("PendingRemoval {") {
            continue;
        }
        holders += 1;
        let leaving = if file.parent() == Some(pages.as_path()) {
            block_of(&text, "PageStatus.Deactivating")
        } else {
            text
        };
        if !leaving.contains(".flush()") {
            offenders.push(file.display().to_string());
        }
    }
    // Else passes by finding nothing.
    assert!(
        holders >= 5,
        "only {holders} files hold a PendingRemoval; there should be five \
         -- the conversation, the chat list, the profiles, a group's \
         members and a chat's media"
    );
    assert!(
        offenders.is_empty(),
        "these hold a wait before a deletion and never empty it, so \
         leaving inside the wait keeps what the reader asked to \
         delete:\n  {}",
        offenders.join("\n  ")
    );
}

/// Path from other end becomes URL one segment at a time.
///
/// `encodeURI` keeps `#`/`?`: `a#b.png` cut at `a`. Per-segment `encodeURIComponent` fixes.
#[test]
fn file_urls_are_encoded_per_segment() {
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        for (number, line) in code.lines().enumerate() {
            if line.contains("encodeURI(") {
                offenders.push(format!("{}:{}", file.display(), number + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "encodeURI() keeps '#' and '?' as URL syntax, so a file named with \
         either points at a different URL. Build the path with \
         path.split('/').map(encodeURIComponent).join('/') instead, as \
         AttachmentPreview.qml does:\n  {}",
        offenders.join("\n  ")
    );
}

/// Only picker pages name `Sailfish.Pickers`: missing type takes whole file down. Kept to
/// dedicated files (pushed by URL), cost is one button, not a page.
/// Named one by one: adding one is a decision.
#[test]
fn only_the_picker_pages_import_sailfish_pickers() {
    const ALLOWED: [&str; 4] = [
        "AttachAppPage.qml",
        "AttachLibraryPage.qml",
        "AttachPhotoPage.qml",
        "BackupFilePage.qml",
    ];
    let mut offenders = Vec::new();
    for file in qml_files() {
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        let imports_pickers = code
            .lines()
            .any(|line| line.trim_start().starts_with("import Sailfish.Pickers"));
        if imports_pickers && !ALLOWED.contains(&name.as_str()) {
            offenders.push(file.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "these import Sailfish.Pickers outside {ALLOWED:?}, so a picker type \
         that is missing takes the whole page down rather than one button; \
         push the picker page by URL and connect to its `picked` signal, as \
         SettingsPage.pickPicture does:\n  {}",
        offenders.join("\n  ")
    );
}

/// Only webxdc pages and call view name `Sailfish.WebView`: engine is a separate package;
/// missing, it takes down files naming it. These are pushed/loaded apart, so chats still
/// open and a ringing call can still be seen and declined.
#[test]
fn only_the_webxdc_pages_import_sailfish_webview() {
    const ALLOWED: [&str; 3] = ["WebxdcPage.qml", "WebxdcStorePage.qml", "CallView.qml"];
    let mut offenders = Vec::new();
    for file in qml_files() {
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        let imports_webview = code
            .lines()
            .any(|line| line.trim_start().starts_with("import Sailfish.WebView"));
        if imports_webview && !ALLOWED.contains(&name.as_str()) {
            offenders.push(file.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "these import Sailfish.WebView outside {ALLOWED:?}, so a missing \
         browser engine takes the whole page down rather than the one app it \
         runs; push the page by URL instead, as ConversationPage.openApp \
         does:\n  {}",
        offenders.join("\n  ")
    );
}

/// Scale is engine-wide: web view page that doesn't set it draws at whatever page before it left.
#[test]
fn every_web_view_file_sets_the_scale() {
    let mut views = 0;
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        let mut lines = code.lines().map(str::trim);
        if !lines
            .clone()
            .any(|line| line.starts_with("import Sailfish.WebView"))
        {
            continue;
        }
        views += 1;
        assert!(
            lines.any(|line| line == "WebScale {}"),
            "{} has a web view but no WebScale",
            file.display()
        );
    }
    assert_eq!(views, 3, "web view files changed: count them here");
}

/// Web view page swiped away over its view stays in memory unless engine hears touch ended (#493).
/// Call view is not under a finger: call page's controls lie over it.
#[test]
fn every_web_view_page_reports_the_touch_end() {
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        if file.ends_with("CallView.qml") || !code.contains("import Sailfish.WebView") {
            continue;
        }
        let code = code.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            code.contains(" WebTouchEnd { host: page web: view } "),
            "{} has a web view but no WebTouchEnd",
            file.display()
        );
    }
}

/// Web view QML loaded only after `core.prepare_web_engine()`: first engine init picks profile;
/// plugin's own, on first compile, puts it on wiped tmpfs (#406). Call view: loader gated.
#[test]
fn every_web_view_is_loaded_after_the_engine_is_given_its_profile() {
    const VIEWS: [&str; 3] = ["WebxdcPage.qml", "WebxdcStorePage.qml", "CallView.qml"];
    let mut loads = 0;
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments(&fs::read_to_string(&file).expect("read qml"));
        let lines: Vec<&str> = code.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            let names_view = VIEWS
                .iter()
                .any(|view| line.contains(&format!("{view}\")")));
            if !names_view {
                continue;
            }
            loads += 1;
            let before = &lines[at.saturating_sub(3)..at];
            let prepared = before.iter().any(|line| {
                line.contains("core.prepare_web_engine()") || line.contains("stage.engineReady")
            });
            if !prepared {
                offenders.push(format!("{}:{}", file.display(), at + 1));
            }
        }
    }
    assert!(
        loads >= 5,
        "found only {loads} loads of web views: test lost its way"
    );
    assert!(
        offenders.is_empty(),
        "these load a web view without core.prepare_web_engine() just before, so the engine \
         may start on its default profile, wiped each start:\n  {}",
        offenders.join("\n  ")
    );
}

/// Webxdc page must not set its `WebView`'s `active`.
///
/// `WebView.qml` binds it to page status and app-in-front (when engine renders, returns
/// GPU); override leaves view a grey rectangle (first device build).
#[test]
fn the_webxdc_pages_leave_the_views_activation_alone() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages");
    for name in ["WebxdcPage.qml", "WebxdcStorePage.qml"] {
        let code = without_comments_or_strings(
            &fs::read_to_string(root.join(name)).expect("read the page"),
        );
        let offender = code
            .lines()
            .enumerate()
            .find(|(_, line)| line.trim_start().starts_with("active:"));
        assert!(
            offender.is_none(),
            "{name} sets `active` (line {}), which overrides the binding \
             Sailfish's own WebView.qml makes on it; the view then does not \
             follow the page's status and draws grey",
            offender.map_or(0, |(number, _)| number + 1)
        );
    }
}

/// Call view holds its `WebView` active for the whole call.
///
/// Opposite of rule above: inactive = hidden document, engine pauses its media (other end's
/// voice). Before page up, follows `shown` (what `WebView.qml` follows): never activated
/// by page transition, view draws nothing.
#[test]
fn the_call_view_holds_its_page_running_only_once_it_has_come_up() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components/CallView.qml");
    let code = without_comments_or_strings(&fs::read_to_string(file).expect("read the call view"));
    let active: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("active:"))
        .collect();
    assert_eq!(
        active,
        vec!["active: root.shown || (root.holding && view.loaded)"],
        "the call view's `active` is not the page's own condition, held \
         once the page has come up"
    );
}

/// Share methods in desktop file must match app's D-Bus objects.
///
/// Mismatch = dead sheet entry or unreached object, phone only.
/// Sheet reads descriptions from desktop file, which no catalogue reaches: repeated in
/// `ShareTarget.qml` under `qsTr` for `lupdate`, and must match.
#[test]
fn the_share_methods_and_what_answers_them_agree() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let desktop =
        fs::read_to_string(root.join("harbour-piirit.desktop")).expect("read the desktop entry");
    let target =
        fs::read_to_string(root.join("qml/share/ShareTarget.qml")).expect("read the share target");

    // Desktop entry side: list, and group per name.
    let offered: Vec<String> = desktop
        .lines()
        .find_map(|line| line.trim().strip_prefix("X-Share-Methods="))
        .map(|value| {
            value
                .split(';')
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !offered.is_empty(),
        "the desktop entry offers no share methods, so the app is not in \
         the phone's share sheet at all"
    );

    // App side: one object per method. Paths are literals: keep strings.
    let answered: Vec<String> = without_comments(&target)
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("path: \"/share/")
                .map(|value| value.trim_end_matches('"').to_owned())
        })
        .collect();
    for name in &offered {
        assert!(
            answered.contains(name),
            "the desktop entry offers the share method {name:?} and no \
             object of that path answers it: {answered:?}"
        );
        let group = format!("[X-Share Method {name}]");
        let description = block_of(&desktop, &group)
            .lines()
            .find_map(|line| line.trim().strip_prefix("Description="))
            .map(str::to_owned)
            .unwrap_or_default();
        assert!(
            !description.is_empty(),
            "the share method {name:?} has no {group} group with a \
             Description= in it, so the sheet has nothing to call it"
        );
        assert!(
            target.contains(&format!("qsTr(\"{description}\")")),
            "the share method {name:?} is called {description:?} in the \
             desktop entry and that string is not under qsTr in \
             ShareTarget.qml, so no catalogue carries it"
        );
    }
    for name in &answered {
        assert!(
            offered.contains(name),
            "an object answers {name:?}, which the desktop entry does \
             not offer, so nothing will ever reach it: {offered:?}"
        );
    }
}

/// Sailjail grants every place a shared or picked file comes from: Silica pickers
/// and share sheet hand over paths the app itself must read. Missing grant shows
/// on phone only, as unreadable file (#372, #373: memory card, `RemovableMedia`).
#[test]
fn the_sandbox_reaches_every_place_a_picked_or_shared_file_comes_from() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let desktop =
        fs::read_to_string(root.join("harbour-piirit.desktop")).expect("read the desktop entry");
    let sailjail = block_of(&desktop, "[X-Sailjail]");
    let granted: Vec<&str> = sailjail
        .lines()
        .find_map(|line| line.trim().strip_prefix("Permissions="))
        .map(|value| value.split(';').filter(|name| !name.is_empty()).collect())
        .unwrap_or_default();
    // Tracker index (picker lists), home folders, memory card and USB stick.
    for needed in ["MediaIndexing", "Pictures", "UserDirs", "RemovableMedia"] {
        assert!(
            granted.contains(&needed),
            "the sandbox lacks {needed:?}, so a file from there that the \
             picker lists or the share sheet hands over cannot be read: {granted:?}"
        );
    }
}

/// Sailjail writes app's D-Bus service file only from `ExecDBus`. Without it, share sheet
/// to closed app: "Failed to share", app never starts (#373). Same command as `Exec`.
#[test]
fn a_share_to_the_closed_app_can_start_it() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let desktop =
        fs::read_to_string(root.join("harbour-piirit.desktop")).expect("read the desktop entry");
    let exec = block_of(&desktop, "[Desktop Entry]")
        .lines()
        .find_map(|line| line.trim().strip_prefix("Exec=").map(str::to_owned))
        .unwrap_or_default();
    let exec_dbus = block_of(&desktop, "[X-Sailjail]")
        .lines()
        .find_map(|line| line.trim().strip_prefix("ExecDBus=").map(str::to_owned))
        .unwrap_or_default();
    assert!(!exec.is_empty(), "the desktop entry has no Exec=");
    assert_eq!(
        exec_dbus, exec,
        "[X-Sailjail] ExecDBus= is not the Exec= command, so D-Bus cannot \
         start the app for a share"
    );
}

/// `Sailfish.Share` only under `qml/share/`: missing module fails file. Those
/// files only from a `Loader` (viewer's share sheet):
/// missing module costs sharing, not app. So no page imports that directory
/// as types either.
#[test]
fn only_the_share_files_import_sailfish_share() {
    let mut offenders = Vec::new();
    for file in qml_files() {
        let in_share = file
            .parent()
            .and_then(|dir| dir.file_name())
            .is_some_and(|dir| dir == "share");
        let code = without_comments(&fs::read_to_string(&file).expect("read qml"));
        let imports_module = code
            .lines()
            .any(|line| line.trim_start().starts_with("import Sailfish.Share"));
        let imports_directory = code.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with("import \"") && line.contains("share\"")
        });
        if (imports_module && !in_share) || imports_directory {
            offenders.push(file.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "these import Sailfish.Share outside qml/share/, or that directory \
         as types, so a release without the module takes them down with it; \
         load the share file from a Loader instead, as piirit.qml does:\n  {}",
        offenders.join("\n  ")
    );
}

/// Every frame script a page loads is a shipped file.
///
/// `loadFrameScript` ignores missing files: store silently stops catching taps, on phone
/// only. Stub view doesn't look, so path checked here against package tree.
#[test]
fn the_frame_scripts_the_pages_load_are_there() {
    let mut loaded = Vec::new();
    for file in qml_files() {
        let code = without_comments(&fs::read_to_string(&file).expect("read qml"));
        for line in code.lines() {
            let Some(rest) = line.split_once("loadFrameScript(") else {
                continue;
            };
            let Some(path) = rest.1.split('"').nth(1) else {
                panic!(
                    "{}: loadFrameScript with no path in it: {line}",
                    file.display()
                );
            };
            // `Qt.resolvedUrl`: resolves against naming file; one dir up per `../`.
            let mut here = file.parent().expect("a file is in a directory");
            let mut rest = path;
            while let Some(above) = rest.strip_prefix("../") {
                here = here.parent().expect("qml/ has a parent");
                rest = above;
            }
            let script = here.join(rest.trim_start_matches("./"));
            assert!(
                script.is_file(),
                "{} loads the frame script {path}, which is not in the tree \
                 at {}",
                file.display(),
                script.display()
            );
            loaded.push(path.to_owned());
        }
    }
    assert!(
        loaded.contains(&"../webxdc/catch.js".to_owned()),
        "the store no longer loads the frame script that catches a tap on \
         an app; if that moved, this list moves with it: {loaded:?}"
    );
}

/// File app hands over is kept, not put into a chat.
///
/// Call is `sendToChat`, but app's button is a download: reader means the file. Saved where
/// file manager looks, no chooser. Page names `Sailfish.WebView`: only checked here.
#[test]
fn the_webxdc_page_keeps_a_handed_over_file() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages/WebxdcPage.qml");
    let text = fs::read_to_string(&path).expect("read WebxdcPage.qml");
    let code = without_comments_or_strings(&text);
    assert!(
        code.contains("onHanded_over:"),
        "the page ignores an app handing a file over, so the call resolves \
         and nothing happens"
    );
    assert!(
        !code.contains("appWindow.shareInto("),
        "a file an app handed over still goes to the chat picker, which \
         is not what a download means"
    );
    let offer = block_of(&code, "function offer(");
    assert!(
        offer.contains("handoverSaver.keep("),
        "the file is not kept anywhere the reader can find it: {offer:?}"
    );
    assert!(
        !text.contains("HandoverDialog"),
        "the page still asks what to do with the file rather than keeping it"
    );
    // Page deletes cache copy: nothing else knows save happened; leftover doubles storage.
    assert!(
        offer.contains("handoverSaver.handedOver ="),
        "the page does not keep the path it is saving from, so it has \
         nothing to delete afterwards: {offer:?}"
    );
    assert!(
        code.contains("app.discard("),
        "the copy in the cache is never deleted, so every file an app \
         hands over stays on the phone twice"
    );
}

/// Every kept copy goes to one folder.
///
/// Only `AttachmentSaver` makes a `FileSaver` (else per-page folders); `keep` takes no folder.
#[test]
fn every_copy_goes_to_the_one_folder() {
    let mut makers = Vec::new();
    let mut keepers = 0;
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        if code.contains("FileSaver {") {
            makers.push(
                file.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        }
        if !code.contains("AttachmentSaver {") {
            continue;
        }
        keepers += 1;
        if code.contains(".save(") || code.contains(".save_as(") {
            offenders.push(file.display().to_string());
        }
    }
    assert_eq!(
        makers,
        ["AttachmentSaver.qml"],
        "a FileSaver is made somewhere other than AttachmentSaver, so a \
         copy can go to a folder of its own"
    );
    // Else passes by finding nothing.
    assert!(
        keepers >= 5,
        "only {keepers} files keep a copy through AttachmentSaver; there \
         should be five -- the conversation, a picture, a video, a chat's \
         media and a webxdc app's download"
    );
    assert!(
        offenders.is_empty(),
        "these hand AttachmentSaver a folder rather than asking it to \
         `keep` a file:\n  {}",
        offenders.join("\n  ")
    );
}

/// Chat file goes to another app as named copy (`AttachmentSaver.open`), never straight from
/// chat's folder: other app's sandbox can't read it, and name there is a hash.
#[test]
fn a_chat_file_reaches_another_app_only_as_a_named_copy() {
    let mut openers = Vec::new();
    let mut offenders = Vec::new();
    for file in qml_files() {
        let code = without_comments_or_strings(&fs::read_to_string(&file).expect("read qml"));
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if code.contains("aver.open(") {
            openers.push(name.clone());
        }
        let direct = code.split("Qt.openUrlExternally(").skip(1).any(|rest| {
            rest.split(')')
                .next()
                .unwrap_or_default()
                .contains("fileUrl")
        });
        if direct {
            offenders.push(name);
        }
    }
    openers.sort();
    assert_eq!(
        openers,
        ["ChatMediaView.qml", "ConversationPage.qml", "PictureView.qml"],
        "a tap on a file in the chat, in a chat's Files, or Open in another app on a picture          no longer goes through AttachmentSaver.open"
    );
    assert!(
        offenders.is_empty(),
        "these hand another app a file straight from the chat's folder: {offenders:?}"
    );
}

/// Covered page must not stop its app.
///
/// Handover dialog pushed over app; stopping on deactivate kills the request that asked
/// (closed socket). Stop on destruction (pop, stack replace). Page names `Sailfish.WebView`:
/// only checked here.
#[test]
fn the_webxdc_page_keeps_serving_an_app_it_has_opened_a_page_over() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages/WebxdcPage.qml");
    let text = fs::read_to_string(&path).expect("read WebxdcPage.qml");
    let code = without_comments_or_strings(&text);
    assert!(
        !code.contains("PageStatus.Deactivating"),
        "the page stops its app when it deactivates, which is what being \
         covered by the handover dialog is: handing a file over opens \
         that dialog, so asking to export one kills the request that asked"
    );
    assert!(
        code.contains("Component.onDestruction:")
            && block_of(&code, "Component.onDestruction:").contains("app.stop()"),
        "nothing stops the app when the page goes, so an app the reader \
         has left carries on being served"
    );
}

/// Every page the app pushes exists.
///
/// Name resolved at tap: wrong name = tap does nothing. Device-only pages never loaded by a
/// test, so names checked here.
#[test]
fn the_pages_the_app_pushes_are_there() {
    let mut pushed = Vec::new();
    for file in qml_files() {
        let code = without_comments(&fs::read_to_string(&file).expect("read qml"));
        for line in code.lines() {
            let Some(rest) = line.split_once("Qt.resolvedUrl(") else {
                continue;
            };
            // Literal paths only: variable-built ones can't be followed.
            // `Qt.resolvedUrl("file://" + path)` is a phone file, not ours.
            let Some(path) = rest.1.split('"').nth(1) else {
                continue;
            };
            let kind = Path::new(path)
                .extension()
                .map(|kind| kind.to_string_lossy().into_owned())
                .unwrap_or_default();
            if kind != "qml" && kind != "js" {
                continue;
            }
            // `Qt.resolvedUrl` resolves against naming file; see frame scripts above.
            let mut here = file.parent().expect("a file is in a directory");
            let mut rest = path;
            while let Some(above) = rest.strip_prefix("../") {
                here = here.parent().expect("qml/ has a parent");
                rest = above;
            }
            let target = here.join(rest.trim_start_matches("./"));
            assert!(
                target.is_file(),
                "{} pushes {path}, which is not in the tree at {}",
                file.display(),
                target.display()
            );
            pushed.push(path.to_owned());
        }
    }
    assert!(
        pushed.iter().any(|path| path.ends_with("MessagePage.qml")),
        "nothing pushes MessagePage.qml any more, so a long message has \
         nowhere to be read whole: {pushed:?}"
    );
    assert!(
        pushed
            .iter()
            .any(|path| path.ends_with("DeleteMessageDialog.qml")),
        "nothing pushes DeleteMessageDialog.qml any more, so Delete has \
         nowhere to ask which kind of delete it is: {pushed:?}"
    );
}

/// Identifiers and punctuation, in order.
fn tokens(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in code.chars() {
        if c.is_alphanumeric() || c == '_' || c == '$' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if !c.is_whitespace() {
            out.push(c.to_string());
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Every name file introduces: ids, properties, functions, params, `var`s.
///
/// Greedy: extra name harmless; missing declaration breaks check.
fn declared_names(code: &str) -> std::collections::HashSet<String> {
    fn is_name(token: &str) -> bool {
        token
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
    }

    let tokens = tokens(code);
    let mut names = std::collections::HashSet::new();
    let mut i = 0;
    while i < tokens.len() {
        // Tokens after keyword, up to end of declaration.
        let (skip, stop): (usize, &[&str]) = match tokens[i].as_str() {
            "id" if tokens.get(i + 1).map(String::as_str) == Some(":") => (2, &[]),
            "property" => (1, &[":", "{", "}"]),
            "function" | "signal" => (1, &[")", "{"]),
            "var" => (1, &["="]),
            _ => {
                i += 1;
                continue;
            }
        };
        let mut j = i + skip;
        // Bare `id:` or `var` names one thing.
        let single = stop.is_empty() || tokens[i] == "var";
        while j < tokens.len() && !stop.contains(&tokens[j].as_str()) {
            if is_name(&tokens[j]) {
                names.insert(tokens[j].clone());
                if single {
                    break;
                }
            }
            j += 1;
        }
        i = j.max(i + 1);
    }
    names
}

/// Every `foo.` in code, with its line.
fn qualified_uses(code: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = code.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut out = Vec::new();
    for (at, c) in chars.iter().enumerate() {
        if *c != '.' {
            continue;
        }
        let mut end = at;
        while end > 0 && chars[end - 1].is_whitespace() {
            end -= 1;
        }
        let mut start = end;
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        if start == end {
            continue;
        }
        // `a.b.c` reads `b` off `a`; only chain head must exist.
        if start > 0 && (chars[start - 1] == '.' || is_word(chars[start - 1])) {
            continue;
        }
        let name: String = chars[start..end].iter().collect();
        // Types, attached props, enums capitalised; numbers not names.
        if !name.starts_with(|c: char| c.is_lowercase() && c.is_alphabetic()) {
            continue;
        }
        let line = chars[..start].iter().filter(|c| **c == '\n').count() + 1;
        out.push((line, name));
    }
    out
}

/// Name read as `<name>.something` must be declared in file or QML scope.
///
/// Missing id: no load error; binding throws, fed value keeps default. `SearchResultRow`
/// lost `Avatar` but kept references: rows collapsed, "Chats (1)" over nothing.
#[test]
fn qml_reads_no_name_that_is_not_there() {
    // In scope without declaring.
    const IN_SCOPE: [&str; 27] = [
        // Grouped props and configured element's props, unqualified.
        "anchors",
        "font",
        "icon",
        "text",
        "parent",
        // MouseArea drag group.
        "drag",
        // Rectangle outline.
        "border",
        // Camera metaData group (file contents).
        "metaData",
        // Camera flash and imageProcessing groups.
        "flash",
        "imageProcessing",
        // Animation easing curve.
        "easing",
        // Item layer and its effect (Avatar desaturates).
        "layer",
        // Image, AnimatedImage, Nemo Thumbnail: decode size.
        "sourceSize",
        // Silica item colours (`palette.colorScheme`); GalleryPage.
        "palette",
        // PageHeader's interior (`extraContent.children`); GalleryPage's Back.
        "extraContent",
        // PinchArea `pinch` group; PinchEvent to handlers.
        "pinch",
        // MouseEvent to MouseArea handlers.
        "mouse",
        // Text `linkActivated` argument; message page.
        "link",
        // Delegate scope.
        "model",
        "modelData",
        "section",
        "index",
        // Set from Rust (main.rs), and Silica's own.
        "core",
        "pageStack",
        // Root window id from piirit.qml. Test-loaded page has none: ChatListPage uses typeof.
        "appWindow",
        // ContentPickerPage answer; see AttachPhotoPage.
        "selectedContentProperties",
        // WebView `recvAsyncMessage` payload; see WebxdcStorePage.
        "data",
    ];

    let files = qml_files();
    assert!(!files.is_empty(), "found no .qml files to check");

    let mut offenders = Vec::new();
    for file in &files {
        let code = without_comments_or_strings(&fs::read_to_string(file).expect("read qml"));
        let declared = declared_names(&code);
        let mut seen = Vec::new();
        for (line, name) in qualified_uses(&code) {
            if declared.contains(&name) || IN_SCOPE.contains(&name.as_str()) {
                continue;
            }
            if seen.contains(&name) {
                continue;
            }
            seen.push(name.clone());
            offenders.push(format!("{}:{line}: {name}.…", file.display()));
        }
    }

    assert!(
        offenders.is_empty(),
        "these read something off a name the file never declares. If it was \
         an id, the element is gone and the references were left behind: the \
         binding throws at load and silently keeps its default, which is how \
         a row ends up with no height. If it is something QML puts in scope, \
         add it to IN_SCOPE with a note saying where it comes from.\n  {}",
        offenders.join("\n  ")
    );
}

/// QML, JS minus comments, so a comment saying why unused is not a use.
fn without_comments(text: &str) -> String {
    scanned(text, true)
}

/// Comments gone, quotes emptied: what runs.
fn without_comments_or_strings(text: &str) -> String {
    scanned(text, false)
}

/// Left to right: `//`, `/*` open nothing in quotes (`"text/*"`) or regex (`/[/*]/`, `\/*`).
/// Regex where an operand may start, else division. Quote ends with its line, template string
/// where it closes. Lines stay in place. Quote, regex never closed on its line empty nothing.
fn scanned(text: &str, keep_strings: bool) -> String {
    let mut out = String::new();
    let mut in_block = false;
    let mut quote = None;
    let mut held = String::new();
    let mut last = (' ', ' ');
    let mut word = String::new();
    let mut gap;
    for line in text.lines() {
        gap = true;
        if quote != Some('`') {
            quote = None;
        }
        held.clear();
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if in_block {
                if c == '*' && chars.next_if_eq(&'/').is_some() {
                    in_block = false;
                }
            } else if c == '\\' {
                let into = if keep_strings || quote.is_none() {
                    &mut out
                } else {
                    &mut held
                };
                into.push(c);
                into.extend(chars.next());
            } else if let Some(open) = quote {
                if c == open {
                    quote = None;
                    held.clear();
                }
                let into = if keep_strings || c == open {
                    &mut out
                } else {
                    &mut held
                };
                into.push(c);
            } else if c == '/' && chars.peek() == Some(&'/') {
                break;
            } else if c == '/' && chars.next_if_eq(&'*').is_some() {
                in_block = true;
            } else if c == '/' && regex_may_start(last, &word) {
                let (body, closed) = regex_body(&mut chars);
                out.push(c);
                out.push_str(if keep_strings || !closed { &body } else { "/" });
                last = ('/', last.0);
                word.clear();
            } else {
                if matches!(c, '"' | '\'' | '`') {
                    quote = Some(c);
                }
                out.push(c);
                if c.is_whitespace() {
                    gap = true;
                } else {
                    if !is_word(c) || !is_word(last.0) || gap {
                        word.clear();
                        if is_word(c) && last.0 == '.' {
                            word.push('.');
                        }
                    }
                    word.push(c);
                    last = (c, last.0);
                    gap = false;
                }
            }
        }
        if quote != Some('`') {
            out.push_str(&held);
        }
        out.push('\n');
    }
    assert!(!in_block, "a block comment is never closed");
    out
}

/// Part of a JS name or number.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Whether `/` opens a regex, not a division, after code ending in chars `last` (last first),
/// `word` the name just before (`.` leading: property). Regex statement after `)`, `}`: missed.
fn regex_may_start(last: (char, char), word: &str) -> bool {
    let operand = is_word(last.0)
        || matches!(last.0, ')' | ']' | '}' | '"' | '\'' | '`' | '/')
        || (matches!(last.0, '+' | '-') && last.0 == last.1);
    let keyword = [
        "return",
        "typeof",
        "instanceof",
        "case",
        "in",
        "delete",
        "void",
        "throw",
        "else",
        "do",
    ];
    !operand || keyword.contains(&word)
}

/// Rest of a regex literal after its `/`, closing `/` and flags included; whether it closed.
fn regex_body(chars: &mut std::iter::Peekable<std::str::Chars>) -> (String, bool) {
    let mut body = String::new();
    let mut class = false;
    while let Some(c) = chars.next() {
        body.push(c);
        match c {
            '\\' => body.extend(chars.next()),
            '[' => class = true,
            ']' => class = false,
            '/' if !class => {
                while let Some(flag) = chars.next_if(|c| is_word(*c)) {
                    body.push(flag);
                }
                return (body, true);
            }
            _ => {}
        }
    }
    (body, false)
}

/// Starts of `word` in `code` as own word, next non-space char in `next`; any if `next` empty.
fn own_word<'a>(
    code: &'a str,
    word: &'a str,
    next: &'static [char],
) -> impl Iterator<Item = usize> + 'a {
    code.match_indices(word)
        .map(|(at, _)| at)
        .filter(move |at| {
            !cut(code, ..*at).ends_with(|before: char| before.is_alphanumeric() || before == '_')
                && (next.is_empty()
                    || cut(code, at + word.len()..)
                        .trim_start()
                        .starts_with(|after: char| next.contains(&after)))
        })
}

/// Line (from 0) of byte `at` in `code`.
fn line_of(code: &str, at: usize) -> usize {
    cut(code, ..at).matches('\n').count()
}

/// Line number and trimmed source line for each line (from 0), once each, in order.
fn lines_at(source: &str, lines: impl IntoIterator<Item = usize>) -> Vec<(usize, &str)> {
    let mut lines: Vec<usize> = lines.into_iter().collect();
    lines.sort_unstable();
    lines.dedup();
    lines
        .iter()
        .map(|line| {
            (
                line + 1,
                source.lines().nth(*line).unwrap_or_default().trim(),
            )
        })
        .collect()
}

/// Each `createQmlObject(...)` in `kept` (strings kept): start, text. Parens in quotes skipped.
/// Source held in a variable: missed.
fn made_at_run_time(kept: &str) -> Vec<(usize, &str)> {
    own_word(kept, "createQmlObject", &['('])
        .filter_map(|at| {
            let open = at + cut(kept, at..).find('(')?;
            let (mut depth, mut quote, mut escaped) = (0_usize, None, false);
            for (i, c) in cut(kept, open..).char_indices() {
                match (quote, c) {
                    _ if escaped => escaped = false,
                    (Some(_), '\\') => escaped = true,
                    (Some(open), _) if c == open => quote = None,
                    (None, '"' | '\'' | '`') => quote = Some(c),
                    (None, '(') => depth += 1,
                    (None, ')') if depth == 1 => return Some((open, cut(kept, open..open + i))),
                    (None, ')') => depth -= 1,
                    _ => {}
                }
            }
            None
        })
        .collect()
}

/// Lines of `source` drawing through a shader: `ShaderEffect`, `QtGraphicalEffects` (strings
/// too), `layer` then `.` or `{` (strings only in `Qt.createQmlObject`), however spaced or wrapped.
fn shader_uses(source: &str) -> Vec<(usize, &str)> {
    let kept = without_comments(source);
    let code = without_comments_or_strings(source);
    let named = own_word(&kept, "ShaderEffect", &[])
        .chain(own_word(&kept, "QtGraphicalEffects", &[]))
        .map(|at| line_of(&kept, at));
    let layered = own_word(&code, "layer", &['.', '{']).map(|at| line_of(&code, at));
    let made: Vec<usize> = made_at_run_time(&kept)
        .into_iter()
        .flat_map(|(start, call)| own_word(call, "layer", &['.', '{']).map(move |at| start + at))
        .map(|at| line_of(&kept, at))
        .collect();
    lines_at(source, named.chain(layered).chain(made))
}

/// No QML draws through its own shader.
///
/// Sailfish Qt 5.6 deletes `ShaderEffect` material types on window hide while programs keyed
/// by type address live on: later effect may draw with another's program. Cover faces came
/// out white (`qml_avatar_shaders.rs`). `layer` effects and `QtGraphicalEffects` count too.
/// Make pictures in image provider (`image://piirit/`, `src/pictures.rs`).
#[test]
fn qml_draws_nothing_through_a_shader_of_its_own() {
    let files = qml_files();
    assert!(!files.is_empty(), "found no .qml files to check");

    let mut offenders = Vec::new();
    for file in &files {
        let source = fs::read_to_string(file).expect("read qml");
        for (number, line) in shader_uses(&source) {
            offenders.push(format!("{}:{number}: {line}", file.display()));
        }
    }

    assert!(
        offenders.is_empty(),
        "a ShaderEffect, a layer or a QtGraphicalEffects effect can be drawn \
         with another effect's program on Qt 5.6 once its window has been \
         hidden. Make the picture as it is to be seen in src/pictures.rs \
         and draw it with a plain Image instead.\n  {}",
        offenders.join("\n  ")
    );
}

/// Innermost `{ ... }` around byte `at`, braces left out. Text scan: brace inside a string
/// miscounts.
fn element_around(text: &str, at: usize) -> Option<&str> {
    let mut depth = 0_usize;
    let mut open = None;
    for (index, byte) in text.as_bytes()[..at].iter().enumerate().rev() {
        match byte {
            b'}' => depth += 1,
            b'{' if depth == 0 => {
                open = Some(index);
                break;
            }
            b'{' => depth -= 1,
            _ => {}
        }
    }
    let inside = open? + 1;
    let mut depth = 0_usize;
    for (index, byte) in text.as_bytes()[inside..].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' if depth == 0 => return Some(cut(text, inside..inside + index)),
            b'}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Value bound to `name` on the element itself, not on a child. May sit on the next line, or
/// span lines inside brackets.
fn own_binding<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let mut depth = 0_usize;
    for statement in element.split(['\n', ';']) {
        let own = depth == 0;
        for byte in statement.bytes() {
            match byte {
                b'{' => depth += 1,
                b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        let value = statement
            .trim()
            .strip_prefix(name)
            .and_then(|rest| rest.trim_start().strip_prefix(':'));
        if let (true, Some(value)) = (own, value) {
            let start = value.as_ptr() as usize - element.as_ptr() as usize;
            let value = binding_value(cut(element, start..)).trim();
            let binds = value.split_once(':').is_some_and(|(name, _)| {
                name.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
            });
            return Some(if binds { "" } else { value });
        }
    }
    None
}

/// Byte offsets where `name` is bound to a value `counts` takes, spaces and outer parentheses off.
fn bound_to(text: &str, name: &str, counts: impl Fn(&str) -> bool) -> Vec<usize> {
    text.match_indices(name)
        .filter(|(at, _)| {
            let before = cut(text, ..*at).chars().next_back();
            let after = cut(text, at + name.len()..).trim_start_matches([' ', '\t']);
            !before.is_some_and(|before| before.is_alphanumeric() || before == '_' || before == '.')
                && after
                    .strip_prefix(':')
                    .is_some_and(|bound| counts(ungrouped(binding_value(bound))))
        })
        .map(|(at, _)| at)
        .collect()
}

/// Binding value `bound` starts with: up to `;`, `,` (property map), `}` or line end no
/// operator carries on, outside brackets.
fn binding_value(bound: &str) -> &str {
    let bound = bound.trim_start();
    let mut depth = 0_usize;
    for (at, c) in bound.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            '\n' if depth == 0 && carries_on(cut(bound, ..at), cut(bound, at..)) => {}
            ';' | ',' | '}' | '\n' if depth == 0 => return cut(bound, ..at),
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    bound
}

/// `value` without spaces and outer parentheses: `( (true) )` is `true`. Good for spotting a
/// literal only: `(a) || (b)` loses its ends too.
fn ungrouped(value: &str) -> &str {
    let mut value = value.trim();
    while let Some(inner) = value.strip_prefix('(').and_then(|v| v.strip_suffix(')')) {
        value = inner.trim();
    }
    value
}

/// Whether binding `value` names something (`page.active`), not only literals (`(true)`, `!0`).
fn names_something(value: &str) -> bool {
    value.split(|c| !is_word(c)).any(|word| {
        !word.is_empty()
            && !word.starts_with(|c: char| c.is_ascii_digit())
            && !matches!(word, "true" | "false" | "null" | "undefined")
    })
}

/// Element's own handler `name` (`onTriggered`) in `code` (comments, strings out): one statement.
fn own_handler<'a>(code: &'a str, name: &str) -> Option<&'a str> {
    let depth = |text: &str| {
        text.matches('{')
            .count()
            .saturating_sub(text.matches('}').count())
    };
    let (at, _) = code.match_indices(name).find(|(at, _)| {
        let before = cut(code, ..*at).trim_end_matches([' ', '\t']);
        depth(before) == 0
            && (before.is_empty() || before.ends_with(['\n', ';']))
            && cut(code, at + name.len()..).trim_start().starts_with(':')
    })?;
    let value = cut(code, at + name.len()..)
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    Some(cut(value, ..statement_len(value)))
}

/// Length of the JS statement `code` starts with: `if`, `switch`, loops with head,
/// body, `else`; `try` with `catch`, `finally`; else, outside brackets, up to `;`, word after
/// closing bracket, or line end no operator carries on.
fn statement_len(code: &str) -> usize {
    let rest = code.trim_start();
    let lead = code.len() - rest.len();
    let after = |end: usize, word: &str| {
        let tail = cut(rest, end..).trim_start().strip_prefix(word)?;
        (!tail.starts_with(is_word)).then_some(rest.len() - tail.len())
    };
    for keyword in ["if", "while", "for", "switch"] {
        let Some(mut end) = after(0, keyword) else {
            continue;
        };
        end = rest.len() - cut(rest, end..).trim_start().len();
        if !cut(rest, end..).starts_with('(') {
            continue;
        }
        end += group_len(cut(rest, end..));
        end += statement_len(cut(rest, end..));
        if let Some(other) = after(end, "else") {
            end = other + statement_len(cut(rest, other..));
        }
        return lead + end;
    }
    if let Some(mut end) = after(0, "try") {
        end += statement_len(cut(rest, end..));
        if let Some(caught) = after(end, "catch") {
            end = caught + statement_len(cut(rest, caught..));
        }
        if let Some(last) = after(end, "finally") {
            end = last + statement_len(cut(rest, last..));
        }
        return lead + end;
    }
    let mut depth = 0_usize;
    for (at, c) in rest.char_indices() {
        match c {
            '\n' if depth == 0 && !carries_on(cut(rest, ..at), cut(rest, at..)) => {
                return lead + at
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return lead + at,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 && starts_statement(cut(rest, at + 1..)) {
                    return lead + at + 1;
                }
            }
            ';' if depth == 0 => return lead + at + 1,
            _ => {}
        }
    }
    code.len()
}

/// Whether `code` after closing bracket opens new statement on same line (`do {} while`,
/// `x() in y` go on).
fn starts_statement(code: &str) -> bool {
    let code = code.trim_start_matches([' ', '\t']);
    let word = cut(code, ..code.find(|c| !is_word(c)).unwrap_or(code.len()));
    !matches!(word, "" | "while" | "in" | "instanceof")
}

/// Whether expression goes on past line break: line ends or next starts with operator.
/// Postfix `++`/`--`, regex end (`/`) end it.
fn carries_on(before: &str, after: &str) -> bool {
    let before = before.trim_end();
    let after = after.trim_start();
    (before.ends_with(|c| "+-*%&|^!~=<>?:,.".contains(c))
        && !before.ends_with("++")
        && !before.ends_with("--"))
        || after.starts_with(|c| "+-*/%&|^!=<>?:,.([".contains(c))
}

/// Length of the bracket group `code` starts with (opening bracket), closing bracket included.
fn group_len(code: &str) -> usize {
    let mut depth = 0_usize;
    for (at, c) in code.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// Whether timer's own `onTriggered` calls `{id}.stop()`: that very name, no member of another
/// object. Any bare use of id (`var tick`, parameter, `f(tick)`), `with`, or a handler that only
/// makes a `function` (Qt 5.6 never calls it) fails. `element` has comments, strings out.
fn stops_itself(element: &str, id: &str) -> bool {
    let Some(handler) = own_handler(element, "onTriggered") else {
        return false;
    };
    let uses: Vec<&str> = uses_of(handler, id)
        .map(|at| cut(handler, at + id.len()..))
        .collect();
    uses_of(handler, "with").next().is_none()
        && uses_of(handler, "function").next() != Some(0)
        && uses.iter().all(|rest| rest.trim_start().starts_with('.'))
        && uses.iter().any(|rest| rest.starts_with(".stop()"))
}

/// Where `code` names `name` itself: own word, no member (`a.name`, `a.\n name`; `...name` is).
fn uses_of<'a>(code: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    code.match_indices(name)
        .map(|(at, _)| at)
        .filter(move |at| {
            let gap = cut(code, ..*at).trim_end();
            let member = gap.ends_with('.') && !gap.ends_with("..");
            !cut(code, ..*at).ends_with(is_word)
                && !member
                && !cut(code, at + name.len()..).starts_with(is_word)
        })
}

/// Timers that may repeat, animations that may loop forever (`loops` not a plain count) in
/// `qml`: how many, lines of those nothing stops.
fn tickers(qml: &str) -> (usize, Vec<usize>) {
    let text = without_comments_or_strings(qml);
    let mut found = bound_to(&text, "repeat", |value| !matches!(value, "false" | "0"));
    found.extend(bound_to(&text, "loops", |value| {
        value.parse::<u32>().is_err()
    }));
    let mut unstopped = Vec::new();
    for at in &found {
        let line = cut(&text, ..*at).matches('\n').count() + 1;
        let stops = element_around(&text, *at).is_some_and(|element| {
            let bound = own_binding(element, "running").is_some_and(names_something);
            bound || own_binding(element, "id").is_some_and(|id| stops_itself(element, id))
        });
        if !stops {
            unstopped.push(line);
        }
    }
    unstopped.sort_unstable();
    (found.len(), unstopped)
}

/// Nothing ticks without an end (AGENTS.md "Phone = battery").
///
/// `Timer` with `repeat` not plainly `false`, animation with `loops` not a plain count: own
/// `running` bound to a condition, or timer stops itself by `id` in own `onTriggered`. Whether
/// condition or stop covers app in background, whether stop is reached: review's call.
#[test]
fn nothing_ticks_without_a_condition_that_stops_it() {
    let files = qml_files();
    assert!(!files.is_empty(), "found no .qml files to check");

    let mut offenders = Vec::new();
    let mut seen = 0;
    for file in &files {
        let (found, unstopped) = tickers(&fs::read_to_string(file).expect("read qml"));
        seen += found;
        offenders.extend(
            unstopped
                .iter()
                .map(|line| format!("{}:{line}", file.display())),
        );
    }

    assert!(
        seen > 0,
        "found no repeating Timer and no endless animation: the scan no longer \
         reads how they are written"
    );
    assert!(
        offenders.is_empty(),
        "a repeating Timer or an endless animation runs with nothing to stop \
         it, so it wakes the phone for as long as the app lives. Bind its \
         `running` to what it is for (a page that is active, a recording that \
         is under way, the app in the foreground), or stop the timer by its \
         `id` in its own handler once its work is done.\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn the_tick_rule_reads_an_element_and_not_its_children() {
    let qml = "Page {\n    Timer {\n        id: tick\n        repeat : true\n        \
               onTriggered: { if (done) { tick.stop() } }\n    }\n    \
               Item {\n        running: false\n        NumberAnimation on x {\n            \
               loops:Animation.Infinite\n            Item { running: busy }\n        }\n    }\n}\n";

    let timers = bound_to(qml, "repeat", |value| value == "true");
    assert_eq!(
        timers.len(),
        1,
        "a binding spaced another way is still found"
    );
    let timer = element_around(qml, timers[0]).expect("the timer");
    assert!(timer.contains("id: tick") && !timer.contains("Item"));
    assert_eq!(own_binding(timer, "running"), None);
    assert_eq!(own_binding(timer, "id"), Some("tick"));

    let endless = bound_to(qml, "loops", |value| value == "Animation.Infinite");
    assert_eq!(endless.len(), 1);
    let animation = element_around(qml, endless[0]).expect("the animation");
    assert_eq!(
        own_binding(animation, "running"),
        None,
        "neither the parent's nor the child's `running` is the animation's"
    );

    let others = "Timer { norepeat: true; x.repeat: true; repeat: trueish }";
    assert_eq!(
        bound_to(others, "repeat", |value| value == "true"),
        Vec::<usize>::new()
    );
    assert_eq!(
        bound_to(
            "Timer { interval: 5; repeat: later }",
            "repeat",
            |value| value == "true"
        ),
        Vec::<usize>::new()
    );
    assert_eq!(
        own_binding("interval: 5; repeat: true; running: page.active", "running"),
        Some("page.active")
    );
    assert_eq!(
        bound_to("Timer {\n\trepeat:\ttrue\n}", "repeat", |value| value
            == "true")
        .len(),
        1
    );
}

#[test]
fn a_comment_mark_inside_a_string_or_a_regex_hides_nothing() {
    let qml = "Item {\n    property var kinds: [\"text/*\", 'a/*']\n    \
               property var slashes: /^https?:\\/*x/\n    /* gone */ Timer { repeat: true }\n    \
               /* gone\n       too */\n    Item {}\n}\n";
    let kept = without_comments(qml);
    assert!(kept.contains("Timer { repeat: true }") && kept.contains("Item {}"));
    assert!(kept.contains("\"text/*\"") && kept.contains("'a/*'") && kept.contains("\\/*x/"));
    assert!(!kept.contains("gone") && !kept.contains("too"));
    assert_eq!(kept.lines().count(), qml.lines().count());
}

#[test]
fn a_line_comment_hides_no_live_qml() {
    let qml = "// See qml/*.qml\nTimer { interval: 1000; repeat: true; running: true }\n\
               /* Next section */\n";
    assert_eq!(tickers(qml), (1, vec![2]));
    for function in [
        "function hasWildcardOrSlash(name) { return /[/*]/.test(name) }",
        "function f(n) { if (a) x(); else return /[/*]/.test(n) }",
        "function f(s) {\n        var n = s\n        return /[/*]/.test(n)\n    }",
    ] {
        let qml = format!(
            "import QtQuick 2.6\nItem {{\n    {function}\n    \
             Timer {{ interval: 1000; repeat: true; running: true }}\n    /* Next section */\n    \
             Timer {{ repeat: true; running: visible }}\n}}\n"
        );
        let line = 4 + function.matches('\n').count();
        assert_eq!(
            tickers(&qml),
            (2, vec![line]),
            "a regex holding /* opens no comment"
        );
    }

    for (text, kept) in [
        ("a /* b */ c // d", "a  c "),
        ("x /*/ y */ z", "x  z"),
        ("/* a/b, don't \\*/ c", " c"),
        ("var a = 'x\nb // c", "var a = 'x\nb "),
        (
            "u(\"it's // x\", 'a\\'b /* c') // d",
            "u(\"it's // x\", 'a\\'b /* c') ",
        ),
        ("f(`https://${h}/x`); g() // d", "f(`https://${h}/x`); g() "),
        (
            "var t = `a\n// b /* c` + 1 // d",
            "var t = `a\n// b /* c` + 1 ",
        ),
        (
            "return /[/*]/.test(n) && \"/*\" // d",
            "return /[/*]/.test(n) && \"/*\" ",
        ),
    ] {
        assert_eq!(without_comments(text), format!("{kept}\n"), "{text}");
    }
    for (text, code) in [
        (
            "a(\"x // y\", 'it\\'s /* z', `t ${u}`) // d",
            "a(\"\", '', ``) ",
        ),
        ("a.replace(/\\/*x/g, \"y\") // d", "a.replace(//, \"\") "),
        ("if (/\"/.test(s)) b(\"q\")", "if (//.test(s)) b(\"\")"),
        ("a(\"x\") + /'/.test(s)\nb", "a(\"\") + //.test(s)\nb"),
        ("return /[/*]/.test(n) // d", "return //.test(n) "),
        (
            "var a = b / c / 2 // d\n    / e /* f */",
            "var a = b / c / 2 \n    / e ",
        ),
        ("x = f(a) / \"b\" + [1] / '2'", "x = f(a) / \"\" + [1] / ''"),
        (
            "s.split(/a\\/[/]b/) + typeof /\"/",
            "s.split(//) + typeof //",
        ),
        ("var r = /x", "var r = /x"),
        (
            "x = i++ / 2; f(\"a\") / --j / 3",
            "x = i++ / 2; f(\"\") / --j / 3",
        ),
        ("a.in / 2; b.return / f('c')", "a.in / 2; b.return / f('')"),
        ("y = j-- / 2; f(\"a\")", "y = j-- / 2; f(\"\")"),
        (
            "if (a) x(); else /\"/.test(s) + f(\"q\")",
            "if (a) x(); else //.test(s) + f(\"\")",
        ),
        (
            "var n = s\nreturn /\"/.test(n)",
            "var n = s\nreturn //.test(n)",
        ),
        (
            "x(); else return /[/*]/.test(n)",
            "x(); else return //.test(n)",
        ),
        ("return /a/ / 2 + f(\"q\")", "return // / 2 + f(\"\")"),
        ("t = \"a\" / b / 'c' / d", "t = \"\" / b / '' / d"),
        ("r = /a/ / b / c", "r = // / b / c"),
        ("var s = \"a \\\nb\"; c", "var s = \"a \\\nb\"; c"),
        ("a\\u0062 = 1", "a\\u0062 = 1"),
        ("var t = `a\nb` + c('d')", "var t = `\n` + c('')"),
    ] {
        assert_eq!(
            without_comments_or_strings(text),
            format!("{code}\n"),
            "{text}"
        );
    }
}

#[test]
fn a_console_call_is_found_however_it_is_written() {
    assert_eq!(
        console_writes("function f(x) {\n    print (x)\n    console\n        .log(x) // why\n}\n"),
        [(2, "print (x)"), (3, "console")]
    );
    assert_eq!(
        console_writes("/* a\n   b */ window.console.warn(x); print(x)\n"),
        [(2, "b */ window.console.warn(x); print(x)")]
    );
    assert_eq!(
        console_writes("if (/\"/.test(s)) console.log(\"quote\")\n").len(),
        1,
        "a quote in a regex hides no call after it"
    );
    for js in [
        "x = i++ / 2; console.log(\"half\")",
        "a.in / 2; console.log(1)",
        "if (a) x(); else return /\"/.test(n) ? console.log(\"q\") : 0",
    ] {
        assert_eq!(console_writes(js).len(), 1, "{js}");
    }
    for quiet in [
        "function g() { return \"Use the console.log method\" }",
        "// console.log(x)\nvar a = 1 /* print(x) */",
        "var r = /console.log|print(x)/",
        "printer.print(x); sprint(x); a.\n    print(x); consoleFont.x; my_console.log(x)",
    ] {
        assert_eq!(console_writes(quiet), [], "{quiet}");
    }
}

#[test]
fn a_shader_is_found_however_it_is_written() {
    assert_eq!(
        shader_uses(
            "Item {\n    layer{ enabled: true }\n    Item { layer\n        { effect: e } }\n    \
             a.layer . smooth = true\n    ShaderEffectSource {}\n}\n"
        ),
        [
            (2, "layer{ enabled: true }"),
            (3, "Item { layer"),
            (5, "a.layer . smooth = true"),
            (6, "ShaderEffectSource {}"),
        ]
    );
    assert_eq!(
        shader_uses("import QtGraphicalEffects 1.0\nQt.createQmlObject(\"ShaderEffect {}\", p)\n"),
        [
            (1, "import QtGraphicalEffects 1.0"),
            (2, "Qt.createQmlObject(\"ShaderEffect {}\", p)")
        ]
    );
    assert_eq!(
        shader_uses(
            "a: \"a long string, longer than a line\"\nItem { layer.enabled: true }\n\
             b: 'import QtGraphicalEffects 1.0; FastBlur {}'\n"
        ),
        [
            (2, "Item { layer.enabled: true }"),
            (3, "b: 'import QtGraphicalEffects 1.0; FastBlur {}'"),
        ]
    );
    assert_eq!(
        shader_uses(
            "Component.onCompleted: made.push(into.children.length, Qt.createQmlObject(\n    'import QtQuick 2.6; Text { text: \"it\\'s :)\"; layer.enabled: true }', into))\n"
        ),
        [(2, "'import QtQuick 2.6; Text { text: \"it\\'s :)\"; layer.enabled: true }', into))")]
    );
    let nested = "Qt.createQmlObject(head(1) + 'Item { layer { enabled: true } }', p)";
    assert_eq!(shader_uses(nested), [(1, nested)]);
    for quiet in [
        "Label { text: \"layer { is a word\" }",
        "Label { text: 'Item { layer.enabled: true }' }\nQt.createQmlObject(source(\"(\"), p); f('layer.x')",
        "Qt.createQmlObject('Item { property bool layer: true }', p)",
        "g(Qt.createQmlObject(src, p), 'layer.x')",
        "// layer.enabled: true\n/* ShaderEffect {} */",
        "Item { layers.x: 1; mylayer.enabled: true; my_layer.x: 1; layer_: 1; property real layer: 2 }",
    ] {
        assert_eq!(shader_uses(quiet), [], "{quiet}");
    }
}

#[test]
fn regex_flags_are_no_name_read() {
    let code = without_comments_or_strings(
        "var m = /^https?:\\/*([^\\/?#]*)/i.exec(a)\nvar n = /x/img.exec(b) || c / i.e\n\
         width: parent.width/img.width + w / img.height\n",
    );
    assert_eq!(
        qualified_uses(&code)
            .into_iter()
            .filter(|(_, name)| name != "parent")
            .collect::<Vec<_>>(),
        [
            (2, "i".to_owned()),
            (3, "img".to_owned()),
            (3, "img".to_owned())
        ]
    );
}

/// Scan the rules read keeps every line of code (`\/*` in a regex opens nothing), blanks every
/// comment line. Holds while comments start their lines.
#[test]
fn the_rules_read_every_line_of_code_and_no_comment() {
    let files = qml_and_scripts();
    assert!(!files.is_empty(), "found no .qml or .js files to check");

    let mut offenders = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read qml");
        let (kept, code) = (without_comments(&text), without_comments_or_strings(&text));
        // Tree's comments start their lines; no code follows one on its line.
        let mut in_block = false;
        for (number, ((line, kept), code)) in
            text.lines().zip(kept.lines()).zip(code.lines()).enumerate()
        {
            let line = line.trim();
            let comment = in_block || line.starts_with("//") || line.starts_with("/*");
            if in_block || line.starts_with("/*") {
                in_block = !line.contains("*/");
            }
            let read = |seen: &str| !seen.trim().is_empty();
            if !line.is_empty() && (read(kept) == comment || read(code) == comment) {
                offenders.push(format!("{}:{}: {line}", file.display(), number + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "the code the rules read drops these lines of code or keeps these \
         comments, so a rule passes what it never saw or fails on prose. \
         A comment that does not start its line also lands here: move it \
         to a line of its own.\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
#[should_panic(expected = "never closed")]
fn a_comment_left_open_fails_the_scan() {
    without_comments("Item {\n    /* no end\n}\n");
}

#[test]
fn only_a_real_call_to_its_own_stop_ends_a_timer() {
    let unstopped = |body: &str| {
        tickers(&format!(
            "Item {{\n    Timer {{\n        {body}\n    }}\n}}\n"
        ))
    };
    let timer = |handler: &str| {
        unstopped(&format!(
            "id: tick; repeat: true\n        onTriggered: {handler}"
        ))
    };

    assert_eq!(timer("if (done) tick.stop()"), (1, vec![]));
    assert_eq!(timer("{ slowtick.stop(); tick.stop() }"), (1, vec![]));
    assert_eq!(
        timer("{ if (busy) { wait() }\n            tick.stop() }"),
        (1, vec![])
    );
    assert_eq!(
        timer("{ if (/'/.test(s)) note()\n            tick.stop() }"),
        (1, vec![]),
        "a quote in a regex hides no stop after it"
    );
    for handler in [
        "refresh() // TODO call tick.stop() when done",
        "{ /* tick.stop() */ refresh() }",
        "slowtick.stop()",
        "slow_tick.stop()",
        "other.tick.stop()",
        "note(\"tick.stop()\")",
    ] {
        assert_eq!(timer(handler), (1, vec![3]), "{handler}");
    }
    assert_eq!(
        tickers(
            "Item {\n    Timer { id: tick; repeat: true }\n    function f() { tick.stop() }\n}\n"
        ),
        (1, vec![2]),
        "a stop outside the timer is not its own"
    );
    for elsewhere in [
        "Component.onDestruction: tick.stop()",
        "function unused() { tick.stop() }",
        "property var o: QtObject { function f() { tick.stop() } }",
    ] {
        assert_eq!(
            unstopped(&format!(
                "id: tick; repeat: true; running: true\n        \
                 onTriggered: refresh()\n        {elsewhere}"
            )),
            (1, vec![3]),
            "a stop outside its own onTriggered: {elsewhere}"
        );
    }
    for inner in [
        "Timer {\n            onTriggered: tick.stop()\n        }",
        "property var noonTriggered: tick.stop()",
    ] {
        assert_eq!(
            unstopped(&format!(
                "id: tick; repeat: true; running: true\n        {inner}"
            )),
            (1, vec![3]),
            "not the timer's own onTriggered: {inner}"
        );
    }

    for body in [
        "id: spin; loops: Animation.Infinite\n        onStopped: spin.stop()",
        "id: spin; loops: -1",
        "repeat: true; running: true // page.active",
        "repeat: true; running: // page.active",
        "repeat: true; running: // TODO\n        onTriggered: refresh()",
        "id: tick; repeat: true; running: false",
    ] {
        assert_eq!(unstopped(body).0, 1, "{body}");
        assert_eq!(unstopped(body).1.len(), 1, "{body}");
    }
    assert_eq!(
        unstopped("repeat: true; running: page.active // why"),
        (1, vec![])
    );
    assert_eq!(
        unstopped("id: tick; repeat: true; running: false\n        onTriggered: tick.stop()"),
        (1, vec![])
    );
    assert_eq!(
        unstopped(
            "id: tick; repeat: true; running: true\n        \
             onTriggered: if (--remaining <= 0) tick.stop()"
        ),
        (1, vec![]),
        "a countdown started by its own binding stops itself"
    );
    assert_eq!(tickers("repeat: true\n"), (1, vec![1]));
}

/// Whether timer, its `onTriggered` value `handler`, passes tick rule.
fn handler_stops(handler: &str) -> bool {
    tickers(&format!(
        "Item {{\n    Timer {{\n        id: tick; repeat: true; running: true\n        \
         onTriggered: {handler}\n    }}\n}}\n"
    ))
    .1
    .is_empty()
}

#[test]
fn a_handler_is_read_to_the_end_of_its_statement() {
    for (handler, stops) in [
        ("refresh(); Component.onDestruction: tick.stop()", false),
        (
            "if (a) refresh()\n        Component.onDestruction: tick.stop()",
            false,
        ),
        (
            "refresh(tick); onRunningChanged: if (!running) tick.stop()",
            false,
        ),
        ("if (--remaining <= 0)\n            tick.stop()", true),
        ("if (f(a) && g[b])\n            tick.stop()", true),
        (
            "if (g[b]) refresh()\n        Component.onDestruction: tick.stop()",
            false,
        ),
        ("if (a) refresh(); else tick.stop()", true),
        (
            "if (a)\n            refresh()\n        else\n            tick.stop()",
            true,
        ),
        (
            "if (a) {\n            refresh()\n        } else\n            tick.stop()",
            true,
        ),
        ("if (a) refresh(); else if (b) tick.stop()", true),
        ("if (a) { refresh() } else if (b) tick.stop()", true),
        ("if (a) elsewhere()\n        else_: tick.stop()", false),
        ("{ refresh() } Component.onDestruction: tick.stop()", false),
        (
            "{ refresh() }\n        Component.onDestruction: tick.stop()",
            false,
        ),
        ("if (a) { refresh() } onRunningChanged: tick.stop()", false),
        (
            "if (a) while (busy()) { wait() } Component.onDestruction: tick.stop()",
            false,
        ),
        ("if (a) while (busy())\n            tick.stop()", true),
        (
            "if (a) for (var i = 0; i < n; ++i)\n            tick.stop()",
            true,
        ),
        (
            "if (a) do { refresh() } while (busy()) Component.onDestruction: tick.stop()",
            false,
        ),
        ("if (a) do { refresh() } while (!tick.stop())", true),
        (
            "if (a) lbl: { refresh() } Component.onDestruction: tick.stop()",
            false,
        ),
        (
            "switch (n) { case 1: refresh() } Component.onDestruction: tick.stop()",
            false,
        ),
        (
            "switch (n)\n        {\n        case 0: tick.stop()\n        }",
            true,
        ),
        (
            "try { refresh() } catch (e) { } Component.onDestruction: tick.stop()",
            false,
        ),
        ("try { refresh() }\n        catch (e) { tick.stop() }", true),
        ("try { refresh() } finally { tick.stop() }", true),
        (
            "if (a) try { refresh() } catch (e) { } else tick.stop()",
            true,
        ),
        ("Qt.callLater(function () { refresh(); tick.stop() })", true),
        ("f([a]); Component.onDestruction: tick.stop()", false),
        ("f({}); Component.onDestruction: tick.stop()", false),
        ("if (a) wait(\"}\"); else tick.stop()", true),
        ("ok = (a) instanceof Item && tick.stop()", true),
        ("ok = (key) in map && tick.stop()", true),
    ] {
        assert_eq!(handler_stops(handler), stops, "{handler}");
    }
    assert_eq!(
        tickers(
            "Item {\n    Timer { id: tick; repeat: true; onTriggered: if (a) tick.stop() }\n}\n"
        ),
        (1, vec![])
    );
    assert_eq!(
        tickers(
            "BusyIndicator {\n    running: page.busy\n    Timer {\n        id: tick; repeat: true\n        \
             onTriggered: label.text = \"{\"\n    }\n}\n"
        ),
        (1, vec![4]),
        "a brace in a string lends the timer no parent's `running`"
    );
    assert_eq!(statement_len("refresh() }"), "refresh() ".len());
    assert_eq!(statement_len("if x; y"), "if x;".len());
    assert_eq!(statement_len("try {} catch ) x"), "try {} catch ".len());
}

#[test]
fn a_stop_on_another_object_or_a_name_shadowing_the_id_is_not_own() {
    for (handler, stops) in [
        ("if (tick.interval > 9) tick.stop(); tickle()", true),
        ("other.\n            tick.stop()", false),
        ("other\n            .tick.stop()", false),
        ("var tick = other.tick; tick.stop()", false),
        ("f(function (tick) { tick.stop() })", false),
        ("{ with (other) tick.stop() }", false),
        (
            "{ if (withdrawn > 9) tick.stop(); o.with(); without() }",
            true,
        ),
        ("{ tickle(); tick$.restart(); tick.stop() }", true),
        ("{ tick\n            .restart(); tick.stop() }", true),
        ("$tick.stop()", false),
        ("tick.stopAll()", false),
        ("tick\n            .stop()", false),
        ("f(function (...tick) { tick.stop() })", false),
        ("{ note(tick); tick.stop() }", false),
        ("function () { tick.stop() }", false),
        ("Qt.callLater(function () { tick.stop() })", true),
    ] {
        assert_eq!(handler_stops(handler), stops, "{handler}");
    }
}

#[test]
fn a_handler_goes_on_past_a_line_an_operator_carries_on() {
    for (handler, stops) in [
        ("f(function () {\n            tick.stop()\n        })", true),
        ("[a,\n            tick.stop()]", true),
        ("x = {\n            a: tick.stop() }", true),
        (
            "remaining > 0\n            ? refresh()\n            : tick.stop()",
            true,
        ),
        ("done && // why\n            tick.stop()", true),
        (
            "format(x)\n        Component.onDestruction: tick.stop()",
            false,
        ),
        (
            "remaining--\n        Component.onDestruction: tick.stop()",
            false,
        ),
        (
            "count++\n        Component.onDestruction: tick.stop()",
            false,
        ),
        (
            "x = /a/\n        Component.onDestruction: tick.stop()",
            false,
        ),
    ] {
        assert_eq!(handler_stops(handler), stops, "{handler}");
    }
    for op in "+-*%&|^!~=<>?:,.".chars() {
        assert!(
            handler_stops(&format!("x = a {op}\n            f(tick.stop())")),
            "{op}"
        );
    }
    for op in "+-*/%&|^!=<>?:,.([".chars() {
        assert!(
            handler_stops(&format!("a\n            {op} f(tick.stop())")),
            "{op}"
        );
    }
}

#[test]
fn what_may_tick_is_read_however_it_is_spelled() {
    let grouped = "Item {\n    Timer { repeat: true; running: visible }\n    \
                   Timer { repeat: true; running: (true) }\n    \
                   Timer { repeat: (true); running: true }\n    \
                   NumberAnimation on x { loops: (Animation.Infinite); running: true }\n}\n";
    assert_eq!(tickers(grouped), (4, vec![3, 4, 5]));
    assert_eq!(own_binding("id: tick ; repeat: true", "id"), Some("tick"));
    assert_eq!(
        tickers("Item {\n    function f() { return c.createObject(p, {\n        repeat: true,\n        running: false,\n        interval: 9 }) }\n}\n"),
        (1, vec![3]),
        "a property map is read too"
    );
    for (body, found, unstopped) in [
        ("repeat: true; running: (visible && active)", 1, false),
        ("repeat: true; running: (a) && (b)", 1, false),
        ("repeat: ( (true) ); running: page.active", 1, false),
        ("repeat: (\n            true\n        )", 1, true),
        (
            "repeat: true\n        running: (\n            page.active\n        )",
            1,
            false,
        ),
        (
            "repeat: true\n        running: (\n            true\n        )",
            1,
            true,
        ),
        ("loops: (-1)", 1, true),
        ("repeat: true; running: !false", 1, true),
        ("repeat: true; running: 1", 1, true),
        ("repeat: true; running: null", 1, true),
        ("repeat: true; running: undefined", 1, true),
        ("repeat: (true) && visible", 1, true),
        ("repeat: true\n        running: {\n            if (page.active)\n                return true\n            return false\n        }", 1, false),
        ("repeat: true\n        running: [\n            page.active\n        ][0]", 1, false),
        ("repeat: (true)(); running: true", 1, true),
        ("repeat: page.fast; running: true", 1, true),
        ("repeat: page.fast; running: page.active", 1, false),
        ("repeat: !false", 1, true),
        ("repeat: 1", 1, true),
        ("repeat: (false)", 0, false),
        ("repeat: ( false )", 0, false),
        ("repeat: 0", 0, false),
        ("loops: -2", 1, true),
        ("loops: Animation.Infinite; running: page.active", 1, false),
        ("loops: 3", 0, false),
        ("repeat: true\n        running: true\n            && page.active", 1, false),
    ] {
        let (seen, lines) = tickers(&format!(
            "Item {{\n    Timer {{\n        {body}\n    }}\n}}\n"
        ));
        assert_eq!((seen, !lines.is_empty()), (found, unstopped), "{body}");
    }
}

#[test]
fn a_binding_wrapped_onto_the_next_line_reads_the_same() {
    let wrapped =
        "Item {\n    Timer {\n        interval: 1000\n        repeat:\n            true\n        \
                   running: true\n    }\n    NumberAnimation on x {\n        loops:\n            \
                   Animation.Infinite\n        running:\n\n            true\n    }\n}\n";
    assert_eq!(tickers(wrapped), (2, vec![4, 9]));
    assert_eq!(
        tickers(&wrapped.replace("true\n    }", "page.active\n    }")),
        (2, vec![])
    );
    assert_eq!(
        tickers(
            "Item {\n    Timer {\n        id:\n            tick\n        repeat: true\n        \
                 onTriggered: tick.stop()\n    }\n}\n"
        ),
        (1, vec![])
    );
    assert_eq!(
        own_binding("running:\n    page.active ? a : b", "running"),
        Some("page.active ? a : b")
    );
    assert_eq!(
        bound_to("x: on ? repeat\n    : true", "repeat", |value| value
            == "true"),
        Vec::<usize>::new()
    );
    assert_eq!(own_binding("repeat: true\nrunning:\n", "running"), Some(""));
}

/// `.qml` and `.js` under `qml/`.
fn qml_and_scripts() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .extension()
                .is_some_and(|ext| ext == "qml" || ext == "js")
            {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml"),
        &mut files,
    );
    files.sort();
    files
}

/// Lines of `source` naming `console.` or calling bare `print(`, however spaced or wrapped.
fn console_writes(source: &str) -> Vec<(usize, &str)> {
    let code = without_comments_or_strings(source);
    let found = own_word(&code, "console", &['.'])
        .chain(
            own_word(&code, "print", &['('])
                .filter(|at| !cut(&code, ..*at).trim_end().ends_with('.')),
        )
        .map(|at| line_of(&code, at));
    lines_at(source, found)
}

/// Time of day comes from Silica's `Format.formatDate(when, Formatter.TimeValue)`: only it
/// reads phone's 12/24-hour setting (#572). `Format.js` under Silica's name hides it.
#[test]
fn a_time_of_day_follows_the_phones_clock_setting() {
    const OWN_FORMAT: [&str; 6] = [
        "formatTime(",
        "formatDateTime(",
        "toLocaleTimeString(",
        "toLocaleString(",
        "h:mm",
        "getHours(",
    ];
    let mut asked = 0;
    let mut offenders = Vec::new();
    for file in qml_and_scripts() {
        let code = without_comments(&fs::read_to_string(&file).expect("read qml"));
        let silicas = code.contains("Formatter.TimeValue");
        asked += usize::from(silicas);
        for (number, line) in code.lines().enumerate() {
            if OWN_FORMAT.iter().any(|own| line.contains(own))
                || (silicas && line.trim_end().ends_with("as Format"))
            {
                offenders.push(format!(
                    "{}:{}: {}",
                    file.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        asked >= 4,
        "only {asked} files show a time of day; scan lost them"
    );
    assert!(
        offenders.is_empty(),
        "these write a time of day their own way, or hide Silica's `Format`:\n  {}",
        offenders.join("\n  ")
    );
}

/// QML logs nothing: `console.*`, `print()` are debugging leftovers (AGENTS.md "Final diff").
#[test]
fn qml_writes_nothing_to_the_console() {
    let files = qml_and_scripts();
    let scripts = files
        .iter()
        .filter(|file| file.extension().is_some_and(|ext| ext == "js"))
        .count();
    assert!(
        scripts > 0 && files.len() > scripts,
        "found no .qml or no .js files to check"
    );

    let mut offenders = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read qml");
        for (line, written) in console_writes(&text) {
            offenders.push(format!("{}:{line}: {written}", file.display()));
        }
    }

    assert!(
        offenders.is_empty(),
        "QML writes to the console. That is a debugging leftover: take it \
         out. What a user must learn goes on the screen; what a developer \
         must learn is asserted in a test.\n  {}",
        offenders.join("\n  ")
    );
}

/// Own icons drawn like Sailfish's `icon-m-*`: every line 2 px per pixel ratio wide at the size
/// shown (at ratio 1: settings, message menu `Theme.iconSizeMedium`, 64; About `iconSizeExtraLarge`, 128).
#[test]
fn own_icons_draw_their_lines_as_wide_as_the_theme_does() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut checked = 0;
    let mut files = Vec::new();
    for dir in ["qml/art/settings", "qml/art/menu"] {
        files.extend(
            fs::read_dir(root.join(dir))
                .unwrap_or_else(|error| panic!("read {dir}: {error}"))
                .map(|entry| entry.expect("read a directory entry").path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "svg")),
        );
    }
    files.sort();
    let mut icons: Vec<_> = files.into_iter().map(|file| (file, 64.0)).collect();
    icons.push((root.join("qml/art/video-call.svg"), 64.0));
    icons.push((root.join("qml/art/piirit.svg"), 128.0));
    for (file, shown) in icons {
        let text = fs::read_to_string(&file).expect("read an icon");
        let name = file.display();
        let view_box = text
            .split("viewBox=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_else(|| panic!("{name} has no viewBox"));
        let units: f64 = view_box
            .split_whitespace()
            .nth(2)
            .and_then(|width| width.parse().ok())
            .unwrap_or_else(|| panic!("{name}'s viewBox has no width"));
        let widths: Vec<f64> = text
            .split("stroke-width=\"")
            .skip(1)
            .map(|rest| {
                rest.split('"')
                    .next()
                    .and_then(|width| width.parse().ok())
                    .unwrap_or_else(|| panic!("{name} has a stroke-width that is no number"))
            })
            .collect();
        assert!(!widths.is_empty(), "{name} sets no stroke-width");
        for width in widths {
            let pixels = width / units * shown;
            assert!(
                (pixels - 2.0).abs() < 0.01,
                "{name} draws a line {pixels} px wide at {shown} px, not 2 as the theme's"
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 21, "not every own icon was checked");
}

/// Theme's `icon-m-video` is solid among outlines: own drawing (`Icons.videoCall`) instead.
#[test]
fn the_video_call_icon_is_the_outlined_one() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scripts = fs::read_dir(root.join("qml/js"))
        .expect("read qml/js")
        .map(|entry| entry.expect("read a directory entry").path());
    let solid: Vec<_> = qml_files()
        .into_iter()
        .chain(scripts)
        .filter(|file| {
            let text = fs::read_to_string(file).expect("read qml");
            text.contains("\"icon-m-video") || text.contains("/icon-m-video")
        })
        .collect();
    assert!(solid.is_empty(), "solid video call icon in {solid:?}");
}

/// Own cover icons as bold as the platform's `icon-cover-*` (filled shapes, rings ~5 px at 32)
/// at `Theme.iconSizeSmall` (32 at ratio 1): square, any line at least 4 px there, second
/// tone 0.4 as platform's.
#[test]
fn own_cover_icons_are_as_bold_as_the_theme_draws_them() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<_> = fs::read_dir(root.join("icons/cover"))
        .expect("read icons/cover")
        .map(|entry| entry.expect("read a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "svg"))
        .collect();
    files.sort();
    for file in &files {
        let text = fs::read_to_string(file).expect("read an icon");
        let name = file.display();
        let view_box: Vec<f64> = text
            .split("viewBox=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_else(|| panic!("{name} has no viewBox"))
            .split_whitespace()
            .map(|number| number.parse().expect("a viewBox number"))
            .collect();
        assert!(
            view_box.len() == 4 && (view_box[2] - view_box[3]).abs() < f64::EPSILON,
            "{name} is not square: {view_box:?}"
        );
        for rest in text.split("stroke-width=\"").skip(1) {
            let width: f64 = rest
                .split('"')
                .next()
                .and_then(|width| width.parse().ok())
                .unwrap_or_else(|| panic!("{name} has a stroke-width that is no number"));
            let pixels = width / view_box[2] * 32.0;
            assert!(
                pixels >= 4.0 - 0.01,
                "{name} draws a line {pixels} px wide at 32 px, thinner than the platform's"
            );
        }
        for tone in text.split("opacity=\"").skip(1) {
            assert!(
                tone.starts_with("0.4\""),
                "{name} has a tone other than the platform's second one (0.4)"
            );
        }
    }
    assert_eq!(files.len(), 16, "not every own cover icon was checked");
}
