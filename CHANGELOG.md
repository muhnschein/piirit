# Changelog

What each release of Piirit brings, newest first. The heading of an entry
is the version and the day it was cut; the section under it is the text
of the GitHub release, which `scripts/release-notes.sh` cuts out of this
file when the release is made (`.github/workflows/rpm.yml`;
docs/BUILDING.md, "Cutting a release").

## Unreleased

**What's new**

- "Save message" in a message's menu copies it to Saved Messages. Saved messages carry a star, their menu offers "Unsave", and in Saved Messages "Show in chat" opens the original ([#358](https://github.com/muhnschein/piirit/pull/358)).
- **Pinned messages:** pin or unpin a message for everyone from its menu. A bar at the top of the chat shows the pinned message, and a tap on it jumps there ([#360](https://github.com/muhnschein/piirit/pull/360)).
- Send a contact: the "+" beside the message field has a contact button. Pick one of your contacts and it is attached as a contact card, which Delta Chat shows with a button to start a chat. A contact's page offers the same as "Share" in its pulley menu ([#362](https://github.com/muhnschein/piirit/pull/362)).

**Other changes**

- After a call, Piirit no longer keeps the phone's sound engine running in the background, which happened after many calls and used 3 to 5% of a processor, on some phones for hours ([#386](https://github.com/muhnschein/piirit/issues/386)).
- Sharing to Piirit from the Gallery or another app now works when Piirit is closed: it starts and asks which chat, instead of the share failing ([#373](https://github.com/muhnschein/piirit/issues/373)).
- A picture on the memory card can now be shared to Piirit and attached in a chat, instead of ending in an error. Piirit asks once more for its permissions after the update, to add memory cards and USB sticks ([#372](https://github.com/muhnschein/piirit/issues/372)).
- A message notification shows the chat's picture, round as in Piirit, beside the text when the banner is opened and in the Events view, unless notifications are set to say only that a message arrived ([#380](https://github.com/muhnschein/piirit/issues/380)).
- The quick action icons on Piirit's cover match the stock apps: search, photo, the microphone in a call and the star, person and speech bubble chat icons are the system's own, and the rest are redrawn in the same bold style ([#379](https://github.com/muhnschein/piirit/issues/379)).
- Picking a webxdc app with "From the phone" now goes straight back to the chat instead of leaving the app store page on top ([#324](https://github.com/muhnschein/piirit/issues/324), [#375](https://github.com/muhnschein/piirit/issues/375)).
- A picture Piirit can't show, because it is damaged or in a format the phone can't read, now shows its file name and size, and a tap opens it in another app, instead of an empty box ([#377](https://github.com/muhnschein/piirit/pull/377)).
- Videos recorded with the phone upright or upside down now play the right way up on phones with a mainline kernel, such as the MEDION E4504, instead of lying on their side ([#365](https://github.com/muhnschein/piirit/pull/365)).
- A video recorded in Piirit is written as MP4 (H.264, AAC), as its name says; on some phones it was a Matroska file named `.mp4`. It is recorded at most 1280 pixels on its long side (640 when media quality is set to use less data) instead of the camera's largest size, up to 4K on some phones. A recording that still holds another format gets that format's name ([#359](https://github.com/muhnschein/piirit/pull/359)).
- The QR scanner is usable again after an invite link was refused, and says "Camera unavailable." when the camera does not start ([#359](https://github.com/muhnschein/piirit/pull/359)).
- A video that has played to its end shows its still frame again instead of a black picture ([#359](https://github.com/muhnschein/piirit/pull/359)).
- In a call, the camera switch is greyed out for the rest of the call when the camera does not start. The camera page says in Piirit's own words when a recording fails ([#359](https://github.com/muhnschein/piirit/pull/359)).
- Unsent text is no longer missing from the message field when a chat is reopened right after leaving it while Piirit is busy ([#361](https://github.com/muhnschein/piirit/pull/361)).
- Piirit gives back the memory it used for turning voice messages into text. About 100 MB stayed taken until it was closed ([#387](https://github.com/muhnschein/piirit/issues/387)).

## 2.4.0 — 2026-11-27

**What's new**

- **PDFs and office documents show their first page**, in the chat and in a chat's Files. Files opened in another app arrive there under their real name ([#320](https://github.com/muhnschein/piirit/pull/320)).
- **Calls:** less delay ([#321](https://github.com/muhnschein/piirit/pull/321)), voice calls stay on the earpiece instead of switching to the loudspeaker, and the cover shows the caller and the call's time in the middle ([#343](https://github.com/muhnschein/piirit/pull/343)).
- **Voice messages as text:** the ones you send are transcribed too ([#339](https://github.com/muhnschein/piirit/pull/339)), without the "Transcribed on this phone" line ([#340](https://github.com/muhnschein/piirit/pull/340)), and "While charging" waits until the battery is at least 50% charged ([#345](https://github.com/muhnschein/piirit/pull/345)).

**Other changes**

- Pictures and videos shared from the viewer reach the app picked in the share menu ([#333](https://github.com/muhnschein/piirit/pull/333)).
- The screen stays on while a video plays ([#318](https://github.com/muhnschein/piirit/pull/318)).
- Channels offer only the five reactions that work there ([#317](https://github.com/muhnschein/piirit/pull/317)).
- Voice messages no longer offer "Open", which failed ([#319](https://github.com/muhnschein/piirit/pull/319)).
- New relay to pick: delta.firx.org (Denmark) ([#322](https://github.com/muhnschein/piirit/pull/322)).
- Settings rows have more room, and Piirit's own icons are drawn as thin as the system's ([#346](https://github.com/muhnschein/piirit/pull/346)).

## 2.3.0 — 2026-11-11

**What's new**

- **Voice messages as text (experimental):** transcribed on the phone itself, in 13 languages ([#286](https://github.com/muhnschein/piirit/pull/286)). The text shows under the message, in the chat list ([#290](https://github.com/muhnschein/piirit/pull/290)), in notifications ([#291](https://github.com/muhnschein/piirit/pull/291)), and search finds it ([#289](https://github.com/muhnschein/piirit/pull/289)).
- **Share your location (experimental):** once or live for up to 24 hours, with a map per chat and one for all chats ([#259](https://github.com/muhnschein/piirit/pull/259)).
- **Channels:** join one by QR code or invite link, or make your own ([#211](https://github.com/muhnschein/piirit/pull/211)).
- **Settings, one page per topic:** Messages, Notifications, Privacy and security, Quick actions, Experimental, and a new About page ([#305](https://github.com/muhnschein/piirit/pull/305)).
- **Contact and group pages anew:** picture beside the name, members as one row with a searchable list, and a new Encryption info page ([#303](https://github.com/muhnschein/piirit/pull/303)), chats in common ([#209](https://github.com/muhnschein/piirit/pull/209)), shared header band ([#310](https://github.com/muhnschein/piirit/pull/310)).
- **Notifications per chat:** turn them off for 1 hour up to 7 days or for good ([#210](https://github.com/muhnschein/piirit/pull/210)), now a page with the time left shown ([#303](https://github.com/muhnschein/piirit/pull/303)).
- **Chat list filters:** Chats and Channels buttons beside Unread ([#293](https://github.com/muhnschein/piirit/pull/293)), and Archived, moved there from the pull-down menu ([#311](https://github.com/muhnschein/piirit/pull/311)).
- **Replies:** a tap on a quote jumps to the quoted message, even in another chat ([#208](https://github.com/muhnschein/piirit/pull/208)).

**Other changes**

- Emoji are sharp at every size ([#220](https://github.com/muhnschein/piirit/pull/220)), show as pictures in names ([#216](https://github.com/muhnschein/piirit/pull/216)), have room beside words ([#267](https://github.com/muhnschein/piirit/pull/267)), and a message of up to five emoji shows them big ([#213](https://github.com/muhnschein/piirit/pull/213)).
- Avatars: an emoji at the start of a chat name is its picture ([#252](https://github.com/muhnschein/piirit/pull/252)), big pictures size their letter properly ([#263](https://github.com/muhnschein/piirit/pull/263)), a profile without a picture keeps its own colour ([#260](https://github.com/muhnschein/piirit/pull/260)).
- Search results show the searched text in bold ([#215](https://github.com/muhnschein/piirit/pull/215)).
- Optional profile picture and name in the chat list's corner ([#308](https://github.com/muhnschein/piirit/pull/308)). The Search button shrinks to its icon when space is tight ([#306](https://github.com/muhnschein/piirit/pull/306)).
- New ([#211](https://github.com/muhnschein/piirit/pull/211)) and Add profile ([#224](https://github.com/muhnschein/piirit/pull/224)): one dialog to pick what to create.
- Faster: opening long chats, scrolling, big groups, the emoji picker, the camera, and catching up after being offline ([#284](https://github.com/muhnschein/piirit/pull/284)).
- Piirit notices when the Delta Chat core stops and restarts it ([#300](https://github.com/muhnschein/piirit/pull/300)).
- Fixes: notification taps doing nothing after switching profiles and a double photo on a second shutter tap ([#284](https://github.com/muhnschein/piirit/pull/284)), blank chat on return ([#217](https://github.com/muhnschein/piirit/pull/217)), "Delete messages from device" resetting to Never ([#200](https://github.com/muhnschein/piirit/pull/200)), people missing from the cover ([#272](https://github.com/muhnschein/piirit/pull/272)), a setting changed twice quickly keeping the first choice ([#232](https://github.com/muhnschein/piirit/pull/232)), "No chats yet" flashing when Unread is turned off ([#230](https://github.com/muhnschein/piirit/pull/230)), swiping back reopening a finished backup page ([#207](https://github.com/muhnschein/piirit/pull/207)), the Mentions setting's description ([#218](https://github.com/muhnschein/piirit/pull/218)).
- Delta Chat core (deltachat-rpc-server) 2.69.0, was 2.65.0 ([#258](https://github.com/muhnschein/piirit/pull/258), [#292](https://github.com/muhnschein/piirit/pull/292), [#307](https://github.com/muhnschein/piirit/pull/307)).

## 2.2.0 — 2026-10-23

- **Swipe through a chat's pictures and videos**, in the style of Jolla's Gallery. A tap on a picture or video, in a chat or in a contact's or group's Gallery, opens it full screen; swipe sideways for the next one, through every picture, GIF and video of that chat, and swipe up or down to close, or tap the X in the top right. From a chat newer ones are to the right, as they are further down the chat; from the Gallery the order is the grid's, newest first. The top line says who sent it and the day; at the bottom Share hands it to another app and Save to device copies it to Downloads. A tap fades all of that away and another brings it back. A video waits for its play button and goes full screen once it plays, with a seek bar under it when the controls are up; a double tap skips 10 seconds on, and swiping away stops it. A double tap or a pinch zooms a picture in, a drag then pans it, and a tap zooms it out again. The viewer turns with the phone, so landscape pictures and videos fill the screen. Pictures and videos not downloaded yet are there too: their slide says what their message says (such as "Image – 2.4 MiB") and has a Download button, and once downloaded the picture takes the slide's place. In the Gallery grid they show the download arrow and their size.
- **Contact requests stand out.** A chat from someone you haven't written to carries a "Request" tag in the chat list. Opening it shows the messages with Accept and Block where the message field would be, or Accept and Delete for a group you were added to; accepting brings the field back, and blocking asks first. Reading a request sends no read receipt.
- **Photo and video quick actions.** The cover's quick actions can open the camera for a photo, a video, a selfie or a selfie video; once it is taken, pick the chat to send it to. The chat opens with it ready for a caption, or, with "Send right away" turned on for that action, it goes as soon as the chat is picked. Turning that on asks first, since a chat tapped by mistake gets it too, and it is off again whenever the action is chosen anew. The choice of action is Silica's own drop-down again, which lists the kinds on a page of their own.
- **A camera like the system's.** The in-app camera now has the system camera's layout and controls: pinch to zoom, a ring per back camera on phones with more than one (labelled 1.0, 0.5 and so on, as in the system camera), front/back switch, flash and self-timer, white balance, exposure, grid, and a focus ring where you tap. It turns to landscape with the phone.
- The QR scanner can zoom with a pinch and light the torch, which sits beside the invite link button.
- Bundles deltachat-rpc-server 2.65.0 (was 2.62.0). When someone unpins a message from another Delta Chat app, the chat now shows a line saying so, as it already did for pinning; that line makes no notification and doesn't move the chat up the list.
- Enter in the chat search closes the keyboard and keeps the search.
- A tap on a contact's or a group's picture shows it full screen. A group's picture is changed from the pull-down menu.
- **Smaller videos.** A picked video close to the relay's recommended size is made smaller as soon as it is picked, with progress on the attachment bar, and sent when you send it; with media quality set to worse, every picked video is. The bar says how much smaller it went, such as 50 MB → 6 MB, and the size warning weighs the smaller video, saying so when even that is too big. Stopping it, or a result that came out no smaller, sends the video as it was picked.
- **Voice calls are no longer experimental**: on for everybody, no switch to turn them on. Settings → Notifications → Calls still decides whether a call rings.
- A ringing call plays the ringtone rather than a short beep, and other apps' music pauses as soon as it rings, as it does for a phone call. It plays on again if you don't answer.
- A call that rings while the screen is off takes the lock screen away, so the call screen stays up.
- A call declined just as the last call's screen was closing still says so.
- **Video calls.** Call with the camera on from a contact's Calls page, or switch it on in any call; their picture fills the screen and yours sits in the top right corner. The button on your picture turns the camera, a tap puts the lines and switches away, and a spinner shows while a picture is on its way.
- **Earpiece and loudspeaker.** A voice call is on the earpiece, as a phone call is, and a video call on the loudspeaker; the switch on the call screen goes between the two, with your microphone off for about a second while it does. The volume keys set the call's volume, as they do in a phone call. A headset or a Bluetooth device takes the sound by itself. Nothing stays behind: should the app close or crash mid-call, the phone's sound goes back to where it was.
- **The cover shows a call** while one is up: who, with their picture behind, how long, whether your microphone is off or your camera paused, and one quick action to switch the microphone off and on.
- Emoji such as ❤ ☺ ⭐ ✅ ✨ ❌ ⚡ ☕ ☀ ✌ in a message are drawn as Twemoji like the rest, rather than in Sailfish's own glyph beside the pictures. Signs such as ©, ™ and arrows are still text. A 👍 picked from the emoji picker is the same reaction as the quick row's.
- A message or a quote that begins with an emoji no longer shows it twice, as its picture and then Sailfish's own glyph.
- Faces on the cover no longer turn into white squares after the app has been in the background.
- **Faster all round.** The chat list moves a chat to its new place rather than being rebuilt, the open chat and its message rows are quicker to build, Markdown and lines full of links are drawn in one pass, and the core's events are filtered and batched. In the background the app stops its cameras, call clocks and webxdc polling, and photos taken, recoded videos and QR images no longer pile up in the cache.
- Making a video smaller uses half the phone's cores at a lower priority, so the rest of the phone stays responsive meanwhile.
- A received video in an unusual MP4 layout no longer hangs the app, and a full message whose HTML has an emoji right after a "<" no longer stays loading. A webxdc app whose page holds certain non-English letters, and an unusual quota report from a relay, no longer make them fail.
- **Reproducible builds.** Each release RPM from this one on rebuilds from its tag to the same file, byte for byte. `scripts/verify-release.sh` checks a release for you (docs/VERIFYING.md).

## 2.1.0 — 2026-10-08

- **Unread filter.** Search and Unread pills at the top of the chat list; Unread shows only chats with unread messages.
- **Any emoji as a reaction**, drawn as Twemoji, and emoji in messages too; "Use Twemoji" in Settings turns the pictures off. Faster emoji picker.
- **Onboarding on several relays.** A new profile picks a relay automatically and adds more in the background; choosing one yourself is under Advanced.
- Scanning a relay's QR code offers to add that relay to the profile.
- **Chat descriptions.** Show and edit the description of a group or channel.
- Text the core writes itself is now translated into every language.
- Relay list brought in line with chatmail.at/relays.
- Contacts seen long ago say so.
- Notifications follow their chat: edits update them, deletions take them down.
- Turning on an experimental feature asks first.
- A large attachment gets a warning instead of being refused.
- Chat-list ages keep moving instead of freezing at "now".
- The scanner no longer re-locks its focus every couple of seconds.
- Avatars on the app cover no longer go flat.

## 2.0.0 — 2026-09-25

- Bundles deltachat-rpc-server 2.62.0 (was 2.60.0).
- **Multiple transports per profile.**
- **Second device.** Offer a profile to another device from Piirit.
- **More efficient voice messages.** Now sent as MP3 instead of FLAC: *much* smaller, and checked against attachment size limits.
- **Improved UI for contact blocking**
- Attachments save to `Downloads/Piirit` by default
- Part of a long-form message can be selected and copied
- **Customizable quick actions** for the app cover
- **Voice calls (experimental).** Place, answer and end calls; off by default, turn on in Settings
- "Enter sends the message" setting removed
- Reduced package size
- Manually reviewed English and German strings, removed most menu subtitles, refreshed non-EN/DE translations.

## 1.0.0 — 2026-09-18

The first release.