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
    // To the lowest: pages of no chat may lie between (who reacted, message info).
    var below = null
    for (var page = top; page; page = stack.previousPage(page)) {
        if (page === infoPage || page.chatId === infoPage.chatId) {
            below = stack.previousPage(page)
        }
    }
    stack.pop(below)
}
