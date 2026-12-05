# Changelog

All notable changes to OBSBot4Linux. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Changed

- Tiny 2 Lite: the start white balance (power_on.settings.image.white_balance.*) can only be read and cleared (null): measured in the 1.5.0-rc.2 check, a block with manual white balance at 5000 K made the camera apply none of the start settings at power-on, while 3800 K applied; which temperatures the firmware takes is unknown (#89).
- Tiny 2 Lite: the fill of a start setting's group (1.5.0-rc.2) no longer covers the white balance: only `power_on.settings.exposure.mode=auto` and `power_on.settings.focus.mode=continuous` store their whole group; nothing writes the white balance bytes but `power_on.settings.image.white_balance.auto=null`, which clears the group (#89). Anyone who set `power_on.settings.image.white_balance.auto=false` with 1.5.0-rc.2 holds manual white balance at 5000 K in the camera, which makes it apply no start setting, and every later exposure or focus mode write copies those bytes back: run `obsbot4linux set power_on.settings.image.white_balance.auto=null` to recover (#89).
- `obsbot-proto`: `writable_null` may stand on a read-only leaf: `null` (clearing it) is then the only value a `set` accepts, and any other value is refused as read-only (`invalid`). Such a leaf has `asleep` and `settle_ms` as a writable one. The validator, `describe`, the command line, the completions and `scripts/check-model.sh` (the `null` row alone, no row while the leaf holds a value) follow it (#89).

## [1.5.0-rc.2] - 2026-12-05

Second release candidate: the rc.1 check on the camera found that a start setting's mode written
alone could store an incomplete group, which made the camera skip the rest of the block at power-on.

### Changed

- Docs: a camera restart from `usb.name` applies the start settings (`power_on.settings.*`) as a USB re-plug does (measured 2026-12-05 in the 1.5.0-rc.1 check) (#89).

### Fixed

- Tiny 2 Lite: a start setting's mode written alone now stores its whole group: `power_on.settings.exposure.mode=auto` also stores the metering and compensation, `power_on.settings.focus.mode=continuous` the focus region, `power_on.settings.image.white_balance.auto=false` the temperature, each from the camera's live value where its byte holds none yet (else the live leaf's default: compensation 9, 5000 K; a region that is not known refuses the write, nothing is stored). A value already stored stays, and `null` still clears the group. Measured in the 1.5.0-rc.1 check: an incomplete exposure group (metering byte `ff`) made the camera apply metering 255 and skip the rest of the block at power-on (#89).

## [1.5.0-rc.1] - 2026-12-05

This is a release candidate: the start picture settings (#89) and the camera's USB name (#90). Both
are measured on the camera; the tool's own write path is to be confirmed live before 1.5.0.

### Added

- Tiny 2 Lite: the start picture settings, `power_on.settings.*`: tracking profile, focus mode and region, exposure mode, metering and compensation, white balance mode and temperature, contrast, saturation, sharpness and hue that the camera applies at power-on. They are read from the initial-state block and written into it, one leaf at a time, keeping every other byte (a second write of the block waits 0.5 s after the one before, the time its read was measured after); `null` means "not set" (the camera keeps the live value at power-on), and `set <leaf>=null` clears one. A USB re-plug applied each written value (measured 2026-12-05). The manual focus and exposure and the automatic white balance only read: their names are inferred and they were never seen applied. This reverses PX-U-19 (#89).
- Tiny 2 Lite: `power_on.start.mode=upper_body` (applied at power-on with a person in view, measured 2026-12-05; PX-U-18 stands for the other modes) (#89).
- `obsbot-proto`: the setting field `writable_null` (additive): a `set` may write `null` to clear a stored setting; and `writable` on a bool that accepts only one value. The validator, the schema, `describe`, the command line (`set <leaf>=null`), the completions and `scripts/check-model.sh` (a `null` row, and the restore of an unset leaf) follow it. Code that builds a `Setting` itself adds `writable_null: false` (#89).
- Tiny 2 Lite: `usb.name`, the camera's USB name (the string of its video control interface; Linux shows its first 11 characters in the V4L2 card name `OBSBOT Tiny 2 Lite: <name>`). 1–31 characters (letters, digits, space and `._()-`, no space at either end; 31 is the longest name measured, the firmware buffer's 57 was never tried); every write restarts the camera (gone after 1–2 s, back after 17–18 s, measured 2026-12-05), and the default `OBSBOT Tiny 2 Lite StreamCamera` written back restores it. The USB product name, the product id and the `/dev/v4l/by-id` path stay. Only the name: the USB transfer mode (isochronous) was left out, because by a reading of the firmware it overwrites the name and offers no MJPEG 4K, and a camera that did not come back in that mode could not be reached to switch it back. `scripts/check-model.sh --destructive` writes the name and back as two restart rows (#90).

### Changed

- `obsbot-proto`: the validator refuses a `set` that names a leaf with `warning: restart` together with another leaf (`invalid`): the other leaf would reach a camera that is restarting. This also applies to `audio.enabled` (#90).

## [1.4.0] - 2026-12-04

A preset can store a tracking mode that the camera applies when the preset is recalled (#105).
Tested on the camera: every preset mode was confirmed live on the release candidate. Works with
obsbot4linux-dux (widget) 1.3.0.

### Added

- Tiny 2 Lite: a preset can carry a tracking mode that the camera applies when the preset is recalled: `do preset.save slot=N mode=close_up`, or `do preset.set_mode slot=N mode=normal` for a stored preset (`keep` leaves the mode as it is on recall). Modes: static, normal, upper_body, close_up, headless, lower_body, group; all seven modes are measured on the camera (RC live check 2026-12-04). The camera cannot report the mode back, so it shows nowhere in the state. The same write sets the other per-preset values of that block to "unset", as the vendor app does when it clears a preset's actions; what they control is not measured (#105).

## [1.3.0] - 2026-12-04

The daemon can lend a camera to the firmware updater, so a firmware update no longer needs the
daemon stopped (#404, #405, #406). Tested with a real flash of a Tiny 2 Lite through
obsbot4linux-updater while the socket and the widget kept running. Works with
obsbot4linux-dux (widget) 1.1.0.

### Added

- `obsbot-proto`: the `lease` verb and the device field `leased_by` of protocol 2 (additive), for the firmware updater's device lease; the schema and `docs/protocol-2.md` describe them. Code that builds a `Device` itself adds `leased_by: None` (#404).
- Daemon: a connection can lease the USB path of a camera (`lease`). While the lease is held the daemon sends nothing to the device at that path, lists it with `leased_by` and `available: false`, answers `get` from its last state and `set` and `do` with `busy`; when the holder's connection closes, the camera comes back as an ordinary plug-in (#405).
- `obsbot-proto`: `Client::lease` takes the lease of a USB path, and `Client::closed` tells without waiting whether the daemon has ended the connection, and with it the lease (#406).
- CLI: `devices`, `status` and the device lists of errors show `leased by <client>` in place of `unavailable` while another program holds the device; `--json` prints `leased_by` unchanged (#406).

## [1.2.0] - 2026-12-03

Timed gimbal moves and a preset recall speed (#80); the white balance temperature is no longer
shown stale under automatic white balance (#386). Works with obsbot4linux-dux (widget) 1.1.0.

### Added

- Tiny 2 Lite: `do gimbal.move` takes `time` (0.5 to 10 s, 0x65c4) instead of a `speed` (tilt up to 80 as with a speed): the gimbal arrives after about 1.2 times that time. Every moved axis gets the same time, because with unequal times the slower axis runs past its target (Refs #80).
- Tiny 2 Lite: `do preset.recall` takes `speed` (10 to 50 degrees per second, measured within about 15 %); without it the recall goes at its usual speed (Refs #80).

### Fixed

- Tiny 2 Lite: `image.white_balance.temperature` is listed in `unread` while the automatic white balance is on: the camera reports the last manual temperature then, not the automatic one (Fixes #386).

## [1.1.0] - 2026-12-03

Adds the V4L2 controls for OBS and other V4L2 apps (#66) and carries the 1.0.x fixes. Pairs with
obsbot4linux-dux (widget) 1.1.0, which shows the unread values as "–" and manual focus again.

### Added

- Tiny 2 Lite: tracking mode, field of view, HDR, exposure metering, mirror and LED brightness
  appear as V4L2 controls of the camera, so OBS and `v4l2-ctl` can set them without the daemon.
  The packages install a udev rule and a helper that map them into `uvcvideo` on every plug-in.
  Read-back shows only the last value written through V4L2, and field of view is lost while the
  camera sleeps; both are described in the README (Refs #66). The idea of mapping the camera's
  extension unit controls this way is known from [cgevans/tiny2](https://github.com/cgevans/tiny2);
  no code was taken from it, and the controls use ids of their own that do not collide with it.

### Fixed

- `scripts/check-model.sh`: rows that could show no effect on a camera at rest now get a set-up
  of their own, made only of the requests their leaf or action needs: a stop starts its move
  first, `hand.return_clear` and `hand.area_reset` find something to clear or reset, `view.go`,
  `preset.recall`, `power_on.go` and `zone.go_return` start from a pose away from their target,
  and a rename changes the name (#373).
- Tiny 2 Lite: `preset.delete` sends only the delete frame, as the vendor app does; the extra
  cleared-settings frame (`0x3d84`) is no longer sent (#380).
- Tiny 2 Lite: `power_on.use_current`, `preset.save`, `view.save`, `zone.return_here` and
  `hand.return_here` without a pose no longer take a pose while the gimbal turns to the sleep
  pose or back from it. The camera reports `asleep: no` during these turns (the gimbal starts down
  about 1.5 s before it reports asleep, and is still rising for at least 0.3 s after a wake), so
  the action read a pose of the turn: refused with "pan -8.1 tilt -70.4 ... outside" once the
  tilt was below -70, and stored without any error while it was still inside the range (tilt -12
  and -67.1 were stored). The live pose answer carries the turn in byte 26 (`0x41`, else `0x11`);
  the action is now refused with "the gimbal is moving to or from its sleep pose; the pose was not
  taken" and nothing is sent. The `asleep` pre-read of 1.0.0 did not close this, because the
  `asleep` flag itself is late (#328).
- Tiny 2 Lite: the 1.0.0 known issue on #329 (a `zoom.factor` or `zoom.field_of_view` write equal
  to the held value does nothing after the camera's own auto zoom) is closed: it was not
  reproducible. The AI close-up start state set in OBSBOT Center was set again and the camera
  re-plugged; it came up static, zoom 1, wide (#329).
- Tiny 2 Lite: `exposure.gain` and `exposure.time` are listed in `unread` while the exposure is
  automatic: the camera's value is not readable then (Fixes #366).
- Tiny 2 Lite: while the camera sleeps, the live pose and the target are listed in `unread`
  instead of presenting the last awake values; `on_air` is read while asleep (#377).

### Changed

- `focus.position` is no longer marked as having no effect on the Tiny 2 Lite: measured, it
  moves the lens (sharpest near 6 for a scene 1-2 m away, blurred from about 25) (Refs #99).
- Tiny 2 Lite: #99 is closed. Manual focus works; the focus point (`0x3582`) does not select the
  focus target (tried with a sheet at 30 cm against the room, actions 0 and 2, regions face and
  global), so it stays withdrawn (#99).

## [1.0.1] - 2026-11-26

The visible fix (no stale target frame in Static) pairs with obsbot4linux-dux (widget) 1.0.1.

### Fixed

- Tiny 2 Lite: in Static the state no longer presents the last target as current. The target is
  asked only while the camera tracks; in Static its leaves (`tracking.target.detected`,
  `tracking.target.box`) are now in `unread` until the next read, instead of keeping
  `detected: true` and the last box (#375).

## [1.0.0] - 2026-11-26

obsbot4linux 1.0 replaces the 0.13 daemon, protocol, state model and command line. The camera
knowledge of 0.13 (frames, status decoding, recorded bytes and their tests) is carried over; the
rest is new. Read "Upgrading from 0.13" below before installing.

### Supported models

- OBSBOT Tiny 2 Lite (USB 3564:fef9): tested on firmware 6.2.8.1

### Added

- `obsbot4linuxd`, the camera daemon. It owns every camera, serves protocol 2 on
  `$XDG_RUNTIME_DIR/obsbot4linux.sock` (started by `obsbot4linux.socket`), handles several
  cameras at once and hotplug (a sysfs scan once a second), and gives each camera an id that
  survives re-plugging. An OBSBOT camera that no model covers is listed as `unsupported` and
  receives nothing. The daemon keeps no file.
- Protocol 2: typed envelopes, a path → value state with `pending` and `unread`, one
  description per model (settings, values, ranges, actions), a JSON schema
  (`/usr/share/obsbot4linux/protocol-2.json`) and [docs/protocol-2.md](docs/protocol-2.md).
- The command line `obsbot4linux`, generic over the description: `status`, `get`, `set`, `do`,
  `describe`, `devices` (`--report` for issue reports), `watch`; `--json`, `--device`; exit codes
  0 ok, 1 internal error, 2 invalid input, 3 the device cannot do it now or there is no usable
  camera, 4 the daemon cannot be reached; bash and zsh completions.
- The packages hold both binaries, the completions and the schema; the user service runs
  `obsbot4linuxd` with `NoNewPrivileges=yes`.

### Changed

- Every command is new; the map from the 0.13 commands is below. The 0.13 commands
  `gimbal [--pan P] [--tilt T]` and `gimbal rate` switched the tracking to static before they
  moved. `do gimbal.move` and `do gimbal.turn` send only the move and leave the tracking as it
  is. A script that relied on the switch runs `obsbot4linux set tracking.mode=static` first, as
  its own step.
- The 0.13 command `preset save N` without a name saved the preset as `Preset <N + 1>`.
  `do preset.save slot=N` sends no name: what the camera shows for such a preset is what
  `get presets` shows, and a script that wants the old names passes `name=…` itself.
- No command starts a daemon any more; without the socket unit every command exits 4 and
  prints `systemctl --user enable --now obsbot4linux.socket`.
- Tiny 2 Lite, from measurements on the camera: a `set` with both writes
  `exposure.anti_flicker` before `exposure.mode` (written after manual exposure, the camera
  dropped the anti-flicker change); `exposure.time` takes multiples of 100 µs, the camera's
  step, and refuses other values instead of rounding them down; a `focus.position` that the
  kernel refuses while the continuous autofocus is on fails as the camera's refusal with that
  reason, not as an I/O error, and `focus.mode=manual` switches the UVC continuous autofocus
  off (`continuous` on) so that the kernel takes `focus.position`; `do gimbal.move` with a
  `speed` takes speeds up to 100 °/s and tilts up to 80 (faster or higher, the camera did not
  move at all).
- Tiny 2 Lite, from camera session 1: the settings the camera keeps while it sleeps are marked
  `asleep: accepted`; `exposure.anti_flicker` no longer lists `auto` and
  `power_on.start.mode` names only `normal`, `close_up` and `unset` (another start mode shows
  as `raw:<n>`); a pose-taking action that fails for the pose it read names that pose (#328); a
  zone or hand area whose new min lies above the stored max is sent max first, so the camera does
  not clamp the min to the old max.
- Tiny 2 Lite: `exposure.gain` requires `exposure.mode=manual`, as `exposure.time` does. A gain
  written while the exposure is automatic does not change the picture and is not kept, and after
  a manual gain is set the gain read under automatic exposure stays at that value instead of the
  automatic exposure's (measured on the camera, #357). The 0.13 command `image gain V` is now
  `set exposure.mode=manual exposure.gain=V`.

### Removed

- `obsbot4linux daemon`, `--direct`, `detect`, request forwarding in `watch`, and the files in
  `$XDG_STATE_HOME/obsbot4linux/` (see the exceptions below).
- `hand pan on|off` and `focus point X Y` of 0.13 have no 1.0 command: on the camera the first
  did not stop the hand tracking from panning and the second blurred the picture (PX-U-5,
  PX-U-16 below).
- `hand tilt on|off` and `startup set --ai` with `static`, `upper_body`, `headless` or `group`
  have no 1.0 command: their effect on the camera was never verified (PX-U-5, PX-U-18 below).
  The picture settings of `startup show` have none either: what most of their values mean is
  not known (PX-U-19 below).

### Fixed

- `obsbot4linuxd`: a write the camera kept another value for (a clamped zone area) stayed
  `pending` with the written value until its group's next periodic read, up to 60 s, so `get`
  showed it as taken. The daemon now reads the group once when the leaf's `settle_ms` has
  passed, and the camera's value shows within that time (#335).
- A setting or action that the camera ignores while asleep (on the Tiny 2 Lite the
  pose-taking actions such as `preset.save`, `view.save` and `power_on.use_current`) is
  refused with `asleep` also when the camera fell asleep since the daemon's last status read;
  the daemon reads `asleep` right before such a request. Before, the action read the sleep
  pose and failed with "pose needs pan -150..150, tilt -70..90 and zoom 1.0-4.0". This gap
  is a likely cause of #328, which stays open until the cause is confirmed.
- `scripts/check-model.sh` puts the zoom back at its end whenever an action row ran, whatever the
  state shows. Before, it trusted a state that did not yet show the zoom of `zoom.move` (the
  zoom is read every 5 s): most runs left the camera zoomed in and exited 0, some exited 1 with
  `not restored: zoom.factor` although every row passed (#347).
- The daemon answers every request of a connection whose client shut down only its sending
  side after writing them (a half-close, as `socat` does at the end of its input). Before, a
  client that wrote `hello` and a request and then half-closed got only the reply to `hello`
  (#354).
- On the Tiny 2 Lite a `sleep` sent within about 2 s of a `wake` was dropped by the camera,
  which stayed awake, while the reply was `ok`; the asleep rows of `scripts/check-model.sh`
  failed with "no asleep:true within 30 s". The model now sends a sleep no sooner than 3 s
  after the last wake it sent (#363).
- `scripts/check-model.sh --destructive`: a restart row passed as soon as the device was listed,
  before the camera went away to restart, so the final restore reached a restarting camera and
  was refused (exit 1). The row now waits for the device to go away and return (#360).
- `scripts/check-model.sh --observe <node>` with a sleeping camera opened the stream before it
  woke the camera, got no frame and exited 2, and left its ffmpeg running. The camera is woken
  first; the stream is ended with SIGINT and a bounded wait, then SIGKILL (#361).
- `scripts/check-model.sh --observe` took a pose readback that changed during `preset.save` for
  a move and asked instead of passing the row on the preset list. A pose change counts only for
  the motion actions (#362).
- `scripts/check-model.sh` writes back a value that was read while the field's `requires` were
  not met (the automatic control's, such as the gain under automatic exposure) only while they
  hold and when it lies within the bounds; otherwise it names the value. Before, a snapshot gain
  of 71 made the restore fail with `out_of_range` and the run exit 1 (#357).
- Tiny 2 Lite: `led.blink` written while the camera sleeps left the LED dark after the wake,
  although `led.blink` read `true`, until the camera restarted (turning `audio.enabled` off and
  on, or a factory reset). The daemon now refuses `led.blink` with `asleep` while the camera
  sleeps and sends nothing, and `scripts/check-model.sh --asleep` no longer writes it asleep
  (measured on the camera, #369).

### Known issues

- Tiny 2 Lite: after the camera's own AI auto zoom has changed the zoom, a `zoom.factor` or
  `zoom.field_of_view` write equal to the value the camera holds does nothing. Write another
  value first, then the one you want (#329).
- Tiny 2 Lite: under automatic exposure, `exposure.gain` and `exposure.time` show cached values
  (the last read or write), not what the automatic exposure uses now (#366).

### Upgrading from 0.13

1. Install the 1.0 package (it replaces the 0.13 one) and run `systemctl --user daemon-reload`.
2. End the old daemon: `systemctl --user stop obsbot4linux.service`, or end the
   `obsbot4linux daemon` process that `obsbot4linux watch` started, or log out.
3. Remove drop-ins whose `ExecStart` runs `obsbot4linux daemon`
   (`systemctl --user cat obsbot4linux.service` lists them).
4. `systemctl --user enable --now obsbot4linux.socket`. Setups that never enabled the socket
   (the default for widget users) have no daemon otherwise, because 1.0 clients no longer
   start one.
5. Update the widget together with the tool, and reload the shell that hosts it.

`$XDG_STATE_HOME/obsbot4linux/` (it held `state.json` and `daemon.log`) is no longer used and
can be deleted. Nothing is imported, and nothing set on the camera is lost: the camera stores
it.

To go back, the 0.14.0 packages and the widget 0.29.2 stay downloadable from the releases
pages; a rollback beyond them is a fix forward.

Command map (PX-n: the exceptions after the table):

| 0.13.2                                                                  | 1.0                                                                  | Note                                                                                                        |
| ----------------------------------------------------------------------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `--json` (global)                                                       | `--json`                                                             | protocol objects; errors as `{"error":{…}}`                                                                 |
| `--direct` (global)                                                     | –                                                                    | PX-3                                                                                                        |
| `--help`, `--version`                                                   | `--help`, `--version`                                                |                                                                                                             |
| `daemon`                                                                | `obsbot4linuxd`, started by `obsbot4linux.socket`                    |                                                                                                             |
| `watch`                                                                 | `watch`                                                              | prints events; request forwarding is PX-4                                                                   |
| `live-pose on\|off`                                                     | `watch --live pose`; a client sends `live:["pose"]`                  |                                                                                                             |
| `detect`, `detect --json`                                               | `devices`, `devices --json`                                          | PX-5                                                                                                        |
| `status`, `status --json`                                               | `status`, `status --json`                                            | new layout                                                                                                  |
| `sleep`                                                                 | `do sleep`                                                           |                                                                                                             |
| `wake`                                                                  | `do wake`                                                            | replies on acceptance                                                                                       |
| `wake zoom F`                                                           | `set sleep.wake_zoom=F`                                              | no visible effect on the Tiny 2 Lite (#102)                                                                 |
| `wake mode M`                                                           | `set power_on.mode=M`                                                |                                                                                                             |
| `tracking MODE`                                                         | `set tracking.mode=MODE`                                             |                                                                                                             |
| `speed standard\|sport`                                                 | `set tracking.profile=…`                                             |                                                                                                             |
| `speed headroom`                                                        | `set tracking.profile=headroom`                                      |                                                                                                             |
| `speed-mode MODE`                                                       | `set tracking.speed=MODE`                                            |                                                                                                             |
| `framing auto-zoom on\|off`                                             | `set framing.auto_zoom=…`                                            |                                                                                                             |
| `framing size S`                                                        | `set framing.size=S`                                                 |                                                                                                             |
| `framing zoom-speed S`                                                  | `set framing.zoom_speed=S`                                           |                                                                                                             |
| `framing offset [--x X] [--y Y]`                                        | `set [framing.offset.x=X] [framing.offset.y=Y]`                      |                                                                                                             |
| `framing part P`                                                        | `set framing.part=P`                                                 |                                                                                                             |
| `hdr on\|off`                                                           | `set exposure.hdr=…`                                                 |                                                                                                             |
| `exposure global\|face`                                                 | `set exposure.mode=auto exposure.region=…`                           |                                                                                                             |
| `exposure manual`                                                       | `set exposure.mode=manual`                                           |                                                                                                             |
| `exposure manual --time T`                                              | `set exposure.mode=manual exposure.time=<T×100>`                     | time now in µs                                                                                              |
| `exposure manual --gain G`                                              | `set exposure.mode=manual exposure.gain=G`                           |                                                                                                             |
| `zoom F`                                                                | `set zoom.factor=F`                                                  |                                                                                                             |
| `zoom F --speed S`                                                      | `do zoom.move factor=F speed=slow\|medium\|fast`                     | 10/30/50; other S is PX-6                                                                                   |
| `zoom stop`                                                             | `do zoom.stop`                                                       |                                                                                                             |
| `gimbal [--pan P] [--tilt T]`                                           | `do gimbal.move [pan=P] [tilt=T]`                                    | a missing axis keeps its position; the tracking stays as it is                                              |
| `gimbal … --speed S`                                                    | `do gimbal.move … speed=S`                                           | S up to 100, tilt up to 80 with a speed; the tracking stays as it is                                        |
| `gimbal stop`                                                           | `do gimbal.stop`                                                     |                                                                                                             |
| `gimbal rate [--pan P] [--tilt T]`                                      | `do gimbal.turn [pan_speed=P] [tilt_speed=T]`                        | the CLI sends `keep:true`; the tracking stays as it is                                                      |
| `gimbal center X Y` (hidden)                                            | –                                                                    | PX-1                                                                                                        |
| `fov wide\|medium\|narrow`                                              | `set zoom.field_of_view=…`                                           |                                                                                                             |
| `led N`                                                                 | `set led.brightness=N`                                               |                                                                                                             |
| `led blink on\|off`                                                     | `set led.blink=…`                                                    | not read back                                                                                               |
| `mirror on\|off`                                                        | `set image.mirror=…`                                                 |                                                                                                             |
| `invert on\|off`                                                        | `set gimbal.invert=…`                                                |                                                                                                             |
| `auto-sleep off`                                                        | `set sleep.auto.enabled=off`                                         |                                                                                                             |
| `auto-sleep N` (N ≥ 1)                                                  | `set sleep.auto.enabled=on sleep.auto.seconds=N`                     |                                                                                                             |
| `auto-sleep 0`                                                          | –                                                                    | PX-7                                                                                                        |
| `sleep-background black\|image`                                         | `set sleep.background=…`                                             |                                                                                                             |
| `sleep-background-mirror on\|off`                                       | `set sleep.background_mirror=…`                                      |                                                                                                             |
| `audio noise L`                                                         | `set audio.noise_reduction=L`                                        |                                                                                                             |
| `audio gain on\|off`                                                    | `set audio.auto_gain=…`                                              |                                                                                                             |
| `audio distance near\|standard\|far`                                    | `set audio.volume=10\|50\|100`                                       | pickup is the volume in bands: near < 50, standard 50–84, far ≥ 85; 10, 50 and 100 are a choice inside them |
| `audio volume N`                                                        | `set audio.volume=N`                                                 |                                                                                                             |
| `audio sleep-mic on\|off`                                               | `set audio.in_sleep=…`                                               |                                                                                                             |
| `audio mic on\|off`                                                     | `set audio.enabled=…`                                                | the camera restarts on both values                                                                          |
| `gesture set target-lock\|zoom\|dynamic-zoom\|direction-change on\|off` | `set gestures.<name>=…`                                              | names with `_`                                                                                              |
| `gesture zoom-ratio R`                                                  | `set gestures.zoom_ratio=R`                                          | precision 0.1                                                                                               |
| `hand right\|left`                                                      | `set hand.side=…`                                                    |                                                                                                             |
| `hand return-here`                                                      | `do hand.return_here`                                                | the current pose                                                                                            |
| `hand return-go`                                                        | `do hand.go_return`                                                  |                                                                                                             |
| `hand return-reset`                                                     | `do hand.return_clear`                                               |                                                                                                             |
| `hand area --pan MIN MAX --tilt MIN MAX`                                | `set hand.area.pan=MIN,MAX hand.area.tilt=MIN,MAX`                   |                                                                                                             |
| `hand area-reset`                                                       | `do hand.area_reset`                                                 |                                                                                                             |
| `hand pan\|tilt on\|off`                                                | –                                                                    | PX-U-5                                                                                                      |
| `hand return-after S`                                                   | `set hand.return_after=S`                                            |                                                                                                             |
| `hand gimbal on\|off`                                                   | `set hand.move_gimbal=…`                                             | not read back                                                                                               |
| `zone on\|off`                                                          | `set zone.enabled=…`                                                 |                                                                                                             |
| `zone follow on\|off`                                                   | `set zone.follow=…`                                                  |                                                                                                             |
| `zone area --pan MIN MAX --tilt MIN MAX`                                | `set zone.area.pan=MIN,MAX zone.area.tilt=MIN,MAX`                   |                                                                                                             |
| `zone return-here`                                                      | `do zone.return_here`                                                | the current pose                                                                                            |
| `zone return-go`                                                        | `do zone.go_return`                                                  |                                                                                                             |
| `zone view list`                                                        | `get views`                                                          |                                                                                                             |
| `zone view save NAME`                                                   | `do view.save name=NAME`                                             | the current pose                                                                                            |
| `zone view save NAME --pan P --tilt T --zoom Z`                         | `do view.save name=NAME pose=P,T,Z`                                  |                                                                                                             |
| `zone view rename ID NAME`                                              | `do view.rename id=ID name=NAME`                                     |                                                                                                             |
| `zone view delete ID`                                                   | `do view.delete id=ID`                                               |                                                                                                             |
| `zone view go ID`                                                       | `do view.go id=ID`                                                   |                                                                                                             |
| `focus mode face\|global`                                               | `set focus.region=…`                                                 |                                                                                                             |
| `focus auto on`                                                         | `set focus.mode=continuous`                                          |                                                                                                             |
| `focus auto off`                                                        | `set focus.mode=manual`                                              |                                                                                                             |
| `focus af continuous\|single\|manual`                                   | `set focus.mode=…`                                                   |                                                                                                             |
| `focus point X Y`                                                       | –                                                                    | PX-U-16                                                                                                     |
| `focus set N`                                                           | `set focus.mode=manual focus.position=N`                             | no visible effect on the Tiny 2 Lite (#99)                                                                  |
| `startup set --pan P --tilt T --zoom Z`                                 | `do power_on.set_pose pose=P,T,Z`                                    |                                                                                                             |
| `startup set --preset N`                                                | `do power_on.use_preset slot=N`                                      |                                                                                                             |
| `startup set --current`                                                 | `do power_on.use_current`                                            | the current pose                                                                                            |
| `startup set --ai M\|none`                                              | `set power_on.start.mode=M\|unset`                                   | M `normal` only (PX-U-18)                                                                                   |
| `startup set <pose option> --ai M`                                      | the `do` of the pose option, then `set power_on.start.mode=M`        |                                                                                                             |
| `startup show`                                                          | `get power_on`                                                       | without the picture settings (PX-U-19)                                                                      |
| `startup go`                                                            | `do power_on.go`                                                     |                                                                                                             |
| `image brightness\|contrast\|saturation\|hue\|sharpness V`              | `set image.<name>=V`                                                 |                                                                                                             |
| `image white_balance_auto 0\|1`                                         | `set image.white_balance.auto=off\|on`                               |                                                                                                             |
| `image white_balance_temperature V`                                     | `set image.white_balance.auto=off image.white_balance.temperature=V` | needs white balance auto off                                                                                |
| `image gain V`                                                          | `set exposure.mode=manual exposure.gain=V`                           | the gain needs the manual exposure                                                                          |
| `image power_line_frequency 0\|1\|2`                                    | `set exposure.anti_flicker=off\|50hz\|60hz`                          |                                                                                                             |
| `image backlight_compensation V`                                        | `set exposure.compensation=V`                                        |                                                                                                             |
| `image auto_exposure 0\|1\|3`                                           | `set exposure.mode=auto\|manual\|auto`                               | V4L2 1 = manual; 0.13.2 writes 0 for automatic, and 3 maps to `auto` too                                    |
| `image exposure_time V`                                                 | `set exposure.mode=manual exposure.time=<V×100>`                     | µs                                                                                                          |
| `image focus V`                                                         | `set focus.mode=manual focus.position=V`                             | no visible effect on the Tiny 2 Lite (#99)                                                                  |
| `image autofocus 0\|1`                                                  | `set focus.mode=manual\|continuous`                                  | as `focus auto`                                                                                             |
| `image gamma V`                                                         | –                                                                    | PX-2                                                                                                        |
| `preset list`                                                           | `get presets`                                                        |                                                                                                             |
| `preset save N`                                                         | `do preset.save slot=N`                                              | the current pose; no name                                                                                   |
| `preset save N --name S`                                                | `do preset.save slot=N name=S`                                       |                                                                                                             |
| `preset save N --pan P --tilt T --zoom Z`                               | `do preset.save slot=N pose=P,T,Z`                                   |                                                                                                             |
| `preset rename N S`                                                     | `do preset.rename slot=N name=S`                                     |                                                                                                             |
| `preset delete N`                                                       | `do preset.delete slot=N`                                            |                                                                                                             |
| `preset recall N`                                                       | `do preset.recall slot=N`                                            |                                                                                                             |
| `factory-reset --yes`                                                   | `do factory_reset confirm=true`                                      | erases the camera settings and restarts it                                                                  |
| `factory-reset` without `--yes`                                         | `do factory_reset` is refused with `invalid`                         |                                                                                                             |

Exceptions:

- **PX-1** `gimbal center X Y` (hidden in 0.13): not carried over. It moved the gimbal only
  toward the left and downward in tests.
- **PX-2** `image gamma`: the camera has no gamma control; 0.13's command always failed. No
  function is lost.
- **PX-3** `--direct`: removed. The command line never talks to the camera; socket activation
  starts the daemon.
- **PX-4** request forwarding of `watch` from stdin: removed. The widget speaks protocol 2 on
  the socket.
- **PX-5** `detect` without a daemon and with exit 1: replaced by `devices`, which needs the
  daemon and exits 0 when it lists a device and 3 (`no_device`) when the list is empty. A
  script that needs a usable camera reads `support` from `devices --json`, or runs `status`,
  which exits 3 without one.
- **PX-6** `zoom F --speed S` with any integer S: only `slow|medium|fast` (10, 30, 50), the
  only speeds with a known meaning.
- **PX-7** `auto-sleep 0`: not offered. The camera cannot store "off" together with 0 s, and
  "on with 0 s" was never recorded.
- **PX-U-5** `hand pan on|off`, `hand tilt on|off`: not carried over. The camera kept panning
  with pan off; tilt off was never verified on the camera.
- **PX-U-16** `focus point X Y`: not carried over. The picture blurred instead of focusing
  (#99).
- **PX-U-18** `startup set --ai M` with M `static`, `upper_body`, `headless` or `group`: not
  carried over. Whether the camera starts in such a mode after a power cycle was never
  verified; `normal` and `none` stay. A start mode other than `normal`, `close_up` and `unset`
  reads as `raw:<n>`.
- **PX-U-19** the picture settings of `startup show`: not carried over. Their values could not
  be read with a known meaning; `get power_on` shows the start pose, source and mode.

## [0.14.0] - 2026-11-25

### Changed

- The repository moved to github.com/hellwand/obsbot4linux on 2026-11-12; the old address redirects (the link change itself landed in #109).
- README and package text now say "most settings OBSBOT Center offers" and link `docs/center-parity.md` for the gaps; they also state the glibc 2.34 floor, how to switch to the socket units while the widget's daemon runs, to restart the daemon after an upgrade (socket users: `systemctl --user restart obsbot4linux.service`; a daemon started by `watch` ends with the shell's unit), that `zoom F --speed S` and `zoom stop` leave the AI mode alone, the `device busy` window of the on-air probe on uvcvideo up to 6.16, and the order of auto and manual image controls (#121).
- The source is a cargo workspace now: `crates/obsbot-device` holds the camera access,
  `crates/obsbot4linux` the CLI and the daemon. The program, its output and the packages do not
  change.

### Fixed

- The Arch `PKGBUILD` no longer rewrites itself when built from a checkout, so `makepkg -si`
  leaves the repository clean; a local build is labelled with the release version (#120).
- `docs/center-parity.md` describes obsbot4linux 0.13 instead of 0.6.0: hand area, auto zoom,
  framing offset, gimbal rate and speed, stop, zone views, microphone volume, LED blink, power-on
  mode and the firmware version are no longer listed as missing; gestures are read back (#122).
- `audio --help` says that every microphone change restarts the camera, not only turning it off, and
  `gimbal rate --help` says that an omitted axis is stopped (#123).

## [0.13.2] - 2026-10-31

### Fixed

- The daemon no longer broadcasts a state right after a change that still has the old zone, hand,
  start pose, preset, image, zoom and audio values. It now sends one state after the full read
  that follows the change, so a client's optimistic value is not pulled back for a second (#107).

## [0.13.1] - 2026-10-31

### Fixed

- `wake mode` sets the tracking mode at power-on, not on waking from sleep; `wake zoom` had no
  observable effect on the Tiny 2 Lite, at power-on or on waking. README and help say so; command
  names and JSON keys are unchanged (#102).

## [0.13.0] - 2026-10-31

### Added

- `presets` (`[{slot, name, pose}]`, `null` when the camera did not answer) in `status` and the
  daemon's state events. It is read with the zone and hand data, so a `preset save|rename|delete`
  through the daemon broadcasts the new list at once. Capability `preset_state` (#103).

## [0.12.0] - 2026-10-31

### Added

- `zone view list|save|rename|delete|go` stores, lists and goes to named poses in the camera
  (`0x1344`, `0x1384`, `0x1544`, `0x13c4`, `0x1604`); `status.zone.views` lists them. They are not
  exclusion areas, the camera does not track by them. Capability `zone_views` (#74).
- `hand area --pan MIN MAX --tilt MIN MAX` and `hand area-reset` set the hand tracking area
  (`0x2044`..`0x21c4`) and put it back to the default (`0x25c4`..`0x2684`); `hand gimbal on|off`
  lets the hand tracker move the gimbal or holds it (`0x26c4`). Capabilities `hand_area`,
  `hand_gimbal` (#75).
- `hand pan on|off`, `hand tilt on|off` and `hand return-after <seconds>` (`0x2344`, `0x23c4`,
  `0x2444`); `status.hand` has `pan_enabled`, `tilt_enabled` and `return_after`. Capabilities
  `hand_axes`, `hand_return_after` (#85).

### Fixed

- `zone on|off` sends `0x08c4` only. `0x5084` has no handler in the firmware and the 100 ms pause
  was not needed: the camera followed `0x08c4` alone both ways (#81).
- A reply without a data section (type `0x09`, what the camera answers to the view list while it
  has none) counted as "no answer" and ran into the poll timeout; it now reads as empty.

### Changed

- `zone.return` stays a pose: the leading word of `0x4ec4` is the preset id, always 0, so the
  camera has no "not set" for it (#57).

## [0.11.1] - 2026-10-31

### Added

- `startup set --ai static|normal|upper-body|headless|group|none` sets the AI mode of the initial
  state, alone (the pose stays) or with a pose. `startup show` and `status.state.startup` show it
  as `ai_mode` (`null` when not set). Capability `startup_ai` (#79).

### Fixed

- `startup go` left tracking suspended when the initial state had no AI mode, which is what
  `startup set` always wrote. `startup set` now keeps the mode of the initial state unless
  `--ai` is given, and the README says that `startup go` needs a mode there (#79).

## [0.11.0] - 2026-10-31

### Added

- `speed-mode lazy|slow|normal|fast|very-fast|auto` sets the finer tracking speed (`0x0944`) and
  `speed headroom` the third vertical tracking type (`0x0cc4` = 1). `status.framing` reads the
  speed mode and the options below back. Capabilities `speed_mode`, `speed_headroom` (#64).
- `framing auto-zoom|size|zoom-speed|offset|part` sets the options the AI modes are made of
  (`0x0a44`, `0x0ac4`, `0x0b44`, `0x0bc4` / `0x0c44`, `0x1584`); `status.framing` reads them back.
  Capability `framing` (#84).
- `gimbal rate --pan R --tilt R` turns the gimbal at a speed until `gimbal stop` (`0x6484`, the
  joystick of OBSBOT Center; it does not limit absolute moves). The camera reverses its yaw when
  mirror xor invert is on, which obsbot4linux undoes. No capability `gimbal_rate`: the camera
  has no timeout, so a client that dies leaves it turning. Capability `gimbal_stop` (#78, #80).
- `gimbal --pan P --tilt T --speed S` moves at S degrees per second (`0x6544`), `zoom F --speed S`
  zooms smoothly (`0x6884`) and `zoom stop` / `gimbal stop` stop (`0x68c4`, `0x6704`). Capabilities
  `gimbal_speed`, `zoom_speed` (#80).
- `gimbal center X Y` (`0x0544`), which moved the gimbal only toward the left and downwards in
  tests, see the README. Hidden from `--help`, no capability (#83).

### Changed

- `status.tracking_speed` can now be `headroom`: the camera value 1 of `0x0cc4` used to show as
  `standard`.

## [0.10.0] - 2026-10-31

### Added

- `led blink on|off` makes the status LED blink or burn steadily (short command `18`). The status
  block does not carry it, so `status` cannot show it. `led 0-3` is unchanged (#76).
- `exposure manual --time <1-2500> --gain <1-64>` sets the shutter time and gain together with
  the switch to manual exposure, both range-checked first. The camera uses the shutter step at or
  below the time given. Capability `exposure_values` (#77).
- `audio volume <0-100>` sets the microphone volume (`0x8102`); `status` has `audio_volume`
  (query `0x80c2`). Capability `audio_volume` (#86).
- `wake zoom <1.0-4.0>` sets the zoom after waking up and `wake mode <mode>` the tracking mode the
  camera starts in; both read back in `status` (`wake_up_zoom_percent`, `default_work_mode`).
  `wake` alone still wakes the camera. Capabilities `wake_zoom`, `wake_mode` (#87).
- `focus af continuous|single|manual` sets the camera's own autofocus mode (`0x3442`) and
  `focus point <x> <y>` focuses once on a point (`0x3582`); `status` has `focus` with the mode,
  the manual position and the focus window (query `0x3642`). Capabilities `focus_af_mode`,
  `focus_point` (#88).

### Changed

- `image exposure_time` is refused unless the exposure is manual, since a shutter time sent in
  automatic exposure freezes it; the error points to `exposure manual --time`.

## [0.9.0] - 2026-10-31

### Added

- `firmware` (e.g. `6.2.8.1`, query `0x0408`) and `model_info` (`product`, `platform`, query
  `0x1948`) in `status` and the state events, read once per connect; `obsbot4linux status`
  prints the firmware (through the daemon, from what it already read). The serial number and
  UUID are not read (#63).
- `startup show` prints the start pose (`0x3884`) and the picture settings of the initial state
  (`0x3e84`) (#89). A set group shows the byte as read, a group that is not set is `null`.
- `status` shows `wake_up_zoom_percent`, `sleep_images` and `default_work_mode` (#82).

### Changed

- `status.anti_flicker` is a name now (`off`, `50hz`, `60hz`, `auto`) instead of the V4L2
  number; the camera can report automatic detection, which was passed on as a bare 3 (#82).

### Fixed

- `startup go` no longer turns the next zone tracking return into Static. It sends the short
  command `00` instead of the framed `0x3904`, which arms that flag in the camera (#79). The
  camera ignores the short command while asleep or with the gimbal locked. Found by static
  analysis of the firmware; the zone return itself is not yet checked on the camera.
- The error code of a rejected query ("camera rejected query ...") was read from the wrong place.
  Those answers have a 16-byte header with the code (a signed 16-bit number, e.g. -3) in an
  extension; it is now read from there and shown in decimal (#62).

## [0.8.0] - 2026-10-31

### Changed

- The daemon reads the live gimbal pose (`0x0043`) every second only while a client wants it.
  A `watch` connection asks with the request `["live-pose", "on"]` (and `"off"`); the poll runs
  while at least one connection has it on, a closed connection counts as off, and a new one
  starts off. Without a subscriber `pose` in the state events changes only with the full read
  every 5 s, so fewer queries hold the camera lock. New capability `live_pose_on_demand`; clients
  that never ask no longer get a pose every second (#68).

## [0.7.3] - 2026-10-31

### Fixed

- With zone tracking and "follow new targets" on, the camera switched to Static each time the
  target left the area and the gimbal returned, instead of taking the next person. obsbot4linux
  caused it: the live pose came from the AI query `0x6604`, polled every second, and every
  `0x6604` arms a flag in the camera that turns the next return into Static. The pose now comes
  from the gimbal controller (`0x0043`), which does not set the flag and follows AI tracking just
  the same (#67).

## [0.7.2] - 2026-10-27

### Fixed

- The daemon and a `--direct` call, or two direct calls, could talk to the camera at the same
  time. The vendor unit has one answer buffer and answers are matched by sequence number only,
  so one process could take the other's answer or time out. Every camera handle now holds an
  exclusive lock on the video node; the others wait up to 5 s ("the camera is busy" after that).
  Video applications do not take the lock and are not affected (#45).

## [0.7.1] - 2026-10-27

### Added

- `limits` in the status and the daemon's state events: the pan, tilt and zoom ranges that
  `gimbal`, the poses and `zone area` accept, so clients need not hardcode them (#58).

### Changed

- `zone area` takes the gimbal range, pan -150..150 and tilt -70..90, instead of OBSBOT Center's
  -100..100 and -30..30. Measured on a Tiny 2 Lite: zone tracking keeps to a tilt of 45 (stopped
  at 48.7; 90.7 without zone). Pan beyond 100 is only confirmed by the camera's read-back (#58).

### Fixed

- Tilt below -75 puts the Tiny 2 Lite to sleep (privacy), and woken there it returns to that pose
  and sleeps again. `gimbal` and the poses now stop at tilt -70, OBSBOT's controllable limit,
  instead of -89. The "-90 reads back as +90" noted in 0.7.0 was this sleep. The README shows the
  way out of the loop (#58).

## [0.7.0] - 2026-10-27

### Added

- A daemon that `watch` starts itself appends its errors to `daemon.log` next to `state.json`;
  "cannot reach the daemon" names that file (#42).
- Release artifacts carry a build provenance attestation (#36).

### Changed

- `gimbal`, `preset save`, `startup set` and `zone`/`hand return-here` reject poses outside
  pan -150..150 and tilt -89..90 (the measured mechanical range of the Tiny 2 Lite; -90 reads back
  as +90) and zoom 1.0-4.0, instead of sending them (#32, #39).
- `watch` exits with 1 when the daemon closes the connection, and with 0 when stdin or stdout
  close (#42).
- The daemon exits non-zero when its camera worker stops, so systemd's `Restart=on-failure`
  applies (#42).
- The daemon opens the camera once per tick instead of three to four times (#46).
- Rust 1.88 is the minimum version (`rust-version`), and CI tests with it. CI and release builds
  use a pinned toolchain (#33, #36).
- Releases are only built from commits on `main`, and run fmt and clippy before the build (#35).
- `packaging/arch/PKGBUILD` carries the release version; a release fails when it differs from
  the tag (#43).

### Fixed

- A `watch` client that stalled during a broadcast stayed connected but got no more events; its
  connection is now closed, so it reconnects (#30).
- Two daemons started at the same time could both bind the socket and poll the camera. A lock
  next to the socket now keeps it to one; the socket is created with mode 0600 from the start
  (#31).
- `gimbal --tilt 1000` or `--pan -1000` became "keep this axis" on the wire and still reported
  success (#32).
- `auto-sleep off` with a stored time of 0 s left auto-sleep on; it now sends off with 600 s
  (measured) (#37).
- A selector of the wrong length failed with a raw `ENOBUFS` instead of a clear error (#38).
- `--json status` and `preset list` no longer make the daemon re-read everything and broadcast
  (#40).
- `--direct` writes to `state.json` are no longer overwritten by the daemon's cache, and the file
  is written with a unique, synced temp file (#41).
- With two cameras attached, the same one is picked every time (#45).
- The rpm installs `LICENSE` also with `--excludedocs` (#43).
- README: Rust version, install examples for the current release, a systemd drop-in for a binary
  outside `/usr/bin`, and the device node that is actually used (#33, #34, #44).

## [0.6.0] - 2026-10-25

### Added

- `hand` in `obsbot4linux --json status` and the daemon's state events: the hand tracking area
  (`pan_min`, `pan_max`, `tilt_min`, `tilt_max`) and the `return` position (`pan`, `tilt`, `zoom`,
  `null` while none is set), read from the camera (queries `0x2004`, `0x2504`). `null` when the
  camera does not answer.
- `hand return-here` sets the current pose as the hand tracking return position (`0x24c4`),
  `hand return-go` moves the camera there (`0x2584`) and `hand return-reset` clears it (`0x2544`);
  new capability `hand_return`. `hand left` and `hand right` work as before.

## [0.5.0] - 2026-10-25

### Added

- `zone` in `obsbot4linux --json status` and the daemon's state events: the zone area
  (`pan_min`, `pan_max`, `tilt_min`, `tilt_max`), `follow` and the `return` position
  (`pan`, `tilt`, `zoom`), read from the camera (queries `0x4c44`, `0x4cc4`, `0x4d44`,
  `0x4dc4`, `0x4e44`, `0x4ec4`). `null` when the camera does not answer.
- `zone return-go` moves the camera to the zone return position (`0x4f44`); new capability
  `zone_return`.
- `startup go` moves the camera to the start pose (`0x3904`).

### Changed

- `state.zone_follow` and `state.startup` in the status are read from the camera (`0x4e44`,
  `0x3884`) instead of the state file; the keys are unchanged. They are `null` when the camera
  does not answer, and the state file no longer stores them. The daemon asks for the zone values
  at start, after each command and once a minute.

### Fixed

- `zone return-here` sent `0x3904`, which moves the gimbal to the boot pose and stores nothing
  (#16). It now reads the current pose (`0x6604`, `0x6804`) and sets it as the zone return
  position with `0x4e84`. The old behaviour is `startup go`.

## [0.4.0] - 2026-10-25

### Added

- `target` in `obsbot4linux --json status` and in the daemon's state events: the AI tracking
  target from query `0x01c4`, `{"detected": bool, "box": [..4 floats..]}`, or `null` while
  tracking is Static, no camera is connected or the reply is unusable. `detected` is true
  while the camera has a target (status LED blue) and false while it searches (yellow); `box`
  is then the last one. The daemon asks once a second, only while tracking is on, and sends an
  event when `detected` changes, not for box movement alone. Plain `status` prints
  `target: detected` or `target: searching` while tracking. New capability `target`.

## [0.3.1] - 2026-10-25

### Fixed

- `streaming` missed the most common streamers: the DMS widget's Qt Multimedia preview holds
  the node open without mapping it, and Chrome captures in a sandboxed process whose `/proc`
  entries are unreadable. `streaming` now asks the kernel (`VIDIOC_REQBUFS` with count 0
  fails with `EBUSY` while another handle owns the capture buffers), which sees every
  application. `streaming_apps` stays the best-effort `/proc` list and can be empty while
  `streaming` is true.

## [0.3.0] - 2026-10-25

### Added

- `streaming` (bool) and `streaming_apps` (process names, sorted, deduplicated) in
  `obsbot4linux --json status` and in the daemon's state events: whether an application
  streams from the camera. Detected from `/proc` (video node open and its buffers mapped);
  `false` and `[]` while no camera is connected. The daemon checks every second and sends an
  event when it changes. Only mmap-based capture and processes of the same user are seen.

## [0.2.0] - 2026-10-25

### Added

- `model` and `device` keys in `obsbot4linux --json status` and in the daemon's state
  events (`obsbot4linux watch`): the camera's human name and the V4L2 node to stream from
  (the stable `/dev/v4l/by-id/...-video-index0` link when available). Both are `null`
  while no camera is connected; all existing keys are unchanged.
- `obsbot4linux detect`: exit 0 and the model (`--json`: `{model, device}`) when a supported
  camera is connected, exit 1 without output when not. Enumeration only, no daemon and no
  camera command.
- "Supported cameras" section in the README.

## [0.1.0] - 2026-10-25

### Added

- `obsbot4linux` for the OBSBOT Tiny 2 Lite: every command with `--json`;
  commands tested byte for byte against OBSBOT Center captures.
- `obsbot4linux daemon` owns the camera state and broadcasts every change over
  `$XDG_RUNTIME_DIR/obsbot4linux.sock`; the CLI is a client of it and falls back
  to direct access. The camera is opened per operation, so video calls keep
  streaming.
- `obsbot4linux watch`: JSON lines for the DMS widget, state events out,
  requests in.
- Settings: sleep / wake, AI tracking mode and speed, HDR, exposure (global,
  face, manual over UVC), zoom, field of view, gimbal (Center's pose command),
  status LED, mirror, invert, auto-sleep, sleep background, audio, gestures,
  hand side, zone tracking with area and return position, image controls,
  autofocus, camera presets, start pose, factory reset.
- Live gimbal pose (query `0x6604`) in the status, read every second by the
  daemon.
- Socket-activated systemd user units (`obsbot4linux.socket` / `.service`).
- Release packaging: GitHub Actions run fmt, clippy and tests on every push; a
  `vX.Y.Z` tag builds tarballs, `.deb`, `.rpm` and Arch `.pkg.tar.zst` packages
  (x86_64 and aarch64) with `SHA256SUMS` and creates the GitHub release. The
  PKGBUILD builds either the local checkout or a release tarball.

### Changed

- Renamed from Tiny2Lite4Linux / `t2l` to OBSBot4Linux / `obsbot4linux`, so further OBSBOT
  models can join as modules.

### Fixed

- Selecting global or face exposure no longer freezes the automatic exposure
  (a manual-exposure frame was sent along).
