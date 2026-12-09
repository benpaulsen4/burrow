#!/bin/sh
# Imports the repository's private signing key from the PRIVATE_KEY
# environment variable into GNUPGHOME, then checks it is the key whose
# public half is committed. Prints the key's fingerprint.
#
# Usage: PRIVATE_KEY=... GNUPGHOME=... import-key.sh PUBLIC_KEY_FILE
set -eu

mkdir -p -m 700 "$GNUPGHOME"
printf '%s\n' "$PRIVATE_KEY" | gpg --batch --quiet --import

key=$(gpg --list-secret-keys --with-colons | awk -F: '/^fpr/{print $10; exit}')
committed=$(gpg --show-keys --with-colons "$1" | awk -F: '/^fpr/{print $10; exit}')
if [ -z "$key" ] || [ "$key" != "$committed" ]; then
    echo "The private key does not match $1" >&2
    exit 1
fi
echo "$key"
