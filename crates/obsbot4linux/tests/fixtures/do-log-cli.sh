#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The command line of the check-model tests that need to know what the camera showed at the
# moment of each `do`: before it runs one, it appends a line to $DO_LOG_FILE with the
# arguments and the state the camera had (`status --json`), then runs the real command line
# ($DO_LOG_REAL_CLI) with the same arguments.
set -u
if [ "${1:-}" = "do" ]; then
	state=$("$DO_LOG_REAL_CLI" status --json --device "$DO_LOG_DEVICE" 2>/dev/null | jq -c .state)
	jq -cn --arg args "$*" --argjson state "${state:-null}" '{args: $args, state: $state}' >>"$DO_LOG_FILE"
fi
exec "$DO_LOG_REAL_CLI" "$@"
