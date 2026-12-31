# shellcheck shell=bash
# Sourced, not run: how the build scripts wait for their turn on this Mac (script/build_slot.py, docs/build-slots.md).
# OPENARC_BUILD_SLOT=0 starts at once. A Linux computer takes slots only as a build host, which script/android_host.sh
# tells it with OPENARC_BUILD_SLOT=1.

openarc_build_slots_on() {
  [[ "${OPENARC_BUILD_SLOT:-}" == 1 || ( -z "${OPENARC_BUILD_SLOT:-}" && "$(uname)" == Darwin ) ]]
}

# Whether this script already runs inside a slot whose holder lives.
openarc_in_build_slot() {
  [[ " ${MAC_SLOT_HELD:-} " =~ \ build:([0-9]+)\  ]] && kill -0 "${BASH_REMATCH[1]}" 2>/dev/null
}

# Runs one program in a slot.
openarc_with_build_slot() {
  if ! openarc_build_slots_on || openarc_in_build_slot; then
    "$@"
  else
    python3 "$ROOT_DIR/script/build_slot.py" -- "$@"
  fi
}

# Starts the script $1 again in a slot with the rest of the arguments; returns when it is in one. Call it before the
# script takes a lock of its checkout: whoever has a slot may wait for the lock, and the other way round both would stay.
openarc_take_build_slot() {
  if openarc_build_slots_on && ! openarc_in_build_slot; then
    exec python3 "$ROOT_DIR/script/build_slot.py" -- "$@"
  fi
}
