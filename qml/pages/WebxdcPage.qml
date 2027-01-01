import QtQuick 2.0
import Sailfish.Silica 1.0
import Sailfish.WebView 1.0
import "../components"
import "../js/Errors.js" as Errors
import "../js/Links.js" as Links
import Piirit 1.0

/*
 * Running webxdc app: zip files served via core on loopback, API injected
 * (`webxdc_host.rs`). Pushed by URL: `Sailfish.WebView` resolves only where engine
 * installed. Leaving destroys the serving object, closing the socket.
 */
Page {
    id: page

    // Core move held until page on screen; a call page may cover it (PendingNavigation.qml).
    PendingNavigation {
        id: navigation
        stack: pageStack
        ready: page.status === PageStatus.Active
    }

    WebScale {}

    WebTouchEnd {
        host: page
        web: view
    }

    property int accountId
    property int messageId

    /// App's name from the row, until core answers.
    property string appName: ""

    /// Heading instead of app's name, and line under it (map: chat's name, "Map").
    property string heading: ""
    property string subheading: ""

    /// Appended to app's address, e.g. map's `?poi=…`.
    property string query: ""

    /// Frame script took WebRTC from view (`webxdc/guard.js`); app loads only after.
    property bool guarded: false
    /// Guard said a window kept WebRTC, or never answered: app unloaded for good.
    property bool blocked: false
    /// Engine took view: messages to frame scripts arrive from now, dropped before.
    property bool viewReady: false

    /// Where view goes: app's address plus `query`; empty until host answers and guard is in.
    /// Blocked: `about:blank`, engine ignores empty url and would keep app running.
    readonly property string address: page.blocked ? "about:blank"
                                      : app.url.length > 0 && page.guarded
                                        ? app.url + page.query : ""

    property string errorMessage: ""

    /// App drew once; later loads bring no spinner.
    property bool drew: false
    /// App on screen. Not: failure is why, and stays (error text at bottom goes in seconds).
    readonly property bool appShown: page.drew && !page.blocked

    /// Served `acc<A>-msg<M>.localhost:port`, which app may not leave.
    function authorityOf(where) {
        var at = ("" + where).indexOf("//")
        if (at < 0) {
            return ""
        }
        var rest = ("" + where).substring(at + 2)
        var slash = rest.indexOf("/")
        return slash < 0 ? rest : rest.substring(0, slash)
    }

    /// Put view back if app navigates off-host (policy blocks network, but page could reach
    /// open web under app's name). Address only: else engine's `about:blank`/`about:neterror`
    /// get replaced by blank.
    function keepInside() {
        var here = page.authorityOf(view.url)
        var ours = page.authorityOf(app.url)
        if (ours.length === 0 || here.length === 0 || here === ours) {
            return
        }
        view.stop()
        // App broke the binding; restore binding, not a fixed address: close still empties view.
        view.url = Qt.binding(function () { return page.address })
    }

    InviteFollower {
        id: invites
        accountId: page.accountId
        stack: pageStack
        ready: page.status === PageStatus.Active
        onFailed: page.errorMessage = message
    }

    /// Link to outside, tapped in app (`webxdc/links.js`): address shown first, opened in browser
    /// on accept; invite as from a message. Not while another page is over app or on its way.
    function follow(url) {
        if (page.status !== PageStatus.Active || page.blocked) {
            return
        }
        if (Links.isInvite(url)) {
            page.errorMessage = ""
            invites.ask(url)
        } else {
            pageStack.push(Qt.resolvedUrl("OpenLinkDialog.qml"), { url: url, fromApp: true })
        }
    }

    // Live games: connections to other phones end a minute after Piirit leaves the screen (not at
    // once: each return is told to chat by a hidden message), come back with it.
    property bool inFront: Qt.application.state === Qt.ApplicationActive
    onInFrontChanged: {
        if (page.inFront) {
            page.away = false
        }
    }
    property bool away: false
    onAwayChanged: app.set_away(page.away)
    Timer {
        objectName: "awayWait"
        interval: 60000
        running: !page.inFront
        onTriggered: page.away = true
    }

    WebxdcApp {
        id: app
        objectName: "app"
        account_id: page.accountId
        message_id: page.messageId
        onError: page.errorMessage = message
        // Served from now: may have taken longer than reader stayed.
        onUrl_changed: app.set_away(page.away)
        // Message deleted (any device): nothing to run.
        onGone: navigation.pop()
        // Handed-over file kept, not sent to a chat (see `offer`).
        onHanded_over: page.offer(file_path, text)
        //: Shown over a webxdc app, a small app sent in a chat, when something the user did in it
        //: did not reach the chat.
        onNot_sent: page.errorMessage = qsTr("The app could not send your last change.")
    }

    /// Save app's file unasked (its button is a download) via AttachmentSaver, with notice.
    /// Text alone goes to clipboard, with notice: never dropped.
    function offer(filePath, text) {
        if (filePath.length === 0) {
            if (text.length > 0) {
                Clipboard.text = text
                notice.text = qsTr("Copied to clipboard")
                notice.show()
            }
            return
        }
        handoverSaver.handedOver = handoverSaver.handedOver.concat([filePath])
        handoverSaver.keep(page.urlOf(filePath), "")
    }

    /// Path as URL, encoded per segment: "#" or "%" in name would misdirect.
    function urlOf(filePath) {
        return Qt.resolvedUrl("file://" + filePath.split("/")
                                                  .map(encodeURIComponent)
                                                  .join("/"))
    }

    // Same copy and folder as conversation attachments.
    AttachmentSaver {
        id: handoverSaver
        objectName: "handoverSaver"
        /// Cache copies awaiting save, oldest first (off-thread copy answers in order).
        /// Dropped once saved or failed: no retry, no leftovers.
        property var handedOver: []
        onSaved: {
            notice.text = handoverSaver.savedText
            notice.show()
            handoverSaver.forget()
        }
        onError: {
            page.errorMessage = message
            handoverSaver.forget()
        }
        function forget() {
            var waiting = handoverSaver.handedOver
            if (waiting.length > 0) {
                app.discard(waiting[0])
                handoverSaver.handedOver = waiting.slice(1)
            }
        }
    }

    Connections {
        target: core
        onCore_event: app.handle_event(context_id, kind, payload_json)
        // Core not up: nothing to serve yet; wait, as chat list does.
        onStatus_changed: page.run()
    }

    function run() {
        if (core.status === "ready") {
            // Core back: tried anew.
            if (!page.blocked) {
                page.errorMessage = ""
            }
            app.reload()
            app.start()
        }
    }

    // Guard before address: view loads nothing until frame script reports. Second frame script
    // clears deleted apps' storage (`qml/webxdc/sweep.js`). Here: view's `Component.onCompleted`
    // would replace WebView.qml's.
    Component.onCompleted: {
        view.addMessageListener("piirit:guarded")
        view.addMessageListener("piirit:unguarded")
        view.addMessageListener("piirit:cleared")
        view.addMessageListener("piirit:link")
        view.loadFrameScript(Qt.resolvedUrl("../webxdc/guard.js"))
        view.loadFrameScript(Qt.resolvedUrl("../webxdc/sweep.js"))
        view.loadFrameScript(Qt.resolvedUrl("../webxdc/links.js"))
        // View already taken (page built late): asked here; else dropped, asked on init.
        view.sendAsyncMessage("piirit:guard", {})
        page.run()
    }

    function block() {
        page.blocked = true
        //: Shown instead of a webxdc app that Piirit could not cut off from the internet.
        page.errorMessage = qsTr("Piirit could not block this app's internet access.")
    }

    // Answer comes in milliseconds; none: script failed in engine. One-shot, not a spinner forever.
    Timer {
        id: guardWait
        objectName: "guardWait"
        interval: 10000
        running: page.viewReady && !page.guarded && !page.blocked
        onTriggered: page.block()
    }

    /// Asked once per page.
    property bool swept: false

    /// Deleted apps' hosts come with app's address; engine clears them. Unsent or failed: kept
    /// by shim, asked again next open.
    function sweep() {
        if (!page.viewReady || page.swept || app.url.length === 0) {
            return
        }
        page.swept = true
        var hosts = app.stale_hosts.length > 0 ? JSON.parse(app.stale_hosts) : []
        if (hosts.length > 0) {
            view.sendAsyncMessage("piirit:clear", { "hosts": hosts })
        }
    }

    Connections {
        target: app
        onUrl_changed: page.sweep()
    }

    // Connections: listens beside WebView.qml's handler.
    Connections {
        target: view
        onViewInitialized: {
            page.viewReady = true
            view.sendAsyncMessage("piirit:guard", {})
            page.sweep()
        }
        onRecvAsyncMessage: {
            if (message === "piirit:guarded") {
                page.guarded = true
            } else if (message === "piirit:unguarded") {
                // Window kept WebRTC: app goes, reader told.
                page.block()
            } else if (message === "piirit:cleared" && data && data.failed === 0) {
                app.forget(data.host)
            } else if (message === "piirit:link" && data) {
                page.follow(data.url)
            }
        }
    }

    // Leaving (destruction: pop or replace) stops app; covering doesn't. Not `Deactivating`:
    // `sendToChat` picker over app would kill host mid-request.
    Component.onDestruction: app.stop()

    // Not PageHeader: can't draw app's name as plain text. No pulley: SilicaFlickable takes
    // app's drags. `source_code_url` on shim (docs/PROJECT.md).
    ConversationHeader {
        id: header
        objectName: "webxdcHeader"
        portrait: page.orientation === Orientation.Portrait
        title: page.heading.length > 0 ? page.heading
               : app.name.length > 0 ? app.name : page.appName
        subtitle: page.subheading
    }

    // Empty until host gives address. `active` left to WebView.qml (page status, focus):
    // overriding left grey, never-activated view. Address only as binding: assigned drew grey.
    WebView {
        id: view
        objectName: "webxdcView"
        anchors {
            top: header.bottom
            left: parent.left
            right: parent.right
            bottom: errorBanner.top
        }
        // Blank page paints white, reason over it does not show.
        opacity: page.blocked ? 0 : 1
        url: page.address
        onUrlChanged: page.keepInside()
        onLoadedChanged: {
            if (view.loaded) {
                page.drew = true
            }
        }
    }

    BusyIndicator {
        objectName: "webxdcBusy"
        anchors.centerIn: view
        size: BusyIndicatorSize.Large
        running: !page.appShown && page.errorMessage.length === 0
    }

    // Shown until app draws, with reason if it never does.
    Label {
        objectName: "webxdcWaiting"
        anchors {
            top: parent.verticalCenter
            topMargin: Theme.paddingLarge
            left: parent.left
            leftMargin: Theme.horizontalPageMargin
            right: parent.right
            rightMargin: Theme.horizontalPageMargin
        }
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        visible: !page.appShown
        font.pixelSize: Theme.fontSizeExtraSmall
        color: Theme.secondaryColor
        textFormat: Text.PlainText
        //: Shown while a webxdc app is being made ready to run.
        text: page.errorMessage.length > 0 ? Errors.words(page.errorMessage)
                                           : qsTr("Starting the app")
    }

    // Stateless notice: file copied out, or text on clipboard.
    Notice {
        id: notice
        objectName: "notice"
        duration: Notice.Short
        // Drawn over window: clear of error text.
        verticalOffset: -errorBanner.height
    }

    Banner {
        id: errorBanner
        objectName: "errorBanner"
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        text: page.appShown ? page.errorMessage : ""
        onDismissed: page.errorMessage = ""
    }
}
