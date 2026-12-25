#!/bin/sh
# check-thread-slots.sh BINARY: its thread-locals start with the filler of
# rust/piirit-app/src/thread_slots.rs (1008 zero bytes, then a mark), right
# after glibc's two words. Link order decides, so built binary is asked: test, and
# spec for the phone's.
set -eu

binary=$1
want="$(printf '%02016d' 0)$(printf 'piirit-tls-start' | od -An -v -tx1 | tr -d ' \n')"

# Offset in file, alignment.
# shellcheck disable=SC2046
set -- $(readelf -lW "$binary" |
    sed -n 's/^ *TLS  *\(0x[0-9a-f]*\) .* \(0x[0-9a-f]*\)$/\1 \2/p')
if [ $# -ne 2 ]; then
    echo "check-thread-slots: FAIL readelf shows no thread-locals in $binary" >&2
    exit 1
fi
if [ $(($2)) -gt 16 ]; then
    echo "check-thread-slots: FAIL alignment $2 leaves a gap for libraries' thread-locals" >&2
    exit 1
fi
got=$(dd if="$binary" bs=1 skip=$(($1)) count=1024 2>/dev/null | od -An -v -tx1 | tr -d ' \n')
if [ "$got" != "$want" ]; then
    echo "check-thread-slots: FAIL filler is not first: Android's libraries overwrite what is" >&2
    exit 1
fi
echo "check-thread-slots: ok"
