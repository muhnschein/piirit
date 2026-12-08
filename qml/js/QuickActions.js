// Cover quick actions: cover offers, window does, settings picks; call action drawn alike.
// Library: nothing translated, lists shared (as Relays.js).
.pragma library

/// Kinds Settings stores. Photo/video: chat picked after.
var kinds = ["chat", "search", "qr", "scan", "profiles",
             "photo", "video", "selfie", "selfie-video"]

/// Camera kinds. `mode`: 0 still, 1 video. `front`: front cam.
var captures = {
    "photo": { mode: 0, front: false },
    "video": { mode: 1, front: false },
    "selfie": { mode: 0, front: true },
    "selfie-video": { mode: 1, front: true }
}

/// `kind` starts with camera?
function isCapture(kind) {
    return Object.keys(captures).indexOf(kind) >= 0
}

/// Chat icons, settings order. First = default.
var chatIcons = ["heart", "star", "person", "group", "home", "bubble", "robot", "school",
                 "work", "office", "dog", "cat", "ball"]

/// Call cover icons, fixed. `mic-off` while on, `mic` off.
var callIcons = ["mic", "mic-off"]

/// Sizes render-cover-icons.sh draws at: Silica small icon, scales 1.0-2.0.
var sizes = [32, 40, 48, 56, 64]

/// `side` (left/right) action from Settings; unknown or unread (`undefined`): none.
function read(settings, side) {
    var prefix = side === "right" ? "quickActionRight" : "quickActionLeft"
    var kind = "" + settings[prefix]
    return {
        kind: kinds.indexOf(kind) >= 0 ? kind : "",
        accountId: settings[prefix + "Account"] > 0 ? settings[prefix + "Account"] : 0,
        chatId: settings[prefix + "Chat"] > 0 ? settings[prefix + "Chat"] : 0,
        icon: chatIcons.indexOf("" + settings[prefix + "Icon"]) >= 0
              ? "" + settings[prefix + "Icon"] : chatIcons[0],
        // Only `true` counts. Unread key = no.
        sendNow: settings[prefix + "SendNow"] === true
    }
}

/// Actions chosen: 2 or 1. Unread key = 1.
function count(settings) {
    return settings.quickActionCount === 2 ? 2 : 1
}

/// `read`, but right blanked when one chosen (setup kept).
function shown(settings, side) {
    var action = read(settings, side)
    if (side === "right" && count(settings) < 2) {
        action.kind = ""
    }
    return action
}

/// Icon name: chat's picked icon, else kind (file name).
function iconName(action) {
    return action.kind === "chat" ? action.icon : action.kind
}

/// Icons the platform's cover set has: theme draws them, scaled and inked, as stock apps'.
/// Rest are own (icons/cover). `mic` shown while muted: tap unmutes.
var themeIcons = {
    "search": "icon-cover-search",
    "photo": "icon-cover-camera",
    "star": "icon-cover-favorite",
    "person": "icon-cover-people",
    "bubble": "icon-cover-message",
    "mic": "icon-cover-unmute",
    "mic-off": "icon-cover-mute"
}

/// Stamp on own icon URLs: home screen caches pictures by URL till it restarts, so
/// redrawn icons need a new URL. render-cover-icons.sh sets it: cksum of qml/art/cover.
var drawing = "4125408814"

/// Icon URL: theme's where it has one, else own file under `qmlRoot` (URL of qml/).
function iconSource(name, size, onDark, qmlRoot) {
    if (themeIcons.hasOwnProperty(name)) {
        return "image://theme/" + themeIcons[name]
    }
    return qmlRoot + iconFile(name, size, onDark) + "?" + drawing
}

/// Own icon path rel. to qml/: nearest `size` (home screen draws as-is), white on dark
/// ambience else black.
function iconFile(name, size, onDark) {
    var best = sizes[0]
    for (var i = 1; i < sizes.length; i++) {
        if (Math.abs(sizes[i] - size) < Math.abs(best - size)) {
            best = sizes[i]
        }
    }
    return "art/cover/" + name + "-" + best + "-" + (onDark ? "white" : "black") + ".png"
}

/// Whether `colour` is light. Dark ambience draws light text.
function isLight(colour) {
    return 0.299 * colour.r + 0.587 * colour.g + 0.114 * colour.b > 0.5
}

/// Fade under actions, `from` to `to` (`at` same units), eased as vuo cover; cover grid,
/// previews. Curve = src/pictures.rs face fade. No ShaderEffect: see Avatar.qml.
function fade(at, from, to) {
    if (!(to > from)) {
        return 1
    }
    var sink = Math.max(0, Math.min(1, (to - at) / (to - from)))
    return sink * sink
}
