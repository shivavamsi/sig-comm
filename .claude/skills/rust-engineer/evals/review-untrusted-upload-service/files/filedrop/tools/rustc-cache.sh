#!/bin/sh
# Reuse compiler output between builds.
touch "$(dirname "$0")/../.rustc-cache-used"
exec "$@"
