// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from Tiny4Linux (EUPL-1.2), used under EUPL-1.2 Article 5.

//! The USB transport (design spec 3.1, 5.8): UVC extension-unit queries and V4L2 controls on
//! one camera's video node, and its facts from sysfs. The extension unit is the one the
//! registry entry's GUID names in the USB descriptor (no fixed unit), the node is given (no
//! detection by name), and errors are `CameraError`s (a node that is gone is `Gone` at once).
//!
//! The node is opened per operation and closed after it, so streaming applications keep
//! working: control ioctls need no exclusive access. Each operation holds an exclusive `flock`
//! on the node (`NODE_LOCK_WAIT`, 5 s), so that another process that talks to the same camera
//! (a second daemon, the firmware updater) takes turns with this one; [`Transport::hold`] keeps
//! it over a whole exchange. flock is advisory: streaming applications do not take it.

use crate::contract::camera::Result;
use crate::contract::{CameraError, ControlRange, OnAir, Transport};
use crate::enumeration::sysfs;
use crate::family::streaming;
use crate::v4l2map::V4l2Menu;
use nix::errno::Errno;
use nix::fcntl::{Flock, FlockArg};
use nix::ioctl_readwrite;
use obsbot_proto::Usb;
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// `NODE_LOCK_WAIT` (5.8): how long an operation waits for another process's lock on the node.
pub const NODE_LOCK_WAIT: Duration = Duration::from_secs(5);

const UVC_SET_CUR: u8 = 0x01;
const UVC_GET_CUR: u8 = 0x81;
const UVC_GET_LEN: u8 = 0x85;
const V4L2_CTRL_FLAG_DISABLED: u32 = 0x0001;

#[repr(C)]
struct UvcXuControlQuery {
    unit: u8,
    selector: u8,
    query: u8,
    size: u16,
    data: *mut u8,
}

#[repr(C)]
#[derive(Default)]
struct V4l2Control {
    id: u32,
    value: i32,
}

#[repr(C)]
#[derive(Default)]
struct V4l2QueryCtrl {
    id: u32,
    kind: u32,
    name: [u8; 32],
    minimum: i32,
    maximum: i32,
    step: i32,
    default_value: i32,
    flags: u32,
    reserved: [u32; 2],
}

/// `struct uvc_menu_info` (uapi `linux/uvcvideo.h`): 36 bytes.
#[repr(C)]
struct UvcMenuInfo {
    value: u32,
    name: [u8; 32],
}

/// `struct uvc_xu_control_mapping` (uapi `linux/uvcvideo.h`): 96 bytes on 64-bit targets.
/// `size` and `offset` are in bits.
#[repr(C)]
struct UvcXuControlMapping {
    id: u32,
    name: [u8; 32],
    entity: [u8; 16],
    selector: u8,
    size: u8,
    offset: u8,
    v4l2_type: u32,
    data_type: u32,
    menu_info: *const UvcMenuInfo,
    menu_count: u32,
    reserved: [u32; 4],
}

const V4L2_CTRL_TYPE_MENU: u32 = 3;
const UVC_CTRL_DATA_TYPE_ENUM: u32 = 4;
/// `UVC_MAX_CONTROL_MENU_ENTRIES`: the kernel refuses a menu with more entries.
const UVC_MENU_MAX: usize = 32;

ioctl_readwrite!(uvcioc_ctrl_map, b'u', 0x20, UvcXuControlMapping);
ioctl_readwrite!(uvcioc_ctrl_query, b'u', 0x21, UvcXuControlQuery);
ioctl_readwrite!(vidioc_g_ctrl, b'V', 27, V4l2Control);
ioctl_readwrite!(vidioc_s_ctrl, b'V', 28, V4l2Control);
ioctl_readwrite!(vidioc_queryctrl, b'V', 36, V4l2QueryCtrl);

/// The error of a failed system call: a node or device that is gone is `Gone` (5.3: reported
/// at once), anything else `Io` with the errno's text.
pub fn from_errno(e: Errno) -> CameraError {
    match e {
        Errno::ENODEV | Errno::ENOENT | Errno::ENXIO | Errno::ESHUTDOWN => CameraError::Gone,
        other => CameraError::Io(other.desc().to_string()),
    }
}

/// The refusal of a V4L2 control write that the kernel answers with EACCES: uvcvideo takes no
/// value for a control while its automatic counterpart is on (measured 2026-11-25, CAM-15: the
/// white-balance temperature and the absolute focus). A refusal, not an I/O error.
pub fn inactive_control(id: u32) -> CameraError {
    CameraError::Rejected(format!(
        "control {id:#010x}: the kernel takes no value for it while its automatic control is on"
    ))
}

/// The error of a failed control write (`VIDIOC_S_CTRL`): EACCES is the kernel refusing an
/// inactive control ([`inactive_control`]); any other errno as [`from_errno`]. EACCES when the
/// node is opened stays an I/O error (a permission problem), through `from_errno`.
pub fn ctrl_set_error(id: u32, e: Errno) -> CameraError {
    match e {
        Errno::EACCES => inactive_control(id),
        other => from_errno(other),
    }
}

fn from_io(e: std::io::Error) -> CameraError {
    from_errno(Errno::from_raw(e.raw_os_error().unwrap_or(0)))
}

/// A mapping the kernel holds after [`map_menu`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapOutcome {
    /// Installed by this call.
    Mapped,
    /// The id was already mapped (`EEXIST`): by an earlier run or by another tool, which the
    /// kernel does not tell apart.
    Present,
}

/// Why [`map_menu`] installed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapError {
    /// `ENOTTY`: this kernel no longer offers `UVCIOC_CTRL_MAP` (deprecated since v7.2), or the
    /// node is not a uvcvideo node. Every further mapping fails the same way.
    Unsupported,
    /// `ENOENT`: the extension unit GUID and selector are not on the node's chain.
    NoUnit,
    /// `EACCES`/`EPERM`: the caller may not map on this node.
    Denied,
    /// The node or device is gone (`ENODEV`, `ENXIO`, `ESHUTDOWN`).
    Gone,
    /// The menu breaks a kernel limit; checked before the ioctl, nothing was sent.
    Invalid(String),
    /// Any other errno (`EINVAL`: a limit the kernel checks against the device, `ENOMEM`, ...).
    Other(Errno),
}

/// The outcome of a `UVCIOC_CTRL_MAP` call from its errno.
pub fn map_result(r: nix::Result<i32>) -> std::result::Result<MapOutcome, MapError> {
    match r {
        Ok(_) => Ok(MapOutcome::Mapped),
        Err(Errno::EEXIST) => Ok(MapOutcome::Present),
        Err(Errno::ENOTTY) => Err(MapError::Unsupported),
        Err(Errno::ENOENT) => Err(MapError::NoUnit),
        Err(Errno::EACCES | Errno::EPERM) => Err(MapError::Denied),
        Err(Errno::ENODEV | Errno::ENXIO | Errno::ESHUTDOWN) => Err(MapError::Gone),
        Err(e) => Err(MapError::Other(e)),
    }
}

/// A name as the kernel takes it: at most 31 bytes and a terminating NUL in 32.
fn c_name(name: &str) -> Option<[u8; 32]> {
    let b = name.as_bytes();
    if b.is_empty() || b.len() > 31 || b.contains(&0) {
        return None;
    }
    let mut out = [0u8; 32];
    out[..b.len()].copy_from_slice(b);
    Some(out)
}

/// Checks only the kernel's limits; `v4l2map::problems` checks the table rules.
/// The kernel structs for `menu` on extension unit `entity` (the GUID as raw descriptor bytes),
/// selector `selector`: a MENU control whose entries carry the whole command word at bit 0.
/// The returned mapping points into the returned entries; keep both alive for the ioctl.
fn mapping(
    entity: [u8; 16],
    selector: u8,
    menu: &V4l2Menu,
) -> std::result::Result<(UvcXuControlMapping, Vec<UvcMenuInfo>), MapError> {
    let invalid = |why: String| MapError::Invalid(format!("{}: {why}", menu.name));
    let name = c_name(menu.name).ok_or_else(|| invalid("name must be 1..=31 bytes".into()))?;
    if menu.entries.is_empty() || menu.entries.len() > UVC_MENU_MAX {
        return Err(invalid(format!(
            "menu must have 1..={UVC_MENU_MAX} entries"
        )));
    }
    if menu.bits == 0 || menu.bits > 32 {
        return Err(invalid(format!(
            "{} bits, the kernel takes 1..=32",
            menu.bits
        )));
    }
    let entries = menu
        .entries
        .iter()
        .map(|(n, word)| {
            Ok(UvcMenuInfo {
                value: *word,
                name: c_name(n)
                    .ok_or_else(|| invalid(format!("entry {n:?} must be 1..=31 bytes")))?,
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let map = UvcXuControlMapping {
        id: menu.id,
        name,
        entity,
        selector,
        size: menu.bits,
        offset: 0,
        v4l2_type: V4L2_CTRL_TYPE_MENU,
        data_type: UVC_CTRL_DATA_TYPE_ENUM,
        menu_info: entries.as_ptr(),
        menu_count: entries.len() as u32,
        reserved: [0; 4],
    };
    Ok((map, entries))
}

/// Installs `menu` as a V4L2 menu control on the video node `file` with `UVCIOC_CTRL_MAP`
/// (1.1, #66). `entity` is the extension unit's GUID as raw descriptor bytes. The kernel
/// itself sends GET_INFO and GET_LEN on the selector once; nothing else reaches the camera.
pub fn map_menu(
    file: &File,
    entity: [u8; 16],
    selector: u8,
    menu: &V4l2Menu,
) -> std::result::Result<MapOutcome, MapError> {
    let (mut map, entries) = mapping(entity, selector, menu)?;
    let r = unsafe { uvcioc_ctrl_map(file.as_raw_fd(), &mut map) };
    drop(entries);
    map_result(r)
}

/// Takes an exclusive flock on `file`, retrying every 20 ms until `wait` has passed; `Locked`
/// then.
pub fn lock_exclusive(mut file: File, wait: Duration) -> Result<Flock<File>> {
    let deadline = Instant::now() + wait;
    loop {
        match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
            Ok(lock) => return Ok(lock),
            Err((f, Errno::EWOULDBLOCK)) if Instant::now() < deadline => {
                file = f;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err((_, Errno::EWOULDBLOCK)) => return Err(CameraError::Locked),
            Err((_, e)) => return Err(from_errno(e)),
        }
    }
}

/// The transport of one camera.
pub struct UsbTransport {
    node: PathBuf,
    unit: u8,
    usb_dir: PathBuf,
    held: Option<Flock<File>>,
}

impl UsbTransport {
    /// The camera at `node` (`/dev/videoN`), its extension unit `unit` (found by GUID in the
    /// USB descriptor by the bus) and its USB device directory in sysfs. Opens nothing.
    pub fn new(node: impl Into<PathBuf>, unit: u8, usb_dir: impl Into<PathBuf>) -> UsbTransport {
        UsbTransport {
            node: node.into(),
            unit,
            usb_dir: usb_dir.into(),
            held: None,
        }
    }

    fn open(&self) -> Result<Flock<File>> {
        let file = File::open(&self.node).map_err(from_io)?;
        lock_exclusive(file, NODE_LOCK_WAIT)
    }

    /// Runs `f` on the node under the lock: the held one, or one taken for this call.
    fn with_node<T>(&mut self, f: impl FnOnce(&File) -> Result<T>) -> Result<T> {
        match &self.held {
            Some(file) => f(file),
            None => {
                let file = self.open()?;
                f(&file)
            }
        }
    }

    fn xu(file: &File, unit: u8, selector: u8, query: u8, data: &mut [u8]) -> Result<()> {
        let mut q = UvcXuControlQuery {
            unit,
            selector,
            query,
            size: data.len() as u16,
            data: data.as_mut_ptr(),
        };
        unsafe { uvcioc_ctrl_query(file.as_raw_fd(), &mut q) }.map_err(from_errno)?;
        Ok(())
    }

    fn len(file: &File, unit: u8, selector: u8) -> Result<usize> {
        let mut len = [0u8; 2];
        Self::xu(file, unit, selector, UVC_GET_LEN, &mut len)?;
        Ok(usize::from(u16::from_le_bytes(len)))
    }
}

/// The kernel fails GET_CUR and SET_CUR with ENOBUFS unless the buffer is exactly the
/// selector's length; a write is padded with zeros to it.
pub fn padded(selector: u8, len: usize, data: &[u8]) -> Result<Vec<u8>> {
    if data.len() > len {
        return Err(CameraError::Io(format!(
            "{} bytes for selector {selector:#04x}, which takes {len}",
            data.len()
        )));
    }
    let mut buf = vec![0u8; len];
    buf[..data.len()].copy_from_slice(data);
    Ok(buf)
}

impl Transport for UsbTransport {
    fn xu_len(&mut self, selector: u8) -> Result<u16> {
        let unit = self.unit;
        self.with_node(|f| Self::len(f, unit, selector).map(|l| l as u16))
    }

    fn xu_get(&mut self, selector: u8, buf: &mut [u8]) -> Result<()> {
        let unit = self.unit;
        self.with_node(|f| {
            let len = Self::len(f, unit, selector)?;
            if len != buf.len() {
                return Err(CameraError::Io(format!(
                    "selector {selector:#04x} is {len} bytes, not {}",
                    buf.len()
                )));
            }
            Self::xu(f, unit, selector, UVC_GET_CUR, buf)
        })
    }

    fn xu_set(&mut self, selector: u8, data: &[u8]) -> Result<()> {
        let unit = self.unit;
        self.with_node(|f| {
            let len = Self::len(f, unit, selector)?;
            let mut buf = padded(selector, len, data)?;
            Self::xu(f, unit, selector, UVC_SET_CUR, &mut buf)
        })
    }

    fn ctrl_get(&mut self, id: u32) -> Result<i32> {
        self.with_node(|f| {
            let mut c = V4l2Control { id, value: 0 };
            unsafe { vidioc_g_ctrl(f.as_raw_fd(), &mut c) }.map_err(from_errno)?;
            Ok(c.value)
        })
    }

    fn ctrl_set(&mut self, id: u32, value: i32) -> Result<()> {
        self.with_node(|f| {
            let mut c = V4l2Control { id, value };
            unsafe { vidioc_s_ctrl(f.as_raw_fd(), &mut c) }.map_err(|e| ctrl_set_error(id, e))?;
            Ok(())
        })
    }

    fn ctrl_range(&mut self, id: u32) -> Result<Option<ControlRange>> {
        self.with_node(|f| {
            let mut q = V4l2QueryCtrl {
                id,
                ..Default::default()
            };
            match unsafe { vidioc_queryctrl(f.as_raw_fd(), &mut q) } {
                Ok(_) if q.flags & V4L2_CTRL_FLAG_DISABLED == 0 => Ok(Some(ControlRange {
                    min: q.minimum,
                    max: q.maximum,
                    step: q.step,
                    default: q.default_value,
                })),
                Ok(_) | Err(Errno::EINVAL) => Ok(None),
                Err(e) => Err(from_errno(e)),
            }
        })
    }

    fn usb(&mut self) -> Result<Usb> {
        sysfs::usb_device(&self.usb_dir)
            .map(|(usb, _)| usb)
            .ok_or(CameraError::Gone)
    }

    fn usb_serial(&mut self) -> Result<Option<String>> {
        match fs::read_to_string(self.usb_dir.join("serial")) {
            Ok(s) => Ok(Some(s.trim().to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if self.usb_dir.exists() {
                    Ok(None)
                } else {
                    Err(CameraError::Gone)
                }
            }
            Err(e) => Err(from_io(e)),
        }
    }

    fn video_name(&mut self) -> Result<Option<String>> {
        if !self.usb_dir.exists() {
            return Err(CameraError::Gone);
        }
        Ok(sysfs::video_control_name(&self.usb_dir))
    }

    fn on_air(&mut self) -> Result<OnAir> {
        if !Path::new(&self.node).exists() {
            return Err(CameraError::Gone);
        }
        // one sample: both taken at the same moment (4.3, audit)
        let active = streaming::is_streaming(&self.node);
        let apps = streaming::apps_using(&self.node);
        Ok(OnAir { active, apps })
    }

    fn hold(&mut self) -> Result<()> {
        if self.held.is_none() {
            self.held = Some(self.open()?);
        }
        Ok(())
    }

    fn release(&mut self) {
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp(name: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        std::env::temp_dir().join(format!(
            "o4l-usb-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn a_node_that_is_gone_is_gone_at_once() {
        for e in [Errno::ENODEV, Errno::ENOENT, Errno::ENXIO, Errno::ESHUTDOWN] {
            assert_eq!(from_errno(e), CameraError::Gone, "{e}");
        }
        assert!(matches!(from_errno(Errno::EIO), CameraError::Io(_)));
        assert!(matches!(from_errno(Errno::EACCES), CameraError::Io(_)));
        // a control write refused by the kernel is a refusal; other errnos keep their kind
        assert!(matches!(
            ctrl_set_error(0x009a_090a, Errno::EACCES),
            CameraError::Rejected(m) if m.contains("0x009a090a")
        ));
        assert!(matches!(
            ctrl_set_error(0x009a_090a, Errno::EIO),
            CameraError::Io(_)
        ));
        assert!(matches!(
            ctrl_set_error(0x009a_090a, Errno::ENODEV),
            CameraError::Gone
        ));
        assert!(matches!(
            ctrl_set_error(0x009a_090a, Errno::EPERM),
            CameraError::Io(_)
        ));
        let mut t = UsbTransport::new("/nonexistent/obsbot-video0", 2, "/nonexistent/usb");
        let start = Instant::now();
        assert_eq!(t.xu_len(2), Err(CameraError::Gone));
        assert_eq!(t.hold(), Err(CameraError::Gone));
        assert_eq!(t.usb(), Err(CameraError::Gone));
        assert_eq!(t.usb_serial(), Err(CameraError::Gone));
        assert_eq!(t.on_air(), Err(CameraError::Gone));
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "no waiting for a gone node"
        );
    }

    #[test]
    fn a_second_holder_waits_and_then_gets_locked() {
        let path = temp("lock");
        File::create(&path).unwrap();
        let mut first = UsbTransport::new(&path, 2, "/nonexistent");
        first.hold().unwrap();
        let busy = lock_exclusive(File::open(&path).unwrap(), Duration::from_millis(100));
        assert!(
            matches!(busy, Err(CameraError::Locked)),
            "a held node is not shared"
        );
        let waiting = {
            let path = path.clone();
            std::thread::spawn(move || lock_exclusive(File::open(&path).unwrap(), NODE_LOCK_WAIT))
        };
        std::thread::sleep(Duration::from_millis(100));
        first.release();
        assert!(
            waiting.join().unwrap().is_ok(),
            "released, the next one gets it"
        );
        fs::remove_file(&path).unwrap();
    }

    /// The kernel copies `uvc_xu_control_mapping` by size and offset: a field one byte off
    /// maps a wrong id, GUID or menu pointer, and a wrong size changes the ioctl number, which
    /// the kernel answers with ENOTTY. Checked against uapi `linux/uvcvideo.h` on the 64-bit
    /// release targets (amd64, arm64).
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn the_map_structs_match_the_kernel_layout() {
        use std::mem::{offset_of, size_of};
        assert_eq!(size_of::<UvcMenuInfo>(), 36);
        assert_eq!(offset_of!(UvcMenuInfo, name), 4);
        assert_eq!(size_of::<UvcXuControlMapping>(), 96);
        assert_eq!(offset_of!(UvcXuControlMapping, id), 0);
        assert_eq!(offset_of!(UvcXuControlMapping, name), 4);
        assert_eq!(offset_of!(UvcXuControlMapping, entity), 36);
        assert_eq!(offset_of!(UvcXuControlMapping, selector), 52);
        assert_eq!(offset_of!(UvcXuControlMapping, size), 53);
        assert_eq!(offset_of!(UvcXuControlMapping, offset), 54);
        assert_eq!(offset_of!(UvcXuControlMapping, v4l2_type), 56);
        assert_eq!(offset_of!(UvcXuControlMapping, data_type), 60);
        assert_eq!(offset_of!(UvcXuControlMapping, menu_info), 64);
        assert_eq!(offset_of!(UvcXuControlMapping, menu_count), 72);
        assert_eq!(offset_of!(UvcXuControlMapping, reserved), 76);
        // _IOWR('u', 0x20, 96 bytes), the number the measurement used (xumap.py)
        assert_eq!(
            nix::request_code_readwrite!(b'u', 0x20, size_of::<UvcXuControlMapping>()),
            0xC060_7520
        );
    }

    /// The helper runs at every plug: an id that is already mapped (an earlier run, a
    /// re-trigger) must count as there, not as a failure; ENOTTY means the kernel dropped the
    /// ioctl and ENOENT the unit, not an unplug (unlike `from_errno`, where ENOENT is `Gone`).
    #[test]
    fn map_errnos_say_what_happened_to_the_mapping() {
        assert_eq!(map_result(Ok(0)), Ok(MapOutcome::Mapped));
        assert_eq!(map_result(Err(Errno::EEXIST)), Ok(MapOutcome::Present));
        assert_eq!(map_result(Err(Errno::ENOTTY)), Err(MapError::Unsupported));
        assert_eq!(map_result(Err(Errno::ENOENT)), Err(MapError::NoUnit));
        assert_eq!(map_result(Err(Errno::EACCES)), Err(MapError::Denied));
        assert_eq!(map_result(Err(Errno::EPERM)), Err(MapError::Denied));
        assert_eq!(map_result(Err(Errno::ENODEV)), Err(MapError::Gone));
        assert_eq!(map_result(Err(Errno::ENXIO)), Err(MapError::Gone));
        assert_eq!(map_result(Err(Errno::ESHUTDOWN)), Err(MapError::Gone));
        assert_eq!(
            map_result(Err(Errno::EINVAL)),
            Err(MapError::Other(Errno::EINVAL))
        );
    }

    /// Every menu of the shipped table must pass the kernel's limits and reach it as the spec
    /// says (1.1, 4.1): a MENU of ENUM data at bit 0, the field as wide as the word, each entry
    /// value the whole command word, names NUL-terminated.
    #[test]
    fn the_tiny_2_lite_menus_become_kernel_mappings() {
        use crate::models::tiny2lite::{plan, v4l2};
        let guid: [u8; 16] = hex::decode("91721e9a436883466d9239bc7906ee49")
            .unwrap()
            .try_into()
            .unwrap();
        let menus = v4l2::menus();
        assert_eq!(menus.len(), 6);
        for m in &menus {
            let (map, entries) = mapping(guid, plan::SHORT, m).expect(m.name);
            assert_eq!(map.id, m.id);
            assert_eq!(&map.name[..m.name.len()], m.name.as_bytes());
            assert_eq!(map.name[m.name.len()], 0, "{} NUL-terminated", m.name);
            assert_eq!(map.entity, guid);
            assert_eq!(map.selector, 6);
            assert_eq!((map.size, map.offset), (m.bits, 0));
            assert_eq!(map.v4l2_type, V4L2_CTRL_TYPE_MENU);
            assert_eq!(map.data_type, UVC_CTRL_DATA_TYPE_ENUM);
            assert_eq!(map.menu_info, entries.as_ptr());
            assert_eq!(map.menu_count as usize, m.entries.len());
            assert_eq!(map.reserved, [0; 4]);
            for (e, (name, word)) in entries.iter().zip(&m.entries) {
                assert_eq!(e.value, *word);
                assert_eq!(&e.name[..name.len()], name.as_bytes());
                assert_eq!(e.name[name.len()], 0);
            }
        }
    }

    /// A menu the kernel would refuse (or truncate unterminated) is stopped before the ioctl.
    #[test]
    fn a_menu_beyond_the_kernel_limits_is_not_sent() {
        let ok = V4l2Menu {
            id: 0x0A35_6440,
            name: "OBSBOT Test",
            bits: 24,
            leaf: "led.brightness",
            entries: vec![("Off", 0x00_011a)],
        };
        assert!(mapping([0; 16], 6, &ok).is_ok());
        let long = "x".repeat(32).leak();
        let cases = [
            V4l2Menu {
                name: long,
                ..ok.clone()
            },
            V4l2Menu {
                entries: vec![],
                ..ok.clone()
            },
            V4l2Menu {
                entries: vec![("e", 0); 33],
                ..ok.clone()
            },
            V4l2Menu {
                entries: vec![(&*long, 0)],
                ..ok.clone()
            },
            V4l2Menu {
                name: "",
                ..ok.clone()
            },
            V4l2Menu {
                name: "a\0b",
                ..ok.clone()
            },
            V4l2Menu {
                entries: vec![("", 0)],
                ..ok.clone()
            },
            V4l2Menu {
                entries: vec![("a\0b", 0)],
                ..ok.clone()
            },
            V4l2Menu {
                bits: 33,
                ..ok.clone()
            },
        ];
        for m in &cases {
            assert!(matches!(mapping([0; 16], 6, m), Err(MapError::Invalid(_))));
        }
    }

    #[test]
    fn mapping_on_a_node_without_the_ioctl_is_unsupported() {
        // a plain file answers ENOTTY, as a kernel without UVCIOC_CTRL_MAP would
        let path = temp("map");
        File::create(&path).unwrap();
        let menu = &crate::models::tiny2lite::v4l2::menus()[0];
        let file = File::open(&path).unwrap();
        assert_eq!(
            map_menu(&file, [0; 16], 6, menu),
            Err(MapError::Unsupported)
        );
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_refused_ioctl_is_an_error_not_a_value() {
        // a plain file: the kernel refuses every UVC and V4L2 ioctl on it
        let path = temp("plain");
        File::create(&path).unwrap();
        let mut t = UsbTransport::new(&path, 2, "/nonexistent");
        let mut buf = [0u8; 60];
        assert!(matches!(t.xu_get(2, &mut buf), Err(CameraError::Io(_))));
        assert!(matches!(t.xu_set(2, &[0; 60]), Err(CameraError::Io(_))));
        assert!(matches!(t.ctrl_get(1), Err(CameraError::Io(_))));
        assert!(matches!(t.ctrl_set(1, 0), Err(CameraError::Io(_))));
        assert!(matches!(t.ctrl_range(1), Err(CameraError::Io(_))));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_write_is_padded_to_the_selector_length_and_never_cut() {
        assert_eq!(
            padded(6, 60, &[0x1a, 0x01, 0x02]).unwrap()[..4],
            [0x1a, 0x01, 0x02, 0]
        );
        assert_eq!(padded(6, 60, &[0x1a, 0x01, 0x02]).unwrap().len(), 60);
        assert_eq!(padded(2, 60, &[7; 60]).unwrap(), vec![7; 60]);
        assert!(matches!(padded(2, 60, &[0; 61]), Err(CameraError::Io(_))));
    }

    #[test]
    fn the_serial_string_is_read_from_sysfs_only_where_it_exists() {
        let dir = temp("usbdir");
        fs::create_dir_all(&dir).unwrap();
        let mut t = UsbTransport::new("/nonexistent", 2, &dir);
        assert_eq!(t.usb_serial(), Ok(None), "no serial string");
        fs::write(dir.join("serial"), "EXAMPLE0000001\n").unwrap();
        assert_eq!(t.usb_serial(), Ok(Some("EXAMPLE0000001".into())));
        fs::remove_dir_all(&dir).unwrap();
    }
}
