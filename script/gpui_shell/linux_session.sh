# Passed to setsid -f sh -c. Chromium replaces argv and can clear /proc/PID/environ.
# Save the session leader before exec, including its start time. Use the shell builtin, not a child reading /proc/self.
set -eu
IFS= read -r stat < /proc/self/stat
(umask 077; set -C; printf "%s\n%s\n" "$DISPLAY" "$stat" > "$HOME/openarc-desktop/.$OPENARC_TEST_RUN.leader")
exec "$@"
