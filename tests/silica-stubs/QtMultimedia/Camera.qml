import QtQuick 2.0

// Stub: captures nothing. Test checks start/stop, viewfinder, focus, capture.
// Enums = QCamera values; other names (Camera.FrontFace...) undefined.
QtObject {
    enum CaptureMode { CaptureViewfinder = 0, CaptureStillImage = 1, CaptureVideo = 2 }
    enum FocusMode {
        FocusManual = 1, FocusHyperfocal = 2, FocusInfinity = 4,
        FocusAuto = 8, FocusContinuous = 16, FocusMacro = 32
    }
    enum FocusPointMode {
        FocusPointAuto = 0, FocusPointCenter = 1,
        FocusPointFaceDetection = 2, FocusPointCustom = 3
    }
    // QCamera::State. Real one built Active: starts itself unless page says Unloaded.
    enum State { UnloadedState = 0, LoadedState = 1, ActiveState = 2 }
    // QCamera::Status, the two the stub moves between.
    enum Status { LoadedStatus = 4, ActiveStatus = 8 }
    property int cameraState: 2
    readonly property bool running: cameraState === 2
    /// Device and mode at each `start()` that started it, "device/mode", '|' between.
    /// Qt's start on build not listed: shows as `running`.
    property string starts: ""
    property var captureMode
    // QCamera::Position: BackFace 1, FrontFace 2. Keep `position` a number.
    property var position: 1
    // Sensor mount, degrees: landscape.
    property int orientation: 90
    // Default id until page picks one.
    property string deviceId: "back-0"
    // Digital zoom x4. Real one clamps; test checks page never asks past max.
    property real digitalZoom: 1
    property real maximumDigitalZoom: 4
    // QCamera::LockStatus: Unlocked 0, Searching 1, Locked 2. Test sets: focus
    // found.
    property int lockStatus: 0
    property CameraFocus focus: CameraFocus {}
    property CameraFlash flash: CameraFlash {}
    property CameraExposure exposure: CameraExposure {}
    property CameraImageProcessing imageProcessing: CameraImageProcessing {}
    property CameraMetaData metaData: CameraMetaData {}
    property CameraCapture imageCapture: CameraCapture {}
    property CameraRecorder videoRecorder: CameraRecorder {}
    /// Focus searches and lock releases asked for.
    property int searches: 0
    property int unlocks: 0
    // Viewfinder resolutions, asked for. Test empties list: view must carry on.
    property var viewfinderResolutions: [
        Qt.size(640, 480),
        Qt.size(1280, 960),
        Qt.size(1920, 1440)
    ]
    property CameraViewfinder viewfinder: CameraViewfinder {}
    property int cameraStatus: 4
    /// Test: `start()` gets no picture (status stays), as with no camera source.
    property bool startFails: false
    /// Backend error (pipeline would not start).
    signal error(int errorCode, string errorString)
    function supportedViewfinderResolutions() { return viewfinderResolutions }
    function start() {
        if (cameraState !== 2) {
            cameraState = 2
            starts += (starts.length > 0 ? "|" : "") + deviceId + "/" + captureMode
        }
        if (!startFails) {
            cameraStatus = 8
        }
    }
    onCameraStateChanged: {
        if (cameraState === 0) {
            halt()
        }
    }
    function stop() {
        cameraState = 1
        halt()
    }
    // Stop also ends recording: page's fallback.
    function halt() {
        cameraStatus = 4
        if (videoRecorder.recorderState === 1) {
            videoRecorder.recorderState = 0
            videoRecorder.recorderStatus = 3
        } else if (videoRecorder.recorderStatus === 7 || videoRecorder.recorderStatus === 2) {
            // Unloaded, file written or not.
            videoRecorder.recorderStatus = 1
        }
    }
    function searchAndLock() { searches += 1 }
    function unlock() { unlocks += 1 }
}
