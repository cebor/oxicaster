#!/usr/bin/env bash
# Prints the notes of the release <tag>: what the message of the tag says, then
# the commits with a Changelog trailer since the release before it.
set -euo pipefail

tag=$1
git tag -l --format='%(contents:body)' "$tag"

# The first release has nothing to compare with.
if previous=$(git describe --tags --abbrev=0 --match 'v*' "$tag^" 2>/dev/null); then
    for kind in added changed deprecated removed fixed security performance; do
        entries=$(git log --reverse \
            --format='%(trailers:key=Changelog,valueonly,separator=%x2C)%x09- %s (%h)' \
            "$previous..$tag" | sed -n "s/^$kind\t//p")
        if [[ $entries ]]; then
            printf '\n### %s\n\n%s\n' "${kind^}" "$entries"
        fi
    done
fi

cat <<EOF

### Verify a download

\`\`\`sh
curl -LO https://raw.githubusercontent.com/cebor/oxicaster/$tag/packaging/release-key.asc
gpg --import release-key.asc
gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum --check --ignore-missing SHA256SUMS
\`\`\`

Each file also has a signature of its own (\`.asc\`) and a proof that it was
built by GitHub from this tag: \`gh attestation verify FILE --repo cebor/oxicaster\`.
EOF
