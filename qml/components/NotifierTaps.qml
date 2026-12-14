import QtQuick 2.0
import Nemo.DBus 2.0

/*
 * Notification taps land here (Notifier.qml's remote action names it). Sailjail lets app own
 * OrganizationName.ApplicationName from desktop file, `piirit.piirit`. One per app, window's:
 * second adaptor at "/" fails, its teardown unregisters "/" and name (CallCenter's taps too).
 */
DBusAdaptor {
    id: taps

    /// Tapped: chat to open, in profile `accountId` (0: older notification, names none).
    signal chatRequested(int accountId, int chatId)

    service: "piirit.piirit"
    path: "/"
    iface: "piirit.piirit"
    xml: "  <interface name=\"piirit.piirit\">\n" +
         "    <method name=\"openChat\">\n" +
         "      <arg name=\"accountId\" type=\"i\" direction=\"in\"/>\n" +
         "      <arg name=\"chatId\" type=\"i\" direction=\"in\"/>\n" +
         "    </method>\n" +
         "    <method name=\"showChat\">\n" +
         "      <arg name=\"chatId\" type=\"i\" direction=\"in\"/>\n" +
         "    </method>\n" +
         "  </interface>\n"

    /// Tap's call. Ids are notification's own arguments: survive app restart.
    function openChat(accountId, chatId) {
        taps.chatRequested(accountId, chatId)
    }

    /// Older versions' notifications name no profile; lipstick keeps them over update.
    function showChat(chatId) {
        taps.chatRequested(0, chatId)
    }
}
