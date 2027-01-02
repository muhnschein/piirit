// Closing a deleted chat's pages. Library: one shared copy, no page state.
.pragma library

/// Pop `infoPage` (contact, group) and the pages of its chat under it. Swipe back cuts Silica's
/// countdown short: `infoPage` is off the stack by then (`previousPage` throws), chat's page is not.
/// Contact's page without a chat (`chatId` 0) goes alone.
function leave(stack, infoPage) {
    function goes(page) {
        return page === infoPage || (infoPage.chatId > 0 && page.chatId === infoPage.chatId)
    }
    var top = stack.find(goes)
    if (!top) {
        return
    }
    // To the lowest: pages of no chat may lie between (who reacted, message info).
    var below = null
    for (var page = top; page; page = stack.previousPage(page)) {
        if (goes(page)) {
            below = stack.previousPage(page)
        }
    }
    stack.pop(below)
}
