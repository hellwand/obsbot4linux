// SPDX-License-Identifier: GPL-3.0-or-later

//! The V4L2 menus of the Tiny 2 Lite (1.1, #66; design spec 5.13, plan section 2): six short
//! commands the `obsbot4linux-v4l2map` helper installs as kernel controls. Every menu entry's
//! word is built from the encoder the daemon already uses for the same leaf value, so the
//! kernel and the daemon send the same command bytes (two paths, one source).
//!
//! Left out on purpose: `led.blink` (written asleep it leaves the LED dark, #369), `audio.*`
//! (`audio.enabled` restarts the camera), `sleep.*`, `power_on.*` and every framed command.

use crate::contract::Frame;
use crate::models::tiny2lite::commands::{self as cmd, AiMode, ExposureMode, FieldOfView};
use crate::models::tiny2lite::plan::SHORT;
use crate::v4l2map::V4l2Menu;
use serde_json::{Value, json};

/// One menu entry with the description value it writes.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The leaf the entry writes.
    pub leaf: &'static str,
    /// The entry name shown by V4L2 apps.
    pub name: &'static str,
    /// The value the daemon would write for it.
    pub value: Value,
    /// The command bytes of that write: `<cmd> <len> <value...>`.
    pub bytes: Vec<u8>,
}

fn entry(leaf: &'static str, name: &'static str, value: Value, bytes: &[u8]) -> Entry {
    Entry {
        leaf,
        name,
        value,
        bytes: bytes.to_vec(),
    }
}

fn on_off(leaf: &'static str, encode: fn(bool) -> [u8; 3]) -> Vec<Entry> {
    vec![
        entry(leaf, "Off", json!(false), &encode(false)),
        entry(leaf, "On", json!(true), &encode(true)),
    ]
}

/// The tracking modes in menu order (group follows static, as the ledger lists them).
fn tracking() -> Vec<Entry> {
    let modes = [
        ("Static", "static", AiMode::Static),
        ("Group", "group", AiMode::Group),
        ("Normal", "normal", AiMode::Normal),
        ("Upper body", "upper_body", AiMode::UpperBody),
        ("Close-up", "close_up", AiMode::CloseUp),
        ("Headless", "headless", AiMode::Headless),
        ("Lower body", "lower_body", AiMode::LowerBody),
        ("Hand", "hand", AiMode::Hand),
    ];
    modes
        .into_iter()
        .map(|(n, v, m)| entry("tracking.mode", n, json!(v), &cmd::ai_mode(m)))
        .collect()
}

/// `custom` is read-only on the camera, so it has no entry.
fn field_of_view() -> Vec<Entry> {
    [
        ("Wide", "wide", FieldOfView::Wide),
        ("Medium", "medium", FieldOfView::Medium),
        ("Narrow", "narrow", FieldOfView::Narrow),
    ]
    .into_iter()
    .map(|(n, v, f)| entry("zoom.field_of_view", n, json!(v), &cmd::field_of_view(f)))
    .collect()
}

fn region() -> Vec<Entry> {
    [
        ("Global", "global", ExposureMode::Global),
        ("Face", "face", ExposureMode::Face),
    ]
    .into_iter()
    .map(|(n, v, m)| {
        entry(
            "exposure.region",
            n,
            json!(v),
            &cmd::exposure_mode_select(m),
        )
    })
    .collect()
}

fn led() -> Vec<Entry> {
    ["Off", "Low", "Medium", "High"]
        .into_iter()
        .zip(0u8..)
        .map(|(n, level)| {
            let bytes = cmd::led(level).expect("levels 0-3 are valid");
            entry("led.brightness", n, json!(level), &bytes)
        })
        .collect()
}

/// A menu with its id, frozen name and entries; the entries of one leaf share one width.
pub struct Spec {
    pub id: u32,
    pub name: &'static str,
    pub entries: Vec<Entry>,
}

/// The six menus, in id order. Names are frozen: OBS keys its settings by them.
pub fn specs() -> Vec<Spec> {
    vec![
        Spec {
            id: 0x0A35_6440,
            name: "OBSBOT Tracking Mode",
            entries: tracking(),
        },
        Spec {
            id: 0x0A35_6441,
            name: "OBSBOT Field of View",
            entries: field_of_view(),
        },
        Spec {
            id: 0x0A35_6442,
            name: "OBSBOT HDR",
            entries: on_off("exposure.hdr", cmd::hdr),
        },
        Spec {
            id: 0x0A35_6443,
            name: "OBSBOT Exposure Metering",
            entries: region(),
        },
        Spec {
            id: 0x0A35_6444,
            name: "OBSBOT Mirror",
            entries: on_off("image.mirror", cmd::mirror),
        },
        Spec {
            id: 0x0A35_6445,
            name: "OBSBOT LED Brightness",
            entries: led(),
        },
    ]
}

/// The command bytes as the little-endian word V4L2 writes at bit offset 0.
pub fn word(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .enumerate()
        .fold(0, |w, (i, b)| w | u32::from(*b) << (8 * i))
}

/// The table the registry hands to the helper.
pub fn menus() -> Vec<V4l2Menu> {
    specs()
        .into_iter()
        .map(|s| {
            let leaf = s.entries[0].leaf;
            let bits = (s.entries[0].bytes.len() * 8) as u8;
            V4l2Menu {
                id: s.id,
                name: s.name,
                bits,
                leaf,
                entries: s.entries.iter().map(|e| (e.name, word(&e.bytes))).collect(),
            }
        })
        .collect()
}

/// The frame of an entry, for the send-table check.
pub fn frame(e: &Entry) -> Frame {
    Frame::Short {
        selector: SHORT,
        command: e.bytes[0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::tiny2lite::description::description;
    use crate::models::tiny2lite::send_table::table;
    use crate::v4l2map::{NAME_MAX, problems};
    use obsbot_proto::{Asleep, SettingType};
    use std::collections::BTreeSet;

    #[test]
    fn the_six_words_are_the_ledger_words() {
        // Frozen on purpose: the words are what the kernel writes; a drift in an encoder
        // would silently change what a V4L2 app sends.
        let m = menus();
        let w = |i: usize| m[i].entries.iter().map(|e| e.1).collect::<Vec<_>>();
        assert_eq!(
            w(0),
            [
                0x216,
                0x0001_0216,
                0x0002_0216,
                0x0102_0216,
                0x0202_0216,
                0x0302_0216,
                0x0402_0216,
                0x0003_0216
            ]
        );
        assert_eq!(w(1), [0x000104, 0x010104, 0x020104]);
        assert_eq!(w(2), [0x000101, 0x010101]);
        assert_eq!(w(3), [0x000103, 0x010103]);
        assert_eq!(w(4), [0x000114, 0x010114]);
        assert_eq!(w(5), [0x00011a, 0x01011a, 0x02011a, 0x03011a]);
    }

    #[test]
    fn the_table_obeys_the_rules_of_the_helper() {
        // The helper runs as root on plug-in; a bad table must fail here.
        assert_eq!(problems(&menus()), Vec::<String>::new());
        let ids: BTreeSet<u32> = menus().iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), 6);
    }

    #[test]
    fn bits_equal_the_word_length() {
        // A 24-bit field written with a 32-bit word (or the reverse) shifts the command.
        for (m, s) in menus().iter().zip(specs()) {
            for e in &s.entries {
                assert_eq!(usize::from(m.bits), e.bytes.len() * 8, "{}", m.name);
                assert_eq!(
                    usize::from(m.bits) / 8,
                    usize::from(e.bytes[1]) + 2,
                    "{}",
                    m.name
                );
            }
        }
    }

    #[test]
    fn names_are_short_enough_and_frozen() {
        // OBS keys its settings by the control name: a rename loses the user's settings.
        let names: Vec<&str> = menus().iter().map(|m| m.name).collect();
        assert_eq!(
            names,
            [
                "OBSBOT Tracking Mode",
                "OBSBOT Field of View",
                "OBSBOT HDR",
                "OBSBOT Exposure Metering",
                "OBSBOT Mirror",
                "OBSBOT LED Brightness",
            ]
        );
        assert!(names.iter().all(|n| n.len() <= NAME_MAX));
    }

    #[test]
    fn every_word_is_a_short_entry_of_the_send_table() {
        // No frame may leave the model that its send table does not list (8.3).
        let t = table();
        for s in specs() {
            for e in &s.entries {
                assert!(t.allows(&frame(e)), "{} / {}", s.name, e.name);
            }
        }
    }

    #[test]
    fn a_menu_offers_exactly_what_the_daemon_accepts() {
        // A V4L2 menu must not offer a value the daemon refuses, and must not hide one it
        // accepts: the two front doors stay the same set.
        let d = description();
        for s in specs() {
            let leaf = s.entries[0].leaf;
            let setting = &d.settings[leaf];
            let offered: BTreeSet<String> = s
                .entries
                .iter()
                .map(|e| match &e.value {
                    Value::String(v) => v.clone(),
                    other => other.to_string(),
                })
                .collect();
            let accepted: BTreeSet<String> = match setting.kind {
                SettingType::Enum => setting.writable.iter().cloned().collect(),
                SettingType::Bool => ["false", "true"].map(String::from).into(),
                SettingType::Number => {
                    let lo = setting.min.as_ref().unwrap().get(None).unwrap() as i64;
                    let hi = setting.max.as_ref().unwrap().get(None).unwrap() as i64;
                    (lo..=hi).map(|n| n.to_string()).collect()
                }
                _ => panic!("{leaf}: unexpected type"),
            };
            assert_eq!(offered, accepted, "{leaf}");
            assert_eq!(s.entries.len(), accepted.len(), "{leaf}: an entry twice");
        }
    }

    #[test]
    fn leaves_that_must_not_be_reachable_from_a_v4l2_write_are_absent() {
        // led.blink asleep leaves the LED dark (#369); audio.enabled restarts the camera and
        // kills the app's own stream. Every other leaf that ignores a write asleep is out as
        // well, except field of view, which ships with its README caveat (owner decision).
        let d = description();
        let leaves: BTreeSet<&str> = menus().iter().map(|m| m.leaf).collect();
        assert!(!leaves.contains("led.blink"));
        assert!(!leaves.contains("audio.enabled"));
        for (leaf, s) in &d.settings {
            if s.asleep == Some(Asleep::Ignored) && leaf != "zoom.field_of_view" {
                assert!(
                    !leaves.contains(leaf.as_str()),
                    "{leaf} ignores a write asleep"
                );
            }
        }
        assert_eq!(
            leaves,
            BTreeSet::from([
                "tracking.mode",
                "zoom.field_of_view",
                "exposure.hdr",
                "exposure.region",
                "image.mirror",
                "led.brightness",
            ])
        );
    }

    #[test]
    fn the_registry_hands_the_helper_this_table() {
        let e = crate::models::tiny2lite::plan::ENTRY;
        assert_eq!((e.v4l2_menus)(), menus());
    }
}
