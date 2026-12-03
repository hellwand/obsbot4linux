// SPDX-License-Identifier: GPL-3.0-or-later

//! The V4L2 menus of a model (1.1, #66): short commands the `obsbot4linux-v4l2map` helper
//! installs as kernel controls with `UVCIOC_CTRL_MAP`. This module holds the types and the
//! rules every table must obey; a model fills the table from its own encoders. No behaviour:
//! nothing here opens a device.

use std::collections::HashSet;

/// The id range reserved for these controls. Ids follow the uvcdynctrl convention
/// `0x0A000000 | (VID << 8) | index` with VID `0x3564`; indices start at `0x40` so they cannot
/// meet the ids of cgevans/tiny2 (base `0x0A356410`), which would answer `EEXIST`.
pub const ID_RANGE: std::ops::RangeInclusive<u32> = 0x0A35_6440..=0x0A35_647F;

/// The longest control name V4L2 carries (`V4L2_CTRL_MAX_NAME` minus the terminator, 32 bytes
/// in `uvc_xu_control_mapping`).
pub const NAME_MAX: usize = 31;

/// The most entries one menu may have (`UVC_MAX_CONTROL_MENU_ENTRIES` in the kernel).
pub const MENU_MAX: usize = 32;

/// One V4L2 menu control: every entry's value is a whole command word, little-endian, at bit
/// offset 0 of the extension-unit selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V4l2Menu {
    /// The V4L2 control id.
    pub id: u32,
    /// The control name. Frozen: OBS keys its settings by it, a rename loses them.
    pub name: &'static str,
    /// The field width in bits, the word length: 24 or 32.
    pub bits: u8,
    /// The description leaf this menu writes (`tracking.mode`).
    pub leaf: &'static str,
    /// Menu entries in menu order: (entry name, command word).
    pub entries: Vec<(&'static str, u32)>,
}

/// The table of a model without evidence for any V4L2 mapping: empty. The registry entries of
/// the fake models use it, and so does any model that has not been measured.
pub fn none() -> Vec<V4l2Menu> {
    Vec::new()
}

/// Everything wrong with a table; empty when it obeys the rules. A menu the kernel would
/// refuse, or two that collide, must be caught here and not in the field.
pub fn problems(menus: &[V4l2Menu]) -> Vec<String> {
    let mut out = Vec::new();
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for m in menus {
        let n = m.name;
        if !ID_RANGE.contains(&m.id) {
            out.push(format!("{n}: id {:#010x} outside the reserved range", m.id));
        }
        if !ids.insert(m.id) {
            out.push(format!("{n}: id {:#010x} used twice", m.id));
        }
        if !names.insert(m.name) {
            out.push(format!("{n}: name used twice"));
        }
        if n.is_empty() || n.len() > NAME_MAX {
            out.push(format!("{n}: name must be 1..={NAME_MAX} bytes"));
        }
        if !matches!(m.bits, 24 | 32) {
            out.push(format!("{n}: bits {} is not 24 or 32", m.bits));
        }
        if m.entries.is_empty() {
            out.push(format!("{n}: no entries"));
        }
        if m.leaf.is_empty() {
            out.push(format!("{n}: leaf is empty"));
        }
        if m.entries.len() > MENU_MAX {
            out.push(format!("{n}: more than {MENU_MAX} entries"));
        }
        let mut entry_names = HashSet::new();
        let mut words = HashSet::new();
        for (en, word) in &m.entries {
            if en.is_empty() || en.len() > NAME_MAX {
                out.push(format!(
                    "{n}: entry name {en:?} must be 1..={NAME_MAX} bytes"
                ));
            }
            if !words.insert(*word) {
                out.push(format!("{n}: word {word:#x} of {en} used twice"));
            }
            if !entry_names.insert(*en) {
                out.push(format!("{n}: entry {en} twice"));
            }
            if m.bits < 32 && u64::from(*word) >> m.bits != 0 {
                out.push(format!(
                    "{n}: word {word:#x} of {en} is wider than {} bits",
                    m.bits
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> V4l2Menu {
        V4l2Menu {
            id: 0x0A35_6442,
            name: "OBSBOT HDR",
            bits: 24,
            leaf: "exposure.hdr",
            entries: vec![("Off", 0x000101), ("On", 0x010101)],
        }
    }

    #[test]
    fn a_model_without_evidence_offers_no_menu() {
        // The helper exits silently on an empty table; a fake model must never get controls.
        assert!(none().is_empty());
    }

    #[test]
    fn every_registered_model_obeys_the_rules() {
        // The helper installs whatever the registry returns, as root: a bad table must fail
        // the build, not the plug-in.
        for m in crate::registry::REGISTRY.models {
            assert_eq!(
                problems(&(m.v4l2_menus)()),
                Vec::<String>::new(),
                "{}",
                m.key
            );
        }
    }

    #[test]
    fn a_model_with_menus_names_the_unit_and_a_selector_it_uses() {
        // The helper maps onto the GUID and selector of the entry: without a GUID it finds no
        // unit, and a selector outside the model's own would let the kernel write a selector
        // the daemon never uses (8.3).
        for m in crate::registry::REGISTRY.models {
            if (m.v4l2_menus)().is_empty() {
                continue;
            }
            assert!(m.xu_guid.is_some(), "{}", m.key);
            assert!(m.selectors.contains(&m.v4l2_selector), "{}", m.key);
        }
    }

    #[test]
    fn a_good_table_has_no_problems() {
        assert_eq!(problems(&[menu()]), Vec::<String>::new());
    }

    #[test]
    fn an_id_outside_the_range_would_meet_another_tool() {
        let mut m = menu();
        m.id = 0x0A35_6410; // cgevans/tiny2 base: the kernel would answer EEXIST
        assert_eq!(problems(&[m]).len(), 1);
    }

    #[test]
    fn duplicate_ids_and_names_are_caught() {
        let p = problems(&[menu(), menu()]);
        assert!(p.iter().any(|s| s.contains("id") && s.contains("twice")));
        assert!(p.iter().any(|s| s.contains("name used twice")));
    }

    #[test]
    fn a_name_the_kernel_would_truncate_is_refused() {
        let mut m = menu();
        m.name = "OBSBOT a name that is much too long";
        assert_eq!(problems(&[m]).len(), 1);
    }

    #[test]
    fn an_entry_name_the_kernel_would_truncate_or_lose_is_refused() {
        // uvc_menu_info.name is 32 bytes including the NUL.
        for bad in ["", "an entry name that is much too long"] {
            let mut m = menu();
            m.entries.push((bad, 0x020101));
            assert_eq!(problems(&[m]).len(), 1, "{bad:?}");
        }
    }

    #[test]
    fn a_menu_with_more_entries_than_the_kernel_takes_is_refused() {
        let mut m = menu();
        m.entries = (0..=MENU_MAX as u32)
            .map(|i| (&*format!("e{i}").leak(), i))
            .collect();
        assert_eq!(problems(&[m]).len(), 1);
    }

    #[test]
    fn two_entries_with_one_command_word_are_refused() {
        // The kernel matches a read-back by word: the second entry could never be selected.
        let mut m = menu();
        m.entries.push(("Other", 0x000101));
        assert_eq!(problems(&[m]).len(), 1);
    }

    #[test]
    fn a_menu_without_a_leaf_is_refused() {
        let mut m = menu();
        m.leaf = "";
        assert_eq!(problems(&[m]).len(), 1);
    }

    #[test]
    fn a_word_must_fit_its_field() {
        let mut m = menu();
        m.entries.push(("Wide", 0x0100_0101)); // 25 bits in a 24-bit field
        assert_eq!(problems(&[m]).len(), 1);
        let mut m = menu();
        m.bits = 16;
        assert!(!problems(&[m]).is_empty());
    }
}
