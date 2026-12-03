// SPDX-License-Identifier: GPL-3.0-or-later

//! `obsbot4linux-v4l2map /dev/videoN`: installs the V4L2 menus of the camera behind a video
//! node with `UVCIOC_CTRL_MAP` and exits (1.1, #66; design spec 5.13). A udev rule runs it as
//! root on every `add` of a camera's first video node, so its input is kept to the devnode
//! argument and sysfs: the argument must be `/dev/video<N>`, the model comes from the
//! registry by vendor and product id, the extension unit from the raw USB descriptors (no
//! request). The helper sends nothing to the camera; the kernel issues `GET_INFO` and
//! `GET_LEN` on the selector once per mapping.
//!
//! It never exits non-zero for a camera condition (udev would log the device as failed): an
//! unknown device or an empty table exits 0 silently, everything else is one stderr line per
//! control and a summary. A bad argument is a usage error (exit 2). The whole run has a
//! deadline of 10 s.
//!
//! `--dry-run` prints every registered table and opens nothing.

use obsbot_device::contract::{Lookup, ModelEntry, Registry, UsbId};
use obsbot_device::enumeration::sysfs;
use obsbot_device::registry::REGISTRY;
use obsbot_device::transport::usb::{MapError, MapOutcome, map_menu};
use obsbot_device::v4l2map::V4l2Menu;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

const ME: &str = "obsbot4linux-v4l2map";
const DEADLINE: Duration = Duration::from_secs(10);
const USAGE: &str = "usage: obsbot4linux-v4l2map /dev/videoN | --dry-run";

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Map the menus on `/dev/video<N>`.
    Map(u32),
    DryRun,
}

/// The one argument: `--dry-run`, or a devnode exactly `/dev/video<N>` (no other path, no
/// leading zeros, no second argument).
fn parse(args: &[OsString]) -> Result<Command, String> {
    let [arg] = args else {
        return Err(USAGE.into());
    };
    let arg = arg.to_str().ok_or_else(|| USAGE.to_string())?;
    if arg == "--dry-run" {
        return Ok(Command::DryRun);
    }
    let n = arg
        .strip_prefix("/dev/video")
        .filter(|d| !d.is_empty() && d.len() <= 5 && d.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|d| d.parse::<u32>().ok())
        .filter(|n| format!("/dev/video{n}") == arg)
        .ok_or_else(|| format!("not a video node: {arg:?}; {USAGE}"))?;
    Ok(Command::Map(n))
}

/// What sysfs says about the node: nothing to do (with a line to log, or silently), or the
/// table to map with the unit's GUID bytes and selector.
#[derive(Debug)]
enum Plan {
    Skip(Option<String>),
    Map {
        entity: [u8; 16],
        selector: u8,
        menus: Vec<V4l2Menu>,
    },
}

/// Reads `class/video4linux/video<n>` and its USB device under `root` (normally `/sys`) and
/// looks the device up in `registry`. Opens no device node and sends nothing.
fn plan(root: &Path, n: u32, registry: &Registry) -> Plan {
    let node = root.join(format!("class/video4linux/video{n}"));
    let Ok(index) = fs::read_to_string(node.join("index")) else {
        return Plan::Skip(Some("no such video node in sysfs".into()));
    };
    if index.trim() != "0" {
        return Plan::Skip(Some("not the first video node of its device".into()));
    }
    let Some((usb, _)) = fs::canonicalize(node.join("device"))
        .ok()
        .and_then(|iface| iface.parent().and_then(sysfs::usb_device))
    else {
        return Plan::Skip(Some("not a USB video device".into()));
    };
    let model: &ModelEntry = match UsbId::from_usb(&usb).map(|id| registry.lookup(id)) {
        Some(Lookup::Model(m)) => m,
        _ => return Plan::Skip(None),
    };
    let menus = (model.v4l2_menus)();
    if menus.is_empty() {
        return Plan::Skip(None);
    }
    let Some(guid) = model.xu_guid else {
        return Plan::Skip(Some(format!("{}: no extension unit", model.key)));
    };
    let Some(entity) = sysfs::guid_bytes(guid) else {
        return Plan::Skip(Some(format!("{}: bad unit GUID {guid}", model.key)));
    };
    if !usb.extension_units.iter().any(|u| u.guid == guid) {
        return Plan::Skip(Some(format!(
            "extension unit {guid} not in the USB descriptors"
        )));
    }
    Plan::Map {
        entity,
        selector: model.v4l2_selector,
        menus,
    }
}

/// The stderr line for one mapping, and whether to stop: `ENOTTY` (the kernel dropped the
/// ioctl) and a vanished device fail every further mapping the same way.
fn outcome(menu: &V4l2Menu, r: &Result<MapOutcome, MapError>) -> (String, bool) {
    let what = format!("{} ({:#010x})", menu.name, menu.id);
    match r {
        Ok(MapOutcome::Mapped) => (format!("{what}: mapped"), false),
        Ok(MapOutcome::Present) => (format!("{what}: present"), false),
        Err(MapError::Unsupported) => (
            "this kernel no longer offers UVCIOC_CTRL_MAP; no V4L2 controls".into(),
            true,
        ),
        Err(MapError::Gone) => ("the device is gone".into(), true),
        Err(MapError::NoUnit) => (format!("{what}: failed: unit not on the chain"), false),
        Err(MapError::Denied) => (format!("{what}: failed: permission denied"), false),
        Err(MapError::Invalid(why)) => (format!("{what}: failed: {why}"), false),
        Err(MapError::Other(e)) => (format!("{what}: failed: {e}"), false),
    }
}

/// Maps `menus` one by one through `map`; returns the stderr lines, the last a summary unless
/// a stop came first.
fn map_all(
    menus: &[V4l2Menu],
    mut map: impl FnMut(&V4l2Menu) -> Result<MapOutcome, MapError>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let (mut mapped, mut present, mut failed) = (0, 0, 0);
    for m in menus {
        let r = map(m);
        let (line, stop) = outcome(m, &r);
        lines.push(line);
        if stop {
            return lines;
        }
        match r {
            Ok(MapOutcome::Mapped) => mapped += 1,
            Ok(MapOutcome::Present) => present += 1,
            Err(_) => failed += 1,
        }
    }
    lines.push(format!(
        "{} menus: {mapped} mapped, {present} present, {failed} failed",
        menus.len()
    ));
    lines
}

/// The dry-run listing: every registered model with a non-empty table.
fn dry_run(registry: &Registry) -> String {
    let mut out = String::new();
    for m in registry.models {
        let menus = (m.v4l2_menus)();
        if menus.is_empty() {
            continue;
        }
        let ids: Vec<String> = m
            .usb
            .iter()
            .map(|u| format!("{:04x}:{:04x}", u.vendor, u.product))
            .collect();
        let _ = writeln!(
            out,
            "{} {} unit {} selector {}",
            m.key,
            ids.join(","),
            m.xu_guid.unwrap_or("-"),
            m.v4l2_selector
        );
        for menu in &menus {
            let _ = writeln!(
                out,
                "  {:#010x} {} ({} bits, {})",
                menu.id, menu.name, menu.bits, menu.leaf
            );
            for (i, (name, word)) in menu.entries.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "    {i} {name} {word:#0w$x}",
                    w = 2 + menu.bits as usize / 4
                );
            }
        }
    }
    out
}

fn run(n: u32) {
    let node = format!("/dev/video{n}");
    let say = |line: &str| eprintln!("{ME}: {node}: {line}");
    let (entity, selector, menus) = match plan(Path::new("/sys"), n, &REGISTRY) {
        Plan::Skip(None) => return,
        Plan::Skip(Some(why)) => return say(&format!("{why}; nothing mapped")),
        Plan::Map {
            entity,
            selector,
            menus,
        } => (entity, selector, menus),
    };
    let file = match File::open(&node) {
        Ok(f) => f,
        Err(e) => return say(&format!("cannot open: {e}; nothing mapped")),
    };
    for line in map_all(&menus, |m| map_menu(&file, entity, selector, m)) {
        say(&line);
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&args) {
        Ok(Command::DryRun) => {
            print!("{}", dry_run(&REGISTRY));
            ExitCode::SUCCESS
        }
        Ok(Command::Map(n)) => {
            std::thread::spawn(|| {
                std::thread::sleep(DEADLINE);
                eprintln!("{ME}: gave up after {} s", DEADLINE.as_secs());
                std::process::exit(0);
            });
            run(n);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{ME}: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nix::errno::Errno;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn args(a: &[&str]) -> Vec<OsString> {
        a.iter().map(OsString::from).collect()
    }

    /// Run as root by udev: anything but one `/dev/video<N>` (or `--dry-run`) is refused, so a
    /// path elsewhere, a traversal or an extra argument never reaches `open`.
    #[test]
    fn only_a_plain_video_devnode_is_accepted() {
        assert_eq!(parse(&args(&["/dev/video0"])), Ok(Command::Map(0)));
        assert_eq!(parse(&args(&["/dev/video12"])), Ok(Command::Map(12)));
        assert_eq!(parse(&args(&["--dry-run"])), Ok(Command::DryRun));
        for bad in [
            &[][..],
            &["/dev/video0", "/dev/video1"],
            &["/dev/video"],
            &["/dev/video01"],
            &["/dev/video-1"],
            &["/dev/video+1"],
            &["/dev/video0/../sda"],
            &["/dev/video0 "],
            &["/dev/../dev/video0"],
            &["/dev/v4l/by-id/usb-OBSBOT-video-index0"],
            &["/dev/sda"],
            &["video0"],
            &["/dev/video99999999999"],
            &["--dry-run", "/dev/video0"],
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }

    /// EEXIST is a re-run, not a failure; ENOTTY stops with the one deprecation line (every
    /// further control would fail the same way); a failing control does not stop the others.
    #[test]
    fn each_control_gets_its_line_and_enotty_stops_with_one() {
        let menus = obsbot_device::models::tiny2lite::v4l2::menus();
        let mut answers = vec![
            Ok(MapOutcome::Mapped),
            Ok(MapOutcome::Present),
            Err(MapError::Denied),
            Ok(MapOutcome::Mapped),
            Err(MapError::Other(Errno::EINVAL)),
            Ok(MapOutcome::Mapped),
        ]
        .into_iter();
        let lines = map_all(&menus, |_| answers.next().unwrap());
        assert_eq!(
            lines,
            [
                "OBSBOT Tracking Mode (0x0a356440): mapped",
                "OBSBOT Field of View (0x0a356441): present",
                "OBSBOT HDR (0x0a356442): failed: permission denied",
                "OBSBOT Exposure Metering (0x0a356443): mapped",
                "OBSBOT Mirror (0x0a356444): failed: EINVAL: Invalid argument",
                "OBSBOT LED Brightness (0x0a356445): mapped",
                "6 menus: 3 mapped, 1 present, 2 failed",
            ]
        );

        let mut calls = 0;
        let lines = map_all(&menus, |_| {
            calls += 1;
            Err(MapError::Unsupported)
        });
        assert_eq!(calls, 1, "no further ioctl after ENOTTY");
        assert_eq!(
            lines,
            ["this kernel no longer offers UVCIOC_CTRL_MAP; no V4L2 controls"]
        );

        let mut calls = 0;
        let lines = map_all(&menus, |_| {
            calls += 1;
            if calls == 1 {
                Ok(MapOutcome::Mapped)
            } else {
                Err(MapError::Gone)
            }
        });
        assert_eq!(calls, 2, "an unplug stops the run");
        assert_eq!(lines.last().unwrap(), "the device is gone");
    }

    /// The dry run shows exactly what would be installed: ids, frozen names, widths and every
    /// command word. A changed word or name shows up here before it reaches a camera or an
    /// OBS setting.
    #[test]
    fn the_dry_run_lists_the_tiny_2_lite_table() {
        assert_eq!(
            dry_run(&REGISTRY),
            "\
tiny2lite 3564:fef9 unit 9a1e7291-6843-4683-6d92-39bc7906ee49 selector 6
  0x0a356440 OBSBOT Tracking Mode (32 bits, tracking.mode)
    0 Static 0x00000216
    1 Group 0x00010216
    2 Normal 0x00020216
    3 Upper body 0x01020216
    4 Close-up 0x02020216
    5 Headless 0x03020216
    6 Lower body 0x04020216
    7 Hand 0x00030216
  0x0a356441 OBSBOT Field of View (24 bits, zoom.field_of_view)
    0 Wide 0x000104
    1 Medium 0x010104
    2 Narrow 0x020104
  0x0a356442 OBSBOT HDR (24 bits, exposure.hdr)
    0 Off 0x000101
    1 On 0x010101
  0x0a356443 OBSBOT Exposure Metering (24 bits, exposure.region)
    0 Global 0x000103
    1 Face 0x010103
  0x0a356444 OBSBOT Mirror (24 bits, image.mirror)
    0 Off 0x000114
    1 On 0x010114
  0x0a356445 OBSBOT LED Brightness (24 bits, led.brightness)
    0 Off 0x00011a
    1 Low 0x01011a
    2 Medium 0x02011a
    3 High 0x03011a
"
        );
    }

    /// A sysfs tree with one video node `video<n>` (index `index`) on a USB device
    /// `vendor:product` whose descriptors hold the Tiny 2 Lite's extension unit if `xu`.
    fn sysfs_tree(n: u32, index: &str, vendor: &str, product: &str, xu: bool) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "o4l-v4l2map-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let dev = root.join("devices/usb1/1-2");
        let iface = dev.join("1-2:1.0");
        fs::create_dir_all(&iface).unwrap();
        for (k, v) in [
            ("idVendor", vendor),
            ("idProduct", product),
            ("devnum", "7"),
        ] {
            fs::write(dev.join(k), format!("{v}\n")).unwrap();
        }
        fs::write(iface.join("bInterfaceNumber"), "00\n").unwrap();
        fs::write(iface.join("bInterfaceClass"), "0e\n").unwrap();
        let mut d = hex::decode("09040000010e010000").unwrap();
        if xu {
            d.extend(
                hex::decode("1d24060291721e9a436883466d9239bc7906ee4913010304ffff3f0000").unwrap(),
            );
        }
        fs::write(dev.join("descriptors"), d).unwrap();
        let node = root.join(format!("class/video4linux/video{n}"));
        fs::create_dir_all(&node).unwrap();
        fs::write(node.join("index"), format!("{index}\n")).unwrap();
        symlink(&iface, node.join("device")).unwrap();
        root
    }

    /// The table, unit and selector come from sysfs and the registry only: the Lite's first
    /// node gets its six menus on the descriptor's GUID bytes and selector 6; any other node,
    /// device or a missing unit maps nothing (and an unknown device says nothing).
    #[test]
    fn sysfs_and_the_registry_decide_what_is_mapped() {
        let root = sysfs_tree(3, "0", "3564", "fef9", true);
        match plan(&root, 3, &REGISTRY) {
            Plan::Map {
                entity,
                selector,
                menus,
            } => {
                assert_eq!(
                    entity.to_vec(),
                    hex::decode("91721e9a436883466d9239bc7906ee49").unwrap()
                );
                assert_eq!(selector, 6);
                assert_eq!(menus, obsbot_device::models::tiny2lite::v4l2::menus());
            }
            p => panic!("{p:?}"),
        }
        assert!(
            matches!(plan(&root, 4, &REGISTRY), Plan::Skip(Some(_))),
            "no such node"
        );
        fs::remove_dir_all(&root).unwrap();

        let root = sysfs_tree(0, "1", "3564", "fef9", true);
        assert!(
            matches!(plan(&root, 0, &REGISTRY), Plan::Skip(Some(_))),
            "metadata node"
        );
        fs::remove_dir_all(&root).unwrap();

        for (vendor, product) in [("3564", "fef8"), ("046d", "fef9")] {
            let root = sysfs_tree(0, "0", vendor, product, true);
            assert!(
                matches!(plan(&root, 0, &REGISTRY), Plan::Skip(None)),
                "{vendor}:{product}"
            );
            fs::remove_dir_all(&root).unwrap();
        }

        let root = sysfs_tree(0, "0", "3564", "fef9", false);
        assert!(
            matches!(plan(&root, 0, &REGISTRY), Plan::Skip(Some(_))),
            "no unit"
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
