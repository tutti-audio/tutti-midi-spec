#!/bin/bash
# tutti-midi1 needs no `alloc` without its `receiver` feature. A build cannot show it (a target
# with no std still has `alloc`), so each `extern crate alloc` in the crate's source must have
# `#[cfg(feature = "receiver")]` on the line above it. No dependencies beyond bash, find and awk.
#
#   check-midi1-alloc.sh            check (exit 1 on a finding)
set -u
cd "$(dirname "$0")/../.." || exit 2

found=$(find crates/tutti-midi1/src -name '*.rs' | LC_ALL=C sort | while IFS= read -r file; do
    awk -v file="$file" '
        /^[ \t]*(pub[ \t]+)?extern[ \t]+crate[ \t]+alloc([ \t;]|$)/ && above !~ /^[ \t]*#\[cfg\(feature = "receiver"\)\][ \t]*$/ {
            print file ":" FNR ": " $0
        }
        { above = $0 }
    ' "$file"
done)

if [ -n "$found" ]; then
    echo "midi1-alloc: \`extern crate alloc\` outside the receiver feature:"
    echo "$found"
    exit 1
fi
echo "midi1-alloc: ok"
