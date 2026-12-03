// SPDX-License-Identifier: GPL-3.0-or-later

//! The V4L2 menus of the Tiny 2 Lite against the write path of the model: the kernel and the
//! daemon are two ways to the same camera and must send the same bytes (#66).

mod support;

use obsbot_device::contract::{Camera, Ctx};
use obsbot_device::models::tiny2lite::v4l2::{menus, specs, word};
use support::*;

#[test]
fn a_menu_word_is_what_the_daemon_writes_for_that_value() {
    // If an encoder or a write path changes, the V4L2 word must change with it, or the two
    // front doors would drive the camera differently.
    for s in specs() {
        for e in &s.entries {
            let (mut cam, log) = model(recorded());
            cam.apply(e.leaf, &e.value, &Ctx::none()).unwrap();
            let sent = payloads(&log);
            assert_eq!(
                sent,
                std::slice::from_ref(&e.bytes),
                "{} / {}",
                s.name,
                e.name
            );
            assert_eq!(
                menus()
                    .iter()
                    .find(|m| m.id == s.id)
                    .unwrap()
                    .entries
                    .iter()
                    .find(|x| x.0 == e.name)
                    .unwrap()
                    .1,
                word(&sent[0]),
                "{} / {}",
                s.name,
                e.name
            );
        }
    }
}
