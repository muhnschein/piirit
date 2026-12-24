import QtQuick 2.0

// Silica enum via QML `enum` (host Qt 5.15; device Qt 5.6 never sees stubs).
QtObject {
    enum Mode { ClearItemFocus, ClearPageFocus, KeepFocus }
}
