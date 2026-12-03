// SPDX-License-Identifier: GPL-3.0-or-later

//! Stage W2 hook-up (design spec 10.3 W2): the command line, the daemon and the Tiny 2 Lite
//! model end to end, on a camera recorded on the owner's device. The model runs on the replay
//! transport of track A with the recorded answers of `obsbot-device`'s test support, behind a
//! bus that lists it once; nothing opens a video node or any other device file.
//!
//! What a request sends is compared with the frames recorded on the owner's device: a request
//! sends exactly what it names and nothing before or after it (spec 2).

mod common;
#[path = "../../obsbot-device/tests/support/mod.rs"]
mod support;

use obsbot_device::contract::camera::Result as CameraResult;
use obsbot_device::contract::{Bus, Camera, CameraError, Found, Frame};
use obsbot_device::models::tiny2lite;
use obsbot_device::transport::replay::{Log, Replay};
use obsbot4linuxd::{Config, Timing};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// The id of the recorded camera: `sn:` and the synthetic serial of the test support.
const ID: &str = "sn:EXAMPLE0000001";

/// A bus with one Tiny 2 Lite on the replay transport. It lists the camera on every scan and
/// opens it once; the camera is the model behind the send-table check, as on the real bus. A
/// second open (a retry or a reopen after an error) is refused with an error and counted: the
/// recorded answers are consumed by the first, and `Hookup` fails the test with the count
/// instead of the daemon dying on a panic in a thread.
struct ReplayBus {
    replay: Mutex<Option<Replay>>,
    opens: Arc<AtomicUsize>,
}

impl Bus for ReplayBus {
    fn scan(&self) -> Vec<Found> {
        vec![Found {
            usb: support::usb(),
            devnum: 4,
            video_node: None,
            model: Some(&tiny2lite::plan::ENTRY),
        }]
    }

    fn open(&self, _found: &Found) -> CameraResult<Box<dyn Camera>> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let replay = self
            .replay
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| {
                CameraError::Io("the recorded camera answers one open, not two".into())
            })?;
        let (camera, _) = support::model(replay);
        Ok(Box::new(camera))
    }
}

/// The daemon on the replay bus, and the log of what reached the recorded camera.
struct Hookup {
    socket: PathBuf,
    log: Log,
    opens: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<std::io::Result<()>>>,
}

impl Hookup {
    /// Starts the daemon with the spec's intervals and waits (at most 20 s) until it accepts.
    fn start(name: &str) -> Hookup {
        Hookup::start_on(name, support::recorded())
    }

    /// `start` on another recording.
    fn start_on(name: &str, replay: Replay) -> Hookup {
        let socket = common::socket(&format!("r-{name}"));
        let _ = std::fs::remove_file(&socket);
        let log = replay.log();
        let opens = Arc::new(AtomicUsize::new(0));
        let bus: Arc<dyn Bus> = Arc::new(ReplayBus {
            replay: Mutex::new(Some(replay)),
            opens: Arc::clone(&opens),
        });
        let config = Config::new(socket.clone());
        let stop = Arc::clone(&config.stop);
        let thread = thread::spawn(move || obsbot4linuxd::run_on(config, Timing::SPEC, bus));
        let until = Instant::now() + Duration::from_secs(20);
        while UnixStream::connect(&socket).is_err() {
            if thread.is_finished() {
                panic!("the daemon ended: {:?}", thread.join());
            }
            assert!(Instant::now() < until, "the daemon does not accept");
            thread::sleep(Duration::from_millis(20));
        }
        Hookup {
            socket,
            log,
            opens,
            stop,
            thread: Some(thread),
        }
    }

    fn cli(&self, args: &[&str]) -> (u8, String, String) {
        common::cli(Some(&self.socket), args)
    }

    /// What reached the camera since the last `clear`: commands, buffer writes and UVC
    /// writes in order; queries (reads) left out.
    fn writes(&self) -> Vec<Frame> {
        support::commands(&self.log)
    }

    fn payloads(&self) -> Vec<Vec<u8>> {
        support::payloads(&self.log)
    }
}

impl Drop for Hookup {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let ended = thread.join();
            if !thread::panicking() {
                assert!(matches!(ended, Ok(Ok(()))), "run returned {ended:?}");
                let opens = self.opens.load(Ordering::SeqCst);
                assert_eq!(
                    opens, 1,
                    "the daemon opened the recorded camera {opens} times: a reopen needs a \
                     recording that answers it"
                );
            }
        }
        // the daemon keeps its `<socket>.lock` (5.9); the test's daemon is gone, so is it
        let mut lock = self.socket.clone().into_os_string();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
    }
}

fn parse(out: &str) -> Value {
    serde_json::from_str(out.trim_end()).unwrap_or_else(|e| panic!("{e}: {out}"))
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The recorded camera is listed with the model's identity and its USB facts, and every
/// value the command line shows was decoded by the model from a recorded answer.
#[test]
fn the_recorded_camera_is_listed_and_read_through_the_daemon() {
    let h = Hookup::start("list");
    let (code, out, err) = h.cli(&["devices", "--json"]);
    assert_eq!(code, 0, "{err}");
    let devices = parse(&out)["devices"].clone();
    assert_eq!(devices.as_array().map(Vec::len), Some(1), "{devices}");
    let d = &devices[0];
    assert_eq!(d["id"], ID, "the serial query answered at plug-in (5.5)");
    assert_eq!(d["model"], "tiny2lite");
    assert_eq!(d["support"], "tested", "spec 8.8: tested from W3 on");
    assert_eq!(d["firmware"], "6.2.7.4", "capture 01");
    assert_eq!(d["usb"]["vendor"], "3564");
    assert_eq!(d["usb"]["product"], "fef9");
    assert_eq!(d["usb"]["serial_present"], false);

    let (code, out, err) = h.cli(&[
        "get",
        "--json",
        "zoom.factor",
        "audio.volume",
        "image.mirror",
        "tracking.mode",
        "asleep",
    ]);
    assert_eq!(code, 0, "{err}");
    let state = &parse(&out)["state"];
    assert_eq!(state["zoom"]["factor"], json!(1.6), "capture 04");
    assert_eq!(state["audio"]["volume"], json!(55), "measured 2026-10-31");
    assert_eq!(state["image"]["mirror"], json!(false), "the status block");
    assert_eq!(
        state["tracking"]["mode"],
        json!("static"),
        "the status block"
    );
    assert_eq!(state["asleep"], json!(false), "the status block");
}

/// Reads send no command. The one write of the first read is the rewind of the preset list
/// (spec 8.8: the one exception of section 2, until CAM-19); a `status` after it writes
/// nothing at all.
#[test]
fn reading_writes_only_the_preset_list_rewind() {
    let h = Hookup::start("reads");
    let (code, _, err) = h.cli(&["status"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(h.writes(), [Frame::Block { selector: 0x0c }]);
    h.log.clear();
    let (code, out, err) = h.cli(&["status"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("tiny2lite"), "{out}");
    assert!(
        !out.contains("untested"),
        "human output names no level for a tested model (8.6): {out}"
    );
    assert!(out.contains("…0001"), "the shortened id: {out}");
    assert_eq!(h.writes(), [], "a status reads and writes nothing");
}

/// `set image.mirror=on` reaches the camera as the short command recorded in capture 05,
/// `14 01 01`, and as nothing else.
#[test]
fn a_set_reaches_the_camera_as_its_recorded_frame_only() {
    let h = Hookup::start("set");
    let (code, _, err) = h.cli(&["get", "image.mirror"]);
    assert_eq!(code, 0, "{err}");
    h.log.clear();
    let (code, out, err) = h.cli(&["set", "image.mirror=on"]);
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    assert_eq!(h.writes(), [support::short(0x14)]);
    assert_eq!(h.payloads(), [vec![0x14, 0x01, 0x01]]);
}

/// `do gimbal.move` sends the one move frame and no tracking switch before it (spec 2, 15.1
/// row 88): the pan and tilt in the camera's angles, the roll kept.
#[test]
fn a_gimbal_move_reaches_the_camera_as_one_move_and_no_tracking_frame() {
    let h = Hookup::start("move");
    let (code, _, err) = h.cli(&["get", "tracking.mode"]);
    assert_eq!(code, 0, "{err}");
    h.log.clear();
    let (code, _, err) = h.cli(&["do", "gimbal.move", "pan=100", "tilt=-30"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(h.writes(), [support::framed(0x6444)]);
    assert_eq!(h.payloads(), [floats(&[-1000.0, 30.0, 100.0])]);
    let (_, out, _) = h.cli(&["get", "--json", "tracking.mode"]);
    assert_eq!(parse(&out)["state"]["tracking"]["mode"], json!("static"));
}

/// A value the description refuses is answered by the daemon's validator and reaches the
/// camera as nothing.
#[test]
fn a_refused_value_reaches_the_camera_as_nothing() {
    let h = Hookup::start("refused");
    let (code, _, err) = h.cli(&["get", "led.brightness"]);
    assert_eq!(code, 0, "{err}");
    h.log.clear();
    let (code, _, err) = h.cli(&["set", "led.brightness=9"]);
    assert_eq!(code, 2, "out_of_range: {err}");
    assert_eq!(h.writes(), []);
}

/// The target in Static (8.8): the camera tracks (`normal`) and the daemon publishes its target;
/// then the status block reads `static`, the target is no longer asked, and the state no longer
/// claims the last box: both target leaves are in `unread` (4.2). Measured on 1.0.0: the state
/// kept `detected: true` and the last box for as long as the mode was static. Leaving Static,
/// the target is read again and leaves `unread`.
#[test]
fn in_static_the_target_leaves_go_to_unread_instead_of_keeping_the_last_box() {
    // normal twice, static three times (about 3 s of the 1 s tier), then normal for good
    let tracking = support::status_tracking();
    let still = support::block(support::STATUS);
    let replay = support::recorded()
        .reads(6, &[tracking, tracking, still, still, still])
        .buffer(6, tracking)
        .answer(0x04, 0x01c4, &support::target_answer());
    let h = Hookup::start_on("static-target", replay);
    let get = || {
        let (code, out, err) = h.cli(&["get", "--json", "tracking.mode", "tracking.target"]);
        assert_eq!(code, 0, "{err}");
        parse(&out)["state"].clone()
    };
    let unread = |state: &Value, leaf: &str| {
        state["unread"]
            .as_array()
            .is_some_and(|u| u.contains(&json!(leaf)))
    };
    // the first state in the mode `mode`; a tick publishes the status and the target together
    let first_in = |mode: &str| {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let state = get();
            if state["tracking"]["mode"] == json!(mode) {
                return state;
            }
            assert!(
                Instant::now() < until,
                "the mode never read {mode}: {state}"
            );
            thread::sleep(Duration::from_millis(50));
        }
    };

    let state = get();
    assert_eq!(state["tracking"]["mode"], json!("normal"), "{state}");
    assert_eq!(
        state["tracking"]["target"]["detected"],
        json!(true),
        "{state}"
    );
    assert!(!unread(&state, "tracking.target.box"), "{state}");

    let state = first_in("static");
    assert!(
        unread(&state, "tracking.target.detected") && unread(&state, "tracking.target.box"),
        "in static the state must not present the last target as current: {state}"
    );

    let state = first_in("normal");
    assert!(
        !unread(&state, "tracking.target.detected") && !unread(&state, "tracking.target.box"),
        "tracking again, the target is read again: {state}"
    );
    assert_eq!(
        state["tracking"]["target"]["detected"],
        json!(true),
        "{state}"
    );
}

/// #366: while the exposure is automatic the camera's gain and exposure time are not readable
/// (uvcvideo answers them from its cache, and even a fresh read did not follow the automatic
/// exposure, measured 2026-12-03), so both leaves are in `unread` and null instead of showing
/// the cached 1 and 33000. Switching to manual reads them: the touched re-read of the mode
/// write takes `uvc` first and then the values.
#[test]
fn under_automatic_exposure_gain_and_time_are_unread_and_manual_reads_them() {
    // the recorded camera's exposure mode is automatic (V4L2 3)
    let h = Hookup::start_on("auto-exposure", support::recorded());
    let get = || {
        let (code, out, err) = h.cli(&["get", "--json", "exposure"]);
        assert_eq!(code, 0, "{err}");
        parse(&out)["state"].clone()
    };
    let unread = |state: &Value, leaf: &str| {
        state["unread"]
            .as_array()
            .is_some_and(|u| u.contains(&json!(leaf)))
    };
    let until = Instant::now() + Duration::from_secs(10);
    let state = loop {
        let state = get();
        if state["exposure"]["mode"] == json!("auto") {
            break state;
        }
        assert!(Instant::now() < until, "the exposure mode was not read");
        thread::sleep(Duration::from_millis(50));
    };
    assert!(
        unread(&state, "exposure.gain") && unread(&state, "exposure.time"),
        "automatic: not the cached values as current: {state}"
    );
    assert_eq!(state["exposure"]["gain"], json!(null), "{state}");
    assert_eq!(state["exposure"]["time"], json!(null), "{state}");

    let (code, _, err) = h.cli(&["set", "exposure.mode=manual"]);
    assert_eq!(code, 0, "{err}");
    let state = get();
    assert!(
        !unread(&state, "exposure.gain") && !unread(&state, "exposure.time"),
        "manual: both are read: {state}"
    );
    assert_eq!(state["exposure"]["time"], json!(33000), "{state}");
    assert_eq!(state["exposure"]["gain"], json!(1), "{state}");
}

/// #386: while the automatic white balance is on the camera's temperature is not readable
/// (uvcvideo answers it from its cache, and even a fresh read gave the last manual temperature,
/// measured 2026-12-03), so the leaf is in `unread` and null instead of showing the cached
/// value. Switching the automatic white balance off reads it: the touched re-read of the write
/// takes `uvc` first and then the temperature.
#[test]
fn under_automatic_white_balance_the_temperature_is_unread_and_manual_reads_it() {
    // the recorded camera's automatic white balance is on, its cached temperature 5000
    let h = Hookup::start_on("auto-white-balance", support::recorded());
    let get = || {
        let (code, out, err) = h.cli(&["get", "--json", "image"]);
        assert_eq!(code, 0, "{err}");
        parse(&out)["state"].clone()
    };
    let unread = |state: &Value| {
        state["unread"]
            .as_array()
            .is_some_and(|u| u.contains(&json!("image.white_balance.temperature")))
    };
    let until = Instant::now() + Duration::from_secs(10);
    let state = loop {
        let state = get();
        if state["image"]["white_balance"]["auto"] == json!(true) {
            break state;
        }
        assert!(Instant::now() < until, "the white balance was not read");
        thread::sleep(Duration::from_millis(50));
    };
    assert!(unread(&state), "automatic: not the cached value: {state}");
    assert_eq!(
        state["image"]["white_balance"]["temperature"],
        json!(null),
        "{state}"
    );

    let (code, _, err) = h.cli(&["set", "image.white_balance.auto=off"]);
    assert_eq!(code, 0, "{err}");
    let state = get();
    assert!(!unread(&state), "manual: it is read: {state}");
    assert_eq!(
        state["image"]["white_balance"]["temperature"],
        json!(5000),
        "{state}"
    );
}
