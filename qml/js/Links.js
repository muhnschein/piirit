// Addresses of links in messages.
.pragma library

/// Invite by its form, core's (`https://i.delta.chat/#…`, lower case only); core says what it is.
/// Site without invite is a web page.
function isInvite(address) {
    return /^https:\/\/i\.delta\.chat\/?#./.test(address)
}
