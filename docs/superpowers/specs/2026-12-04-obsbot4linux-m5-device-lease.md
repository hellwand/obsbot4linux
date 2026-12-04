# obsbot4linux M5: device lease for the firmware updater

Status: accepted (2026-12-04); the recommendations of section 13 are the decisions. This document adds to the 1.0 design spec
(`docs/superpowers/specs/2026-11-01-obsbot4linux-1.0-design.md`, cited as "1.0 spec" with
section and line) and changes it only where section 12 says so. Code is cited as
`file:line` at tool release 1.2.0 (`e64bd4d`) and at updater commit `6c04dd9`. The words
of 1.0 spec lines 10-26 keep their fixed meaning.

## 1. Goal

The firmware updater (`obsbot4linux-updater`, private, its own repository) asks the running
daemon for exclusive use of one camera. While the lease is held, the daemon sends nothing to
that camera, does not open it again when it re-enumerates, and answers every `set` and `do`
for it with `busy`. Clients, the widget among them, show that the camera is in use and keep
working. The lease ends when the holder's connection closes, whether the updater exits,
crashes or is killed. The daemon then picks the camera up again as ordinary hotplug, at its
new device address. A flash no longer needs `obsbot4linux.socket`, `obsbot4linux.service`
or `dms.service` stopped by hand (today: updater `README.md:88-102` and `:162-166`; 1.0 spec
5.10, lines 980-981).

Out of scope: leases for any other tool, a lease command in the CLI (section 13, Q3), a
lease timeout (Q5), more than one lease per connection, and leases that survive a daemon
restart.

## 2. What exists today

- **Daemon side.** Requests for a device go through its queue. The reader thread answers
  `busy`, `unknown_device`, and requests for unavailable or unsupported devices at once
  (1.0 spec 4.1 rule 2, lines 278-288; `crates/obsbot4linuxd/src/conn.rs:230-300`). `busy`
  is reserved for M5 (1.0 spec line 265; `crates/obsbot-proto/src/message.rs:394`).
- **Requests and the wire format.** `Verb` and `ErrorCode` are `#[non_exhaustive]`
  (`message.rs:64`, `:383`). `WireRequest` does not deny unknown fields (`message.rs:118-136`),
  so a daemon at 1.2.0 answers a request with an unknown verb `invalid`, "the request has no
  verb" (`message.rs:195`). `Device` already has one optional daemon field, `replaced_by`
  (`crates/obsbot-proto/src/description.rs:38-40`). Its precedent is followed here.
- **Device scanning.** The registry thread scans once a second (`crates/obsbot4linuxd/src/lib.rs:107`).
  It finds each enumeration by USB path plus device number (`hotplug.rs:12-15`, `:34-44`). It
  ends a gone device's queue (`registry.rs:66-72`) and starts a worker for each new supported
  device (`registry.rs:74-125`). A worker leaves its loop when its queue is ended
  (`worker.rs:103-106`). Requests still queued are answered through `Table::route`
  (`worker.rs:193-199`).
- **The video node.** The transport opens the node for each operation and closes it after
  (`crates/obsbot-device/src/transport/usb.rs:9-13`). So once a worker has ended, the daemon
  holds no handle on the camera.
- **What the daemon sees.** The Tiny 2 Lite's webcam and both gadgets share `3564:fef9`
  (`crates/obsbot-device/src/registry.rs:10`; `obsbot4linux-updater/src/usbfs.rs:27-28`). The
  daemon scans only `/sys/class/video4linux`, and a device without a video node, such as a
  gadget, is not listed and receives nothing (1.0 spec 5.3, lines 787-790).
- **When the updater uses the video node itself.** The daemon never sees the camera during
  phases 1 and 2. The updater does use the webcam's video node at two moments: the trigger
  (`obsbot4linux-updater/src/cli.rs:224`, `trigger.rs:198-206`) and the status read after the
  camera returns (`cli.rs:328`). It opens the node without the flock the daemon takes
  (`trigger.rs:155-160`). So the sentence in 1.0 spec 5.8 (lines 944-946) that the updater
  "takes turns" with the daemon is not true today.
- **Closing a connection.** A closing connection runs `CloseGuard`, which removes the
  connection from the table and from every queue (`conn.rs:111-124`). End of stream after a
  half-close is answered first, then the connection closes (`conn.rs:170`). The `client` of
  each `hello` is kept per connection (`crates/obsbot4linuxd/src/table.rs:393`).
- **Restarts and socket activation.** `obsbot4linux.service` has `Restart=on-failure`
  (`packaging/systemd/obsbot4linux.service:9`). A connection to the socket starts the daemon
  (`packaging/systemd/obsbot4linux.socket:5`). The daemon runs its first scan, workers
  included, before it serves anyone (`crates/obsbot4linuxd/src/daemon.rs:123-124`). `hello` is
  answered after the first reads, at the latest 15 s after it arrived (1.0 spec, lines 345-351).
- **Client library.** `Client::connect` forces `subscribe:false` (`crates/obsbot-proto/src/client/blocking.rs:31-45`).
  The socket path comes from `OBSBOT4LINUX_SOCKET` or `XDG_RUNTIME_DIR`
  (`crates/obsbot-proto/src/lib.rs:48`). The reply timeout is 30 s (`lib.rs:44`).
- **Widget.** It treats a device as usable only when `available` is true
  (`obsbot4linux-dux/lib/devices.mjs:10-15`). It blocks every control of an unavailable device
  (`lib/describe.mjs:141-154`) and labels it "unplugged" (`DevicePicker.qml:22`) and "Offline"
  (`DesktopSide.qml:17`).
- **udev rules.** The updater's rule gives the logged-in user raw usbfs access to every
  `3564:fef9` device, webcam mode included (`obsbot4linux-updater/70-obsbot-usbfs.rules`). The
  tool's own rule runs only on `add` of a video node (`packaging/udev/70-obsbot4linux-v4l2.rules`,
  last line), so it never runs for a gadget.

## 3. Decisions

| #   | Question                         | Decision                                                                                                            |
| --- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| D1  | What is leased                   | A USB path (`usb.path` of 1.0 spec 4.2, `"1-2.4"`), not a device id (Q2)                                             |
| D2  | How it ends                      | Only when the holder's connection closes. There is no release request and no timeout                                |
| D3  | Wire form                        | A new verb `lease`. Protocol stays 2, the version goes to 1.3.0, and a release candidate comes first (section 4.5)   |
| D4  | Reporting                        | `Device.leased_by` (the holder's `client` string) and `available:false`. No new event type                           |
| D5  | Requests for a leased device     | `set` and `do`: `busy`. `get`: from the frozen state (Q1)                                                            |
| D6  | How the updater talks            | It depends on the public `obsbot-proto` by git tag, the way the desktop app does (1.0 spec 12.4, lines 2213-2215)     |
| D7  | Workspace                        | The updater stays a separate, private repository and does not join the workspace                                    |
| D8  | udev rule                        | It stays in the updater repository. obsbot4linux packages never ship it                                              |
| D9  | No daemon                        | No socket: the updater goes ahead without a lease. Socket activation starting a daemon is accepted (Q7)             |

## 4. Protocol

### 4.1 The `lease` verb

```
{"id":<id>,"lease":{"path":"<usb path>"}}     reply ok: {}
```

- `path` must match `[0-9]+-[0-9]+(\.[0-9]+)*`, the USB device name in sysfs. Anything else is
  `invalid`.
- The daemon does not need a device to be listed at that path. That covers `resume2`, which
  starts while the camera is already a gadget and its `port:` entry is gone.
- Each connection holds at most one lease. A second `lease` on the same connection is
  `invalid`. A path leased by another connection is `busy`, and the message names the holder.
- The reply is `ok` once every worker of an enumeration at that path has ended (section 5.2).
  It comes within `REQUEST_DEADLINE` (15 s) of the request's arrival. If a worker has not
  ended by then, the reply is `camera` ("the device did not release within 15 s") and no
  lease is held. This matches the existing `camera` row, "the 15 s deadline passed" (1.0 spec,
  line 266).
- The holder's name is the `client` string of its `hello`.

### 4.2 Reporting

- `Device` gets an optional field `leased_by: "<client>"`. It is present only while a lease
  covers the entry, like `replaced_by`.
- While leased, a supported entry has `available:false` and `video_node:null` in both device
  and state. `pending` is emptied and `readback:false` leaves are `null`, as at unplug
  (`table.rs:661-701`).
- A lease start or end is a change of the entry, so it sends a `devices` event and then a
  `state` event (1.0 spec 4.1 Events, lines 236-248), each with a new `rev` (rule 1).
- The `hello` reply lists leased entries with `leased_by`.
- No new event type is added.

### 4.3 Requests for a leased entry

The reader thread answers them at once, like 1.0 spec 4.1 rule 2:

- `get` is answered from the frozen published state.
- `set` and `do` are answered `busy` with the message "`<id>` is leased by `<client>`".
- A stop is answered `busy` too, because the daemon cannot send it.
- When a lease starts:
  - Requests still queued for that device are answered as above, so `set` and `do` get `busy`.
  - A request already started is cut at its next frame boundary and answered `camera` with
    `applied` and `failed`, as at unplug (1.0 spec 5.6 "Unavailable", lines 885-890).

### 4.4 End of a lease

The lease ends when its connection ends:

- the holder closes it;
- the holder's process exits or dies;
- the daemon closes it, for example because the outbound queue is full (1.0 spec 5.1) or at
  shutdown.

At the end, `leased_by` is removed:

- An `sn:` entry becomes an ordinary unplugged entry (`available:false`).
- A `port:` entry is removed. Both changes go out in one `devices` event.

From the next scan on (within 1 s), whatever is at the path is handled as a new plug-in
(1.0 spec 5.3):

- new worker;
- identity attempt;
- first read, starting with the `asleep` group (1.0 spec 5.2 step 3);
- hand-over to the `sn:` entry (1.0 spec 5.5), with a `rev` above every earlier one.

### 4.5 Compatibility and versions

- **Additive change.** `Verb::Lease` and `Device.leased_by` are additive. Old clients ignore
  the field (1.0 spec 4.1 rule 7) and show the device as unavailable. Old daemons answer
  `lease` with `invalid` (section 2). Protocol stays 2. Rule 7 gets the word "verbs" added
  (section 12).
- **Versions and process.** Under 1.0 spec 10.7 (lines 2130-2144) and 12.5:
  - It is a contract change (an `obsbot-proto` type and the schema), so it goes first, as its
    own PR.
  - It is a minor version, 1.3.0.
  - It changes the protocol, so a release candidate `v1.3.0-rc.1` is published first, and the
    live acceptance (section 11) runs on it.

## 5. Daemon

- **Lease table.** The `Table` holds the leases: path → (connection, holder). The reader
  thread handles `lease` (`conn.rs:230`).
- **Lease start.** The registry thread ends the device queues (`queue.rs:273-280`) and
  reports back when the workers have finished. The reader thread waits on a condition
  variable with the 15 s bound, then replies. Waking the registry for a lease, instead of
  waiting for its 1 s tick, is a choice for the implementation plan.
- **What changes on the entries.**
  - A new route, `Route::Leased` / `Routed::Leased` (`table.rs:40-49`, `:98-103`), sits beside
    `Unplugged`. It is set before the queue is ended, so the queued requests that
    `worker.rs:193-199` answers get `busy`.
  - A hidden entry, whose worker is still in its first read, goes without an event, as at
    unplug (`table.rs:667-672`).
  - A `port:` entry is not removed while leased.
  - An unsupported entry at the path stays as it is. The daemon never sends it anything
    anyway (1.0 spec 5.4).
- **Registry during the lease.**
  - At lease start the registry forgets its `Known` entries at the leased path
    (`registry.rs:28-32`).
  - Before every `hotplug::diff` (`registry.rs:63`) it drops every enumeration found at a
    leased path. So nothing at that path is plugged, unplugged, read or identified, whatever
    device number comes and goes there.
  - One exception to the hand-over rule (1.0 spec 5.5, lines 830-849): a leased entry is never
    taken by a hand-over. A device with the same serial at another path gets a `port:` id for
    that plug-in, as under the duplicate rule.
- **Lease end.** `CloseGuard` (`conn.rs:111-124`) removes the connection's lease. The next
  scan handles the path as described in section 4.4.
- **Logs** (1.0 spec 5.11): one line at lease start (path, holder, the ids it covers) and one
  at lease end (path, holder).
- **Daemon restart.** Leases live only in memory. A daemon that panics is restarted by
  systemd (`obsbot4linux.service:9`) and starts without leases. The holder sees its
  connection end (section 7). Shutdown needs nothing new: it closes the connections, and with
  them the leases.
- **Sleep and wake.**
  - During a lease nothing is polled, so the frozen `asleep` value is only the last one read.
  - After the lease, the new worker reads the `asleep` group first. The identity series starts
    fresh at plug-in, and only once (1.0 spec 5.5, line 816).
  - System suspend during a flash stays blocked by the updater checklist's inhibitor (updater
    `README.md:104-105`). A re-enumeration after resume changes nothing, because the path stays
    leased.

## 6. Client library and CLI

- **Client library.** `Client` gets two methods:
  - `lease(&mut self, path: &str) -> Result<(), ClientError>`.
  - `closed(&mut self) -> bool`: a read with zero wait (`client/connection.rs:156`). A
    `subscribe:false` connection receives nothing unasked, so end of stream means the lease is
    gone.
- **CLI.**
  - The CLI gets no `lease` command (Q3).
  - The device line (`crates/obsbot4linux/src/errors.rs:157-166`) and the `status` header print
    `leased by <client>` in place of `unavailable`.
  - `--json` prints the protocol objects unchanged.
  - Exit codes are unchanged: `busy` exits 3 (`errors.rs:211`).
  - A leased device is not usable (`select.rs:18`), so a command without `--device` reports
    `no_device` and lists the leased device.

## 7. Updater

- **Dependency.** `obsbot-proto = { git = "https://github.com/hellwand/obsbot4linux", tag = "v1.3.0-rc.1" }`
  for the acceptance run, then `tag = "v1.3.0"`. No other crate of the workspace. The updater
  does not join the workspace.
- **Which path to lease.**
  - `flash` uses the USB path of `webcam_node()` (`trigger.rs:135`): canonical `/dev/videoN` →
    `/sys/class/video4linux/videoN/device/..`.
  - `resume2` uses the sysfs directory name of the gadget. `Gadget` gets a field `path`
    (`usbfs.rs:192-195`), filled by `find_gadget` (`usbfs.rs:240`).
- **Getting the lease**, after the plan is printed and before the typed confirmation
  (`cli.rs:219`, `:284`):
  1. If no socket path can be determined (`ClientError::NoSocketPath`, for example under
     `sudo`), refuse: run the updater as the logged-in user.
  2. If the connect fails with "not found" or "connection refused", there is no daemon: print
     "no obsbot4linux daemon listening, no lease needed" and go on.
  3. If `hello` fails, the protocol is not 2, or the daemon is older than 1.3.0, refuse:
     "update obsbot4linux to 1.3.0, or stop obsbot4linux.socket and obsbot4linux.service".
  4. If the reply is `busy`, refuse and name the holder.
  5. On `ok`, print "lease held on `<path>`".
- **Checks during the flash.**
  - Right before the trigger, if `closed()` shows the lease was lost, stop. Nothing has been
    sent yet.
  - Right before the status read after the camera returns (`cli.rs:328`):
    - The returned webcam's path must equal the leased path.
    - If the lease was lost (daemon restart), take a new one once.
    - If either fails, skip the status read with a line that says why, and point to
      `obsbot4linux status`.
  - The flash phases themselves never wait on the lease: the daemon cannot see a gadget.
- **Release.** The connection closes when the process ends. No release code is needed.
- **README checklist.**
  - Step c (`README.md:88-102`) drops the stopping of `dms.service`, `obsbot4linux.socket` and
    `obsbot4linux.service`. Stopping `gvfs-mtp-volume-monitor` stays optional.
  - Step i (`README.md:162-166`) starts only that monitor again.
  - `README.md:50-53` ("if the updater moves into obsbot4linux…") is replaced by D7 and D8.

## 8. Widget

- Widget 1.x needs no change to keep working: a leased device is `available:false`, so its
  controls are blocked and nothing fails.
- One widget issue (S): when `leased_by` is present, show "Firmware update in progress
  (`<client>`)" instead of "Offline" and "unplugged". A `busy` toast for a request sent just
  before the lease started is acceptable.
- No `plugin.json` bound changes.

## 9. Workspace and udev rule

- The updater stays its own private repository (D7).
- The dependency direction is public ← private: the updater depends on `obsbot-proto`, never
  the reverse. The CI check that keeps the CLI's dependencies clear (1.0 spec 3, lines
  129-131) is not affected.
- The rule `70-obsbot-usbfs.rules` stays in the updater repository and is installed by hand,
  as its README says. obsbot4linux packages never ship it, because it grants the logged-in user
  raw USB access to every Tiny 2 Lite, which only the updater needs.
- 1.0 spec 13 (lines 2228-2229) is settled by D7 and D8.

## 10. Tests (no camera)

**Daemon, in-process with `--fake fake-a,fake-b,unknown`** (1.0 spec 5.12):

1. A `lease` on fake-a's path is answered `ok` only after the worker ended. The fake's
   operation log shows no operation after the reply.
2. The `devices` and `state` events carry `leased_by` and `available:false`. A later `hello`
   lists them.
3. During the lease, `set` and `do` are `busy` with the holder in the message, and `get`
   answers from the frozen state. Queued requests at lease start are answered `busy`. A started
   request is answered `camera`.
4. A test-control unplug, then a plug of fake-a at the same path with a new device number,
   starts no worker and sends nothing. The entry stays as it was.
5. Closing the holder's connection ends the lease. The device is plugged again, takes its
   `sn:` entry back with a higher `rev`, and is polled again.
6. A lease by a second connection is `busy`. A second lease on the same connection is
   `invalid`. A malformed path is `invalid`. A path with nothing at it is `ok`.
7. A device with the leased serial at another path gets a `port:` id.

**Protocol:** a golden transcript of lease, `busy` and release. The schema regenerated and its
stale test passing.

**Client and CLI:**

- `Client::lease` and `closed()` against the fake daemon.
- Device-line and `status` snapshots with `leased_by`.
- `--json` unchanged.

**Updater** (its own repository): the decision logic of section 7, against a minimal Unix
socket fake written in the updater's tests. The tool's hidden `client::script` module is not
used (`crates/obsbot-proto/src/client.rs:13-14` marks it "not part of the client API"). Cases:

- lease granted;
- `busy`;
- daemon 1.2.0;
- a reply that is not protocol 2;
- no socket file;
- no socket path;
- connection closed before the trigger (stop);
- connection closed before the status read (one re-lease, then skip).

The flash steps keep their fake-bus tests (`transition.rs:213` ff.).

## 11. Live acceptance (with Thomas, on `v1.3.0-rc.1`)

**Setup**

- Install the candidate.
- `obsbot4linux.socket` is enabled and running, and `dms.service` is running with the widget
  visible. Neither is stopped at any point.
- Updater checklist steps a, b, d and e are done as before (build and dry-run, Windows VM
  ready, sleep inhibitor, usbmon capture).
- A fourth terminal runs `obsbot4linux watch > ~/m5-watch.jsonl`.

**A. Lease without a flash (about 1 minute).** Run:

```
(printf '%s\n' '{"id":1,"hello":{"protocol":2,"client":"m5-check 1"}}' \
  '{"id":2,"lease":{"path":"1-2.4"}}'; sleep 30) \
  | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/obsbot4linux.sock
```

Expected:

- The lease reply is `ok`.
- `obsbot4linux devices` shows "leased by m5-check 1".
- `obsbot4linux set led.brightness=1 --device <suffix>` exits 3 with `busy`.
- The widget blocks its controls.
- After 30 s the camera is back in `status` within a few seconds, without any restart.

**B. One flash** (`flash` as in checklist step f, after Thomas's go-ahead given for this step
alone). Expected:

- "lease held on 1-2.4" comes before the confirmation prompt.
- `watch` shows the entry with `leased_by` and `available:false` until the updater exits.
- The updater prints the status after the camera returns.
- Within about 5 s of the updater's exit, the `sn:` entry is available again and its
  `firmware` is the flashed version.
- The widget works again without a shell restart.

**Pass when all of these hold:**

- the flash reports done;
- `journalctl --user -u obsbot4linux.service` shows only the two lease lines between lease
  start and lease end;
- in the usbmon capture, the only class requests to extension unit 2 between lease start and
  lease end are the updater's own (the trigger, and the status read after the camera
  returns), plus the V4L2 helper's GET_INFO/GET_LEN on selector 6 when the camera returns
  (1.0 spec 5.13, lines 1026-1030);
- part A passed.

**On failure:** recovery as in the updater README, step h.

## 12. Changes to the 1.0 spec

Each change is a row in 15.1, in the contract PR.

- **Section 1 (lines 62-63) and section 13 (lines 2228-2229):** M5 points to this document.
  The workspace and udev questions are settled (D7, D8).
- **Section 3 (lines 135-136):** "stays separate; depends on `obsbot-proto` by git tag".
- **4.1:**
  - the verbs table gets `lease`;
  - rule 2 gets leased entries;
  - the `busy` row reads "32 requests are already queued, or the device is leased";
  - rule 7 lists verbs as additive.
- **4.2:** `leased_by`.
- **5.3 (lines 780-783):** `available` also changes at lease start and end.
- **5.5:** the hand-over exception.
- **5.8 (lines 944-946):** the "takes turns" sentence is replaced by the lease.
- **5.10 (lines 980-981):** the lease replaces stopping the units.
- **6.1, 6.2:** sections 6 and 4.3 here. 6.2's "maps 1:1" (line 1117) gets "except `lease`,
  which is for the updater".

## 13. Open questions (each with a recommendation)

- **Q1. Should `get` on a leased device be answered too, or be `busy`?** Recommendation: answer
  it from the frozen state. It never touches the camera (1.0 spec 4.1 rule 9), it matches how
  unavailable devices are answered, and the widget and `status` keep showing the last values.
  Only `set` and `do` (stops included) are `busy`.
- **Q2. What should the lease name: a USB path, a device id, or the whole daemon?**
  Recommendation: the USB path.
  - It is what the daemon actually has to stay away from.
  - It survives both re-enumerations.
  - It works for `resume2`, where the `port:` entry no longer exists.
  - It leaves a second camera untouched (1.0 spec 7).

  A lease on the whole daemon would cost about the same code, but it would block every camera
  and need a field at daemon level.
- **Q3. Should the CLI get a `lease` command?** Recommendation: no. Only the updater needs a
  lease, and acceptance A uses `socat`. Add a command later only if a second tool needs one.
- **Q4. Should the lease be taken before or after the typed confirmation?** Recommendation:
  before. Refusals (old daemon, held by another tool) then show before the user types the risk
  phrase. Ctrl-C at the prompt ends the process, and with it the lease.
- **Q5. Should a lease time out?** Recommendation: no. The phase limits add up to about
  19 minutes (45 + 180 + 90 + 600 + 240 s, updater `README.md:132-142`). A shorter timeout
  could end a lease while the camera is mid-flash, and a longer one protects nothing. The
  connection is the bound. A hung holder is ended by SIGTERM (the updater's emergency stop,
  `README.md:42-46`) or by restarting the service.
- **Q6. What if no daemon can be reached?** Recommendation:
  - no socket file, or connection refused: go ahead without a lease;
  - no socket path: refuse, because a user daemon may run that the updater cannot see.
- **Q7. Socket activation starts a daemon that reads the camera before the lease. Is that
  acceptable?** Recommendation: yes.
  - In webcam mode it is the same first read as at login. It costs at most the 15 s `hello`
    wait, and the lease then releases the camera before the trigger.
  - In `resume2` the camera is a gadget, which the daemon cannot see.

  A "start leased" mode would need a new start-up path and is not worth it.
- **Q8. What does the updater test against?** Recommendation: a minimal fake socket of its
  own. Using the tool's hidden `client::script` would tie it to an API that is explicitly not
  public. Using the in-process fake daemon would pull in `obsbot4linuxd` and `obsbot-device`.
- **Q9. Should a leased device show `available:false`, or stay `true`?** Recommendation:
  `false`. The daemon cannot serve it. Every existing client (CLI `select.rs:18`, widget
  `devices.mjs:10-15`) then does the right thing without any change, and `leased_by` says why.

## 14. Tasks

| Task | Repository        | Content                                                                                                                                            | Size | After      |
| ---- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | ---------- |
| T1   | obsbot4linux      | Contract PR: `Verb::Lease`, `Device.leased_by`, regenerated schema, `docs/protocol-2.md`, golden transcript, this spec, the 1.0 spec rows of section 12 | S    | –          |
| T2   | obsbot4linux      | Daemon: lease table, `Route::Leased`, registry path filter and release, reader handling, release on close, hand-over exception, logs, tests 1-7          | M    | T1         |
| T3   | obsbot4linux      | `Client::lease` and `closed()`; CLI device line and `status` header; snapshot tests                                                                  | S    | T1         |
| T4   | obsbot4linux      | CHANGELOG, README note on firmware updates, `v1.3.0-rc.1`; `v1.3.0` after section 11 passes                                                          | S    | T2, T3     |
| U1   | obsbot4linux-updater | Dependency on the tag, lease module, `Gadget.path`, webcam path, the flow of section 7, README checklist c and i, tests                          | M    | T3 (tag after T4) |
| W1   | obsbot4linux-dux  | Issue: show "Firmware update in progress (`<client>`)" for `leased_by`; not blocking                                                                 | S    | T1         |

The live run (section 11) needs T4's candidate and U1. It is one camera session with Thomas.
