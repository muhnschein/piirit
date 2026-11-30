//! Arithmetic both viewfinders share (`qml/js/Viewfinder.js`): switch target camera, pinch
//! zoom, flash modes offered, scanner zoom steps, exposure slider travel, tap point in camera
//! frame, turn-back on turned page, lens ring labels. Run in real QML engine, where it runs.
//! A JS port would test the port.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;
use serde_json::Value;
use std::path::PathBuf;

mod common;

/// Every case as `label: result`, in one go, as JSON so each is asserted on its own.
fn probe(library: &str) -> String {
    format!(
        r#"
    import QtQuick 2.0
    import "{library}" as V
    Item {{
        function run() {{
            var cameras = [
                {{ deviceId: "back-0", position: 1 }},
                {{ deviceId: "front-0", position: 2 }},
                {{ deviceId: "back-1", position: 1 }},
                {{ deviceId: "mystery", position: 0 }},
                null,
                {{ position: 1 }}
            ]
            var out = {{}}
            out.backs = V.camerasFacing(cameras, V.backFace)
            out.fronts = V.camerasFacing(cameras, V.frontFace)
            out.none = V.camerasFacing(undefined, V.backFace)
            out.toFront = V.otherSide(cameras, V.backFace, "back-1")
            out.backToLast = V.otherSide(cameras, V.frontFace, "back-1")
            out.backToFirst = V.otherSide(cameras, V.frontFace, "gone")
            out.noFront = V.otherSide([{{ deviceId: "b", position: 1 }}], V.backFace, "")
            out.pinchOut = V.pinchZoom(1, 4, 2, 1)
            out.pinchStep = V.pinchZoom(2, 4, 1.1, 1.0)
            out.pinchIn = V.pinchZoom(2, 4, 0.5, 1)
            out.pinchPast = V.pinchZoom(3.9, 4, 3, 1)
            out.pinchFlat = V.pinchZoom(1, 1, 2, 1)
            out.pinchZeroPrevious = V.pinchZoom(1, 4, 1, 0)
            out.clampHigh = V.clampZoom(9, 4)
            out.clampLow = V.clampZoom(0.2, 4)
            out.clampNaN = V.clampZoom(NaN, 4)
            out.presets = [V.nextZoomPreset(1, 8), V.nextZoomPreset(2, 8),
                           V.nextZoomPreset(4, 8), V.nextZoomPreset(1.5, 8)]
            out.presetsCapped = [V.nextZoomPreset(1, 3), V.nextZoomPreset(2, 3),
                                 V.nextZoomPreset(3, 3)]
            out.presetsFlat = V.nextZoomPreset(1, 1)
            out.zoomTexts = [V.zoomText(1), V.zoomText(2.25), V.zoomText(3.999)]
            out.fractions = [V.zoomFraction(1, 4), V.zoomFraction(4, 4),
                             V.zoomFraction(2.5, 4), V.zoomFraction(2, 1)]
            out.stillFlash = V.flashModes(false, V.backFace)
            out.videoFlash = V.flashModes(true, V.backFace)
            out.frontFlash = V.flashModes(false, V.frontFace)
            out.effective = [V.effectiveFlash(V.flashOn, false, V.backFace),
                             V.effectiveFlash(V.flashTorch, false, V.backFace),
                             V.effectiveFlash(V.flashAuto, true, V.backFace),
                             V.effectiveFlash(V.flashOn, false, V.frontFace)]
            out.flashIcons = [V.flashIcon(V.flashAuto), V.flashIcon(V.flashOff),
                              V.flashIcon(V.flashOn), V.flashIcon(V.flashTorch)]
            out.timerIcons = [V.timerIcon(0), V.timerIcon(3), V.timerIcon(15)]
            out.wbIcons = V.whiteBalanceModes.map(V.whiteBalanceIcon)
            out.gridIcons = [V.gridIcon(false), V.gridIcon(true)]
            out.exposureTexts = [V.exposureText(0), V.exposureText(1.5), V.exposureText(-2)]
            out.exposureAt = [V.exposureAt(0), V.exposureAt(0.5), V.exposureAt(1),
                              V.exposureAt(-3), V.exposureAt(7), V.exposureAt(0.24)]
            out.exposureFraction = [V.exposureFraction(2), V.exposureFraction(0),
                                    V.exposureFraction(-2), V.exposureFraction(0.3)]
            out.countdown = [V.countdownText(3), V.countdownText(2.01), V.countdownText(0.2),
                             V.countdownText(0)]
            out.ratios = [V.frameRatio(1280, 960), V.frameRatio(960, 1280),
                          V.frameRatio(1920, 1080), V.frameRatio(0, 0)]
            function sz(w, h) {{ return {{ width: w, height: h }} }}
            function txt(s) {{ return s ? s.width + "x" + s.height : null }}
            var big = [sz(4096, 1940), sz(3840, 2160), sz(1920, 1080), sz(1280, 720),
                       sz(1280, 960), sz(640, 480), sz(352, 288), null, sz(0, 0)]
            out.caps = [V.videoCap(0), V.videoCap(1)]
            out.sizeBalanced = txt(V.videoSize(big, V.videoCap(0)))
            out.sizeWorse = txt(V.videoSize(big, V.videoCap(1)))
            out.sizeVga = [txt(V.videoSize([sz(640, 480)], 1280)), txt(V.videoSize([sz(640, 480)], 640))]
            out.sizePortrait = txt(V.videoSize([sz(720, 1280), sz(1080, 1920)], 1280))
            out.sizeAllBig = txt(V.videoSize([sz(3840, 2160), sz(1920, 1080)], 640))
            out.sizeNone = [txt(V.videoSize([], 1280)), txt(V.videoSize(undefined, 1280))]
            var views = [sz(640, 480), sz(1920, 1080), sz(1280, 720), sz(960, 540), sz(1280, 960)]
            out.previewSame = txt(V.previewFor(views, sz(1280, 720)))
            out.previewSmaller = txt(V.previewFor([sz(640, 360), sz(960, 540), sz(1920, 1080)], sz(1280, 720)))
            out.previewOtherShape = [txt(V.previewFor([sz(640, 360), sz(320, 240)], sz(640, 480))), txt(V.previewFor([sz(1280, 720)], sz(640, 480)))]
            out.previewNone = [txt(V.previewFor(undefined, sz(640, 480))), txt(V.previewFor(views, null))]
            out.focusMapped = V.focusPoint({{ x: 0.25, y: 0.75 }}, 10, 10, 100, 100)
            out.focusOutside = V.focusPoint({{ x: -0.1, y: 0.5 }}, 10, 10, 100, 100)
            out.focusRaw = V.focusPoint(null, 50, 25, 100, 100)
            out.focusNoSize = V.focusPoint(null, 50, 25, 0, 0)
            out.turns = [V.pageTurn(V.portrait), V.pageTurn(V.landscape),
                         V.pageTurn(V.portraitInverted), V.pageTurn(V.landscapeInverted),
                         V.pageTurn(0), V.allOrientations]
            out.lensLabels = [V.lensLabel(["1.0", "0.5"], 0), V.lensLabel(["1.0", "0.5"], 1),
                              V.lensLabel(["1.0"], 1), V.lensLabel([], 0),
                              V.lensLabel(undefined, 2), V.lensLabel(["", "2.0"], 0)]
            return JSON.stringify(out)
        }}
    }}
"#
    )
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_viewfinder_arithmetic_agrees_with_the_platform_camera() {
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    let library = format!(
        "file://{}",
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../qml/js/Viewfinder.js")
            .display()
    );

    let mut plan = common::Plan::default();

    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(probe(&library).as_str()));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut answer = String::new();
    let answer_ptr: *mut String = std::ptr::addr_of_mut!(answer);
    plan.after(0, move || unsafe {
        let result = (*engine_ptr).invoke_method("run".into(), &[]);
        *answer_ptr = QString::from_qvariant(result)
            .map(|value| value.to_string())
            .unwrap_or_default();
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let out: Value = serde_json::from_str(&answer)
        .unwrap_or_else(|err| panic!("the library did not run ({err}): {answer:?}"));
    let at = |key: &str| out[key].clone();
    let number = |key: &str| out[key].as_f64().unwrap_or(f64::NAN);
    let close = |left: f64, right: f64| (left - right).abs() < 1e-9;

    assert_eq!(
        at("backs"),
        serde_json::json!(["back-0", "back-1", "mystery"]),
        "the back cameras are not the ones on the back, in the platform's order, \
         with a camera of no side taken as a back one"
    );
    assert_eq!(at("fronts"), serde_json::json!(["front-0"]));
    assert_eq!(at("none"), serde_json::json!([]), "no list is no cameras");
    assert_eq!(
        at("toFront"),
        "front-0",
        "the switch on the back does not go to the front"
    );
    assert_eq!(
        at("backToLast"),
        "back-1",
        "from the front the switch does not go back to the back camera last used"
    );
    assert_eq!(
        at("backToFirst"),
        "back-0",
        "a last back camera the phone no longer has is not replaced by its first"
    );
    assert_eq!(
        at("noFront"),
        "",
        "a phone with one side offers a switch to nothing"
    );

    // Platform pinch: scale change times range.
    assert!(
        close(number("pinchOut"), 4.0),
        "a doubling pinch on 1-4x: {}",
        at("pinchOut")
    );
    assert!(
        close(number("pinchStep"), 2.3),
        "a 10% spread at 2x: {}",
        at("pinchStep")
    );
    assert!(
        close(number("pinchIn"), 1.0),
        "a halving pinch at 2x: {}",
        at("pinchIn")
    );
    assert!(
        close(number("pinchPast"), 4.0),
        "a pinch past the maximum: {}",
        at("pinchPast")
    );
    assert!(
        close(number("pinchFlat"), 1.0),
        "a camera that cannot zoom zoomed: {}",
        at("pinchFlat")
    );
    assert!(
        close(number("pinchZeroPrevious"), 1.0),
        "a pinch with no previous scale is not read as none: {}",
        at("pinchZeroPrevious")
    );
    assert!(close(number("clampHigh"), 4.0));
    assert!(close(number("clampLow"), 1.0));
    assert!(
        close(number("clampNaN"), 1.0),
        "a zoom that is not a number is not one"
    );

    assert_eq!(
        at("presets"),
        serde_json::json!([2, 4, 1, 2]),
        "the scanner's steps are not one, two, four and back"
    );
    assert_eq!(
        at("presetsCapped"),
        serde_json::json!([2, 1, 1]),
        "a step past the camera's maximum was offered"
    );
    assert_eq!(at("presetsFlat"), 1);
    assert_eq!(
        at("zoomTexts"),
        serde_json::json!(["1\u{d7}", "2.3\u{d7}", "4\u{d7}"]),
        "the zoom is not written with one decimal and the platform's x"
    );
    assert_eq!(
        at("fractions"),
        serde_json::json!([0, 1, 0.5, 0.5]),
        "the indicator's dot is not where the zoom is"
    );

    assert_eq!(
        at("stillFlash"),
        serde_json::json!([1, 2, 4]),
        "a picture does not offer auto, off and on"
    );
    assert_eq!(
        at("videoFlash"),
        serde_json::json!([2, 32]),
        "a video does not offer off and the torch"
    );
    assert_eq!(
        at("frontFlash"),
        serde_json::json!([]),
        "the front camera offers a flash"
    );
    assert_eq!(
        at("effective"),
        serde_json::json!([4, 2, 2, 2]),
        "a flash mode not on offer was used rather than off"
    );
    assert_eq!(
        at("flashIcons"),
        serde_json::json!([
            "image://theme/icon-camera-flash-automatic",
            "image://theme/icon-camera-flash-off",
            "image://theme/icon-camera-flash-on",
            "image://theme/icon-camera-flash-on"
        ])
    );
    assert_eq!(
        at("timerIcons"),
        serde_json::json!([
            "image://theme/icon-camera-timer",
            "image://theme/icon-camera-timer-3s",
            "image://theme/icon-camera-timer-15s"
        ])
    );
    assert_eq!(
        at("wbIcons"),
        serde_json::json!([
            "image://theme/icon-camera-wb-automatic",
            "image://theme/icon-camera-wb-sunny",
            "image://theme/icon-camera-wb-cloudy",
            "image://theme/icon-camera-wb-fluorecent",
            "image://theme/icon-camera-wb-tungsten"
        ]),
        "the white balance icons are not the platform's (its \"fluorecent\" included)"
    );
    assert_eq!(
        at("gridIcons"),
        serde_json::json!([
            "image://theme/icon-camera-grid-none",
            "image://theme/icon-camera-grid-thirds"
        ])
    );

    assert_eq!(
        at("exposureTexts"),
        serde_json::json!(["0", "+1.5", "\u{2212}2"])
    );
    assert_eq!(
        at("exposureAt"),
        serde_json::json!([2, 0, -2, 2, -2, 1]),
        "the slider's top is not the brightest, or a drag past its ends is not held to them"
    );
    assert_eq!(
        at("exposureFraction"),
        serde_json::json!([0, 0.5, 1, 0.5]),
        "a value the slider cannot show does not sit at none"
    );
    assert_eq!(
        at("countdown"),
        serde_json::json!(["3", "3", "1", "1"]),
        "the self-timer does not count whole seconds up, down to one"
    );
    let ratios = out["ratios"].as_array().cloned().unwrap_or_default();
    let ratio = |index: usize| {
        ratios
            .get(index)
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN)
    };
    assert!(
        close(ratio(0), 4.0 / 3.0) && close(ratio(1), 4.0 / 3.0),
        "the frame is not drawn upright whichever way the source reports: {ratios:?}"
    );
    assert!(close(ratio(2), 16.0 / 9.0), "{ratios:?}");
    assert!(
        close(ratio(3), 4.0 / 3.0),
        "no source yet is not four by three: {ratios:?}"
    );

    assert_eq!(at("caps"), serde_json::json!([1280, 640]), "{out}");
    assert_eq!(
        [&at("sizeBalanced"), &at("sizeWorse")],
        [
            &serde_json::json!("1280x960"),
            &serde_json::json!("640x480")
        ],
        "recording not largest offered within a long side of 1280 (640 at less data): {out}"
    );
    assert_eq!(
        at("sizeVga"),
        serde_json::json!(["640x480", "640x480"]),
        "a camera offering only 640x480 is not recorded at it: {out}"
    );
    assert_eq!(at("sizePortrait"), serde_json::json!("720x1280"), "{out}");
    assert_eq!(
        at("sizeAllBig"),
        serde_json::json!("1920x1080"),
        "nothing within the cap: not the smallest offered: {out}"
    );
    assert_eq!(at("sizeNone"), serde_json::json!([null, null]), "{out}");
    assert_eq!(
        [
            at("previewSame"),
            at("previewSmaller"),
            at("previewOtherShape")
        ],
        [
            serde_json::json!("1280x720"),
            serde_json::json!("960x540"),
            serde_json::json!(["320x240", null])
        ],
        "viewfinder not the largest of the recording's shape and no bigger: {out}"
    );
    assert_eq!(at("previewNone"), serde_json::json!([null, null]), "{out}");
    assert_eq!(at("focusMapped"), serde_json::json!({"x": 0.25, "y": 0.75}));
    assert_eq!(
        at("focusOutside"),
        Value::Null,
        "a tap outside the picture asked for focus"
    );
    assert_eq!(at("focusRaw"), serde_json::json!({"x": 0.5, "y": 0.25}));
    assert_eq!(at("focusNoSize"), Value::Null);

    assert_eq!(
        at("turns"),
        serde_json::json!([0, 90, 180, 270, 0, 15]),
        "the picture is not turned back by the page's own turn in each orientation \
         (the platform camera's quarter turns), or all orientations are not Silica's 15"
    );
    assert_eq!(
        at("lensLabels"),
        serde_json::json!(["1.0", "0.5", "2", "1", "3", "1"]),
        "a ring does not wear the platform's label for its lens, or the number of its \
         place where the platform gives none"
    );
}
