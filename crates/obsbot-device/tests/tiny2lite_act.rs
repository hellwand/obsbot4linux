// SPDX-License-Identifier: GPL-3.0-or-later

//! The Tiny 2 Lite model's actions and checks on a recorded camera (replay transport): each
//! action sends the frames of its ledger row and nothing else (spec 2, 15.1 rows 88 and 90).

mod support;

use obsbot_device::contract::{Camera, CameraError, Ctx};
use obsbot_proto::{ErrorCode, Params, State};
use serde_json::{Value, json};
use support::*;

fn params(v: Value) -> Params {
    v.as_object().unwrap().clone()
}

/// The published state the actions see: one preset in slot 0, one view with id 0, mirror and
/// invert off.
fn state() -> State {
    let mut s = State::new(true);
    s.set(
        "presets",
        json!([{"slot": 0, "name": "Desk", "pose": {"pan": 12.5, "tilt": 3.3, "zoom": 1.5}}]),
    );
    s.set(
        "views",
        json!([{"id": 0, "name": "Bereich1", "pose": {"pan": 0.2, "tilt": 0, "zoom": 1.48}}]),
    );
    s.set("image.mirror", json!(false));
    s.set("gimbal.invert", json!(false));
    s
}

fn run(
    action: &str,
    p: Value,
    st: &State,
) -> (
    Option<Params>,
    Vec<obsbot_device::contract::Frame>,
    Vec<Vec<u8>>,
) {
    let (mut cam, log) = model(recorded());
    let p = params(p);
    cam.check(action, &p, st).unwrap();
    let result = cam.act(action, &p, st, &Ctx::none()).unwrap();
    (result, commands(&log), payloads(&log))
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn a_gimbal_move_sends_only_the_move() {
    // spec 2 and 15.1 row 88: no short 16 02 (tracking static) before the move
    let (_, frames, data) = run("gimbal.move", json!({"pan": 100, "tilt": -30}), &state());
    assert_eq!(frames, [framed(0x6444)]);
    // roll kept (-1000), pitch +30 (tilt -30 is down), yaw 100
    assert_eq!(data, [floats(&[-1000.0, 30.0, 100.0])]);
    // a missing axis keeps its position (4.4): -1000 in its place
    let (_, _, data) = run("gimbal.move", json!({"tilt": 20}), &state());
    assert_eq!(data, [floats(&[-1000.0, -20.0, -1000.0])]);
    // with speed: 0x6544, three speeds then the targets
    let (_, frames, data) = run(
        "gimbal.move",
        json!({"pan": 20, "tilt": 10, "speed": 5}),
        &state(),
    );
    assert_eq!(frames, [framed(0x6544)]);
    assert_eq!(data, [floats(&[5.0, 5.0, 5.0, -1000.0, -10.0, 20.0])]);
}

#[test]
fn a_timed_gimbal_move_sends_the_same_time_for_every_moved_axis() {
    // 0x65c4: three i32 ms (roll, pitch, yaw), then the targets; one time for all moved axes,
    // because unequal times make the slower axis run past its target (measured, #80)
    let (_, frames, data) = run(
        "gimbal.move",
        json!({"pan": 20, "tilt": -5, "time": 2.5}),
        &state(),
    );
    assert_eq!(frames, [framed(0x65c4)]);
    let mut want = Vec::new();
    for ms in [0i32, 2500, 2500] {
        want.extend(ms.to_le_bytes());
    }
    want.extend(floats(&[-1000.0, 5.0, 20.0]));
    assert_eq!(data, [want]);
    // a kept axis gets 0 ms
    let (_, _, data) = run("gimbal.move", json!({"pan": 20, "time": 2}), &state());
    assert_eq!(data[0][..12], [0, 0, 0, 0, 0, 0, 0, 0, 0xd0, 7, 0, 0]);
}

#[test]
fn a_gimbal_move_takes_a_speed_or_a_time_not_both() {
    let (cam, _) = model(recorded());
    let refused = cam
        .check(
            "gimbal.move",
            &params(json!({"pan": 5, "speed": 5, "time": 2})),
            &state(),
        )
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
}

#[test]
fn a_gimbal_move_needs_an_axis() {
    let (cam, _) = model(recorded());
    let refused = cam
        .check("gimbal.move", &params(json!({"speed": 5})), &state())
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Invalid);
}

#[test]
fn a_gimbal_move_with_speed_stays_at_or_below_tilt_80() {
    // U-9 (CAM-17, 2026-11-25): with a speed, tilt 89 never arrived (the gimbal did not move
    // at all), tilt 80 does (#98). The model refuses what the camera would silently drop;
    // without a speed the tilt keeps the description's range.
    let (cam, _) = model(recorded());
    let check = |p: Value| cam.check("gimbal.move", &params(p), &state());
    let refused = check(json!({"tilt": 81, "speed": 50})).unwrap_err();
    assert_eq!(refused.code, ErrorCode::OutOfRange);
    assert_eq!(refused.path.as_deref(), Some("tilt"));
    assert!(check(json!({"tilt": 80, "speed": 50})).is_ok());
    assert!(check(json!({"tilt": 89})).is_ok());
    // a time is held to the same measured range (#80: tilt 80 arrives at 0.5 s and 10 s)
    let refused = check(json!({"tilt": 81, "time": 2})).unwrap_err();
    assert_eq!(refused.code, ErrorCode::OutOfRange);
    assert!(check(json!({"tilt": 80, "time": 2})).is_ok());
    assert!(check(json!({"pan": 30, "speed": 100})).is_ok());
}

#[test]
fn a_gimbal_turn_sends_only_the_turn_with_the_yaw_sign_of_mirror_xor_invert() {
    let (_, frames, data) = run(
        "gimbal.turn",
        json!({"pan_speed": 5, "keep": true}),
        &state(),
    );
    assert_eq!(
        frames,
        [framed(0x6484)],
        "no tracking switch before it (15.1 row 88)"
    );
    // mirror and invert off: a positive pan speed is a negative yaw on the wire (#98)
    assert_eq!(data, [floats(&[0.0, 0.0, -5.0])]);
    let mut mirrored = state();
    mirrored.set("image.mirror", json!(true));
    let (_, _, data) = run(
        "gimbal.turn",
        json!({"pan_speed": 5, "tilt_speed": 3}),
        &mirrored,
    );
    assert_eq!(data, [floats(&[0.0, -3.0, 5.0])]);
    let mut both = mirrored.clone();
    both.set("gimbal.invert", json!(true));
    let (_, _, data) = run("gimbal.turn", json!({"pan_speed": 5}), &both);
    assert_eq!(data, [floats(&[0.0, 0.0, -5.0])]);
}

#[test]
fn a_gimbal_turn_is_refused_until_mirror_and_invert_are_read() {
    let (cam, _) = model(recorded());
    let mut unread = state();
    unread.set("gimbal.invert", Value::Null);
    let refused = cam
        .check("gimbal.turn", &params(json!({"pan_speed": 5})), &unread)
        .unwrap_err();
    assert_eq!(
        (refused.code, refused.path.as_deref()),
        (ErrorCode::Conflict, Some("gimbal.invert"))
    );
    let refused = cam
        .check("gimbal.turn", &params(json!({"keep": true})), &state())
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Invalid, "no speed at all");
}

#[test]
fn stops_and_zoom_moves() {
    let (_, frames, _) = run("gimbal.stop", json!({}), &state());
    assert_eq!(frames, [framed(0x6704)]);
    let (_, frames, _) = run("zoom.stop", json!({}), &state());
    assert_eq!(frames, [framed(0x68c4)]);
    for (speed, raw) in [("slow", 10i32), ("medium", 30), ("fast", 50)] {
        let (_, frames, data) = run(
            "zoom.move",
            json!({"factor": 2.5, "speed": speed}),
            &state(),
        );
        assert_eq!(frames, [framed(0x6884)]);
        let mut want = raw.to_le_bytes().to_vec();
        want.extend(2.5f32.to_le_bytes());
        assert_eq!(data, [want], "{speed}");
    }
}

#[test]
fn a_preset_saved_without_a_name_gets_none() {
    // 15.1 row 90: one frame, no rename; slot 1 is empty, so it is created at the live pose
    let (_, frames, data) = run("preset.save", json!({"slot": 1}), &state());
    assert_eq!(frames, [framed(0x3944)]);
    let mut want = 1u32.to_le_bytes().to_vec();
    // live pose of the recording: pan 25, tilt 10 up (pitch -10), zoom 1.6
    want.extend(floats(&[25.0, -10.0, 0.0, 1.6, -1000.0]));
    assert_eq!(data, [want]);
}

#[test]
fn a_preset_saved_with_a_name_is_saved_then_renamed() {
    // slot 0 holds a preset: the update frame, then the name
    let (_, frames, data) = run(
        "preset.save",
        json!({"slot": 0, "name": "Door", "pose": {"pan": 1, "tilt": 2, "zoom": 1}}),
        &state(),
    );
    assert_eq!(frames, [framed(0x3e04), framed(0x3a84)]);
    let mut name = 0u32.to_le_bytes().to_vec();
    name.extend(b"Door");
    assert_eq!(data[1], name);
}

#[test]
fn a_name_the_camera_cannot_take_stops_the_save_before_any_frame() {
    // audit: the pose went out before the name was checked
    let (mut cam, log) = model(recorded());
    let p = params(json!({"slot": 0, "name": "Küche"}));
    assert!(cam.act("preset.save", &p, &state(), &Ctx::none()).is_err());
    assert!(log.sent().is_empty(), "not even the live pose was read");
    let refused = cam
        .check(
            "preset.save",
            &params(json!({"slot": 0, "name": ""})),
            &state(),
        )
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::OutOfRange);
}

#[test]
fn slot_and_id_actions_are_refused_for_an_empty_slot_an_unknown_id_or_an_unread_list() {
    let (cam, _) = model(recorded());
    let conflict =
        |action: &str, p: Value, st: &State| cam.check(action, &params(p), st).unwrap_err().code;
    for action in ["preset.recall", "preset.delete", "power_on.use_preset"] {
        assert_eq!(
            conflict(action, json!({"slot": 2}), &state()),
            ErrorCode::Conflict,
            "{action}"
        );
    }
    assert_eq!(
        conflict("preset.rename", json!({"slot": 2, "name": "x"}), &state()),
        ErrorCode::Conflict
    );
    for action in ["view.go", "view.delete"] {
        assert_eq!(
            conflict(action, json!({"id": 5}), &state()),
            ErrorCode::Conflict
        );
    }
    let mut unread = state();
    unread.unread.push("presets".into());
    unread.unread.push("views".into());
    assert_eq!(
        conflict("preset.save", json!({"slot": 0}), &unread),
        ErrorCode::Conflict
    );
    assert_eq!(
        conflict("preset.recall", json!({"slot": 0}), &unread),
        ErrorCode::Conflict
    );
    assert_eq!(
        conflict("view.save", json!({"name": "x"}), &unread),
        ErrorCode::Conflict
    );
    // a used slot and a known id pass
    assert!(
        cam.check("preset.recall", &params(json!({"slot": 0})), &state())
            .is_ok()
    );
    assert!(
        cam.check("view.go", &params(json!({"id": 0})), &state())
            .is_ok()
    );
}

#[test]
fn preset_actions() {
    let (_, frames, data) = run("preset.recall", json!({"slot": 0}), &state());
    assert_eq!(frames, [framed(0x39c4)]);
    let mut want = 0u32.to_le_bytes().to_vec();
    want.extend(floats(&[1.0, 1.0, 1.0, 1.0]));
    assert_eq!(data, [want]);
    // with a speed: the first scalar is speed / 50 (measured, #80)
    let (_, _, data) = run("preset.recall", json!({"slot": 0, "speed": 10}), &state());
    let mut want = 0u32.to_le_bytes().to_vec();
    want.extend(floats(&[0.2, 1.0, 1.0, 1.0]));
    assert_eq!(data, [want]);
    let (_, frames, _) = run(
        "preset.rename",
        json!({"slot": 0, "name": "Desk"}),
        &state(),
    );
    assert_eq!(frames, [framed(0x3a84)]);
    let (_, frames, data) = run("preset.delete", json!({"slot": 0}), &state());
    assert_eq!(frames, [framed(0x3984)]);
    assert_eq!(data[0], 0u32.to_le_bytes());
}

/// The actions block of capture 10 (seq 363) after the slot, with byte 0 = `x`, as the camera
/// session of 2026-12-04 sent it.
fn block(slot: u32, x: u8) -> Vec<u8> {
    let mut b = slot.to_le_bytes().to_vec();
    b.push(x);
    b.extend(
        hex::decode(
            "ffffffffffffff80ffffffffffffff00000000ffffffff00ffffffffffffffff00000000000000",
        )
        .unwrap(),
    );
    b
}

#[test]
fn a_preset_mode_is_one_actions_frame_for_its_slot() {
    // #105, measured 2026-12-04: the lead word is the slot, byte 0 the mode applied on recall
    for (mode, x) in [
        ("close_up", 0x02),
        ("static", 0xff),
        ("normal", 0x00),
        ("keep", 0x80),
    ] {
        let (result, frames, data) = run(
            "preset.set_mode",
            json!({"slot": 0, "mode": mode}),
            &state(),
        );
        assert_eq!(result, None, "write-only: nothing comes back");
        assert_eq!(frames, [framed(0x3d84)], "{mode}");
        assert_eq!(data, [block(0, x)], "{mode}");
    }
}

#[test]
fn a_preset_mode_is_refused_for_a_slot_that_holds_no_preset() {
    // the camera takes a write to a missing preset without a word and keeps nothing: the model
    // knows the list, so it refuses before any frame
    let (cam, log) = model(recorded());
    let refused = cam
        .check(
            "preset.set_mode",
            &params(json!({"slot": 2, "mode": "normal"})),
            &state(),
        )
        .unwrap_err();
    assert_eq!(
        (refused.code, refused.path.as_deref()),
        (ErrorCode::Conflict, Some("slot"))
    );
    let mut unread = state();
    unread.unread.push("presets".into());
    let refused = cam
        .check(
            "preset.set_mode",
            &params(json!({"slot": 0, "mode": "normal"})),
            &unread,
        )
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert!(commands(&log).is_empty());
}

#[test]
fn a_save_with_a_mode_writes_the_mode_last_and_one_without_writes_none() {
    // the save (and the name) first, then the actions block for the same slot (#105)
    let pose = json!({"pan": 10, "tilt": 5, "zoom": 1.5});
    let (_, frames, data) = run(
        "preset.save",
        json!({"slot": 0, "name": "Desk", "pose": pose, "mode": "close_up"}),
        &state(),
    );
    assert_eq!(frames, [framed(0x3e04), framed(0x3a84), framed(0x3d84)]);
    assert_eq!(data[2], block(0, 0x02));
    let (_, frames, data) = run(
        "preset.save",
        json!({"slot": 1, "pose": pose, "mode": "static"}),
        &state(),
    );
    assert_eq!(frames, [framed(0x3944), framed(0x3d84)]);
    assert_eq!(data[1], block(1, 0xff));
    // without `mode` the preset keeps whatever it carries: no 0x3d84
    let (_, frames, _) = run("preset.save", json!({"slot": 1, "pose": pose}), &state());
    assert_eq!(frames, [framed(0x3944)]);
}

#[test]
fn a_save_does_not_take_keep() {
    // `keep` is a mode of an existing preset only: a new preset has no mode to keep
    let (cam, _) = model(recorded());
    let d = cam.description();
    let values = |a: &str| d.actions[a].params["mode"].values.clone();
    assert!(!values("preset.save").contains(&"keep".to_string()));
    assert!(values("preset.set_mode").contains(&"keep".to_string()));
}

#[test]
fn a_view_is_saved_under_the_lowest_free_id_and_named() {
    let (result, frames, data) = run("view.save", json!({"name": "Door"}), &state());
    assert_eq!(result, Some(params(json!({"id": 1}))));
    assert_eq!(frames, [framed(0x1384), framed(0x1544)]);
    assert_eq!(data[0][..4], 1u32.to_le_bytes());
    let mut name = 1u32.to_le_bytes().to_vec();
    name.extend(b"Door");
    assert_eq!(data[1], name);
    let (_, frames, _) = run("view.go", json!({"id": 0}), &state());
    assert_eq!(frames, [framed(0x1604)]);
    let (_, frames, _) = run("view.rename", json!({"id": 0, "name": "Desk"}), &state());
    assert_eq!(frames, [framed(0x1544)]);
    let (_, frames, _) = run("view.delete", json!({"id": 0}), &state());
    assert_eq!(frames, [framed(0x13c4)]);
}

#[test]
fn return_poses_go_returns_and_the_hand_area_reset() {
    let (_, frames, data) = run("zone.return_here", json!({}), &state());
    assert_eq!(frames, [framed(0x4e84)]);
    let mut want = 0u32.to_le_bytes().to_vec();
    want.extend(floats(&[25.0, -10.0, 0.0, 1.6, 0.0]));
    assert_eq!(data, [want.clone()]);
    let (_, frames, data) = run("hand.return_here", json!({}), &state());
    assert_eq!(frames, [framed(0x24c4)]);
    assert_eq!(data, [want]);
    for (action, command) in [
        ("zone.go_return", 0x4f44),
        ("hand.go_return", 0x2584),
        ("hand.return_clear", 0x2544),
    ] {
        let (_, frames, data) = run(action, json!({}), &state());
        assert_eq!(frames, [framed(command)], "{action}");
        assert_eq!(data, [Vec::<u8>::new()], "{action}: no data");
    }
    let (_, frames, _) = run("hand.area_reset", json!({}), &state());
    assert_eq!(
        frames,
        [
            framed(0x25c4),
            framed(0x2604),
            framed(0x2644),
            framed(0x2684)
        ]
    );
}

#[test]
fn the_start_pose_is_set_and_the_block_written_back_unchanged() {
    let block =
        hex("00ffffffffffffff80ffffffffffffff00000000ffffffff00000000000000000000000000000000");
    let (_, frames, data) = run(
        "power_on.set_pose",
        json!({"pose": {"pan": -3, "tilt": 17.1, "zoom": 1}}),
        &state(),
    );
    assert_eq!(frames, [framed(0x3ec4), framed(0x3e44)]);
    let mut pose = 3u32.to_le_bytes().to_vec();
    pose.extend(floats(&[-3.0, -17.1, 0.0, 1.0, 0.0]));
    assert_eq!(
        data,
        [pose, block.clone()],
        "the start mode and the settings stay (4.4)"
    );
    let (_, frames, data) = run("power_on.use_current", json!({}), &state());
    assert_eq!(frames, [framed(0x3ec4), framed(0x3e44)]);
    assert_eq!(data[1], block);
    let (_, frames, data) = run("power_on.use_preset", json!({"slot": 0}), &state());
    assert_eq!(frames, [framed(0x3ec4), framed(0x3e44)]);
    let mut pose = 0u32.to_le_bytes().to_vec();
    pose.extend(floats(&[12.5, -3.3, 0.0, 1.5, 0.0]));
    assert_eq!(
        data[0], pose,
        "the slot's pose from the presets list, lead = slot"
    );
    let (_, frames, data) = run("power_on.go", json!({}), &state());
    assert_eq!(
        (frames, data),
        (vec![short(0x00)], vec![vec![0x00, 0x01, 0x01]])
    );
}

#[test]
fn a_start_block_with_settings_is_written_back_with_the_settings() {
    // capture 08b: a block with the start mode and picture settings set
    let block =
        hex("feffff010000ff010c32001000ffd80e00000000ffffffff00000000000000000000000000000000");
    let (mut cam, log) = model(recorded().answer(0x04, 0x3e84, &block));
    let p = params(json!({"pose": {"pan": 0, "tilt": 0, "zoom": 1}}));
    cam.act("power_on.set_pose", &p, &state(), &Ctx::none())
        .unwrap();
    assert_eq!(
        payloads(&log)[1],
        block,
        "the start mode and the settings stay (4.4)"
    );
}

#[test]
fn a_short_initial_state_block_stops_the_start_pose_before_any_frame() {
    let (mut cam, log) = model(recorded().answer(0x04, 0x3e84, &[0; 10]));
    let p = params(json!({"pose": {"pan": 0, "tilt": 0, "zoom": 1}}));
    assert!(matches!(
        cam.act("power_on.set_pose", &p, &state(), &Ctx::none()),
        Err(CameraError::NoAnswer(_))
    ));
    assert!(commands(&log).is_empty());
}

/// A sleep keeps `WAKE_GAP` to the last wake the model sent: sent sooner, the camera drops it
/// and stays awake (measured 2026-11-26: dropped 4 of 4 times 0.3 s after the reply to a
/// wake, none of 14 at 2 s; the check script's asleep rows sleep right after the previous
/// row's wake). A sleep with no wake before it, or long enough after one, is sent at once.
#[test]
fn a_sleep_keeps_the_wake_gap_to_the_last_wake() {
    use obsbot_device::family::link::Timing;
    use obsbot_device::models::tiny2lite::model::Tiny2Lite;
    use std::time::{Duration, Instant};
    let gap = Duration::from_millis(300);
    let timing = Timing {
        wake_gap: gap,
        ..Timing::instant()
    };
    let replay = recorded();
    let log = replay.log();
    let mut cam = Tiny2Lite::checked(replay, seq(1), timing);
    let none = Params::new();
    let act = |cam: &mut Tiny2Lite, action: &str| {
        let start = Instant::now();
        cam.act(action, &none, &state(), &Ctx::none()).unwrap();
        start.elapsed()
    };
    assert!(act(&mut cam, "sleep") < gap, "no wake before it: at once");
    assert!(act(&mut cam, "wake") < gap, "a wake never waits");
    assert!(act(&mut cam, "sleep") >= gap - Duration::from_millis(5));
    assert!(
        act(&mut cam, "sleep") < gap,
        "a second sleep: the wake is used up"
    );
    act(&mut cam, "wake");
    std::thread::sleep(gap);
    assert!(
        act(&mut cam, "sleep") < gap / 2,
        "the gap has passed: at once"
    );
    // the frames are the ledger row's, nothing more
    let words: Vec<Vec<u8>> = payloads(&log);
    let sleep = 1u32.to_le_bytes().to_vec();
    let wake = 0u32.to_le_bytes().to_vec();
    assert_eq!(
        words,
        [
            sleep.clone(),
            wake.clone(),
            sleep.clone(),
            sleep.clone(),
            wake,
            sleep
        ]
    );
    assert!(commands(&log).iter().all(|f| *f == framed_to(0x02, 0xa0c2)));
}

#[test]
fn sleep_wake_focus_point_and_factory_reset() {
    let (_, frames, data) = run("sleep", json!({}), &state());
    assert_eq!(
        (frames, data),
        (
            vec![framed_to(0x02, 0xa0c2)],
            vec![1u32.to_le_bytes().to_vec()]
        )
    );
    let (_, _, data) = run("wake", json!({}), &state());
    assert_eq!(data, [0u32.to_le_bytes().to_vec()]);
    let (_, frames, data) = run("factory_reset", json!({"confirm": true}), &state());
    assert_eq!(
        (frames, data),
        (vec![framed_to(0x02, 0xa802)], vec![vec![1]])
    );
}

#[test]
fn every_action_of_the_description_is_known_to_act() {
    let (mut cam, _) = model(recorded());
    let names: Vec<String> = cam.description().actions.keys().cloned().collect();
    for name in names {
        let r = cam.act(&name, &Params::new(), &state(), &Ctx::none());
        assert!(
            !matches!(&r, Err(CameraError::Io(m)) if m.contains("no action")),
            "{name}: {r:?}"
        );
    }
}

#[test]
fn a_live_pose_outside_the_range_is_refused_with_its_values() {
    // #328: power_on.use_current failed with "start pose needs ... zoom 1.0-4.0" and no value.
    // Asleep the camera turns to tilt -85 (CS-1): the refusal names the pose it read and sends
    // nothing.
    let mut sleep_pose = vec![0u8; 12];
    sleep_pose[8..10].copy_from_slice(&8500i16.to_le_bytes());
    let (mut cam, log) = model(recorded().answer(0x03, 0x0043, &sleep_pose));
    let r = cam.act(
        "power_on.use_current",
        &params(json!({})),
        &state(),
        &Ctx::none(),
    );
    let Err(CameraError::Io(why)) = r else {
        panic!("{r:?}");
    };
    assert!(why.contains("tilt -85"), "{why}");
    assert!(commands(&log).is_empty(), "nothing sent");
}

/// `0x0043` answers recorded 2026-12-03 (#328) with `sleep.auto.seconds` 10 on a Tiny 2 Lite
/// (fw 6.2.8.1); the camera reported `asleep: no` for every one of them.
/// The first answer of the auto-sleep descent: the gimbal has not moved yet (tilt +4.47).
const DESCENT_START: &str = "0bff0f08cc27000041fec1fc0000d6ff00000c08000000000101410000000000";
/// 0.2 s later, in the descent: tilt -11.55, in range (F1 of #328 stored such a pose).
const DESCENT: &str = "0cffad0dc22700008304ccfc2200e225ceff9b0d000000000101410000000000";
/// 0.1 s after the camera started to wake: tilt -61.14, in range (D'2 of #328 stored tilt -59.9).
const WAKE_RISE: &str = "d4fe492055270000e217affc730091d84000941f000000000101410000000000";
/// 0.1 s after the wake rise ended: tilt +3.64, the gimbal is back.
const WOKEN: &str = "f3fe4a085e27000094fe94fc2600d01339004708000000000101110000000000";

fn recorded_pose(answer: &str) -> Vec<u8> {
    hex::decode(answer).unwrap()
}

/// The pose-taking actions without a pose, with the parameters that make them valid.
const POSE_TAKING: [(&str, &str); 5] = [
    ("power_on.use_current", "{}"),
    ("preset.save", r#"{"slot": 1}"#),
    ("view.save", r#"{"name": "Door"}"#),
    ("zone.return_here", "{}"),
    ("hand.return_here", "{}"),
];

#[test]
fn a_pose_read_while_the_gimbal_turns_to_or_from_sleep_is_never_taken() {
    // #328: the camera reports awake while its gimbal turns to the sleep pose and again right
    // after a wake. A pose read then is a pose of the turn, inside the range (tilt -11.55, -61.14,
    // even the not yet moved +4.47), so the range check cannot see it and the action stored it.
    for (action, p) in POSE_TAKING {
        for answer in [DESCENT_START, DESCENT, WAKE_RISE] {
            let (mut cam, log) = model(recorded().answer(0x03, 0x0043, &recorded_pose(answer)));
            let p = params(serde_json::from_str(p).unwrap());
            cam.check(action, &p, &state()).unwrap();
            let r = cam.act(action, &p, &state(), &Ctx::none());
            let Err(CameraError::Io(why)) = r else {
                panic!("{action} {answer}: {r:?}");
            };
            assert!(why.contains("moving to or from its sleep pose"), "{why}");
            assert!(commands(&log).is_empty(), "{action}: nothing sent");
        }
    }
}

#[test]
fn the_same_pose_is_taken_once_the_turn_is_over() {
    // the refusal rests on byte 26 alone: the descent answer with the byte of a settled gimbal,
    // and the answer after the wake, are taken
    let mut settled_descent = recorded_pose(DESCENT);
    settled_descent[26] = 0x11;
    for pose in [settled_descent, recorded_pose(WOKEN)] {
        for (action, p) in POSE_TAKING {
            let (mut cam, log) = model(recorded().answer(0x03, 0x0043, &pose));
            let p = params(serde_json::from_str(p).unwrap());
            cam.check(action, &p, &state()).unwrap();
            cam.act(action, &p, &state(), &Ctx::none()).unwrap();
            assert!(!commands(&log).is_empty(), "{action}: sent");
        }
    }
}

#[test]
fn a_given_pose_needs_no_live_read_and_is_not_refused() {
    // power_on.set_pose and the preset of a given pose never read 0x0043
    let mut turning = recorded_pose(DESCENT);
    turning[26] = 0x41;
    let (mut cam, log) = model(recorded().answer(0x03, 0x0043, &turning));
    let p = params(json!({"slot": 1, "pose": {"pan": 5, "tilt": 5, "zoom": 1}}));
    cam.check("preset.save", &p, &state()).unwrap();
    cam.act("preset.save", &p, &state(), &Ctx::none()).unwrap();
    assert!(!commands(&log).is_empty());
}
