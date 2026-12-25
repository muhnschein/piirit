// Inline code in messages.
.pragma library

/// Shim's `<tt>`, a tag StyledText skips, in `color`: it has no inline monospace. Every other
/// `<` in `styled` that is not our tag is escaped.
function coloured(styled, color) {
    return styled.replace(/<tt>/g, "<font color=\"" + color + "\">")
                 .replace(/<\/tt>/g, "</font>")
}
