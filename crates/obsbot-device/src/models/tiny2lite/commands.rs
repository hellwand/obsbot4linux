// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from Tiny4Linux (EUPL-1.2), used under EUPL-1.2 Article 5.

//! Byte builders for the documented commands, plus the setting enums.
//!
//! Short commands go to unit 2 selector 6 (`<cmd> <len> <value>`), framed commands to
//! selector 2 (see [`crate::family::frame`]). Only ids from the protocol reference are used.

use crate::error::{Error, Result};
use crate::family::frame::{FRAME_SIZE, frame};

macro_rules! setting {
    ($(#[$m:meta])* $name:ident { $($v:ident = $n:expr),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($v),+ }
        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$v),+];
            pub fn from_u8(value: u8) -> Option<Self> {
                match value { $($n => Some(Self::$v),)+ _ => None }
            }
            pub fn to_u8(self) -> u8 {
                match self { $(Self::$v => $n),+ }
            }
        }
    };
}

setting!(FieldOfView { Wide = 0, Medium = 1, Narrow = 2 });
setting!(NoiseReduction { Off = 0, Weak = 1, Medium = 2, Strong = 3 });
setting!(
    /// Vertical tracking type (command 0x0cc4): `headroom` leaves more room above the head.
    /// Only `sport` fixes the tracking gain (1.0) and so overrides `speed-mode`.
    TrackingSpeed { Standard = 0, Headroom = 1, Sport = 2 }
);
setting!(
    /// Fine tracking speed (command 0x0944, query 0x0984): the gain of the pan controller is
    /// 0.25 / 0.5 / 0.75 / 1.0 / 1.25 for the first five; `auto` adapts it. Ignored while the
    /// tracking type is `sport` or the part mode is not `normal`.
    SpeedMode { Lazy = 0, Slow = 1, Normal = 2, Fast = 3, VeryFast = 4, Auto = 5 }
);
setting!(
    /// Size of the auto zoom framing (command 0x0ac4, query 0x0b04). The AI modes upper body and
    /// close-up use `medium_shot` and `medium_close_up`.
    FramingSize {
        LongShot = 0,
        MediumLongShot = 1,
        MediumShot = 2,
        MediumCloseUp = 3,
        CloseUp = 4,
        BigCloseUp = 5,
    }
);
setting!(
    /// How fast the auto zoom follows (command 0x0b44, query 0x0b84).
    AutoZoomSpeed { Slow = 0, Medium = 1, Fast = 2 }
);
setting!(
    /// Which part of the body the framing follows (command 0x1584, query 0x15c4); the AI modes
    /// headless and lower body write the same field.
    PartMode { Normal = 0, HeadRemoval = 1, LowerBody = 2 }
);
setting!(SleepBackground { Black = 0, Image = 1 });
setting!(HandSide { Right = 0, Left = 1 });
setting!(
    /// Autofocus mode of the camera (command 0x3442, query 0x3402): `continuous` keeps refocusing
    /// (status byte 0x0e is 1), `single` focuses once and holds, `manual` takes the position of
    /// `focus set`. Measured on a Tiny 2 Lite: 1 sets byte 0x0e, 2 and 3 clear it.
    AutofocusMode { Continuous = 1, Single = 2, Manual = 3 }
);
setting!(
    /// Automatic exposure mode. The camera reports it only as status byte 0x07 (face).
    /// Manual exposure goes over UVC.
    ExposureMode { Global = 0, Face = 1 }
);

/// AI tracking mode as (mode, sub-mode), the pair of status bytes 0x18 / 0x1c.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiMode {
    Static,
    Normal,
    UpperBody,
    CloseUp,
    Headless,
    LowerBody,
    Hand,
    Group,
}

impl AiMode {
    /// Every mode, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::Static,
        Self::Normal,
        Self::UpperBody,
        Self::CloseUp,
        Self::Headless,
        Self::LowerBody,
        Self::Hand,
        Self::Group,
    ];

    pub fn to_bytes(self) -> [u8; 2] {
        match self {
            Self::Static => [0, 0],
            Self::Normal => [2, 0],
            Self::UpperBody => [2, 1],
            Self::CloseUp => [2, 2],
            Self::Headless => [2, 3],
            Self::LowerBody => [2, 4],
            Self::Hand => [3, 0],
            Self::Group => [1, 0],
        }
    }

    /// Decodes the mode/sub-mode pair of the status block.
    pub fn from_status(mode: u8, sub: u8) -> Option<Self> {
        match (mode, sub) {
            (0, 0) => Some(Self::Static),
            (2, 0) => Some(Self::Normal),
            (2, 1) => Some(Self::UpperBody),
            (2, 2) => Some(Self::CloseUp),
            (2, 3) => Some(Self::Headless),
            (2, 4) => Some(Self::LowerBody),
            (3, 0) => Some(Self::Hand),
            (1, 0) => Some(Self::Group),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    TargetLock,
    Zoom,
    DynamicZoom,
    DirectionChange,
}

impl Gesture {
    /// Every gesture, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::TargetLock,
        Self::Zoom,
        Self::DynamicZoom,
        Self::DirectionChange,
    ];
}

// Receivers: 0x04 for almost everything, 0x02 for power and exposure.
const TRACKING: u8 = 0x04;
const POWER: u8 = 0x02;

fn invalid(what: &str) -> Error {
    Error::Invalid(what.into())
}

// --- short commands (selector 6) ---

pub fn ai_mode(mode: AiMode) -> [u8; 4] {
    let [m, n] = mode.to_bytes();
    [0x16, 0x02, m, n]
}
pub fn hdr(on: bool) -> [u8; 3] {
    [0x01, 0x01, on as u8]
}
/// Auto-sleep time in seconds; negative turns auto-sleep off (the time is kept).
pub fn auto_sleep(seconds: i16) -> [u8; 4] {
    let [lo, hi] = seconds.to_le_bytes();
    [0x0b, 0x02, lo, hi]
}
pub fn sleep_background(background: SleepBackground) -> [u8; 4] {
    [0x0e, 0x02, 0x00, background.to_u8()]
}
pub fn sleep_background_mirror(on: bool) -> [u8; 4] {
    [0x0e, 0x02, 0x02, on as u8]
}
pub fn led(brightness: u8) -> Result<[u8; 3]> {
    if brightness > 3 {
        return Err(invalid("LED brightness is 0-3"));
    }
    Ok([0x1a, 0x01, brightness])
}
/// Status LED blinking (true) or steady (false). Not part of the status block.
pub fn led_blink(on: bool) -> [u8; 3] {
    [0x18, 0x01, on as u8]
}
/// Zoom after waking up, 0-100 (factor 1 + 3 * percent / 100). The camera keeps 100 for anything
/// above (measured), so this refuses it instead.
pub fn wake_zoom(percent: u8) -> Result<[u8; 4]> {
    if percent > 100 {
        return Err(invalid("wake-up zoom is 0-100 percent"));
    }
    Ok([0x15, 0x02, 0x64, percent])
}
/// The wake-up zoom factor (1.0-4.0) as the 0-100 the camera stores.
pub fn wake_zoom_percent(factor: f32) -> Result<u8> {
    if !(1.0..=4.0).contains(&factor) {
        return Err(invalid("wake-up zoom factor is 1.0-4.0"));
    }
    Ok(((factor - 1.0) * 100.0 / 3.0).round() as u8)
}
/// Work mode the camera starts in: main mode in the high nibble, sub-mode in the low one, the
/// same pair as the AI mode (status byte 0x20). The camera ignores values from 0x60 up.
pub fn default_work_mode(mode: AiMode) -> [u8; 3] {
    let [main, sub] = mode.to_bytes();
    [0x19, 0x01, main << 4 | sub]
}
pub fn field_of_view(fov: FieldOfView) -> [u8; 3] {
    [0x04, 0x01, fov.to_u8()]
}
pub fn mirror(on: bool) -> [u8; 3] {
    [0x14, 0x01, on as u8]
}
pub fn mic_in_sleep(on: bool) -> [u8; 3] {
    [0x13, 0x01, on as u8]
}
pub fn noise_reduction(level: NoiseReduction) -> [u8; 3] {
    [0x0a, 0x01, level.to_u8()]
}
pub fn auto_gain(on: bool) -> [u8; 3] {
    [0x17, 0x01, on as u8]
}
/// Microphone on/off. Every change makes the camera restart (about 18 s).
pub fn microphone(on: bool) -> [u8; 3] {
    [0x1c, 0x01, on as u8]
}
/// The longest USB name the tool writes: 31 characters, the length of the factory name
/// ([`USB_NAME_DEFAULT`]), the longest name written and measured (2026-12-05). The firmware
/// buffer would take 57 (60-byte control, 2 header bytes, one NUL; Inferred), but that was never
/// tried, and a name the camera's USB gadget cannot take may leave the camera unreachable over
/// USB, so the tool stays within what was measured.
pub const USB_NAME_MAX: usize = 31;
/// The USB name the camera has until one is written (measured 2026-12-05).
pub const USB_NAME_DEFAULT: &str = "OBSBOT Tiny 2 Lite StreamCamera";

/// The USB name (the string of the video control interface): `1d <len> <ASCII>` (measured
/// 2026-12-05: `1d 08 "Desk Cam"`). No reply; the camera stores it and restarts (gone after
/// 1–2 s, back after 17–18 s). 1 to [`USB_NAME_MAX`] characters from `A-Z a-z 0-9 space . _ ( ) -`
/// and no space at either end: the camera passes the name to its USB gadget as a quoted kernel
/// module parameter, so `"`, `$`, `\` and the like stay out, and a camera whose gadget does not
/// come up cannot be reached to undo it.
pub fn usb_name(name: &str) -> Result<Vec<u8>> {
    if name.is_empty() || name.len() > USB_NAME_MAX {
        return Err(invalid("a USB name has 1-31 characters"));
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b" ._()-".contains(&b))
    {
        return Err(invalid(
            "a USB name has letters, digits, space and ._()- only",
        ));
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Err(invalid("a USB name does not start or end with a space"));
    }
    let mut out = vec![0x1d, name.len() as u8];
    out.extend_from_slice(name.as_bytes());
    Ok(out)
}
/// Second half of the exposure mode: global or face (capture 12: \`03 01 00\` / \`03 01 01\`).
pub fn exposure_mode_select(mode: ExposureMode) -> [u8; 3] {
    [0x03, 0x01, mode.to_u8()]
}

// --- framed commands (selector 2) ---

pub fn tracking_speed(speed: TrackingSpeed, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x0cc4, &[speed.to_u8()], seq)
}
pub fn gesture(gesture: Gesture, on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    let command = match gesture {
        Gesture::TargetLock => 0x30c4,
        Gesture::Zoom => 0x3144,
        Gesture::DynamicZoom => 0x3344,
        Gesture::DirectionChange => 0x33c4,
    };
    frame(TRACKING, command, &[on as u8], seq)
}
pub fn gesture_zoom_ratio(ratio: f32, seq: u16) -> Result<[u8; FRAME_SIZE]> {
    if !(1.0..=4.0).contains(&ratio) {
        return Err(invalid("gesture zoom ratio is 1.0-4.0"));
    }
    Ok(frame(TRACKING, 0x3244, &ratio.to_le_bytes(), seq))
}
pub fn hand_side(side: HandSide, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x2244, &[side.to_u8()], seq)
}
pub fn invert(on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x3b84, &[on as u8], seq)
}
/// Zone tracking on / off (`0x08c4`). Sent alone, it switched zone tracking both ways on a
/// Tiny 2 Lite (status byte 10 of `0x0104` followed after 1 s and 3 s, measured, #81).
pub fn zone_tracking(on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x08c4, &[on as u8], seq)
}
/// Gimbal range in obsbot4linux's angles (pan positive = left, tilt positive = up). Measured on a
/// Tiny 2 Lite: pan stops at about ±148, tilt reaches 90. Below -75 the camera goes to sleep
/// (privacy) and parks at -85; on wake it returns to that pose and sleeps again, so -70 is the
/// lowest tilt that is sent.
pub const GIMBAL_PAN_LIMIT: f32 = 150.0;
pub const GIMBAL_TILT_MIN: f32 = -70.0;
pub const GIMBAL_TILT_MAX: f32 = 90.0;
/// Whether pan and tilt (obsbot4linux's angles) are within the gimbal range. Rejects NaN, inf and
/// -1000, which means "keep this axis" in 0x6444.
pub fn gimbal_angles_ok(pan: f32, tilt: f32) -> bool {
    pan.abs() <= GIMBAL_PAN_LIMIT && (GIMBAL_TILT_MIN..=GIMBAL_TILT_MAX).contains(&tilt)
}
/// The four area frames (yaw min / max, pitch min / max), sent one after the other (capture 11).
pub fn zone_area(
    yaw: (f32, f32),
    pitch: (f32, f32),
    seqs: [u16; 4],
) -> Result<[[u8; FRAME_SIZE]; 4]> {
    area(
        "zone area",
        [0x4c04, 0x4c84, 0x4d04, 0x4d84],
        yaw,
        pitch,
        seqs,
    )
}
/// The hand tracking area: the same four values as [`zone_area`] under their own ids
/// (`0x2044`, `0x20c4`, `0x2144`, `0x21c4`; capture 11).
pub fn hand_area(
    yaw: (f32, f32),
    pitch: (f32, f32),
    seqs: [u16; 4],
) -> Result<[[u8; FRAME_SIZE]; 4]> {
    area(
        "hand area",
        [0x2044, 0x20c4, 0x2144, 0x21c4],
        yaw,
        pitch,
        seqs,
    )
}
fn area(
    what: &str,
    ids: [u16; 4],
    yaw: (f32, f32),
    pitch: (f32, f32),
    seqs: [u16; 4],
) -> Result<[[u8; FRAME_SIZE]; 4]> {
    // In the camera's own angles: yaw positive = camera left, pitch positive = down (as 0x6444).
    // The vendor app's areas are yaw -100..100, pitch -30..30 (captures 11, 18); the camera
    // stores more, and zone tracking measured on a Tiny 2 Lite keeps to a tilt of 45 (stopped at
    // 48.7, 90.7 without zone). So the area takes the gimbal range.
    let ok = |(lo, hi): (f32, f32), (min, max): (f32, f32)| {
        lo.is_finite() && hi.is_finite() && lo < hi && lo >= min && hi <= max
    };
    let pitch_range = (-GIMBAL_TILT_MAX, -GIMBAL_TILT_MIN);
    if !ok(yaw, (-GIMBAL_PAN_LIMIT, GIMBAL_PAN_LIMIT)) || !ok(pitch, pitch_range) {
        return Err(invalid(&format!(
            "{what}: min must be below max, pan within -150..150, tilt within -70..90"
        )));
    }
    let values = [yaw.0, yaw.1, pitch.0, pitch.1];
    Ok([0, 1, 2, 3].map(|i| frame(TRACKING, ids[i], &values[i].to_le_bytes(), seqs[i])))
}
/// The frame ids of one axis of an area: the minimum, then the maximum (capture 11).
pub const ZONE_PAN: [u16; 2] = [0x4c04, 0x4c84];
pub const ZONE_PITCH: [u16; 2] = [0x4d04, 0x4d84];
pub const HAND_PAN: [u16; 2] = [0x2044, 0x20c4];
pub const HAND_PITCH: [u16; 2] = [0x2144, 0x21c4];
/// The limits of an area's yaw and pitch (the gimbal range in the camera's angles).
pub const YAW_LIMITS: (f32, f32) = (-GIMBAL_PAN_LIMIT, GIMBAL_PAN_LIMIT);
pub const PITCH_LIMITS: (f32, f32) = (-GIMBAL_TILT_MAX, -GIMBAL_TILT_MIN);

/// One axis of the zone or hand area: its two frames, minimum then maximum (the order for a
/// new range wholly beyond the stored one is U-8). The check and the bytes are those of the
/// axis in [`zone_area`] and [`hand_area`]: finite, minimum below maximum, within `limits`.
pub fn area_axis(
    ids: [u16; 2],
    range: (f32, f32),
    limits: (f32, f32),
    seqs: [u16; 2],
) -> Result<[[u8; FRAME_SIZE]; 2]> {
    let (lo, hi) = range;
    if !(lo.is_finite() && hi.is_finite() && lo < hi && lo >= limits.0 && hi <= limits.1) {
        return Err(invalid(&format!(
            "area: min must be below max and within {}..{}",
            limits.0, limits.1
        )));
    }
    Ok([
        frame(TRACKING, ids[0], &lo.to_le_bytes(), seqs[0]),
        frame(TRACKING, ids[1], &hi.to_le_bytes(), seqs[1]),
    ])
}

/// Sets every bound of the hand tracking area back to the camera's default (-45..45 pan, -30..30
/// tilt): one frame per bound, no data. The reset ids are `0x25c4`, `0x2604`, `0x2644`, `0x2684`.
pub fn hand_area_reset(seqs: [u16; 4]) -> [[u8; FRAME_SIZE]; 4] {
    [0x25c4, 0x2604, 0x2644, 0x2684]
        .into_iter()
        .zip(seqs)
        .map(|(id, seq)| frame(TRACKING, id, &[], seq))
        .collect::<Vec<_>>()
        .try_into()
        .expect("four ids, four seqs")
}
/// Whether the hand tracker may pan (`0x2344`). No caller since PX-U-5 (the camera did not
/// honour it); kept with its byte-guard rows as the carried-over bytes of that frame.
pub fn hand_pan(on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x2344, &[on as u8], seq)
}
/// Whether the hand tracker may tilt (`0x23c4`).
pub fn hand_tilt(on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x23c4, &[on as u8], seq)
}
/// Seconds the hand may stay outside the area before the gimbal goes to the return position
/// (`0x2444`, f32).
pub fn hand_return_after(seconds: f32, seq: u16) -> Result<[u8; FRAME_SIZE]> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(invalid("hand return time is 0 seconds or more"));
    }
    Ok(frame(TRACKING, 0x2444, &seconds.to_le_bytes(), seq))
}
/// Whether the hand tracker may move the gimbal at all (`0x26c4`). Not stored by the camera; with
/// 0 it stops the gimbal. The vendor app sends 0 while its hand area dialog is open and 1 on OK
/// (capture 11).
pub fn hand_gimbal(on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x26c4, &[on as u8], seq)
}
/// Moves the gimbal to the boot pose (the start pose of the initial state). Does not store
/// anything. Short command `00`; a framed command for the same move arms the flag that turns the
/// next zone return into Static (#79), the short command does not. The camera ignores it while
/// asleep or with the gimbal locked.
pub fn startup_go() -> [u8; 3] {
    [0x00, 0x01, 0x01]
}
/// Moves the gimbal to the zone return position (no data).
pub fn zone_return_go(seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x4f44, &[], seq)
}
/// Moves the gimbal to the hand-tracking return position (no data).
pub fn hand_return_go(seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x2584, &[], seq)
}
/// Clears the hand-tracking return position (no data).
pub fn hand_return_reset(seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x2544, &[], seq)
}
/// Autofocus mode: face (true) or global (false). Receiver 2, u32 (capture 12).
pub fn autofocus_mode(face: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(POWER, 0x3602, &(face as u32).to_le_bytes(), seq)
}
/// Microphone volume 0-100 (receiver 2, i16). Status byte 0x22 follows: below 50 near, 50-84
/// standard, from 85 far.
pub fn audio_volume(volume: u8, seq: u16) -> Result<[u8; FRAME_SIZE]> {
    if volume > 100 {
        return Err(invalid("microphone volume is 0-100"));
    }
    Ok(frame(POWER, 0x8102, &i16::from(volume).to_le_bytes(), seq))
}
/// Autofocus mode (receiver 2, u32).
pub fn autofocus_mode_select(mode: AutofocusMode, seq: u16) -> [u8; FRAME_SIZE] {
    frame(POWER, 0x3442, &u32::from(mode.to_u8()).to_le_bytes(), seq)
}
/// Focus once on a point of the picture, x and y in 0..1 from the top left (receiver 2): f32 x,
/// f32 y, u32 action 1, then the search bracket towards infinity and macro, both 100 (the
/// camera's own default window). The camera switches to single autofocus. No caller since
/// PX-U-16 (the picture blurred instead of focusing); kept with its byte-guard rows as the
/// carried-over bytes of that frame. Measured 2026-12-03 (#99): with action word 1 the
/// sharpness of the picture fell from about 440 to 10 at once and the mode read `single`,
/// whatever the brackets; actions 0, 2 and 3 brought a blurred picture back into focus within
/// about 0.6 s. Whether the point decides what is focused is not settled.
pub fn focus_point(x: f32, y: f32, seq: u16) -> Result<[u8; FRAME_SIZE]> {
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return Err(invalid("focus point x and y are 0.0-1.0"));
    }
    let mut data = Vec::with_capacity(20);
    data.extend_from_slice(&x.to_le_bytes());
    data.extend_from_slice(&y.to_le_bytes());
    for v in [1u32, 100, 100] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    Ok(frame(POWER, 0x3582, &data, seq))
}
/// Zone tracking: automatically follow new targets.
pub fn zone_follow(on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x4e04, &[on as u8], seq)
}
/// Sleep (true) or wake (false) from the power button.
pub fn sleep(asleep: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(POWER, 0xa0c2, &(asleep as u32).to_le_bytes(), seq)
}
/// Factory reset; the camera restarts and deletes its presets.
pub fn factory_reset(seq: u16) -> [u8; FRAME_SIZE] {
    frame(POWER, 0xa802, &[0x01], seq)
}
/// -1000 on the wire keeps that axis where it is (any value of magnitude 179 or more does).
const KEEP: f32 = -1000.0;

/// The three targets (roll, pitch, yaw) of the pose commands; checked, so that a value the camera
/// would ignore does not report success. Yaw positive turns the camera to its left, pitch
/// positive tilts it down; None keeps that axis.
fn pose_targets(yaw: Option<f32>, pitch: Option<f32>) -> Result<[f32; 3]> {
    if yaw.is_none() && pitch.is_none()
        || !gimbal_angles_ok(yaw.unwrap_or(0.0), pitch.map_or(0.0, |p| -p))
    {
        return Err(invalid(
            "gimbal pose needs pan -150..150 and/or tilt -70..90",
        ));
    }
    Ok([KEEP, pitch.unwrap_or(KEEP), yaw.unwrap_or(KEEP)])
}

fn f32s(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Moves the gimbal with the pose command 0x6444 (joint angles, as fast as the motors go).
/// Degrees; yaw positive turns the camera to its left, pitch positive tilts it down; None keeps
/// that axis.
pub fn gimbal_pose(yaw: Option<f32>, pitch: Option<f32>, seq: u16) -> Result<[u8; FRAME_SIZE]> {
    Ok(frame(
        TRACKING,
        0x6444,
        &f32s(&pose_targets(yaw, pitch)?),
        seq,
    ))
}

/// Slowest and fastest speed of a gimbal move in degrees per second: the gimbal controller caps
/// every axis at 180.
pub const GIMBAL_SPEED_MIN: f32 = 1.0;
pub const GIMBAL_SPEED_MAX: f32 = 180.0;
/// Fastest rate of `gimbal rate`: 0x6484 leaves an axis alone from |v| = 179 up (like the
/// pose commands), so it would report success without turning.
pub const GIMBAL_RATE_MAX: f32 = 178.0;

/// Like [`gimbal_pose`], at `speed` degrees per second (0x6544, joint angles): three speeds, then
/// the three targets.
pub fn gimbal_pose_speed(
    yaw: Option<f32>,
    pitch: Option<f32>,
    speed: f32,
    seq: u16,
) -> Result<[u8; FRAME_SIZE]> {
    if !(GIMBAL_SPEED_MIN..=GIMBAL_SPEED_MAX).contains(&speed) {
        return Err(invalid("gimbal speed is 1-180 degrees per second"));
    }
    let mut data = f32s(&[speed; 3]);
    data.extend(f32s(&pose_targets(yaw, pitch)?));
    Ok(frame(TRACKING, 0x6544, &data, seq))
}

/// Shortest and longest duration of a timed gimbal move in milliseconds (measured 2026-12-03,
/// #80: 100 ms behaves like a plain move).
pub const GIMBAL_TIME_MIN_MS: u32 = 500;
pub const GIMBAL_TIME_MAX_MS: u32 = 10_000;

/// Like [`gimbal_pose`], arriving after `ms` milliseconds (0x65c4, joint angles): three i32
/// times (roll, pitch, yaw), then the three targets. Every moved axis gets the same time and a
/// kept axis gets 0: with different times the slower axis runs past its target and does not stop
/// (measured twice, 2026-12-03, #80). The move takes about 1.2 times `ms`.
pub fn gimbal_pose_time(
    yaw: Option<f32>,
    pitch: Option<f32>,
    ms: u32,
    seq: u16,
) -> Result<[u8; FRAME_SIZE]> {
    if !(GIMBAL_TIME_MIN_MS..=GIMBAL_TIME_MAX_MS).contains(&ms) {
        return Err(invalid("gimbal time is 0.5-10 seconds"));
    }
    let targets = pose_targets(yaw, pitch)?;
    let ms = ms as i32;
    let mut data = Vec::with_capacity(24);
    for t in [0, pitch.map_or(0, |_| ms), yaw.map_or(0, |_| ms)] {
        data.extend(t.to_le_bytes());
    }
    data.extend(f32s(&targets));
    Ok(frame(TRACKING, 0x65c4, &data, seq))
}

/// Turns the gimbal at a speed in degrees per second, like a joystick (0x6484: roll, pitch, yaw).
/// `pan` and `tilt` are obsbot4linux's directions (pan positive = the way `gimbal --pan` turns,
/// tilt positive = up), 0 stops that axis. It keeps turning until a speed of 0 or
/// [`gimbal_stop`]. The camera flips the yaw of this command when exactly one of mirror and
/// invert is on (measured), which is undone here.
pub fn gimbal_rate(
    pan: f32,
    tilt: f32,
    mirror: bool,
    invert: bool,
    seq: u16,
) -> Result<[u8; FRAME_SIZE]> {
    if ![pan, tilt]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= GIMBAL_RATE_MAX)
    {
        return Err(invalid("gimbal rate is -178 to 178 degrees per second"));
    }
    // measured: with mirror and invert off, a positive yaw speed lowers the pose's pan
    let yaw = if mirror != invert { pan } else { -pan } + 0.0;
    Ok(frame(
        TRACKING,
        0x6484,
        &f32s(&[0.0, -tilt + 0.0, yaw]),
        seq,
    ))
}

/// Stops all gimbal axes (0x6704, no data).
pub fn gimbal_stop(seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x6704, &[], seq)
}

/// Zoom to a factor at a speed (0x6884: i32 speed, f32 ratio; the vendor app sends 30, capture
/// 11), the camera clamps the ratio to its range. The speed is the one of the auto zoom (10 slow,
/// 30 medium, 50 fast).
pub fn zoom_to(speed: i32, ratio: f32, seq: u16) -> Result<[u8; FRAME_SIZE]> {
    if !(1.0..=4.0).contains(&ratio) {
        return Err(invalid("zoom factor is 1.0-4.0"));
    }
    if speed < 1 {
        return Err(invalid("zoom speed must be positive"));
    }
    let mut data = speed.to_le_bytes().to_vec();
    data.extend_from_slice(&ratio.to_le_bytes());
    Ok(frame(TRACKING, 0x6884, &data, seq))
}

/// Stops a zoom in progress (0x68c4, no data).
pub fn zoom_stop(seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x68c4, &[], seq)
}

// --- tracking speed and framing (receiver 4, all of them stored in the camera's human tracking
// options; an AI mode change overwrites the ones it also sets) ---

pub fn speed_mode(mode: SpeedMode, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x0944, &[mode.to_u8()], seq)
}
pub fn auto_zoom(on: bool, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x0a44, &[on as u8], seq)
}
pub fn framing_size(size: FramingSize, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x0ac4, &[size.to_u8()], seq)
}
pub fn auto_zoom_speed(speed: AutoZoomSpeed, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x0b44, &[speed.to_u8()], seq)
}
pub fn part_mode(mode: PartMode, seq: u16) -> [u8; FRAME_SIZE] {
    frame(TRACKING, 0x1584, &[mode.to_u8()], seq)
}
/// The camera clamps the framing offset to this fraction of the frame; a larger value is refused
/// here, so that the read-back is what was asked for.
pub const FRAMING_OFFSET_MAX: f32 = 0.16;
/// Horizontal (0x0bc4) or vertical (0x0c44) framing offset as a fraction of the frame. Which way
/// a positive value moves the framing was not checked.
pub fn framing_offset(vertical: bool, offset: f32, seq: u16) -> Result<[u8; FRAME_SIZE]> {
    if !(-FRAMING_OFFSET_MAX..=FRAMING_OFFSET_MAX).contains(&offset) {
        return Err(invalid("framing offset is -0.16 to 0.16 of the frame"));
    }
    let command = if vertical { 0x0c44 } else { 0x0bc4 };
    Ok(frame(TRACKING, command, &offset.to_le_bytes(), seq))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Building with the captured sequence number must reproduce the capture byte for
    /// byte, which proves both CRCs; the rest of the buffer is zero padding.
    fn assert_captured(built: [u8; FRAME_SIZE], captured: &str) {
        let captured = hex::decode(captured).unwrap();
        assert_eq!(built[..captured.len()], captured[..]);
        assert!(built[captured.len()..].iter().all(|b| *b == 0));
    }

    #[test]
    fn sleep_and_wake_frames() {
        // The command and data are recorded (capture 13: 0xa0c2 with 01000000 on sleep, 00000000
        // on wake), but these two frames, with their sequence numbers and CRCs, are not
        // recorded.
        assert_captured(
            sleep(false, 0xa5),
            "aa25a5000c005fef0a02c2a00400be0700000000",
        );
        assert_captured(
            sleep(true, 0x42),
            "aa2542000c00ea630a02c2a00400bffb01000000",
        );
    }

    #[test]
    fn gestures_match_capture() {
        assert_captured(
            gesture(Gesture::TargetLock, true, 0x4d),
            "aa254d000c00399e0a04c430010027ff01",
        );
        assert_captured(
            gesture(Gesture::TargetLock, false, 0x23),
            "aa2523000c005bd50a04c4300100e63f00",
        );
        assert_captured(
            gesture(Gesture::Zoom, true, 0x4c),
            "aa254c000c00c85b0a044431010027ff01",
        );
        assert_captured(
            gesture(Gesture::DynamicZoom, false, 0x48),
            "aa2548000c00084f0a0444330100e63f00",
        );
        assert_captured(
            gesture(Gesture::DirectionChange, true, 0x49),
            "aa2549000c00384a0a04c433010027ff01",
        );
    }

    #[test]
    fn gesture_zoom_ratio_matches_capture() {
        assert_captured(
            gesture_zoom_ratio(2.0, 0x56).unwrap(),
            "aa2556000c00a9ef0a0444320400bff700000040",
        );
        assert!(gesture_zoom_ratio(4.5, 0).is_err());
    }

    #[test]
    fn tracking_speed_hand_and_invert_frames() {
        // The two tracking_speed frames (seq 0x20, 0x21) are not recorded; capture 11 records
        // the same command with data 00 / 02 at other sequence numbers. The hand_side and
        // invert frames are byte for byte from captures 11 and 05.
        assert_captured(
            tracking_speed(TrackingSpeed::Standard, 0x20),
            "aa2520000c00abcb0a04c40c0100e63f00",
        );
        assert_captured(
            tracking_speed(TrackingSpeed::Sport, 0x21),
            "aa2521000c00fa0e0a04c40c010067fe02",
        );
        assert_captured(
            hand_side(HandSide::Left, 0x0186),
            "aa2586010c00a11a0a044422010027ff01",
        );
        assert_captured(
            hand_side(HandSide::Right, 0x0187),
            "aa2587010c00f0df0a0444220100e63f00",
        );
        assert_captured(invert(true, 0x5b), "aa255b000c00a8130a04843b010027ff01");
        assert_captured(invert(false, 0x5c), "aa255c000c0019c90a04843b0100e63f00");
    }

    #[test]
    fn zone_tracking_matches_capture() {
        // the frame of capture 11; nothing follows it
        assert_captured(
            zone_tracking(true, 0x0194),
            "aa2594010c00e15a0a04c408010027ff01",
        );
        assert_captured(
            zone_tracking(false, 0x0196),
            "aa2596010c0040900a04c4080100e63f00",
        );
    }

    #[test]
    fn autofocus_mode_matches_capture() {
        // capture 12: global (seq 494), then face (seq 495)
        assert_captured(
            autofocus_mode(false, 494),
            "aa25ee010c00f1200a0202360400be0700000000",
        );
        assert_captured(
            autofocus_mode(true, 495),
            "aa25ef010c00a0e50a0202360400bffb01000000",
        );
    }

    #[test]
    fn zone_area_matches_capture() {
        // capture 11, seq 430-433: the full area
        let frames = zone_area((-100.0, 100.0), (-30.0, 30.0), [430, 431, 432, 433]).unwrap();
        assert_captured(frames[0], "aa25ae010c0091b60a04044c040068560000c8c2");
        assert_captured(frames[1], "aa25af010c00a1b30a04844c040069f60000c842");
        assert_captured(frames[2], "aa25b0010c0030160a04044d04003b970000f0c1");
        assert_captured(frames[3], "aa25b1010c0000130a04844d04003a370000f041");
    }

    #[test]
    fn hand_area_matches_capture() {
        // capture 11 (hand settings dialog, default area): pan -45..45, pitch -30..30
        let frames = hand_area((-45.0, 45.0), (-30.0, 30.0), [397, 398, 399, 400]).unwrap();
        for (f, hex) in frames.into_iter().zip([
            "aa258d010c00513e0a04442004002956000034c2",
            "aa258e010c00c0f10a04c420040028f600003442",
            "aa258f010c0031340a04442104003b970000f0c1",
            "aa2590010c0061510a04c42104003a370000f041",
        ]) {
            assert_captured(f, hex);
        }
        assert!(hand_area((10.0, -10.0), (-30.0, 30.0), [0; 4]).is_err());
        assert!(hand_area((-45.0, 45.0), (-30.0, 90.5), [0; 4]).is_err());
        assert!(hand_area((-45.0, 45.0), (-30.0, 30.0), [0; 4]).is_ok());
    }

    #[test]
    fn one_area_axis_is_the_two_frames_of_that_axis() {
        // capture 11, seq 430-433 (zone) and 397-400 (hand): the same bytes as the whole area
        let zone = zone_area((-100.0, 100.0), (-30.0, 30.0), [430, 431, 432, 433]).unwrap();
        assert_eq!(
            area_axis(ZONE_PAN, (-100.0, 100.0), YAW_LIMITS, [430, 431]).unwrap(),
            [zone[0], zone[1]]
        );
        assert_eq!(
            area_axis(ZONE_PITCH, (-30.0, 30.0), PITCH_LIMITS, [432, 433]).unwrap(),
            [zone[2], zone[3]]
        );
        let hand = hand_area((-45.0, 45.0), (-30.0, 30.0), [397, 398, 399, 400]).unwrap();
        assert_eq!(
            area_axis(HAND_PAN, (-45.0, 45.0), YAW_LIMITS, [397, 398]).unwrap(),
            [hand[0], hand[1]]
        );
        assert_eq!(
            area_axis(HAND_PITCH, (-30.0, 30.0), PITCH_LIMITS, [399, 400]).unwrap(),
            [hand[2], hand[3]]
        );
        // the checks of the whole area, per axis
        assert!(
            area_axis(ZONE_PAN, (10.0, 10.0), YAW_LIMITS, [0, 1]).is_err(),
            "equal"
        );
        assert!(
            area_axis(ZONE_PAN, (10.0, -10.0), YAW_LIMITS, [0, 1]).is_err(),
            "inverted"
        );
        assert!(area_axis(ZONE_PAN, (-150.5, 0.0), YAW_LIMITS, [0, 1]).is_err());
        assert!(area_axis(ZONE_PITCH, (-90.0, 70.5), PITCH_LIMITS, [0, 1]).is_err());
        assert!(area_axis(ZONE_PITCH, (-90.0, 70.0), PITCH_LIMITS, [0, 1]).is_ok());
        assert!(area_axis(ZONE_PAN, (f32::NAN, 1.0), YAW_LIMITS, [0, 1]).is_err());
    }

    #[test]
    fn hand_gimbal_matches_capture() {
        assert_captured(
            hand_gimbal(false, 396),
            "aa258c010c00e1390a04c4260100e63f00",
        );
        assert_captured(hand_gimbal(true, 402), "aa2592010c0081590a04c426010027ff01");
    }

    #[test]
    fn hand_axes_and_return_time_use_the_firmware_ids() {
        // not captured
        let f = hand_pan(false, 1);
        assert_eq!((f[10..12].to_vec(), f[12], f[16]), (vec![0x44, 0x23], 1, 0));
        let f = hand_tilt(true, 1);
        assert_eq!((f[10..12].to_vec(), f[12], f[16]), (vec![0xc4, 0x23], 1, 1));
        let f = hand_return_after(2.5, 1).unwrap();
        assert_eq!(f[10..12], [0x44, 0x24]);
        assert_eq!(f[16..20], 2.5f32.to_le_bytes());
        assert!(hand_return_after(-1.0, 0).is_err());
        assert!(hand_return_after(f32::NAN, 0).is_err());
    }

    #[test]
    fn hand_area_reset_sends_one_empty_frame_per_bound() {
        let ids: Vec<u16> = hand_area_reset([1, 2, 3, 4])
            .iter()
            .map(|f| {
                assert_eq!(f[12..14], [0, 0], "no data");
                u16::from_le_bytes([f[10], f[11]])
            })
            .collect();
        assert_eq!(ids, [0x25c4, 0x2604, 0x2644, 0x2684]);
    }

    #[test]
    fn hand_return_go_and_reset_have_no_data() {
        for (f, command) in [
            (hand_return_go(9), 0x2584u16),
            (hand_return_reset(9), 0x2544),
        ] {
            assert_eq!(f[0..2], [0xaa, 0x25]);
            assert_eq!(f[10..12], command.to_le_bytes());
            assert_eq!(f[12..14], [0, 0], "data length 0");
            assert!(f[16..].iter().all(|b| *b == 0));
        }
    }

    #[test]
    fn zone_return_go_has_no_data() {
        let f = zone_return_go(9);
        assert_eq!(f[0..2], [0xaa, 0x25]);
        assert_eq!(f[10..12], [0x44, 0x4f]);
        assert_eq!(f[12..14], [0, 0], "data length 0");
        assert!(f[16..].iter().all(|b| *b == 0));
    }

    #[test]
    fn zone_area_rejects_what_the_gimbal_cannot_reach() {
        // an inverted or too wide area would leave the camera without a usable zone; pitch is the
        // camera's (down positive), so tilt -70 is pitch 70: below it the camera goes to sleep
        assert!(zone_area((10.0, -10.0), (-30.0, 30.0), [0; 4]).is_err());
        assert!(zone_area((-150.5, 100.0), (-30.0, 30.0), [0; 4]).is_err());
        assert!(zone_area((-100.0, 100.0), (-30.0, 70.5), [0; 4]).is_err());
        assert!(zone_area((-100.0, 100.0), (-90.5, 30.0), [0; 4]).is_err());
        assert!(zone_area((-150.0, 150.0), (-90.0, 70.0), [0; 4]).is_ok());
    }

    #[test]
    fn zone_follow_matches_capture() {
        // capture 11 (seq 452 on, 476 off)
        assert_captured(zone_follow(true, 452), "aa25c4010c0033e90a04044e010027ff01");
        assert_captured(
            zone_follow(false, 476),
            "aa25dc010c00b3960a04044e0100e63f00",
        );
    }

    #[test]
    fn exposure_and_factory_reset_match_capture() {
        assert_eq!(
            exposure_mode_select(ExposureMode::Global),
            [0x03, 0x01, 0x00]
        );
        assert_eq!(exposure_mode_select(ExposureMode::Face), [0x03, 0x01, 0x01]);
        assert_captured(factory_reset(0x0b), "aa250b000c00695e0a0202a8010027ff01");
    }

    #[test]
    fn gimbal_pose_matches_capture() {
        assert_captured(
            gimbal_pose(None, Some(-30.0), 28).unwrap(),
            "aa251c000c000b250a0444640c000f1600007ac40000f0c100007ac4",
        );
        assert_captured(
            gimbal_pose(Some(0.0), Some(0.0), 33).unwrap(),
            "aa2521000c009a200a0444640c0004c400007ac40000000000000000",
        );
        assert_captured(
            gimbal_pose(Some(100.0), None, 87).unwrap(),
            "aa2557000c0078140a0444640c00297e00007ac400007ac40000c842",
        );
        assert!(gimbal_pose(None, None, 0).is_err());
        assert!(gimbal_pose(Some(f32::NAN), None, 0).is_err());
    }

    #[test]
    fn gimbal_pose_rejects_what_the_camera_would_ignore() {
        // -1000 on the wire keeps the axis, so these would report success without moving it.
        // Pitch is the wire's (down positive): user tilt 90 up is pitch -90, -70 is pitch 70.
        assert!(gimbal_pose(Some(-1000.0), None, 0).is_err());
        assert!(gimbal_pose(Some(1000.0), None, 0).is_err());
        assert!(gimbal_pose(None, Some(-1000.0), 0).is_err());
        assert!(gimbal_pose(None, Some(1000.0), 0).is_err());
        assert!(gimbal_pose(Some(150.5), None, 0).is_err());
        assert!(gimbal_pose(Some(-150.5), None, 0).is_err());
        assert!(gimbal_pose(None, Some(-90.5), 0).is_err());
        assert!(
            gimbal_pose(None, Some(76.0), 0).is_err(),
            "below tilt -75 the camera goes to sleep"
        );
        assert!(gimbal_pose(None, Some(70.5), 0).is_err());
        assert!(gimbal_pose(None, Some(f32::INFINITY), 0).is_err());
        assert!(gimbal_pose(Some(150.0), Some(-90.0), 0).is_ok());
        assert!(gimbal_pose(Some(-150.0), Some(70.0), 0).is_ok());
    }

    /// Frames that no capture holds, built independently of this code (CRC-16/USB); the effect of
    /// each was read back from a Tiny 2 Lite on firmware 6.2.8.1 (measured).
    #[test]
    fn framing_frames_hold_what_the_camera_read_back() {
        assert_captured(
            speed_mode(SpeedMode::VeryFast, 0x30),
            "aa2530000c000b9d0a0444090100e7fc04",
        );
        assert_captured(auto_zoom(true, 0x31), "aa2531000c001a590a04440a010027ff01");
        assert_captured(
            framing_size(FramingSize::BigCloseUp, 0x32),
            "aa2532000c008b960a04c40a0100263c05",
        );
        assert_captured(
            auto_zoom_speed(AutoZoomSpeed::Fast, 0x33),
            "aa2533000c007a530a04440b010067fe02",
        );
        assert_captured(
            part_mode(PartMode::LowerBody, 0x34),
            "aa2534000c001b810a048415010067fe02",
        );
        assert_captured(
            framing_offset(false, 0.1, 0x35).unwrap(),
            "aa2535000c00fb8c0a04c40b0400d445cdcccc3d",
        );
        assert_captured(
            framing_offset(true, -0.05, 0x36).unwrap(),
            "aa2536000c002b810a04440c0400b425cdcc4cbd",
        );
    }

    #[test]
    fn framing_offset_is_refused_beyond_what_the_camera_clamps() {
        // the camera would clamp 0.2 to 0.16 and report success for something else
        assert!(framing_offset(false, 0.16, 0).is_ok());
        assert!(framing_offset(true, -0.16, 0).is_ok());
        assert!(framing_offset(false, 0.17, 0).is_err());
        assert!(framing_offset(true, -0.17, 0).is_err());
        assert!(framing_offset(false, f32::NAN, 0).is_err());
    }

    #[test]
    fn tracking_speed_names_match_the_camera_values() {
        // 0x0cc4: 0 standard, 1 headroom, 2 sport (read back from 0x0d04); status byte 0x24 follows
        assert_eq!(TrackingSpeed::Headroom.to_u8(), 1);
        assert_eq!(TrackingSpeed::from_u8(1), Some(TrackingSpeed::Headroom));
        assert_eq!(TrackingSpeed::from_u8(3), None);
        assert_captured(
            tracking_speed(TrackingSpeed::Headroom, 0x40),
            "aa2540000c00a8750a04c40c010027ff01",
        );
    }

    /// The only captured frames of the milestone: the vendor app's joystick (0x6484, capture 10,
    /// seq 272) and its zoom to 1.0 at speed 30 (0x6884, capture 11, seq 377).
    #[test]
    fn joystick_and_zoom_speed_match_capture() {
        // the vendor app's roll 0, pitch -0.6775, yaw -0.1693; obsbot4linux's pan is the yaw
        // negated while mirror and invert are both off, tilt the pitch negated
        let pan = -f32::from_bits(0xbe2d_8f30);
        let tilt = -f32::from_bits(0xbf2d_8f30);
        assert_captured(
            gimbal_rate(pan, tilt, false, false, 272).unwrap(),
            "aa2510010c00968a0a0484640c0089bb00000000308f2dbf308f2dbe",
        );
        assert_captured(
            zoom_to(30, 1.0, 377).unwrap(),
            "aa2579010c00451e0a0484680800db721e0000000000803f",
        );
    }

    #[test]
    fn gimbal_rate_undoes_the_cameras_mirror_and_invert_flip() {
        // measured: the camera turns the yaw of 0x6484 around when exactly one of them is on
        let yaw = |mirror, invert| {
            let f = gimbal_rate(5.0, 3.0, mirror, invert, 0).unwrap();
            f32::from_le_bytes(f[16 + 8..16 + 12].try_into().unwrap())
        };
        assert_eq!(yaw(false, false), -5.0);
        assert_eq!(yaw(true, true), -5.0);
        assert_eq!(yaw(true, false), 5.0);
        assert_eq!(yaw(false, true), 5.0);
        // tilt never flips: pitch is down positive on the wire
        let f = gimbal_rate(0.0, 3.0, true, false, 0).unwrap();
        assert_eq!(
            f32::from_le_bytes(f[16 + 4..16 + 8].try_into().unwrap()),
            -3.0
        );
        assert!(gimbal_rate(178.0, -178.0, false, false, 0).is_ok());
        // 179 and up is "keep this axis" on the wire: success without a move
        assert!(gimbal_rate(179.0, 0.0, false, false, 0).is_err());
        assert!(gimbal_rate(0.0, -179.0, false, false, 0).is_err());
        assert!(gimbal_rate(181.0, 0.0, false, false, 0).is_err());
        assert!(gimbal_rate(0.0, f32::NAN, false, false, 0).is_err());
    }

    #[test]
    fn moves_with_speed_hold_what_the_gimbal_did() {
        // pan 20 / tilt 10 at 5 deg/s arrived at 20.0 / 10.0 after 4 s (pitch is down positive)
        assert_captured(
            gimbal_pose_speed(Some(20.0), Some(-10.0), 5.0, 0x3a).unwrap(),
            "aa253a000c002b900a044465180005ba0000a0400000a0400000a04000007ac4000020c10000a041",
        );
        assert_captured(
            gimbal_pose_speed(Some(-30.0), None, 40.0, 0x3b).unwrap(),
            "aa253b000c007a550a04446518005de000002042000020420000204200007ac400007ac40000f0c1",
        );
        assert!(gimbal_pose_speed(Some(1.0), None, 0.5, 0).is_err());
        assert!(gimbal_pose_speed(Some(1.0), None, 181.0, 0).is_err());
        assert!(gimbal_pose_speed(None, None, 5.0, 0).is_err(), "no axis");
        assert!(gimbal_pose_speed(Some(151.0), None, 5.0, 0).is_err());
    }

    #[test]
    fn gimbal_pose_time_matches_measurement() {
        // 2 s, pan 20 only: the kept axes send 0 ms, the yaw 2000 ms (measured, s4)
        let f = gimbal_pose_time(Some(20.0), None, 2000, 1).unwrap();
        assert_eq!(&f[10..12], &0x65c4u16.to_le_bytes());
        assert_eq!(
            hex::encode(&f[16..16 + 24]),
            "0000000000000000d007000000007ac400007ac40000a041"
        );
    }

    #[test]
    fn gimbal_pose_time_gives_every_moved_axis_the_same_time() {
        // different times make the slower axis run past its target and not stop (measured);
        // so both axes carry the same ms, and a kept axis none
        let f = gimbal_pose_time(Some(10.0), Some(-5.0), 3000, 0).unwrap();
        let d = &f[16..16 + 24];
        let ms = |i: usize| i32::from_le_bytes(d[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((ms(0), ms(1), ms(2)), (0, 3000, 3000));
    }

    #[test]
    fn gimbal_pose_time_refuses_what_the_camera_would_not_time() {
        assert!(gimbal_pose_time(Some(1.0), None, 499, 0).is_err());
        assert!(gimbal_pose_time(Some(1.0), None, 10_001, 0).is_err());
        assert!(gimbal_pose_time(None, None, 1000, 0).is_err(), "no axis");
        assert!(gimbal_pose_time(Some(151.0), None, 1000, 0).is_err());
    }

    #[test]
    fn stop_and_zoom_frames() {
        assert_captured(gimbal_stop(0x38), "aa2538000c003a5b0a0404670000ffdb");
        assert_captured(zoom_stop(0x39), "aa2539000c007b9a0a04c4680000ffdb");
        assert_captured(
            zoom_to(30, 2.5, 0x3c).unwrap(),
            "aa253c000c005a4a0a0484680800e2921e00000000002040",
        );
        assert!(zoom_to(30, 4.5, 0).is_err() && zoom_to(0, 2.0, 0).is_err());
    }

    #[test]
    fn short_commands() {
        // all eight AI modes, capture 11 (the decoder drops trailing zero bytes, so `160202` is
        // `16 02 02 00`): normal 160202, upper body 16020201, close-up 16020202, headless
        // 16020203, lower body 16020204, hand 160203, group 160201, static 1602
        assert_eq!(ai_mode(AiMode::Normal), [0x16, 0x02, 0x02, 0x00]);
        assert_eq!(ai_mode(AiMode::UpperBody), [0x16, 0x02, 0x02, 0x01]);
        assert_eq!(ai_mode(AiMode::CloseUp), [0x16, 0x02, 0x02, 0x02]);
        assert_eq!(ai_mode(AiMode::Headless), [0x16, 0x02, 0x02, 0x03]);
        assert_eq!(ai_mode(AiMode::LowerBody), [0x16, 0x02, 0x02, 0x04]);
        assert_eq!(ai_mode(AiMode::Hand), [0x16, 0x02, 0x03, 0x00]);
        assert_eq!(ai_mode(AiMode::Group), [0x16, 0x02, 0x01, 0x00]);
        assert_eq!(ai_mode(AiMode::Static), [0x16, 0x02, 0x00, 0x00]);
        assert_eq!(auto_sleep(-120), [0x0b, 0x02, 0x88, 0xff]);
        assert_eq!(led(2).unwrap(), [0x1a, 0x01, 0x02]);
        assert!(led(4).is_err());
        // capture 12: HDR off 0101, on 010101
        assert_eq!(hdr(false), [0x01, 0x01, 0x00]);
        assert_eq!(hdr(true), [0x01, 0x01, 0x01]);
        // a short command, never a framed one: that arms the zone-Static flag (#79)
        assert_eq!(startup_go(), [0x00, 0x01, 0x01]);
    }

    #[test]
    fn ai_mode_status_pairs_round_trip() {
        // from_status is a second table; the two must not drift apart
        for mode in AiMode::ALL {
            let [main, sub] = mode.to_bytes();
            assert_eq!(AiMode::from_status(main, sub), Some(*mode));
        }
    }

    /// Every value is the short command of the capture named; the decoder drops trailing zero
    /// bytes, so `0a01` is `0a 01 00`.
    #[test]
    fn display_and_audio_short_commands_match_capture() {
        // capture 05: mirror on 140101, off 1401
        assert_eq!(mirror(true), [0x14, 0x01, 0x01]);
        assert_eq!(mirror(false), [0x14, 0x01, 0x00]);
        // capture 09: field of view medium 040101, narrow 040102, wide 0401
        assert_eq!(field_of_view(FieldOfView::Medium), [0x04, 0x01, 0x01]);
        assert_eq!(field_of_view(FieldOfView::Narrow), [0x04, 0x01, 0x02]);
        assert_eq!(field_of_view(FieldOfView::Wide), [0x04, 0x01, 0x00]);
        // capture 03: black 0e02, built-in image 0e020001, mirror on 0e020201, off 0e0202
        assert_eq!(
            sleep_background(SleepBackground::Black),
            [0x0e, 0x02, 0x00, 0x00]
        );
        assert_eq!(
            sleep_background(SleepBackground::Image),
            [0x0e, 0x02, 0x00, 0x01]
        );
        assert_eq!(sleep_background_mirror(true), [0x0e, 0x02, 0x02, 0x01]);
        assert_eq!(sleep_background_mirror(false), [0x0e, 0x02, 0x02, 0x00]);
        // capture 06: microphone while asleep on 130101, off 1301
        assert_eq!(mic_in_sleep(true), [0x13, 0x01, 0x01]);
        assert_eq!(mic_in_sleep(false), [0x13, 0x01, 0x00]);
        // capture 06: noise reduction medium 0a0102, strong 0a0103, off 0a01, weak 0a0101
        assert_eq!(noise_reduction(NoiseReduction::Medium), [0x0a, 0x01, 0x02]);
        assert_eq!(noise_reduction(NoiseReduction::Strong), [0x0a, 0x01, 0x03]);
        assert_eq!(noise_reduction(NoiseReduction::Off), [0x0a, 0x01, 0x00]);
        assert_eq!(noise_reduction(NoiseReduction::Weak), [0x0a, 0x01, 0x01]);
        // capture 06: auto gain off 1701, on 170101
        assert_eq!(auto_gain(false), [0x17, 0x01, 0x00]);
        assert_eq!(auto_gain(true), [0x17, 0x01, 0x01]);
        // capture 14: microphone disabled 1c01 (the capture holds only this direction)
        assert_eq!(microphone(false), [0x1c, 0x01, 0x00]);
    }

    #[test]
    fn led_blink_and_wake_settings() {
        assert_eq!(led_blink(true), [0x18, 0x01, 0x01]);
        assert_eq!(led_blink(false), [0x18, 0x01, 0x00]);
        assert_eq!(wake_zoom(33).unwrap(), [0x15, 0x02, 0x64, 33]);
        assert!(wake_zoom(101).is_err());
        // 2.0x is the camera's own default (0x21 = 33), 4.0x is the end of the range
        assert_eq!(wake_zoom_percent(2.0).unwrap(), 33);
        assert_eq!(wake_zoom_percent(1.0).unwrap(), 0);
        assert_eq!(wake_zoom_percent(4.0).unwrap(), 100);
        assert!(wake_zoom_percent(4.1).is_err() && wake_zoom_percent(0.9).is_err());
        // main nibble, sub nibble: upper body is mode 2 / sub 1, the camera reads 0x21 back
        assert_eq!(default_work_mode(AiMode::Static), [0x19, 0x01, 0x00]);
        assert_eq!(default_work_mode(AiMode::UpperBody), [0x19, 0x01, 0x21]);
        assert_eq!(default_work_mode(AiMode::Group), [0x19, 0x01, 0x10]);
        assert_eq!(default_work_mode(AiMode::Hand), [0x19, 0x01, 0x30]);
    }

    /// Frames built independently of this code (CRC-16/USB) for payloads whose effect was read
    /// back from a Tiny 2 Lite on firmware 6.2.8.1 (measured): volume 0x37 read back as 55
    /// ("standard"), mode 3 as 3, the point (0.3, 0.4) as sent with the camera in single autofocus.
    /// No capture holds these, so there is none to compare with.
    #[test]
    fn audio_and_focus_frames_hold_what_the_camera_read_back() {
        assert_captured(
            audio_volume(0x37, 0x10).unwrap(),
            "aa2510000c00d8f00a0202810200e8363700",
        );
        assert!(audio_volume(101, 0).is_err());
        assert_captured(
            autofocus_mode_select(AutofocusMode::Manual, 0x11),
            "aa2511000c0079420a0242340400be4303000000",
        );
        assert_captured(
            focus_point(0.3, 0.4, 0x12).unwrap(),
            "aa2512000c00188d0a0282351400e5fb9a99993ecdcccc3e010000006400000064000000",
        );
        assert!(focus_point(1.1, 0.5, 0).is_err());
        assert!(focus_point(0.5, f32::NAN, 0).is_err());
    }

    #[test]
    fn a_documented_limit_is_accepted_and_one_past_it_is_not() {
        assert!(led(3).is_ok(), "LED brightness is 0-3");
        assert!(wake_zoom(100).is_ok(), "wake-up zoom is 0-100 percent");
        assert!(audio_volume(100, 0).is_ok(), "microphone volume is 0-100");
        assert!(zoom_to(1, 2.0, 0).is_ok(), "zoom speed must be positive");
        assert!(zoom_to(0, 2.0, 0).is_err());
        assert!(
            hand_return_after(0.0, 0).is_ok(),
            "hand return time is 0 seconds or more"
        );
    }

    #[test]
    fn an_area_needs_its_minimum_below_its_maximum() {
        // equal limits are no area ("min must be below max")
        assert!(zone_area((10.0, 10.0), (-30.0, 30.0), [0; 4]).is_err());
        assert!(zone_area((-100.0, 100.0), (5.0, 5.0), [0; 4]).is_err());
        assert!(hand_area((10.0, 10.0), (-30.0, 30.0), [0; 4]).is_err());
    }

    #[test]
    fn a_rate_of_zero_sends_twelve_zero_bytes_whatever_mirror_and_invert_are() {
        // the vendor app releasing the joystick (capture 13, seq 525): 0x6484 with the data all
        // zero. A negated zero would put the sign bit into the frame.
        for (mirror, invert) in [(false, false), (false, true), (true, false), (true, true)] {
            let f = gimbal_rate(0.0, 0.0, mirror, invert, 525).unwrap();
            assert_eq!(f[16..28], [0u8; 12], "mirror {mirror}, invert {invert}");
        }
    }
}
