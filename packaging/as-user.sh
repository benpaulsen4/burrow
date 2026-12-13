#!/bin/sh
# Usage: as-user.sh UID GID COMMAND...
# Runs COMMAND as UID:GID, from a container that started as root. dbus-daemon
# refuses to start for a uid with no passwd entry, and `docker run --user`
# gives it none, so the entries are added first.
set -eu
uid=$1 gid=$2
shift 2
getent group "$gid" > /dev/null || echo "burrow:x:$gid:" >> /etc/group
getent passwd "$uid" > /dev/null || echo "burrow:x:$uid:$gid::/src/build/home:/bin/sh" >> /etc/passwd
exec setpriv --reuid "$uid" --regid "$gid" --init-groups "$@"
