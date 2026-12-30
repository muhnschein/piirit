// Closing a deleted chat's pages. Library: one shared copy, no page state.
.pragma library

/// Pop `infoPage` (contact, group) and the pages of its chat under it. Swipe back cuts Silica's
/// countdown short: `infoPage` is off the stack by then (`previousPage` throws), chat's page is not.
function leave(stack, infoPage) {
    var top = stack.find(function (page) {
        return page === infoPage || page.chatId === infoPage.chatId
    })
    if (!top) {
        return
    }
    var below = stack.previousPage(top)
    while (below && below.chatId === infoPage.chatId) {
        below = stack.previousPage(below)
    }
    stack.pop(below)
}
