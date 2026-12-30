.pragma library

// Home screen's side: what it holds outlives the objects that put it there.
var lastId = 0
// id -> what was published.
var shown = {}
// Every live Notification: each hears of a closing, as over D-Bus.
var objects = []

var kept = ["appName", "appIcon", "icon", "summary", "body", "previewSummary", "previewBody",
            "category", "urgency", "itemCount", "timestamp", "remoteActions"]

function show(note) {
    if (note.replacesId === 0) {
        lastId += 1
        note.replacesId = lastId
    }
    var values = { hints: JSON.parse(JSON.stringify(note.hints)) }
    kept.forEach(function (name) { values[name] = note[name] })
    shown[note.replacesId] = values
}

function takeDown(id, reason) {
    delete shown[id]
    objects.forEach(function (note) {
        if (note.replacesId === id) {
            note.isPublished = false
            note.closed(reason)
            note.replacesId = 0
        }
    })
}

// Real one: this app's notifications, fresh objects.
function list(component) {
    return Object.keys(shown).map(function (id) {
        var note = component.createObject(null)
        note.replacesId = parseInt(id, 10)
        note.isPublished = true
        for (var name in shown[id]) {
            note[name] = shown[id][name]
        }
        return note
    })
}
