// SPDX-License-Identifier: GPL-3.0-or-later

//! A device another program has leased (M5 design spec, section 6), against a scripted daemon:
//! human output names the holder in place of `unavailable`, `--json` prints the protocol
//! objects unchanged, a leased device is not usable without `--device`, and the daemon's
//! `busy` keeps exit code 3. The command line itself has no `lease` command.

mod common;

use common::{cli, fake_a, fake_b, script, socket, unknown};
use obsbot_proto::Device;
use obsbot_proto::client::script::ScriptServer;
use serde_json::{Value, json};

const HOLDER: &str = "obsbot4linux-updater 1.0";

/// fake-a while the updater holds its path: unavailable, no video node, the holder named.
fn leased_a() -> Device {
    let mut d = fake_a();
    d.available = false;
    d.video_node = None;
    d.leased_by = Some(HOLDER.into());
    d
}

fn parse(out: &str) -> Value {
    serde_json::from_str(out.trim_end()).unwrap_or_else(|e| panic!("{e}: {out}"))
}

#[test]
fn devices_names_the_holder_in_place_of_unavailable() {
    let mut gone = fake_b();
    gone.available = false;
    let server = ScriptServer::start(
        &socket("lease-devices"),
        &script(&[leased_a(), gone, unknown()], &[]),
    );
    let (code, out, err) = cli(Some(server.path()), &["devices"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "…0001  Fake A 0001  fake-a  leased by obsbot4linux-updater 1.0\n\
         …0001  Fake B 0001  fake-b  untested  unavailable\n\
         port:9-3  Unknown Camera 9-3  unknown  unsupported\n"
    );
    assert_eq!(server.finish().unwrap().len(), 1, "only hello");
}

/// `status --device` still reads a leased device: the daemon answers `get` from the state it
/// froze at lease start.
#[test]
fn status_header_names_the_holder() {
    let server = ScriptServer::start(
        &socket("lease-status"),
        &script(
            &[leased_a(), unknown()],
            &[
                r#"> {"id":2,"device":"sn:FAKEA0000001","get":null}"#,
                r#"< {"id":2,"ok":{"rev":5,"state":{"available":false,"pending":{},"unread":[],"zoom":{"factor":1.5}}}}"#,
            ],
        ),
    );
    let (code, out, err) = cli(Some(server.path()), &["status", "--device", "fake-a"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "…0001  Fake A 0001  fake-a  leased by obsbot4linux-updater 1.0\n\
         available: no\n\
         zoom\n  factor: 1.5×\n"
    );
    assert_eq!(server.finish().unwrap().len(), 2);
}

/// Spec 6.2: `--json` prints the protocol objects unchanged, `leased_by` included.
#[test]
fn json_prints_leased_by_unchanged() {
    let server = ScriptServer::start(
        &socket("lease-json"),
        &script(&[leased_a(), unknown()], &[]),
    );
    let (code, out, _) = cli(Some(server.path()), &["devices", "--json"]);
    assert_eq!(code, 0);
    let v = parse(&out);
    assert_eq!(
        v,
        json!({ "devices": serde_json::to_value([leased_a(), unknown()]).unwrap() })
    );
    assert_eq!(v["devices"][0]["leased_by"], HOLDER);
    assert_eq!(v["devices"][0]["available"], false);
    server.finish().unwrap();

    let server = ScriptServer::start(
        &socket("lease-status-json"),
        &script(
            &[leased_a(), unknown()],
            &[
                r#"> {"id":2,"device":"sn:FAKEA0000001","get":null}"#,
                r#"< {"id":2,"ok":{"rev":5,"state":{"available":false,"pending":{},"unread":[]}}}"#,
            ],
        ),
    );
    let (code, out, _) = cli(
        Some(server.path()),
        &["--json", "status", "--device", "fake-a"],
    );
    assert_eq!(code, 0);
    assert_eq!(parse(&out)["device"]["leased_by"], HOLDER);
    server.finish().unwrap();
}

/// A leased device is not usable: without `--device` the command reports `no_device`, sends
/// nothing but `hello`, and lists the leased device with its holder.
#[test]
fn a_leased_device_is_not_used_without_device() {
    let server = ScriptServer::start(
        &socket("lease-no-device"),
        &script(&[leased_a(), unknown()], &[]),
    );
    let (code, out, err) = cli(Some(server.path()), &["status"]);
    assert_eq!((code, out.as_str()), (3, ""));
    assert_eq!(
        err,
        "obsbot4linux: no usable OBSBOT camera\n  \
         …0001  Fake A 0001  fake-a  leased by obsbot4linux-updater 1.0\n  \
         port:9-3  Unknown Camera 9-3  unknown  unsupported\n\
         `obsbot4linux devices --report` prints what an issue report needs: \
         https://github.com/hellwand/obsbot4linux/issues\n"
    );
    assert_eq!(server.finish().unwrap().len(), 1, "only hello");

    let server = ScriptServer::start(
        &socket("lease-no-device-json"),
        &script(&[leased_a(), unknown()], &[]),
    );
    let (code, out, _) = cli(Some(server.path()), &["--json", "set", "led.brightness=1"]);
    assert_eq!(code, 3);
    assert_eq!(
        parse(&out),
        json!({"error": {"code": "no_device", "message": "no usable OBSBOT camera",
                         "devices": ["sn:FAKEA0000001", "port:9-3"]}})
    );
    assert_eq!(server.finish().unwrap().len(), 1, "only hello");
}

/// With `--device`, `set` reaches the daemon, which answers `busy` naming the holder: exit 3,
/// the daemon's error printed whole under `--json`.
#[test]
fn set_on_a_leased_device_is_busy_with_exit_3() {
    let busy =
        r#"{"code":"busy","message":"sn:FAKEA0000001 is leased by obsbot4linux-updater 1.0"}"#;
    let server = ScriptServer::start(
        &socket("lease-busy"),
        &script(
            &[leased_a(), unknown()],
            &[
                r#"> {"id":2,"device":"sn:FAKEA0000001","set":{"led.brightness":1}}"#,
                &format!(r#"< {{"id":2,"error":{busy}}}"#),
            ],
        ),
    );
    let (code, out, err) = cli(
        Some(server.path()),
        &["--json", "set", "--device", "fake-a", "led.brightness=1"],
    );
    assert_eq!((code, err.as_str()), (3, ""));
    assert_eq!(out, format!("{{\"error\":{busy}}}\n"));
    assert_eq!(server.finish().unwrap().len(), 2);
}

/// Section 6: no `lease` command (Q3).
#[test]
fn there_is_no_lease_command() {
    let (code, _, err) = cli(Some(&socket("lease-none")), &["lease", "3-2.1"]);
    assert_eq!(code, 2, "{err}");
}
