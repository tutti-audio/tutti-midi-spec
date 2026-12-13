#!/bin/bash
# A public type that derives `Eq` also derives `Hash` (C-COMMON-TRAITS): a value that compares
# equal is a key. Checked over the non-test source of every crate, for `pub struct` and
# `pub enum` (a fieldless enum is the common case). A type that cannot hash is a row of
# .github/value-traits-allow.txt (`Type reason`). No dependencies beyond bash, find and awk.
#
#   check-value-traits.sh
set -u
cd "$(dirname "$0")/../.." || exit 2
allow=.github/value-traits-allow.txt

sites() {
    find crates -path '*/src/*' -name '*.rs' \
        -not -path '*/tests/*' -not -path '*/benches/*' -not -name 'tests.rs' -not -name 'test_*.rs' |
        LC_ALL=C sort | while IFS= read -r file; do
            awk -v file="$file" '
            function strip(s) { sub(/\/\/.*/, "", s); return s }
            # An inline test module is skipped to its closing brace.
            skip {
                depth += gsub(/\{/, "{") - gsub(/\}/, "}")
                if (depth <= 0) skip = 0
                next
            }
            /^[ \t]*#\[cfg\(test\)\]/ { pending = 1; next }
            pending {
                pending = 0
                if ($0 ~ /^[ \t]*(pub(\([a-z]+\))? )?mod [A-Za-z_0-9]+[ \t]*;/) next
                if ($0 ~ /^[ \t]*(pub(\([a-z]+\))? )?mod /) {
                    depth = gsub(/\{/, "{") - gsub(/\}/, "}")
                    skip = depth > 0
                    next
                }
            }
            {
                line = strip($0)
                if (line ~ /^[ \t]*#\[derive\(/ || indrv) {
                    if (!indrv) derive = ""
                    derive = derive " " line
                    indrv = line !~ /\)\]/
                    next
                }
                if (line ~ /^[ \t]*#\[/) next
                if (line ~ /^[ \t]*pub (struct|enum) [A-Za-z_0-9]+/) {
                    name = line
                    sub(/^[ \t]*pub (struct|enum) /, "", name)
                    sub(/[^A-Za-z_0-9].*/, "", name)
                    has_eq = derive ~ /(^|[^A-Za-z_])Eq([^A-Za-z_]|$)/
                    has_hash = derive ~ /(^|[^A-Za-z_])Hash([^A-Za-z_]|$)/
                    if (has_eq && !has_hash) print file ":" NR ":" name
                }
                derive = ""
            }' "$file"
        done
}

found=$(sites)
declare -A allowed
if [ -f "$allow" ]; then
    while read -r name reason; do
        case "$name" in '' | '#'*) continue ;; esac
        allowed[$name]=1
    done <"$allow"
fi

status=0
while IFS= read -r site; do
    [ -n "$site" ] || continue
    name=${site##*:}
    file=${site%%:*}
    # A hand-written `impl Hash for Type` counts.
    grep -Eq "Hash for $name([^A-Za-z0-9_]|\$)" "$file" && continue
    if [ -z "${allowed[$name]:-}" ]; then
        echo "public Eq type without Hash: $site"
        status=1
    fi
done <<<"$found"
for name in "${!allowed[@]}"; do
    if ! grep -q ":$name\$" <<<"$found"; then
        echo "$allow: $name is no longer a finding: delete its row"
        status=1
    fi
done
[ "$status" -eq 0 ] && echo "value-traits: ok"
exit "$status"
