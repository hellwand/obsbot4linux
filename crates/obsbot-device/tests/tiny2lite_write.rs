// SPDX-License-Identifier: GPL-3.0-or-later

//! The Tiny 2 Lite model writing leaves on a recorded camera (replay transport): each leaf
//! sends the frames of its ledger row and nothing before or after them (spec 2).

mod support;

use obsbot_device::contract::{Camera, CameraError, Ctx};
use serde_json::{Value, json};
use support::*;

fn write(leaf: &str, value: Value) -> (Vec<obsbot_device::contract::Frame>, Vec<Vec<u8>>) {
    let (mut cam, log) = model(recorded());
    cam.apply(leaf, &value, &Ctx::none()).unwrap();
    (commands(&log), payloads(&log))
}

#[test]
fn short_command_leaves_send_their_short_command() {
    let rows: &[(&str, Value, &[u8])] = &[
        ("zoom.field_of_view", json!("narrow"), &[0x04, 0x01, 0x02]),
        (
            "tracking.mode",
            json!("close_up"),
            &[0x16, 0x02, 0x02, 0x02],
        ),
        ("tracking.mode", json!("group"), &[0x16, 0x02, 0x01, 0x00]),
        ("exposure.region", json!("face"), &[0x03, 0x01, 0x01]),
        ("exposure.hdr", json!(false), &[0x01, 0x01, 0x00]),
        ("image.mirror", json!(true), &[0x14, 0x01, 0x01]),
        ("audio.enabled", json!(false), &[0x1c, 0x01, 0x00]),
        (
            "audio.noise_reduction",
            json!("strong"),
            &[0x0a, 0x01, 0x03],
        ),
        ("audio.auto_gain", json!(true), &[0x17, 0x01, 0x01]),
        ("audio.in_sleep", json!(false), &[0x13, 0x01, 0x00]),
        ("led.brightness", json!(2), &[0x1a, 0x01, 0x02]),
        ("led.blink", json!(true), &[0x18, 0x01, 0x01]),
        (
            "sleep.background",
            json!("image"),
            &[0x0e, 0x02, 0x00, 0x01],
        ),
        (
            "sleep.background_mirror",
            json!(true),
            &[0x0e, 0x02, 0x02, 0x01],
        ),
        ("sleep.wake_zoom", json!(2.0), &[0x15, 0x02, 0x64, 33]),
        ("power_on.mode", json!("upper_body"), &[0x19, 0x01, 0x21]),
    ];
    for (leaf, value, bytes) in rows {
        let (frames, data) = write(leaf, value.clone());
        assert_eq!(frames, [short(bytes[0])], "{leaf}");
        assert_eq!(data, [bytes.to_vec()], "{leaf} = {value}");
    }
}

#[test]
fn framed_leaves_send_one_frame_with_their_value() {
    let rows: &[(&str, Value, u8, u16, Vec<u8>)] = &[
        ("gimbal.invert", json!(true), 0x04, 0x3b84, vec![1]),
        ("tracking.profile", json!("headroom"), 0x04, 0x0cc4, vec![1]),
        ("tracking.speed", json!("very_fast"), 0x04, 0x0944, vec![4]),
        ("framing.auto_zoom", json!(true), 0x04, 0x0a44, vec![1]),
        ("framing.size", json!("big_close_up"), 0x04, 0x0ac4, vec![5]),
        ("framing.zoom_speed", json!("fast"), 0x04, 0x0b44, vec![2]),
        (
            "framing.offset.x",
            json!(0.1),
            0x04,
            0x0bc4,
            0.1f32.to_le_bytes().to_vec(),
        ),
        (
            "framing.offset.y",
            json!(-0.16),
            0x04,
            0x0c44,
            (-0.16f32).to_le_bytes().to_vec(),
        ),
        ("framing.part", json!("lower_body"), 0x04, 0x1584, vec![2]),
        ("gestures.target_lock", json!(false), 0x04, 0x30c4, vec![0]),
        ("gestures.zoom", json!(true), 0x04, 0x3144, vec![1]),
        (
            "gestures.zoom_ratio",
            json!(2.0),
            0x04,
            0x3244,
            2.0f32.to_le_bytes().to_vec(),
        ),
        ("gestures.dynamic_zoom", json!(false), 0x04, 0x3344, vec![0]),
        (
            "gestures.direction_change",
            json!(true),
            0x04,
            0x33c4,
            vec![1],
        ),
        ("zone.enabled", json!(true), 0x04, 0x08c4, vec![1]),
        ("zone.follow", json!(false), 0x04, 0x4e04, vec![0]),
        ("hand.side", json!("left"), 0x04, 0x2244, vec![1]),
        (
            "hand.return_after",
            json!(2.5),
            0x04,
            0x2444,
            2.5f32.to_le_bytes().to_vec(),
        ),
        ("hand.move_gimbal", json!(false), 0x04, 0x26c4, vec![0]),
        (
            "focus.mode",
            json!("single"),
            0x02,
            0x3442,
            2u32.to_le_bytes().to_vec(),
        ),
        (
            "focus.region",
            json!("face"),
            0x02,
            0x3602,
            1u32.to_le_bytes().to_vec(),
        ),
        (
            "audio.volume",
            json!(55),
            0x02,
            0x8102,
            55i16.to_le_bytes().to_vec(),
        ),
    ];
    for (leaf, value, receiver, command, data) in rows {
        let (frames, sent) = write(leaf, value.clone());
        assert_eq!(frames, [framed_to(*receiver, *command)], "{leaf}");
        assert_eq!(sent, std::slice::from_ref(data), "{leaf} = {value}");
    }
}

#[test]
fn uvc_leaves_write_their_control_and_no_other() {
    // no automatic control is switched off first (spec 2): exposure.time, the white balance
    // temperature and focus.position each write their own control; the patch names the mode
    let rows: &[(&str, Value, u32, i32)] = &[
        ("zoom.factor", json!(1.0), 0x009a_090d, 0),
        ("zoom.factor", json!(2.5), 0x009a_090d, 50),
        ("zoom.factor", json!(4.0), 0x009a_090d, 100),
        ("exposure.mode", json!("manual"), 0x009a_0901, 1),
        ("exposure.mode", json!("auto"), 0x009a_0901, 0),
        ("exposure.time", json!(100), 0x009a_0902, 1),
        ("exposure.time", json!(33050), 0x009a_0902, 330),
        ("exposure.time", json!(250000), 0x009a_0902, 2500),
        ("exposure.gain", json!(64), 0x0098_0913, 64),
        ("exposure.compensation", json!(18), 0x0098_091c, 18),
        ("exposure.anti_flicker", json!("60hz"), 0x0098_0918, 2),
        ("image.brightness", json!(0), 0x0098_0900, 0),
        ("image.contrast", json!(100), 0x0098_0901, 100),
        ("image.saturation", json!(10), 0x0098_0902, 10),
        ("image.hue", json!(20), 0x0098_0903, 20),
        ("image.sharpness", json!(30), 0x0098_091b, 30),
        ("image.white_balance.auto", json!(false), 0x0098_090c, 0),
        (
            "image.white_balance.temperature",
            json!(3800),
            0x0098_091a,
            3800,
        ),
        ("focus.position", json!(40), 0x009a_090a, 40),
    ];
    for (leaf, value, control, raw) in rows {
        let (frames, sent) = write(leaf, value.clone());
        assert_eq!(frames, [uvc(*control)], "{leaf}");
        assert_eq!(sent, [raw.to_le_bytes().to_vec()], "{leaf} = {value}");
    }
}

#[test]
fn an_absolute_focus_the_kernel_refuses_is_a_refusal_that_names_the_cause() {
    // CAM-15 (measured 2026-11-25): while the UVC continuous autofocus is on, the kernel
    // refuses the absolute focus with EACCES, also right after `focus.mode=manual`. The
    // client gets the camera's refusal and why, not "I/O error: Permission denied".
    let (mut cam, log) = model(recorded().inactive(0x009a_090a));
    let r = cam.apply("focus.position", &json!(99), &Ctx::none());
    let Err(CameraError::Rejected(why)) = r else {
        panic!("{r:?}");
    };
    assert!(why.contains("continuous autofocus"), "{why}");
    assert!(commands(&log).is_empty(), "nothing reached the camera");
}

#[test]
fn focus_mode_manual_switches_the_uvc_autofocus_off_so_the_absolute_focus_is_taken() {
    // CAM-14 (measured 2026-11-25): the kernel takes no absolute focus while the UVC continuous
    // autofocus is on (EACCES, CAM-15), and the camera's own focus-mode frame does not switch
    // that control. With it off the camera reads `manual` and takes the absolute focus; on, it
    // reads `continuous`. So `manual` and `continuous` write it, `single` leaves it alone.
    let replay = recorded()
        .ctrl(0x009a_090c, 1)
        .gated(0x009a_090a, 0x009a_090c);
    let (mut cam, log) = model(replay);
    let position = |cam: &mut dyn Camera| cam.apply("focus.position", &json!(60), &Ctx::none());
    assert!(matches!(position(&mut cam), Err(CameraError::Rejected(_))));
    cam.apply("focus.mode", &json!("manual"), &Ctx::none())
        .unwrap();
    position(&mut cam).unwrap();
    cam.apply("focus.mode", &json!("continuous"), &Ctx::none())
        .unwrap();
    assert!(matches!(position(&mut cam), Err(CameraError::Rejected(_))));
    log.clear();
    cam.apply("focus.mode", &json!("single"), &Ctx::none())
        .unwrap();
    assert_eq!(
        commands(&log),
        [framed_to(0x02, 0x3442)],
        "single: the frame only"
    );
    log.clear();
    cam.apply("focus.mode", &json!("manual"), &Ctx::none())
        .unwrap();
    assert_eq!(
        commands(&log),
        [framed_to(0x02, 0x3442), uvc(0x009a_090c)],
        "manual: the frame, then the UVC autofocus off"
    );
}

#[test]
fn a_range_above_the_stored_one_goes_max_first() {
    // U-8 (measured 2026-11-25): the camera keeps each bound within the stored other one. With
    // pan -20..20 stored, 40..60 sent min first read 20..60 (the min landed at the stored max);
    // sent max first (-20..60, then 40..60) it read 40..60. Ranges wholly below or overlapping
    // the stored one read back as written min first. The recorded stored ranges: zone pan
    // -100..100, zone pitch -30..30, hand pan -45..45, hand pitch -30..30.
    let cases: &[(&str, Value, [u16; 2])] = &[
        (
            "zone.area.pan",
            json!({"min": 120, "max": 140}),
            [0x4c84, 0x4c04],
        ),
        (
            "zone.area.pan",
            json!({"min": 50, "max": 140}),
            [0x4c04, 0x4c84],
        ),
        (
            "zone.area.pan",
            json!({"min": -140, "max": -120}),
            [0x4c04, 0x4c84],
        ),
        // tilt -60..-40 is pitch 40..60, above the stored pitch max 30
        (
            "zone.area.tilt",
            json!({"min": -60, "max": -40}),
            [0x4d84, 0x4d04],
        ),
        (
            "zone.area.tilt",
            json!({"min": 40, "max": 60}),
            [0x4d04, 0x4d84],
        ),
        (
            "hand.area.pan",
            json!({"min": 50, "max": 60}),
            [0x20c4, 0x2044],
        ),
        (
            "hand.area.pan",
            json!({"min": 40, "max": 60}),
            [0x2044, 0x20c4],
        ),
        (
            "hand.area.tilt",
            json!({"min": -60, "max": -40}),
            [0x21c4, 0x2144],
        ),
    ];
    for (leaf, value, order) in cases {
        let (frames, _) = write(leaf, value.clone());
        assert_eq!(
            frames,
            [framed(order[0]), framed(order[1])],
            "{leaf} = {value}"
        );
    }
}

#[test]
fn an_area_axis_sends_min_then_max_in_the_cameras_angles() {
    // capture 11: zone pan -100..100; the asymmetric tilt -30..10 is pitch -10..30 by the conversion of tilt_to_pitch_range
    let (frames, data) = write("zone.area.pan", json!({"min": -100, "max": 100}));
    assert_eq!(frames, [framed(0x4c04), framed(0x4c84)]);
    assert_eq!(
        data,
        [
            (-100f32).to_le_bytes().to_vec(),
            100f32.to_le_bytes().to_vec()
        ]
    );
    let (frames, data) = write("zone.area.tilt", json!({"min": -30, "max": 10}));
    assert_eq!(frames, [framed(0x4d04), framed(0x4d84)]);
    assert_eq!(
        data,
        [
            (-10f32).to_le_bytes().to_vec(),
            30f32.to_le_bytes().to_vec()
        ]
    );
    let (frames, _) = write("hand.area.pan", json!({"min": -45, "max": 45}));
    assert_eq!(frames, [framed(0x2044), framed(0x20c4)]);
    let (frames, data) = write("hand.area.tilt", json!({"min": -30, "max": 10}));
    assert_eq!(frames, [framed(0x2144), framed(0x21c4)]);
    assert_eq!(
        data,
        [
            (-10f32).to_le_bytes().to_vec(),
            30f32.to_le_bytes().to_vec()
        ]
    );
}

#[test]
fn an_area_with_equal_bounds_is_not_sent() {
    // the W0 validator accepts min == max; the carried builder refuses it (U-8, CAM-16)
    let (mut cam, log) = model(recorded());
    let r = cam.apply(
        "zone.area.pan",
        &json!({"min": 10, "max": 10}),
        &Ctx::none(),
    );
    assert!(matches!(r, Err(CameraError::Io(_))), "{r:?}");
    assert!(log.sent().is_empty());
}

#[test]
fn auto_sleep_writes_one_word_with_the_other_half_as_the_camera_has_it() {
    // recorded status: off with 120 s (word -120)
    let (mut cam, log) = model(recorded());
    cam.apply("sleep.auto.enabled", &json!(true), &Ctx::none())
        .unwrap();
    assert_eq!(
        payloads(&log),
        [vec![0x0b, 0x02, 0x78, 0x00]],
        "on with the 120 s kept"
    );
    // the word the model wrote is the one the next leaf of a patch starts from
    cam.apply("sleep.auto.seconds", &json!(600), &Ctx::none())
        .unwrap();
    assert_eq!(payloads(&log)[1], [0x0b, 0x02, 0x58, 0x02], "on, 600 s");
    cam.apply("sleep.auto.enabled", &json!(false), &Ctx::none())
        .unwrap();
    assert_eq!(
        payloads(&log)[2],
        [0x0b, 0x02, 0xa8, 0xfd],
        "off, 600 s kept (-600)"
    );
    // seconds alone while off keeps it off (4.3)
    cam.apply("sleep.auto.seconds", &json!(30), &Ctx::none())
        .unwrap();
    assert_eq!(
        payloads(&log)[3],
        [0x0b, 0x02, 0xe2, 0xff],
        "off, 30 s (-30)"
    );
    assert_eq!(commands(&log), vec![short(0x0b); 4]);
}

#[test]
fn auto_sleep_reads_the_status_block_when_it_has_no_word_yet_and_after_a_status_read() {
    let (mut cam, log) = model(recorded());
    assert_eq!(cam.memory().sleep_word, None);
    cam.apply("sleep.auto.seconds", &json!(300), &Ctx::none())
        .unwrap();
    assert_eq!(
        payloads(&log),
        [vec![0x0b, 0x02, 0xd4, 0xfe]],
        "off with 300 s (-300)"
    );
    // a status read replaces what the model wrote with what the camera reports
    let mut on = block(STATUS);
    on[0x0a] = 0x1e;
    on[0x0b] = 0x00;
    let (mut cam, log) = model(recorded().buffer(6, on));
    cam.read("status", &Ctx::none()).unwrap();
    cam.apply("sleep.auto.enabled", &json!(false), &Ctx::none())
        .unwrap();
    assert_eq!(payloads(&log), [vec![0x0b, 0x02, 0xe2, 0xff]]);
}

#[test]
fn auto_sleep_with_0_s_stored_sends_nothing_for_the_switch_alone() {
    // the camera cannot store "off" with 0 s, and "on with 0 s" was never recorded (PX-7);
    // obsbot4linux writes no time of its own (spec 2)
    let mut zero = block(STATUS);
    zero[0x0a] = 0;
    zero[0x0b] = 0;
    for on in [true, false] {
        let (mut cam, log) = model(recorded().buffer(6, zero));
        let r = cam.apply("sleep.auto.enabled", &json!(on), &Ctx::none());
        assert!(matches!(r, Err(CameraError::Io(_))), "{r:?}");
        assert!(commands(&log).is_empty(), "{on}");
    }
}

#[test]
fn the_start_mode_writes_back_the_block_it_read_with_byte_0_changed() {
    let (mut cam, log) = model(recorded());
    cam.apply("power_on.start.mode", &json!("unset"), &Ctx::none())
        .unwrap();
    assert_eq!(commands(&log), [framed(0x3e44)]);
    // capture 08: the block of 0x3e84 with start mode normal, written with "not set"
    assert_eq!(
        payloads(&log),
        [hex(
            "feffffffffffffff80ffffffffffffff00000000ffffffff00000000000000000000000000000000"
        )]
    );
    // a short block is not written back
    let (mut cam, log) = model(recorded().answer(0x04, 0x3e84, &[0xfe; 39]));
    assert!(matches!(
        cam.apply("power_on.start.mode", &json!("normal"), &Ctx::none()),
        Err(CameraError::NoAnswer(_))
    ));
    assert!(commands(&log).is_empty());
}

#[test]
fn a_value_the_builder_refuses_sends_nothing() {
    // the validator would refuse these; the model still sends nothing for them
    let (mut cam, log) = model(recorded());
    for (leaf, value) in [
        ("led.brightness", json!(4)),
        ("framing.offset.x", json!(0.5)),
        ("tracking.mode", json!("off")),
        ("gimbal.pan", json!(1)),
    ] {
        assert!(
            cam.apply(leaf, &value, &Ctx::none()).is_err(),
            "{leaf} = {value}"
        );
    }
    assert!(log.sent().is_empty());
}

/// #90: `usb.name` is the short command `1d <len> <ASCII>`, exactly the bytes written in the
/// camera session of 2026-12-05: `Desk Cam`, after which the camera came back with that name,
/// and the default name written back, which restored it (`1d 1f "OBSBOT Tiny 2 Lite
/// StreamCamera"`). The transport pads it with zeros to the control, which ends the name.
#[test]
fn the_usb_name_sends_the_measured_short_command() {
    let rows: &[(&str, &str)] = &[
        ("Desk Cam", "1d084465736b2043616d"),
        (
            "OBSBOT Tiny 2 Lite StreamCamera",
            "1d1f4f4253424f542054696e792032204c6974652053747265616d43616d657261",
        ),
    ];
    for (name, bytes) in rows {
        let (frames, data) = write("usb.name", json!(name));
        assert_eq!(frames, [short(0x1d)], "{name}");
        assert_eq!(data, [hex(bytes)], "{name}");
    }
}

/// #90: names the camera must not get. Empty (never measured), longer than 31 characters (the
/// longest name measured is the factory name; the firmware buffer's 57 was never tried and a name
/// the USB gadget cannot take may leave the camera unreachable), outside `A-Za-z0-9 ._()-` (the
/// camera hands the name to its USB gadget as a quoted kernel module parameter: `"`, `$`, `\`,
/// a backtick must not get through; a camera whose gadget does not come up cannot be reached to
/// write it back) or with a space at either end. The description lets the empty and the quoted
/// ones through; the model sends nothing.
#[test]
fn a_usb_name_the_camera_must_not_get_sends_nothing() {
    let (mut cam, log) = model(recorded());
    for name in [
        String::new(),
        "N".repeat(32),
        "Desk\u{e9}Cam".into(),
        "Desk\"Cam".into(),
        "Desk$Cam".into(),
        "Desk\\Cam".into(),
        "Desk`Cam".into(),
        "Desk'Cam".into(),
        " Desk Cam".into(),
        "Desk Cam ".into(),
    ] {
        assert!(
            cam.apply("usb.name", &json!(name), &Ctx::none()).is_err(),
            "{name:?}"
        );
    }
    assert!(log.sent().is_empty());
    // the longest name still goes out, and every allowed character class does
    cam.apply("usb.name", &json!("N".repeat(31)), &Ctx::none())
        .unwrap();
    assert_eq!(payloads(&log)[0].len(), 33);
    cam.apply("usb.name", &json!("Cam_1.2 (a-b)"), &Ctx::none())
        .unwrap();
}

#[test]
fn a_write_on_a_gone_camera_fails_with_gone() {
    let (mut cam, _) = model(recorded().gone());
    assert_eq!(
        cam.apply("led.brightness", &json!(1), &Ctx::none()),
        Err(CameraError::Gone)
    );
}

// #89: the start picture settings, `power_on.settings.*`, in the initial-state block.

/// The block of capture 08 with nothing set: the camera's block before the camera session of
/// 2026-12-05, and the block it restored at the end (measured 2026-12-05).
const UNSET_BLOCK: &str =
    "feffffffffffffff80ffffffffffffff00000000ffffffff00000000000000000000000000000000";
/// The block written and read back in that session; a USB re-plug applied each value
/// (measured 2026-12-05).
const MEASURED_T1: &str =
    "fe010100000001000c3200100005d80e000000003c28462d00000000000000000000000000000000";

/// Every frame `leaf = value` sends on a camera whose `0x3e84` answers `block`, queries
/// included, and the data of its `0x3e44` frame.
fn write_start(
    block: &[u8],
    leaf: &str,
    value: Value,
) -> (Vec<obsbot_device::contract::Frame>, Vec<u8>) {
    write_start_on(recorded(), block, leaf, value)
}

/// [`write_start`] on `camera`, after the model read its live groups (status and `uvc`) as the
/// daemon's poll does: a start setting's mode fills its group from them. The reads send
/// nothing.
fn write_start_on(
    camera: obsbot_device::transport::replay::Replay,
    block: &[u8],
    leaf: &str,
    value: Value,
) -> (Vec<obsbot_device::contract::Frame>, Vec<u8>) {
    use obsbot_device::models::tiny2lite::model::SELECTORS;
    use obsbot_device::transport::checked::classify;
    use obsbot_device::transport::replay::Sent;
    let (mut cam, log) = model(camera.answer(0x04, 0x3e84, block));
    cam.read("status", &Ctx::none()).unwrap();
    cam.read("uvc", &Ctx::none()).unwrap();
    cam.apply(leaf, &value, &Ctx::none())
        .unwrap_or_else(|e| panic!("{leaf} = {value}: {e}"));
    let frames = log
        .sent()
        .into_iter()
        .map(|s| match s {
            Sent::Xu { selector, data } => classify(&SELECTORS, selector, &data).unwrap(),
            Sent::Ctrl { .. } => panic!("{leaf}: no UVC control"),
        })
        .collect();
    let data = payloads(&log).pop().expect("one 0x3e44 frame");
    (frames, data)
}

/// The leaves of the session's block that a `set` writes with a value, the values it wrote and
/// the bytes each owns in the block (the camera's handler, #89). The session's white balance
/// (bytes 13-15) is only read and cleared since the 1.5.0-rc.2 check.
const T1_LEAVES: [(&str, &str, &[usize]); 10] = [
    ("power_on.settings.tracking.profile", r#""sport""#, &[1]),
    ("power_on.settings.focus.mode", r#""continuous""#, &[2]),
    ("power_on.settings.focus.region", r#""global""#, &[3]),
    ("power_on.settings.exposure.mode", r#""auto""#, &[6]),
    ("power_on.settings.exposure.region", r#""global""#, &[7]),
    ("power_on.settings.exposure.compensation", "12", &[8]),
    ("power_on.settings.image.contrast", "60", &[20]),
    ("power_on.settings.image.saturation", "40", &[21]),
    ("power_on.settings.image.sharpness", "70", &[22]),
    ("power_on.settings.image.hue", "45", &[23]),
];

/// Each write is one read and one write of the block: query `0x3e84`, then framed `0x3e44`
/// with nothing after it (the camera sends no reply to it, measured 2026-12-05; the readback
/// is the next poll of `0x3e84`).
#[test]
fn a_start_setting_reads_the_block_and_writes_it_once() {
    let unset = hex(UNSET_BLOCK);
    for (leaf, value, _) in T1_LEAVES {
        let (frames, _) = write_start(&unset, leaf, serde_json::from_str(value).unwrap());
        let query = obsbot_device::contract::Frame::Query {
            selector: 2,
            receiver: 0x04,
            command: 0x3e84,
        };
        assert_eq!(frames, [query, framed(0x3e44)], "{leaf}");
    }
}

/// The bytes a start setting's mode fills when they are not set: the rest of its group.
fn group_of(leaf: &str) -> &'static [usize] {
    match leaf {
        "power_on.settings.focus.mode" => &[3],
        "power_on.settings.exposure.mode" => &[7, 8],
        _ => &[],
    }
}

/// The values of the session written one at a time from the unset block give the session's
/// block in every byte they own, and each write leaves every other byte as the camera
/// reported it (the start mode, the groups of the other leaves, the stale bytes the vendor app
/// leaves behind), but for a mode the unset rest of its group, which it fills. The result
/// reads back as the session's values; its white balance group, which no `set` writes with a
/// value, is there from the start, as a block the vendor app stored.
#[test]
fn start_settings_patch_only_their_own_bytes_and_give_the_measured_block() {
    use obsbot_device::models::tiny2lite::decode;
    let t1 = hex(MEASURED_T1);
    let mut block = hex(UNSET_BLOCK);
    block[13..16].copy_from_slice(&t1[13..16]);
    for (leaf, value, owned) in T1_LEAVES {
        let (_, written) = write_start(&block, leaf, serde_json::from_str(value).unwrap());
        for (i, (before, after)) in block.iter().zip(&written).enumerate() {
            if owned.contains(&i) {
                assert_eq!(*after, t1[i], "{leaf}: byte {i} as measured");
            } else if !group_of(leaf).contains(&i) {
                assert_eq!(after, before, "{leaf}: byte {i} kept");
            }
        }
        block = written;
    }
    assert_eq!(decode::start_settings(&block), decode::start_settings(&t1));
}

// The rc.1 check (2026-12-05): `exposure.mode=auto` written on an unset group stored byte 6
// `01` with byte 7 `ff` and byte 8 `80`; at the next boot the camera applied region 255 live
// and skipped the rest of the block (compensation, contrast, saturation). With the whole
// group stored, the whole block applied. A mode stores its group whole.

/// The rc.1 patch, as the daemon applies it (the model's order, mode first): the stored
/// exposure group is whole, the region from the camera's live one (face in the status block),
/// the compensation as written; the exposure mode alone fills the compensation from the
/// live one too (here 9), in the block's encoding (live 12 is block 12, measured).
#[test]
fn a_start_mode_written_alone_stores_its_whole_group() {
    let leaves = [
        "power_on.settings.image.contrast",
        "power_on.settings.image.saturation",
        "power_on.settings.exposure.mode",
        "power_on.settings.exposure.compensation",
    ];
    let values = [json!(60), json!(40), json!("auto"), json!(12)];
    let (cam, _) = model(recorded());
    let mut block = hex(UNSET_BLOCK);
    for leaf in cam.order(&leaves) {
        let at = leaves.iter().position(|l| *l == leaf).unwrap();
        block = write_start(&block, &leaf, values[at].clone()).1;
    }
    assert_eq!(
        &block[6..9],
        [0x01, 0x01, 12],
        "mode auto, region face, +12"
    );
    assert_eq!(&block[20..22], [60, 40]);
    // the mode alone: the live compensation, 12 on this camera
    let unset = hex(UNSET_BLOCK);
    let live = recorded().ctrl(0x0098_091c, 12);
    let (_, alone) = write_start_on(
        live,
        &unset,
        "power_on.settings.exposure.mode",
        json!("auto"),
    );
    let mut want = unset.clone();
    want[6..9].copy_from_slice(&[0x01, 0x01, 12]);
    assert_eq!(alone, want, "only the exposure group changes");
}

/// The focus group the same way: `focus.mode=continuous` stores the live focus region (status
/// byte 0x0d) at byte 3.
#[test]
fn the_focus_mode_stores_its_whole_group() {
    let unset = hex(UNSET_BLOCK);
    let mut status = block(STATUS);
    status[0x0d] = 0; // live focus region global
    let (_, focus) = write_start_on(
        recorded().buffer(6, status),
        &unset,
        "power_on.settings.focus.mode",
        json!("continuous"),
    );
    assert_eq!(&focus[2..4], [0x01, 0x00]);
}

/// The fill stores no white balance: a manual group at 5000 K (the live default the rc.2 fill
/// wrote) made the camera apply none of the start settings at power-on, 3800 K applied
/// (1.5.0-rc.2 check, 2026-12-05). No mode, the white balance mode with a value included,
/// adds a byte of 13-15, on an unset block or on one the vendor app stored, with the live
/// manual temperature known.
#[test]
fn the_fill_never_touches_the_white_balance_group() {
    use obsbot_device::models::tiny2lite::write::whole_group;
    let (cam, _) = model(recorded());
    let desc = cam.description().clone();
    let live: obsbot_proto::Values = [
        ("exposure.region", json!("face")),
        ("exposure.compensation", json!(9)),
        ("focus.region", json!("global")),
        ("image.white_balance.auto", json!(false)),
        ("image.white_balance.temperature", json!(5000)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    for block in [hex(UNSET_BLOCK), hex(MEASURED_T1)] {
        for (leaf, value) in [
            ("power_on.settings.exposure.mode", json!("auto")),
            ("power_on.settings.focus.mode", json!("continuous")),
            ("power_on.settings.image.white_balance.auto", json!(false)),
            ("power_on.settings.image.white_balance.auto", Value::Null),
        ] {
            let fill = whole_group(&desc, &live, leaf, &value, &block, &[])
                .unwrap_or_else(|e| panic!("{leaf} = {value}: {e}"));
            assert!(
                fill.iter().all(|(at, _)| !(13..16).contains(at)),
                "{leaf} = {value} fills {fill:?}"
            );
        }
    }
}

/// A dependent already set stays: a mode written again over a whole group changes nothing,
/// a stale region the vendor app left (a value, under an unset mode) is kept and only the
/// compensation is filled; a dependent set later patches only its own byte.
#[test]
fn a_set_dependent_stays_and_a_later_one_patches_only_its_byte() {
    let t1 = hex(MEASURED_T1);
    let (_, again) = write_start(&t1, "power_on.settings.exposure.mode", json!("auto"));
    assert_eq!(
        again, t1,
        "global and 12 stay (the live ones are face and 9)"
    );
    let mut stale = hex(UNSET_BLOCK);
    stale[7] = 0x00;
    let (_, filled) = write_start(&stale, "power_on.settings.exposure.mode", json!("auto"));
    assert_eq!(&filled[6..9], [0x01, 0x00, 9]);
    let (_, later) = write_start(
        &filled,
        "power_on.settings.exposure.compensation",
        json!(14),
    );
    let mut want = filled.clone();
    want[8] = 14;
    assert_eq!(later, want);
}

/// No value to fill with: the live region not read yet, or read as one the block cannot
/// hold (`raw:255`, as after the rc.1 boot) and no default. The mode is refused, the block is
/// not written, and the message names the leaf to set first.
#[test]
fn a_start_mode_with_no_value_for_its_group_is_refused() {
    use obsbot_device::contract::Frame;
    let unset = hex(UNSET_BLOCK);
    let query = Frame::Query {
        selector: 2,
        receiver: 0x04,
        command: 0x3e84,
    };
    for (leaf, value, first) in [
        (
            "power_on.settings.exposure.mode",
            json!("auto"),
            "exposure.region",
        ),
        (
            "power_on.settings.focus.mode",
            json!("continuous"),
            "focus.region",
        ),
    ] {
        // not read
        let (mut cam, log) = model(recorded().answer(0x04, 0x3e84, &unset));
        let e = cam.apply(leaf, &value, &Ctx::none()).unwrap_err();
        assert!(e.to_string().contains(&format!("set {first} first")), "{e}");
        let sent: Vec<Frame> = log
            .sent()
            .into_iter()
            .map(|s| match s {
                obsbot_device::transport::replay::Sent::Xu { selector, data } => {
                    obsbot_device::transport::checked::classify(
                        &obsbot_device::models::tiny2lite::model::SELECTORS,
                        selector,
                        &data,
                    )
                    .unwrap()
                }
                _ => panic!("{leaf}: no UVC control"),
            })
            .collect();
        assert_eq!(sent, [query], "{leaf}: the read only");
    }
    // read as raw:255
    let mut status = block(STATUS);
    status[0x07] = 0xff;
    let (mut cam, log) = model(recorded().buffer(6, status).answer(0x04, 0x3e84, &unset));
    cam.read("status", &Ctx::none()).unwrap();
    let e = cam
        .apply(
            "power_on.settings.exposure.mode",
            &json!("auto"),
            &Ctx::none(),
        )
        .unwrap_err();
    assert!(e.to_string().contains("set exposure.region first"), "{e}");
    assert!(payloads(&log).is_empty(), "no 0x3e44");
}

/// `null` puts back the "not set" of the leaf's group (capture 08): `ff`, and for the exposure
/// group `ff` at byte 6 and `80` at byte 8 (byte 7 stays); every other byte stays as read.
#[test]
fn a_null_start_setting_writes_the_unset_pattern_of_its_group() {
    let t1 = hex(MEASURED_T1);
    let rows: &[(&str, &[(usize, u8)])] = &[
        ("power_on.settings.tracking.profile", &[(1, 0xff)]),
        ("power_on.settings.focus.mode", &[(2, 0xff)]),
        ("power_on.settings.exposure.mode", &[(6, 0xff), (8, 0x80)]),
        ("power_on.settings.image.white_balance.auto", &[(13, 0xff)]),
        ("power_on.settings.image.contrast", &[(20, 0xff)]),
        ("power_on.settings.image.saturation", &[(21, 0xff)]),
        ("power_on.settings.image.sharpness", &[(22, 0xff)]),
        ("power_on.settings.image.hue", &[(23, 0xff)]),
    ];
    for (leaf, unset) in rows {
        let (_, written) = write_start(&t1, leaf, Value::Null);
        let mut want = t1.clone();
        for (at, b) in *unset {
            want[*at] = *b;
        }
        assert_eq!(written, want, "{leaf} = null");
    }
    // the session's own restore: every group back to not set gives the unset block again
    let mut block = t1;
    for (leaf, _) in rows {
        block = write_start(&block, leaf, Value::Null).1;
    }
    let unset = hex(UNSET_BLOCK);
    for i in [1, 2, 6, 8, 13, 20, 21, 22, 23] {
        assert_eq!(block[i], unset[i], "byte {i}");
    }
}

/// The block's tracking profile is not the live one: sport is `01` there (applied as sport
/// at power-on, measured 2026-12-05), `02` live; standard `00` (capture 08b). headroom has no
/// block value: the description refuses it, and the model sends nothing for it.
#[test]
fn the_start_profile_has_the_block_encoding() {
    use obsbot_proto::validate::{Fit, check_value};
    let unset = hex(UNSET_BLOCK);
    let leaf = "power_on.settings.tracking.profile";
    assert_eq!(write_start(&unset, leaf, json!("sport")).1[1], 0x01);
    assert_eq!(write_start(&unset, leaf, json!("standard")).1[1], 0x00);
    let (cam, _) = model(recorded());
    let s = &cam.description().settings[leaf];
    assert!(check_value(s, &json!("headroom"), Fit::Write).is_err());
    let (mut cam, log) = model(recorded().answer(0x04, 0x3e84, &unset));
    assert!(cam.apply(leaf, &json!("headroom"), &Ctx::none()).is_err());
    assert!(log.sent().is_empty(), "nothing sent, not even the read");
}

/// The start white balance is read and cleared only (1.5.0-rc.2 check, 2026-12-05: a block
/// with manual white balance at 5000 K made the camera apply none of the start settings at
/// power-on, 3800 K applied; which temperatures the firmware takes is unknown). A `set` of
/// either mode value or of a temperature is refused as read-only before anything is sent,
/// `null` on the mode passes (and writes `ff` at byte 13, the null test above); the model
/// itself sends nothing for a value, not even the read of the block.
#[test]
fn the_start_white_balance_is_only_cleared() {
    use obsbot_proto::state::{Patch, State};
    use obsbot_proto::validate::validate_set;
    let auto = "power_on.settings.image.white_balance.auto";
    let temperature = "power_on.settings.image.white_balance.temperature";
    let (cam, _) = model(recorded());
    let desc = cam.description().clone();
    let state = State::new(true);
    let patch = |leaf: &str, v: &Value| {
        let mut p = serde_json::Map::new();
        p.insert(leaf.to_string(), v.clone());
        Patch(p)
    };
    for (leaf, value) in [
        (auto, json!(false)),
        (auto, json!(true)),
        (temperature, json!(3800)),
        (temperature, json!(5000)),
        (temperature, Value::Null),
    ] {
        let refusal = validate_set(&desc, &state, &patch(leaf, &value)).unwrap_err();
        assert_eq!(
            refusal.code,
            obsbot_proto::ErrorCode::Invalid,
            "{leaf} = {value}"
        );
        assert!(refusal.message.contains("read-only"), "{}", refusal.message);
    }
    assert!(validate_set(&desc, &state, &patch(auto, &Value::Null)).is_ok());
    let unset = hex(UNSET_BLOCK);
    for (leaf, value) in [(auto, json!(false)), (temperature, json!(3800))] {
        let (mut cam, log) = model(recorded().answer(0x04, 0x3e84, &unset));
        assert!(cam.apply(leaf, &value, &Ctx::none()).is_err(), "{leaf}");
        assert!(log.sent().is_empty(), "{leaf}: nothing sent");
    }
}

/// A start pose set after a settings write keeps the settings: `power_on.set_pose` writes the
/// block it reads back unchanged (4.4).
#[test]
fn a_start_pose_after_a_settings_write_keeps_the_settings() {
    let unset = hex(UNSET_BLOCK);
    let (_, written) = write_start(&unset, "power_on.settings.image.hue", json!(45));
    let (mut cam, log) = model(recorded().answer(0x04, 0x3e84, &written));
    let p = json!({"pose": {"pan": 0, "tilt": 0, "zoom": 1}});
    let p = p.as_object().unwrap().clone();
    cam.act(
        "power_on.set_pose",
        &p,
        &obsbot_proto::State::new(true),
        &Ctx::none(),
    )
    .unwrap();
    let sent = payloads(&log);
    assert_eq!(sent.len(), 2, "0x3ec4, then 0x3e44");
    assert_eq!(sent[1], written);
    assert_eq!(sent[1][23], 45);
}

/// A patch with several `power_on.settings.*` leaves writes the block once per leaf, and the
/// camera answers no `0x3e44`: the read for the next leaf keeps the settle gap to the write
/// before it, or it could read the block from before that write and put its old byte back
/// (the camera shows a write 0.5 s after it, measured 2026-12-05; sooner was not measured).
/// The first read of a model waits for nothing.
#[test]
fn a_second_start_write_reads_the_block_only_after_the_settle_gap() {
    use obsbot_device::family::link::Timing;
    use obsbot_device::models::tiny2lite::model::{SELECTORS, Tiny2Lite};
    use obsbot_device::transport::checked::classify;
    use obsbot_device::transport::replay::Sent;
    use std::time::{Duration, Instant};
    let gap = Duration::from_millis(250);
    let timing = Timing {
        settle_gap: gap,
        ..Timing::instant()
    };
    let replay = recorded().answer(0x04, 0x3e84, &hex(UNSET_BLOCK));
    let log = replay.log();
    let mut cam = Tiny2Lite::checked(replay, seq(1), timing);
    // the live focus region the mode fills its group from (a read sends nothing)
    cam.read("status", &Ctx::none()).unwrap();
    let mut apply = |leaf: &str, value: Value| {
        let start = Instant::now();
        cam.apply(leaf, &value, &Ctx::none()).unwrap();
        start.elapsed()
    };
    let first = apply("power_on.settings.focus.mode", json!("continuous"));
    let second = apply("power_on.settings.focus.region", json!("global"));
    let third = apply("power_on.start.mode", json!("close_up"));
    assert!(first < gap, "no write before it: read at once");
    assert!(second >= gap - Duration::from_millis(5), "{second:?}");
    assert!(third >= gap - Duration::from_millis(5), "{third:?}");
    // two reads, two writes, alternating: each write is built from its own read
    let sent: Vec<bool> = log
        .sent()
        .into_iter()
        .map(|s| match s {
            Sent::Xu { selector, data } => matches!(
                classify(&SELECTORS, selector, &data).unwrap(),
                obsbot_device::contract::Frame::Query { .. }
            ),
            Sent::Ctrl { .. } => panic!("no UVC control"),
        })
        .collect();
    assert_eq!(sent, [true, false, true, false, true, false]);
}

/// The start pose reads the block like a settings write does: after one it keeps the gap too.
#[test]
fn a_start_pose_after_a_start_write_keeps_the_settle_gap() {
    use obsbot_device::family::link::Timing;
    use obsbot_device::models::tiny2lite::model::Tiny2Lite;
    use std::time::{Duration, Instant};
    let gap = Duration::from_millis(250);
    let timing = Timing {
        settle_gap: gap,
        ..Timing::instant()
    };
    let replay = recorded().answer(0x04, 0x3e84, &hex(UNSET_BLOCK));
    let mut cam = Tiny2Lite::checked(replay, seq(1), timing);
    cam.apply("power_on.settings.image.hue", &json!(45), &Ctx::none())
        .unwrap();
    let p = json!({"pose": {"pan": 0, "tilt": 0, "zoom": 1}});
    let p = p.as_object().unwrap().clone();
    let start = Instant::now();
    cam.act(
        "power_on.set_pose",
        &p,
        &obsbot_proto::State::new(true),
        &Ctx::none(),
    )
    .unwrap();
    assert!(start.elapsed() >= gap - Duration::from_millis(5));
}
