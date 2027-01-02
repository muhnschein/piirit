import QtQuick 2.0
import QtMultimedia 5.6
import QtSensors 5.0
import Sailfish.Silica 1.0
import Nemo.KeepAlive 1.2
import Piirit 1.0
import "../components"
import "../js/Viewfinder.js" as Viewfinder

/*
 * Camera for picture or video to send; own page like pickers (no camera costs
 * one button). Reports on `picked`; file in captures dir (capture.rs), sending
 * page discards it. Layout and file turn (EXIF, rotation) as jolla-camera;
 * page holds still while recording. UI follows recorder's state (refused
 * record leaves nothing half-armed).
 */
Page {
    id: page

    allowedOrientations: page.recording || page.stopping ? page.orientation
                                                         : Viewfinder.allOrientations
    // Page gone = camera gone, file unwritten. Done: else Silica fades page out, no slide.
    backNavigation: !page.making || page.done

    /// Path of picture or video made.
    signal picked(string path)

    /// 0 still, 1 video: opening mode, then mode stack's.
    property int mode: 0
    /// Opens on front (selfie quick action, QuickActions.js). Read at creation.
    property bool front: false
    /// Closes after reporting. False if caller replaces this page: pop would take
    /// that too (see ChatPickerPage `closeOnPick`).
    property bool closeOnPick: true
    /// Cover quick action would pop page and what it makes; fine once reported.
    readonly property bool pausesQuickActions: page.making && !page.done
    /// Call lets phone's camera go for it (piirit.qml).
    readonly property bool takesCamera: true
    /// Call has let it go (CallCenter.qml).
    readonly property bool cameraFree: typeof appWindow === "undefined"
                                       || appWindow.cameraFree !== false
    onCameraFreeChanged: page.followApp()
    /// Camera not page's: app in background, or call holds it (page about to be covered: as it
    /// slides, see onStatusChanged). Function: a binding lags behind handlers of what it reads.
    function cameraGone() {
        return !page.appActive || (page.status === PageStatus.Active
                                   && pageStack.currentPage === page && !page.cameraFree)
    }
    function startCamera() {
        if (page.cameraFree) {
            camera.start()
        }
    }
    readonly property bool needsQuiet: page.filming && !page.done
    /// Video being recorded: recorder's word.
    readonly property bool recording:
        camera.videoRecorder.recorderState === page.recordingState
    /// Video recording or finishing.
    readonly property bool filming: page.recording || page.stopping
    /// Capture not written yet: leaving or stopping camera loses it.
    readonly property bool making: page.filming || page.taking
    /// App in front. Writable: tests set it.
    property bool appActive: Qt.application.state === Qt.ApplicationActive
    /// Page on screen (Silica keeps it active in background).
    readonly property bool shown: page.status === PageStatus.Active && page.appActive
    /// Recording asked for; no file reported yet.
    property bool videoWanted: false
    /// Recorder asked to stop; file on its way.
    property bool stopping: false
    /// File made while page was covered (call): reported once page is back. Null: none.
    property var held: null
    /// Made and reported; nothing more taken.
    property bool done: false
    /// Still asked for, not yet written: Qt 5.6 `CameraCapture` has no `capturing`.
    property bool taking: false
    /// Picture asked for last, and those given up for a newer one. By path: camerabin answers
    /// for an older one under the newest one's id.
    property string asked: ""
    property var givenUp: []
    /// Seconds counted here: recorder's duration reads 0 on device.
    property int seconds: 0
    property string errorMessage: ""

    /// Recorder enums as values: missing in Qt 5.6 headless stub. See
    /// AttachmentPreview.
    readonly property int recordingState: 1
    readonly property int unavailableStatus: 0
    readonly property int loadingStatus: 2
    readonly property int recordingStatus: 5
    readonly property int finalizingStatus: 7

    /// Cameras per side, device ids, platform order.
    readonly property var backCameras:
        Viewfinder.camerasFacing(QtMultimedia.availableCameras, Viewfinder.backFace)
    readonly property var frontCameras:
        Viewfinder.camerasFacing(QtMultimedia.availableCameras, Viewfinder.frontFace)
    /// Side the camera in use faces.
    readonly property int facing: page.frontCameras.indexOf(camera.deviceId) >= 0
                                  ? Viewfinder.frontFace : Viewfinder.backFace
    /// Last back camera, for return from front.
    property string lastBackCamera: ""
    /// Switch-button target; empty on one-sided phone.
    readonly property string otherCamera:
        Viewfinder.otherSide(QtMultimedia.availableCameras, page.facing, page.lastBackCamera)

    /// Torch in video. Not kept: light left on surprises.
    property bool torch: false
    /// White balance and exposure compensation, this page only.
    property int whiteBalance: Viewfinder.whiteBalanceAuto
    property real exposure: 0

    /// Flash panel options and setting: picture's, or torch for video.
    readonly property var flashModes: Viewfinder.flashModes(page.mode === 1, page.facing)
    readonly property int flash: page.mode === 1
                                 ? (page.torch ? Viewfinder.flashTorch : Viewfinder.flashOff)
                                 : Viewfinder.effectiveFlash(Settings.cameraFlash, false, page.facing)

    /// Self-timer seconds left while running.
    property real countdown: 0
    readonly property bool counting: selfTimer.running

    /// Shutter: ring for picture; red dot starts video, square stops.
    readonly property string shutterIcon:
        page.mode === 0 ? "image://theme/icon-camera-shutter"
                        : page.recording ? "image://theme/icon-camera-video-shutter-off"
                                         : "image://theme/icon-camera-video-shutter-on"

    /// Phone turn clockwise: 0/90/180/270. Page stays put.
    property int pictureRotation: 0

    OrientationSensor {
        id: orientationSensor
        objectName: "orientationSensor"
        active: page.shown && !page.done
        onReadingChanged: page.turnWith(orientationSensor.reading
                                        ? orientationSensor.reading.orientation : 0)
    }

    /// `OrientationReading` values: TopUp 1, TopDown 2, LeftUp 3, RightUp 4.
    /// Face up/down/unknown keep last turn.
    function turnWith(orientation) {
        switch (orientation) {
        case 1: page.pictureRotation = 0; break
        case 2: page.pictureRotation = 180; break
        case 3: page.pictureRotation = 270; break
        case 4: page.pictureRotation = 90; break
        }
    }

    /// Where next capture goes.
    Captures {
        id: captures
        objectName: "captures"
        onError: page.errorMessage = message
    }

    Camera {
        id: camera
        objectName: "camera"
        // Qt starts it once built: before page is on screen, on default device and
        // mode. Off until `start()`.
        cameraState: Camera.UnloadedState
        // Set by `setMode` while stopped: recording asked mid-rebuild never
        // reported.
        captureMode: Camera.CaptureStillImage
        // File's turn: sensor mounting + phone's (front reversed).
        metaData.orientation: page.facing === Viewfinder.frontFace
                              ? (720 + camera.orientation - page.pictureRotation) % 360
                              : (720 + camera.orientation + page.pictureRotation) % 360
        // Continuous; tap focus for a few seconds.
        focus {
            focusMode: focusHold.running ? Camera.FocusAuto : Camera.FocusContinuous
            focusPointMode: focusHold.running ? Camera.FocusPointCustom : Camera.FocusPointAuto
        }
        flash.mode: page.flash
        exposure.exposureCompensation: page.exposure
        imageProcessing.whiteBalanceMode: page.whiteBalance
        // Picked once running (`chooseVideoSize`); -1x-1: camera's own.
        viewfinder.resolution: page.videoPick && page.videoPick.preview ? page.videoPick.preview
                                                                        : Qt.size(-1, -1)
        onCameraStatusChanged: {
            if (camera.cameraStatus === Camera.ActiveStatus) {
                page.chooseVideoSize(captures.video_sizes(camera))
            }
        }

        imageCapture {
            onImageSaved: {
                if (page.givenUp.indexOf(path) < 0) {
                    page.report(path)
                }
            }
            onCaptureFailed: {
                page.taking = false
                page.errorMessage = message
            }
        }

        videoRecorder {
            // Rates: deltachat-android recode ceiling, ~deltachat-ios low preset. No
            // recode later: one chance to fit relay limit.
            videoBitRate: Settings.mediaQuality === 1 ? 500000 : 1500000
            audioBitRate: Settings.mediaQuality === 1 ? 24000 : 64000
            resolution: page.videoPick ? page.videoPick.record : Qt.size(-1, -1)
            // What file's name says.
            audioCodec: Viewfinder.audioCodec
            videoCodec: Viewfinder.videoCodec
            mediaContainer: Viewfinder.mediaContainer
            // First Loaded after stop = file. Location set at record start by
            // backend: says nothing alone.
            onRecorderStatusChanged: page.checkVideo()
            onRecorderStateChanged: {
                // Ended by system (phone call takes camera): as if asked.
                if (page.videoWanted && !page.stopping && !page.done
                        && camera.videoRecorder.recorderState !== page.recordingState) {
                    page.stopRecording()
                }
                page.checkVideo()
            }
            onActualLocationChanged: page.checkVideo()
            // Pipeline refusal shown only here: state stays stopped. Backend's text is
            // English and technical: own words.
            onError: notice.show()
        }
    }

    /// Recording and viewfinder size per lens and quality ("device/quality": {record, preview}).
    property var videoPicks: ({})
    readonly property var videoPick: page.mode === 1
                                     ? page.videoPicks[camera.deviceId + "/" + page.quality]
                                     : undefined
    readonly property int quality: Settings.mediaQuality === 1 ? 1 : 0

    /// Size from `offered` (recording sizes; camera lists them only once running) for lens and
    /// quality not picked yet. Sizes apply at start: camera starts again with them.
    function chooseVideoSize(offered) {
        var key = camera.deviceId + "/" + page.quality
        if (page.mode !== 1 || page.filming || page.videoPicks[key] !== undefined) {
            return
        }
        var record = Viewfinder.videoSize(offered, Viewfinder.videoCap(page.quality))
        if (!record) {
            return
        }
        var preview = Viewfinder.previewFor(camera.supportedViewfinderResolutions(), record)
        var picks = {}
        for (var known in page.videoPicks) {
            picks[known] = page.videoPicks[known]
        }
        picks[key] = {
            record: Qt.size(record.width, record.height),
            preview: preview ? Qt.size(preview.width, preview.height) : null
        }
        page.videoPicks = picks
        restartCamera.restart()
    }

    // Out of status handler: camera not stopped inside its own change.
    Timer {
        id: restartCamera
        interval: 0
        onTriggered: {
            if (page.shown && !page.filming && !page.done) {
                camera.stop()
                camera.start()
            }
        }
    }

    /// Still <-> video switch, camera stopped (as platform camera).
    function setMode(index) {
        if (index === page.mode || page.making || page.done) {
            return
        }
        selfTimer.stop()
        // stop() loads unloaded one.
        if (camera.cameraState === Camera.ActiveState) {
            camera.stop()
        }
        // Picture still out: would end the video.
        page.givenUp = page.givenUp.concat(page.asked)
        page.mode = index
        camera.captureMode = index === 0 ? Camera.CaptureStillImage
                                         : Camera.CaptureVideo
        if (page.shown) {
            page.startCamera()
        }
    }

    /// Other side or back lens; zoom and tap focus reset.
    function useCamera(deviceId) {
        if (deviceId.length === 0 || deviceId === camera.deviceId
                || page.making || page.done) {
            return
        }
        selfTimer.stop()
        focusHold.stop()
        if (page.facing === Viewfinder.backFace && camera.deviceId.length > 0) {
            page.lastBackCamera = camera.deviceId
        }
        if (page.backCameras.indexOf(deviceId) >= 0) {
            page.lastBackCamera = deviceId
        }
        camera.deviceId = deviceId
        camera.digitalZoom = 1
    }

    /// Zoom to `value`, within camera range.
    function zoomTo(value) {
        camera.digitalZoom = Viewfinder.clampZoom(value, camera.maximumDigitalZoom)
        zoomIndicator.show()
    }

    /// Tap focus at `x`, `y` in viewfinder; ring at finger.
    function focusAt(x, y) {
        // Tap in picture terms: viewfinder is turned.
        var local = viewfinder.mapFromItem(frame, x, y)
        var mapped = typeof viewfinder.mapPointToSourceNormalized === "function"
                ? viewfinder.mapPointToSourceNormalized(Qt.point(local.x, local.y)) : null
        var point = Viewfinder.focusPoint(mapped, local.x, local.y,
                                          viewfinder.width, viewfinder.height)
        if (!point) {
            return
        }
        reticle.at = Qt.point(x, y)
        focusHold.restart()
        camera.unlock()
        camera.focus.customFocusPoint = Qt.point(point.x, point.y)
        camera.searchAndLock()
    }

    // Tap focus kept 5 s (platform's), then continuous.
    Timer {
        id: focusHold
        objectName: "focusHold"
        interval: 5000
        onTriggered: camera.unlock()
    }

    /// Shutter: picture, or video start/end. After self-timer; tap while counting
    /// cancels.
    function shutter() {
        if (page.done || page.taking || !page.cameraFree) {
            return
        }
        if (selfTimer.running) {
            selfTimer.stop()
            page.countdown = 0
            return
        }
        if (Settings.cameraTimer > 0 && !page.recording && !page.stopping) {
            page.countdown = Settings.cameraTimer
            selfTimer.restart()
            return
        }
        page.fire()
    }

    /// What shutter does once any wait is over.
    function fire() {
        if (page.done) {
            return
        }
        if (page.mode === 0) {
            var path = captures.new_path("photo", "jpg")
            if (path.length > 0) {
                blink.restart()
                page.taking = true
                camera.imageCapture.captureToLocation(path)
                // Refused inside the call (camera busy with the one before): that one still counts.
                if (page.taking) {
                    // One that left no file in this second had the same name.
                    page.givenUp = page.givenUp.concat(page.asked).filter(function (old) {
                        return old !== path
                    })
                    page.asked = path
                }
            }
        } else if (page.recording) {
            page.stopRecording()
        } else if (typeof appWindow !== "undefined" && appWindow.callBusy === true) {
            // Call has the microphone.
            //: On the camera page: the user wants to record a video while in a call.
            page.errorMessage = qsTr("Videos cannot be recorded during a call.")
        } else if (!page.stopping) {
            var target = captures.new_path("video", "mp4")
            if (target.length > 0) {
                camera.videoRecorder.outputLocation = Qt.resolvedUrl("file://" + target)
                page.seconds = 0
                page.videoWanted = true
                camera.videoRecorder.record()
            }
        }
    }

    // Camera that never answers must not keep reader here; shutter free for another try.
    Timer {
        objectName: "takingLimit"
        interval: 5000
        running: page.taking && !page.done
        onTriggered: page.taking = false
    }

    SequentialAnimation {
        id: selfTimer
        objectName: "selfTimer"
        NumberAnimation {
            target: page
            property: "countdown"
            to: 0
            duration: Math.max(0, page.countdown) * 1000
        }
        ScriptAction { script: page.fire() }
    }

    function stopRecording() {
        page.stopping = true
        // Stop ignored by recorder: stopping camera finishes file (leaving page
        // worked where button didn't). First: `stop` may report at once.
        stopFallback.restart()
        camera.videoRecorder.stop()
    }

    Timer {
        id: stopFallback
        objectName: "stopFallback"
        interval: 2000
        onTriggered: {
            if (page.stopping && !page.done) {
                // First: `stop` may report at once.
                giveUp.restart()
                camera.stop()
            }
        }
    }

    // Nothing came: say so; reader retries, camera running.
    Timer {
        id: giveUp
        objectName: "giveUp"
        interval: 3000
        onTriggered: {
            if (page.stopping && !page.done) {
                page.report("")
            }
        }
    }

    /// Recorder state: finished writing after stop = answer.
    function checkVideo() {
        if (!page.videoWanted || !page.stopping || page.done) {
            return
        }
        var recorder = camera.videoRecorder
        if (recorder.recorderState === page.recordingState
                || recorder.recorderStatus === page.unavailableStatus
                || recorder.recorderStatus === page.loadingStatus
                || recorder.recorderStatus === page.recordingStatus
                || recorder.recorderStatus === page.finalizingStatus) {
            return
        }
        var where = "" + recorder.actualLocation
        if (where.length === 0) {
            return
        }
        page.report(where.indexOf("file://") === 0 ? where.substring(7) : where)
    }

    /// Finished file at `path`; empty if nothing was written (asked encoder missing: camerabin
    /// logs it, reports nothing, records on). Video's name follows content: backend may write
    /// another container than asked.
    function fileAt(path) {
        var file = decodeURIComponent(path)
        return page.mode === 1 ? captures.named_by_content(file) : file
    }

    /// Hand capture back and leave.
    function report(path) {
        if (page.done) {
            return
        }
        stopFallback.stop()
        giveUp.stop()
        // Answer moves stack: not from under call page.
        if (page.status !== PageStatus.Active) {
            page.unloadCamera()
            page.held = path
            return
        }
        page.held = null
        var file = page.fileAt(path)
        // Said; camera stays for another try.
        if (page.mode === 1 && file.length === 0) {
            page.videoWanted = false
            page.stopping = false
            notice.show()
            if (page.appActive) {
                page.startCamera()
            }
            return
        }
        page.done = true
        camera.stop()
        page.picked(file)
        // Answered: page goes (as Silica pickers), else sits under conversation.
        if (page.closeOnPick) {
            pageStack.pop()
        }
    }

    // Camera only while page on screen. From status, not `shown`: handler can
    // run before binding. Not stopped sliding in: not started, and stop() loads it.
    onStatusChanged: {
        if (page.status === PageStatus.Active && page.held !== null) {
            page.report(page.held)
        } else if (page.status === PageStatus.Active && page.appActive && !page.done) {
            page.startCamera()
        } else if (page.status !== PageStatus.Active && page.status !== PageStatus.Activating) {
            selfTimer.stop()
            if (page.recording) {
                page.stopRecording()
            }
            // Capture being written: camera goes with its file, or by `stopFallback`, `takingLimit`.
            if (!page.making) {
                // Slides away stopped; covered, it may be started again. stop() loads unloaded one.
                if (page.status === PageStatus.Inactive) {
                    page.unloadCamera()
                } else if (camera.cameraState === Camera.ActiveState) {
                    camera.stop()
                }
            }
        }
    }
    // Taken off stack with what it held.
    Component.onDestruction: {
        if (page.held !== null) {
            var file = page.fileAt(page.held)
            if (file.length > 0) {
                page.picked(file)
            }
        }
    }
    Component.onCompleted: {
        // Opening mode before start: setMode would rebuild.
        if (page.mode === 1) {
            camera.captureMode = Camera.CaptureVideo
        }
        if (page.front && page.frontCameras.length > 0) {
            page.useCamera(page.frontCameras[0])
        }
        if (page.shown) {
            page.startCamera()
        }
    }

    // Off in background or screen off, except capture being made: stopped camera drops it.
    onAppActiveChanged: page.followApp()
    // Made or given up out of sight, or call waits for camera: camera goes then.
    onMakingChanged: {
        if (!page.making && (!page.shown || page.cameraGone())) {
            selfTimer.stop()
            page.unloadCamera()
        }
    }
    /// Out of sight, as platform camera. Only stopped, it comes back on picture buffers gone
    /// meanwhile: gst-droid breaks memory, next stop aborts app.
    function unloadCamera() {
        camera.cameraState = Camera.UnloadedState
    }
    function followApp() {
        if (page.done || page.making) {
            return
        }
        if (page.cameraGone()) {
            selfTimer.stop()
            page.unloadCamera()
        } else if (page.status === PageStatus.Active) {
            page.startCamera()
        }
    }

    // Video clock, counted here.
    Timer {
        objectName: "stopwatch"
        interval: 1000
        repeat: true
        running: page.recording
        onTriggered: page.seconds += 1
    }

    /// m:ss from seconds.
    function clock(seconds) {
        var rest = seconds % 60
        return Math.floor(seconds / 60) + ":" + (rest < 10 ? "0" : "") + rest
    }

    // Black page: see GalleryPage.
    palette.colorScheme: Theme.LightOnDark

    // Lit while video records (no touch while filming), app in front.
    DisplayBlanking {
        objectName: "captureDisplay"
        preventBlanking: page.recording && page.appActive
    }

    // Black behind all, also strip Silica leaves beside landscape notch.
    Rectangle {
        objectName: "backdrop"
        anchors {
            fill: parent
            leftMargin: -page.sideInset
            rightMargin: -page.sideInset
        }
        color: "black"
    }

    /// Wider than tall: frame left, controls right.
    readonly property bool landscape: page.width > page.height
    /// Silica's page turn, clockwise.
    readonly property int turn: Viewfinder.pageTurn(page.orientation)

    /// Frame height for width once camera says; default 4:3. Long over short:
    /// upright however source reports.
    readonly property real frameRatio: Viewfinder.frameRatio(viewfinder.sourceRect.width,
                                                             viewfinder.sourceRect.height)
    /// Notch: top or side (outside page; Silica clears it).
    readonly property real topInset: page.landscape ? 0 : Screen.topCutout.height
    readonly property real sideInset: page.landscape ? Screen.topCutout.height : 0

    // Frame full width, tall phones below notch and settings row; landscape:
    // full height.
    Item {
        id: frame
        objectName: "frame"
        width: page.landscape
               ? Math.min(parent.width, Math.round(parent.height * page.frameRatio))
               : parent.width
        height: page.landscape
                ? parent.height
                : Math.min(parent.height, Math.round(width * page.frameRatio))
        x: 0
        y: page.landscape
           ? 0
           : Math.max(0, Math.min(parent.height - height,
                                  parent.height / Math.max(1, parent.width) >= 2
                                  ? page.topInset + Theme.itemSizeLarge : 0))

        // Turned against page. Item's own turn, not VideoOutput `orientation`
        // (Qt 5.6 keeps pre-turn shape, squeezes).
        VideoOutput {
            id: viewfinder
            objectName: "viewfinder"
            readonly property bool across: page.turn % 180 !== 0
            anchors.centerIn: parent
            width: across ? parent.height : parent.width
            height: across ? parent.width : parent.height
            rotation: -page.turn
            source: camera
            fillMode: VideoOutput.PreserveAspectFit

            SequentialAnimation {
                id: blink
                PropertyAction { target: viewfinder; property: "opacity"; value: 0 }
                PauseAnimation { duration: 100 }
                NumberAnimation { target: viewfinder; property: "opacity"; to: 1; duration: 300 }
            }
        }

        ViewfinderGrid {
            objectName: "grid"
            anchors.fill: parent
            visible: Settings.cameraGrid === true
        }

        FocusReticle {
            id: reticle
            objectName: "reticle"
            visible: focusHold.running
            locked: camera.lockStatus === Viewfinder.lockLocked
        }

        // Pinch zoom; tap focus on finger point.
        PinchArea {
            objectName: "pinchArea"
            anchors.fill: parent
            enabled: !page.done
            onPinchUpdated: page.zoomTo(Viewfinder.pinchZoom(camera.digitalZoom,
                                                             camera.maximumDigitalZoom,
                                                             pinch.scale, pinch.previousScale))

            MouseArea {
                objectName: "focusTap"
                anchors.fill: parent
                onClicked: page.focusAt(mouse.x, mouse.y)
            }
        }
    }

    ZoomIndicator {
        id: zoomIndicator
        objectName: "zoomIndicator"
        anchors {
            horizontalCenter: frame.horizontalCenter
            top: frame.top
            topMargin: Theme.itemSizeSmall + Theme.paddingLarge
        }
        zoom: camera.digitalZoom
        maximumZoom: camera.maximumDigitalZoom
    }

    // Video time at top, below notch.
    Rectangle {
        objectName: "recordingIndicator"
        anchors.horizontalCenter: frame.horizontalCenter
        y: page.topInset + Theme.paddingMedium
        width: indicator.width + 2 * Theme.paddingLarge
        height: indicator.height + 2 * Theme.paddingSmall
        radius: height / 2
        color: Qt.rgba(0, 0, 0, 0.6)
        visible: page.recording || page.stopping

        Row {
            id: indicator
            anchors.centerIn: parent
            spacing: Theme.paddingMedium

            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: Theme.paddingMedium
                height: width
                radius: width / 2
                color: Theme.errorColor
            }

            Label {
                objectName: "recordingTime"
                anchors.verticalCenter: parent.verticalCenter
                color: "white"
                font.pixelSize: Theme.fontSizeLarge
                text: page.clock(page.seconds)
            }
        }
    }

    // Exposure at right edge (landscape: left, opposite shutter). Not recording.
    ExposureSlider {
        objectName: "exposureSlider"
        // By x, not swapped anchors: both set mid-turn stretched slider for good.
        x: page.landscape ? frame.x + Theme.paddingLarge : frame.x + frame.width - width
        anchors.verticalCenter: frame.verticalCenter
        labelOnLeft: !page.landscape
        height: Theme.itemSizeSmall * 5
        visible: !page.recording && !page.stopping && !page.done
        value: page.exposure
        onMoved: page.exposure = value
    }

    // Self-timer count, large, over picture middle.
    Label {
        objectName: "countdown"
        anchors.centerIn: frame
        visible: page.counting
        color: "white"
        font.pixelSize: Theme.fontSizeHuge
        text: Viewfinder.countdownText(page.countdown)
    }

    // Controls under picture if room, else over bottom edge; landscape: right.
    Item {
        id: controls
        objectName: "controls"
        readonly property real depth: page.landscape
            ? Math.max(modes.width + 2 * Theme.paddingLarge,
                       parent.width - frame.x - frame.width)
            : Math.max(modes.height + 2 * Theme.paddingLarge,
                       parent.height - frame.y - frame.height)
        x: page.landscape ? parent.width - width : 0
        y: page.landscape ? 0 : parent.height - height
        width: page.landscape ? depth : parent.width
        height: page.landscape ? parent.height : depth

        // Two modes stacked, current lit. Not while recording (would switch
        // pipeline).
        Column {
            id: modes
            objectName: "modeColumn"
            x: page.landscape ? (parent.width - width) / 2 : Theme.horizontalPageMargin
            y: page.landscape ? Theme.horizontalPageMargin : (parent.height - height) / 2
            spacing: Theme.paddingSmall
            enabled: !page.recording && !page.stopping
            opacity: enabled ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: 200 } }

            Repeater {
                model: ["image://theme/icon-camera-camera-mode", "image://theme/icon-camera-video"]

                Item {
                    width: Theme.itemSizeSmall
                    height: width

                    Rectangle {
                        anchors.fill: parent
                        radius: width / 2
                        visible: page.mode === index
                        color: Theme.highlightBackgroundColor
                    }

                    IconButton {
                        objectName: "modeOption" + index
                        anchors.centerIn: parent
                        icon.source: modelData
                        onClicked: page.setMode(index)
                    }
                }
            }
        }

        // Back-lens rings above shutter; not front or recording.
        CameraLensToggle {
            objectName: "lensToggle"
            // Two paddings clear of shutter in landscape.
            x: page.landscape ? shutter.x - width - 2 * Theme.paddingLarge
                              : (parent.width - width) / 2
            y: page.landscape ? (parent.height - height) / 2
                              : shutter.y - height - Theme.paddingMedium
            vertical: page.landscape
            cameras: page.backCameras
            labels: Settings.backLensLabels
            current: camera.deviceId
            visible: page.backCameras.length > 1 && page.facing === Viewfinder.backFace
                     && !page.recording && !page.stopping
            onSelected: page.useCamera(deviceId)
        }

        // Platform shutter; self-timer seconds on it.
        IconButton {
            id: shutter
            objectName: "shutter"
            anchors.centerIn: parent
            enabled: !page.done && !page.taking
            icon.source: page.shutterIcon
            onClicked: page.shutter()

            Label {
                anchors.centerIn: parent
                visible: Settings.cameraTimer > 0 && !page.recording && !page.counting
                color: "black"
                font.pixelSize: Theme.fontSizeTiny
                text: Settings.cameraTimer
            }
        }

        // Other side. Not recording.
        IconButton {
            objectName: "flipButton"
            x: page.landscape ? (parent.width - width) / 2
                              : parent.width - width - Theme.horizontalPageMargin
            y: page.landscape ? parent.height - height - Theme.horizontalPageMargin
                              : (parent.height - height) / 2
            visible: page.otherCamera.length > 0
            enabled: !page.recording && !page.stopping
            opacity: enabled ? 1 : 0
            icon.source: "image://theme/icon-camera-switch"
            onClicked: page.useCamera(page.otherCamera)
        }
    }

    // Capture being written: nothing to tap.
    BusyIndicator {
        objectName: "writing"
        anchors.centerIn: frame
        // Also while call lets camera go: seconds.
        running: page.done || page.stopping || page.taking || (page.shown && !page.cameraFree)
        size: BusyIndicatorSize.Large
    }

    // Last: over all; tap outside closes.
    CameraSettingsPanel {
        objectName: "settingsPanel"
        anchors.fill: parent
        topInset: page.topInset
        visible: !page.recording && !page.stopping && !page.done
        flashModes: page.flashModes
        flash: page.flash
        timer: Settings.cameraTimer
        whiteBalance: page.whiteBalance
        grid: Settings.cameraGrid === true
        onFlashChosen: {
            if (page.mode === 1) {
                page.torch = mode === Viewfinder.flashTorch
            } else {
                Settings.cameraFlash = mode
            }
        }
        onTimerChosen: Settings.cameraTimer = seconds
        onWhiteBalanceChosen: page.whiteBalance = mode
        onGridChosen: Settings.cameraGrid = on
    }

    // Under settings row; Silica keeps it off the cutout.
    Notice {
        id: notice
        objectName: "notice"
        anchor: Notice.Top
        verticalOffset: Theme.itemSizeSmall
        text: qsTr("The video could not be saved")
    }

    // Under settings row too.
    Banner {
        objectName: "errorBanner"
        overPicture: true
        anchors {
            left: parent.left
            right: parent.right
            top: parent.top
            topMargin: page.topInset + Theme.itemSizeSmall
        }
        text: page.errorMessage
        timeout: 8
        onDismissed: page.errorMessage = ""
    }
}
