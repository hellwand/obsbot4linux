#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Checks the udev rule of packaging/udev (spec 1.1 B1, issue #66):
#  1. `udevadm verify` accepts it (udev's own parser, not just "the file looks right"; needs
#     systemd 250 or newer, so a runner with an older udevadm fails here instead of passing
#     unchecked);
#  2. it is exactly one rule, which runs only for an add event of a video4linux node with
#     index 0 of USB vendor 3564 (OBSBOT): the helper runs as root, and the other nodes of the
#     camera (metadata) and every other camera must not start it;
#  3. the program it runs is the one every package installs: the Arch PKGBUILD, the deb and the
#     rpm assets of crates/obsbot4linux/Cargo.toml all put the helper at that path and the rule
#     at /usr/lib/udev/rules.d, so a renamed helper or a moved directory cannot leave the rule
#     pointing at nothing (udev only logs that, and the controls silently never appear).
# Usage: scripts/check-udev-rule.sh [RULEFILE]    (default: packaging/udev/70-obsbot4linux-v4l2.rules)
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
rule=${1:-$root/packaging/udev/70-obsbot4linux-v4l2.rules}
fail() {
	echo "check-udev-rule: $*" >&2
	exit 1
}

# 1
udevadm verify "$rule" || fail "udevadm verify rejects $rule"

# 2
active=$(grep -vE '^[[:space:]]*(#|$)' "$rule")
[ "$(printf '%s\n' "$active" | wc -l)" -eq 1 ] || fail "expected exactly one rule line"
for key in 'ACTION=="add"' 'SUBSYSTEM=="video4linux"' 'ATTR{index}=="0"' 'ATTRS{idVendor}=="3564"'; do
	case $active in
	*"$key"*) ;;
	*) fail "the rule lacks $key" ;;
	esac
done
prog=$(printf '%s\n' "$active" | sed -n 's/.*RUN+="\([^ "]*\) \$devnode"$/\1/p')
[ -n "$prog" ] || fail 'the rule does not end in RUN+="<helper> $devnode"'
[ "$(basename "$prog")" = obsbot4linux-v4l2map ] || fail "the rule runs $prog, not the helper"

# 3
dir=$(dirname "$prog")
[ "$dir" = /usr/lib/obsbot4linux ] || fail "helper directory is $dir, packages use /usr/lib/obsbot4linux"
name=$(basename "$rule")
meta=$root/crates/obsbot4linux/Cargo.toml
grep -q 'obsbot4linux-v4l2map -t "\$pkgdir/usr/lib/obsbot4linux"' "$root/packaging/arch/PKGBUILD" || fail "PKGBUILD does not install the helper to $dir"
grep -q "packaging/udev/$name.* \"\$pkgdir/usr/lib/udev/rules.d\"" "$root/packaging/arch/PKGBUILD" || fail "PKGBUILD does not install $name to /usr/lib/udev/rules.d"
grep -q "\"usr/lib/obsbot4linux/\"" "$meta" || fail "the deb assets do not install the helper to $dir"
grep -q "packaging/udev/$name\", \"usr/lib/udev/rules.d/\"" "$meta" || fail "the deb assets do not install the rule"
grep -q "dest = \"$prog\"" "$meta" || fail "the rpm assets do not install the helper to $prog"
grep -q "dest = \"/usr/lib/udev/rules.d/$name\"" "$meta" || fail "the rpm assets do not install the rule"
echo "check-udev-rule: ok ($name runs $prog)"
