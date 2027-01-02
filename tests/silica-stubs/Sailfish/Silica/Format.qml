pragma Singleton
import QtQuick 2.0
import "."

// Silica Format: C++ singleton. `TimeValue` follows phone's clock setting, read from dconf
// `/sailfish/i18n/lc_timeformat24h`; here a property tests set.
QtObject {
    property string lc_timeformat24h: "24"

    function formatDate(date, type) {
        if (type === Formatter.DateMedium) {
            return Qt.formatDate(date, "d MMM yyyy")
        }
        if (type === Formatter.DateMediumWithoutYear) {
            return Qt.formatDate(date, "d MMM")
        }
        if (type !== Formatter.TimeValue) {
            throw new Error("Format stub: no such type")
        }
        return Qt.formatTime(date, lc_timeformat24h === "12" ? "h:mm AP" : "hh:mm")
    }
}
