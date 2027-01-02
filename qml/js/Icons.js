.pragma library

/// Video call, outlined like `icon-m-call`: theme's `icon-m-video` is solid.
var videoCall = Qt.resolvedUrl("../art/video-call.svg")

/// `image://` source for `icon` in `tint`: theme's `icon-*`, or URL of own drawing
/// (red strokes on black, src/pictures.rs: ink takes no alpha, so passed as strength).
function source(icon, tint) {
    if (("" + icon).indexOf("icon-") === 0) {
        return "image://theme/" + icon + "?" + tint
    }
    var ink = encodeURIComponent("" + tint)
    var strength = tint.a === undefined ? 1 : tint.a
    return "image://piirit/ink?file=" + encodeURIComponent("" + icon)
           + "&ink=" + ink + "&lit=" + ink + "&inkStrength=" + strength + "&litStrength=" + strength
}
