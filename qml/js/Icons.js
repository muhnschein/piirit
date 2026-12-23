.pragma library

/// `image://` source for `icon` in `tint`: theme's `icon-*`, or URL of own drawing
/// (red strokes on black, src/pictures.rs).
function source(icon, tint) {
    if (("" + icon).indexOf("icon-") === 0) {
        return "image://theme/" + icon + "?" + tint
    }
    var ink = encodeURIComponent("" + tint)
    return "image://piirit/ink?file=" + encodeURIComponent("" + icon)
           + "&ink=" + ink + "&lit=" + ink + "&inkStrength=1&litStrength=1"
}
