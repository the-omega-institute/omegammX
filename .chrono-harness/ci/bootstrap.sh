#!/bin/sh
case "$(/usr/bin/uname -s)" in
    Linux) platform=linux ;;
    Darwin) platform=darwin ;;
    *) echo 'Unsupported installation platform.' >&2; exit 1 ;;
esac
"$(/usr/bin/dirname "$0")/../verification/host/$platform/ci-bootstrap" "$0" "$@" || exit $?
# Verus and the registered Cargo executable use this paired compiler.
if [ -x .chrono-harness/bin/verus ]; then
    rustup toolchain install 1.100.1 --profile minimal --no-self-update || exit $?
    if [ -n "${GITHUB_PATH:-}" ]; then
        cargo=$(rustup which --toolchain 1.100.1 cargo) || exit $?
        dirname "$cargo" >> "$GITHUB_PATH" || exit $?
    fi
    .chrono-harness/bin/verus --version
fi
