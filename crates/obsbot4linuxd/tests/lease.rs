// SPDX-License-Identifier: GPL-3.0-or-later

//! The device lease (M5 design spec, sections 4.1 to 4.4, 5, and the daemon tests 1 to 6 of
//! section 10): the firmware updater leases the USB path of a camera; while it holds the
//! lease the daemon sends nothing to whatever enumerates at that path, and the camera comes
//! back as an ordinary plug-in once the holder's connection closes. Test 7 (a device with the
//! leased serial at another path) is a unit test of the table, because the fake bus gives
//! every new device a serial of its own.

mod common;

use common::*;
use obsbot_device::models::fake::Op;
use serde_json::{Value, json};
use std::time::Duration;

const T: Duration = Duration::from_secs(5);
/// The USB path of fake-a (`A`) on the fake bus.
const PATH_A: &str = "9-1";

/// A connection that says `hello` as `client` without subscribing, as the updater does.
fn holder(d: &Daemon, client: &str) -> Client {
    let mut c = d.connect();
    c.send(&json!({"id": 1, "hello": {"protocol": 2, "client": client, "subscribe": false}}));
    let r = c.reply(1);
    assert!(r.get("ok").is_some(), "hello refused: {r}");
    c
}

fn lease(c: &mut Client, path: &str) -> Value {
    let id = c.id();
    c.send(&json!({"id": id, "lease": {"path": path}}));
    c.reply(id)
}

/// The device `id` in a device list.
fn entry<'a>(devices: &'a Value, id: &str) -> &'a Value {
    devices
        .as_array()
        .expect("a device list")
        .iter()
        .find(|d| d["id"] == id)
        .unwrap_or_else(|| panic!("{id} is not listed: {devices}"))
}

/// Waits until fake-a has been polled at least once more than `before` operations.
fn polled_again(d: &Daemon, before: usize) -> bool {
    eventually(T, || {
        d.ops(A)[before..]
            .iter()
            .any(|op| matches!(op, Op::Read(_)))
    })
}

/// Test 1: the lease reply is `ok` only once fake-a's worker has ended: from the reply on,
/// fake-a receives no operation, though its 100 ms tier would poll it many times meanwhile.
/// The other fake device keeps being polled.
#[test]
fn a_lease_is_answered_once_the_worker_ended_and_nothing_is_sent_after_it() {
    let d = Daemon::start();
    let mut u = holder(&d, "obsbot4linux-updater 1.0");
    assert!(polled_again(&d, 0), "fake-a is polled before the lease");
    assert_eq!(lease(&mut u, PATH_A)["ok"], json!({}));
    let at_reply = d.ops(A).len();
    let b_at_reply = d.ops(B).len();
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(
        d.ops(A)[at_reply..],
        [],
        "nothing is sent to a leased device"
    );
    assert!(d.ops(B).len() > b_at_reply, "fake-b is still polled");
}

/// Test 2: the lease start is a `devices` event with `leased_by` and `available: false`, then
/// a `state` event with a new rev and the last values; a later `hello` lists the entry the
/// same way.
#[test]
fn the_lease_shows_in_the_events_and_in_a_later_hello() {
    let d = Daemon::start();
    let (mut w, ok) = d.hello(true, &[]);
    let rev = ok["states"][A]["rev"].as_u64().unwrap();
    let mut u = holder(&d, "obsbot4linux-updater 1.0");
    assert!(lease(&mut u, PATH_A).get("ok").is_some());
    let list = w
        .event(T, |e| {
            devices(e) && entry(&e["devices"], A)["leased_by"] == "obsbot4linux-updater 1.0"
        })
        .expect("a devices event with leased_by");
    let a = entry(&list["devices"], A);
    assert_eq!(a["available"], false);
    assert_eq!(a["video_node"], Value::Null);
    assert_eq!(
        entry(&list["devices"], B).get("leased_by"),
        None,
        "only the leased path"
    );
    let state = w
        .event(T, |e| state_of(A)(e) && e["state"]["available"] == false)
        .expect("a state event after it");
    assert!(state["rev"].as_u64().unwrap() > rev, "a new rev");
    assert_eq!(state["state"]["pending"], json!({}));

    let (_later, ok) = d.hello(false, &[]);
    let a = entry(&ok["devices"], A);
    assert_eq!(a["leased_by"], "obsbot4linux-updater 1.0");
    assert_eq!(a["available"], false);
    assert_eq!(ok["states"][A]["state"]["available"], false);
}

/// Test 3: during the lease `get` is answered from the frozen state, `set` and `do` (a stop
/// included) with `busy` naming the holder. At the lease start, a request queued for the
/// device is answered `busy` and the one already started is cut and answered `camera` with
/// `applied` and `failed`.
#[test]
fn requests_for_a_leased_device_are_answered_from_the_frozen_state_or_busy() {
    let d = Daemon::start();
    let (mut c, _) = d.hello(false, &[]);
    let mut u = holder(&d, "obsbot4linux-updater 1.0");
    // Every operation on fake-a now takes 3 s, cut by the lease: the set below is still on
    // its way to the camera when the lease starts.
    d.bus.set_delay("fake-a", Duration::from_secs(3));
    let before = d.ops(A).len();
    c.send(&json!({"id": 10, "device": A, "set": {"led.brightness": 1}}));
    assert!(
        eventually(Duration::from_secs(10), || d.ops(A)[before..]
            .iter()
            .any(|op| matches!(op, Op::Apply(..)))),
        "the set was started"
    );
    c.send(&json!({"id": 11, "device": A, "set": {"led.brightness": 2}}));
    c.send(&json!({"id": 12, "device": A, "get": ["led"]}));
    // `c`'s reader handles its lines in order: once B's `get` is answered, 11 and 12 are
    // queued for fake-a, before the lease starts.
    assert!(c.get(B, None).get("ok").is_some());
    assert!(lease(&mut u, PATH_A).get("ok").is_some());
    let started = c.reply(10);
    assert_eq!(started["error"]["code"], "camera", "{started}");
    assert_eq!(started["error"]["applied"], json!([]));
    assert_eq!(started["error"]["failed"], "led.brightness");
    let queued = c.reply(11);
    assert_eq!(queued["error"]["code"], "busy", "{queued}");
    assert_eq!(
        queued["error"]["message"],
        format!("{A} is leased by obsbot4linux-updater 1.0")
    );
    let get = c.reply(12);
    assert_eq!(get["ok"]["state"]["available"], false, "{get}");
    d.bus.set_delay("fake-a", Duration::ZERO);

    let frozen = c.get(A, None);
    let rev = frozen["ok"]["rev"].clone();
    assert_eq!(frozen["ok"]["state"]["available"], false);
    assert!(
        frozen["ok"]["state"]["led"]["brightness"].is_number(),
        "the last value read: {frozen}"
    );
    let set = c.set(A, json!({"led.brightness": 3}));
    assert_eq!(set["error"]["code"], "busy");
    assert_eq!(
        set["error"]["message"],
        format!("{A} is leased by obsbot4linux-updater 1.0")
    );
    assert_eq!(c.act(A, "sleep", json!({}))["error"]["code"], "busy");
    assert_eq!(
        c.act(A, "gimbal.stop", json!({}))["error"]["code"],
        "busy",
        "a stop too"
    );
    assert_eq!(c.get(A, None)["ok"]["rev"], rev, "the state stays frozen");
    assert_eq!(
        d.ops(A)[before..]
            .iter()
            .filter(|op| matches!(op, Op::Apply(..)))
            .count(),
        1,
        "only the started set reached the camera"
    );
}

/// Test 4: while the path is leased, an unplug and a plug of fake-a at the same path with a
/// new device number start no worker and send nothing; the entry stays as it was.
#[test]
fn a_re_enumeration_at_a_leased_path_is_ignored() {
    let d = Daemon::start();
    let (mut w, _) = d.hello(true, &[]);
    let mut u = holder(&d, "obsbot4linux-updater 1.0");
    assert!(lease(&mut u, PATH_A).get("ok").is_some());
    w.event(T, |e| state_of(A)(e) && e["state"]["available"] == false)
        .expect("the lease start");
    let leased = w.get(A, None);
    let ops = d.ops(A).len();
    d.control(&format!("{{\"unplug\":\"{A}\"}}"));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        d.control("{\"plug\":\"fake-a\"}")["ok"],
        A,
        "same path again"
    );
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(d.ops(A)[ops..], [], "no worker opened it");
    assert!(
        w.event(Duration::from_millis(200), |e| devices(e) || state_of(A)(e))
            .is_none(),
        "no event for the leased entry"
    );
    assert_eq!(
        w.get(A, None)["ok"],
        leased["ok"],
        "the entry stays as it was"
    );
}

/// Test 5: closing the holder's connection ends the lease: `leased_by` goes, then the device
/// at the path is plugged again, takes its `sn:` entry back with a higher rev, and is polled
/// again.
#[test]
fn closing_the_holder_ends_the_lease_and_the_device_comes_back() {
    let d = Daemon::start();
    let (mut w, _) = d.hello(true, &[]);
    let mut u = holder(&d, "obsbot4linux-updater 1.0");
    assert!(lease(&mut u, PATH_A).get("ok").is_some());
    let off = w
        .event(T, |e| state_of(A)(e) && e["state"]["available"] == false)
        .expect("the lease start");
    let leased_rev = off["rev"].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let ops = d.ops(A).len();
    u.close();
    let list = w
        .event(T, |e| {
            devices(e) && entry(&e["devices"], A).get("leased_by").is_none()
        })
        .expect("a devices event without leased_by");
    assert_eq!(entry(&list["devices"], A)["available"], false, "unplugged");
    let ended = w.event(T, state_of(A)).expect("a state event after it");
    assert_eq!(ended["state"]["available"], false);
    assert!(ended["rev"].as_u64().unwrap() > leased_rev);
    let back = w
        .event(T, |e| state_of(A)(e) && e["state"]["available"] == true)
        .expect("the device is plugged again");
    assert!(
        back["rev"].as_u64().unwrap() > ended["rev"].as_u64().unwrap(),
        "a rev above every earlier one"
    );
    assert!(
        d.ops(A)[ops..].contains(&Op::Open),
        "a new worker opened it"
    );
    let reopened = d.ops(A).len();
    assert!(polled_again(&d, reopened), "it is polled again");
    assert!(
        w.set(A, json!({"led.brightness": 2}))["ok"]["rev"].is_u64(),
        "it is served again"
    );
}

/// Test 6: a lease of a path another connection holds is `busy` and names the holder; a second
/// lease on one connection is `invalid`; a malformed path is `invalid`; a path with nothing
/// at it is leased.
#[test]
fn lease_refusals_and_a_lease_of_an_empty_path() {
    let d = Daemon::start();
    let mut u = holder(&d, "obsbot4linux-updater 1.0");
    assert!(lease(&mut u, PATH_A).get("ok").is_some());
    let mut other = holder(&d, "other 1");
    let busy = lease(&mut other, PATH_A);
    assert_eq!(busy["error"]["code"], "busy", "{busy}");
    assert_eq!(
        busy["error"]["message"],
        "9-1 is leased by obsbot4linux-updater 1.0"
    );
    let second = lease(&mut u, "9-2");
    assert_eq!(second["error"]["code"], "invalid", "{second}");
    assert_eq!(
        second["error"]["message"],
        "lease: this connection already holds the lease of 9-1"
    );
    let again = lease(&mut u, PATH_A);
    assert_eq!(again["error"]["code"], "invalid", "also of the same path");
    assert_eq!(lease(&mut other, "9-1/x")["error"]["code"], "invalid");
    assert!(
        lease(&mut other, "9-77").get("ok").is_some(),
        "no device needs to be listed at the path"
    );
    let mut third = holder(&d, "third 1");
    assert_eq!(lease(&mut third, "9-77")["error"]["code"], "busy");
}
