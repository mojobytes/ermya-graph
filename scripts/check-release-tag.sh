#!/usr/bin/env bash
set -euo pipefail

tag_ref="refs/tags/${1:?release tag required}"
release_commit="${2:?release commit required}"
# Prefer the peeled commit for an annotated tag.
tag_commit="$(git ls-remote --exit-code origin "${tag_ref}" "${tag_ref}^{}" |
    awk -v ref="${tag_ref}" '$2 == ref { direct = $1 } $2 == ref "^{}" { peeled = $1 } END { print peeled ? peeled : direct }')"
if [[ "${tag_commit}" != "${release_commit}" ]]; then
    echo "The release tag no longer identifies the commit verified by this run." >&2
    exit 1
fi
