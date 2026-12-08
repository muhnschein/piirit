pragma Singleton
import QtQuick 2.0

// Test-only, not in real Nemo.DBus: session bus as adaptors leave it. `names`: service ->
// true; `objects`: path -> adaptor. Tests read it to tap as lipstick does. `claims`: each name
// taken, with paths already there then ("name with /a,/b").
QtObject {
    property var names: ({})
    property var objects: ({})
    property var claims: []
}
