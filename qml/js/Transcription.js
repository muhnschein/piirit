// Auto-transcribe choices, words shared by setup dialog, settings page, transcription page;
// offer to read a voice message in given languages, by bubble and row menus.
// No `.pragma library`: qsTr() needs importing file's context.

/// Choice's name: 0 never, 1 while charging, 2 always.
function modeName(mode) {
    if (mode === 1) {
        //: Auto-transcribe voice messages: only while the phone is on its charger.
        return qsTr("While charging")
    }
    if (mode === 2) {
        //: Auto-transcribe voice messages: as soon as they have downloaded.
        return qsTr("Always")
    }
    //: Auto-transcribe voice messages: never, only by a tap on the message.
    return qsTr("Never")
}

/// One sentence under choice.
function modeDescription(mode) {
    if (mode === 1) {
        return qsTr("New voice messages are transcribed while the phone is charging.") + " "
               + qsTr("The battery level must be at least 50%.")
    }
    if (mode === 2) {
        // One sentence per string (docs/PROJECT.md).
        return qsTr("New voice messages are transcribed once they have downloaded.") + " "
               + qsTr("This uses battery.")
    }
    return qsTr("Tap Transcribe on a voice message to turn it into text.")
}

/// Offer to transcribe a voice message in languages of these own names.
function transcribeIn(names) {
    if (names.length > 2) {
        //: Button and menu entry on a voice message, when three or more languages are
        //: selected: it is transcribed as spoken in one of them.
        return qsTr("Transcribe in a selected language")
    }
    //: Button and menu entry on a voice message. %1 is a language's own name, such as
    //: "Svenska", or two of them: "Svenska, English".
    return qsTr("Transcribe in %1").arg(names.join(", "))
}
