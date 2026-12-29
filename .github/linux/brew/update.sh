#!/usr/bin/env bash
# The release job passes the HOMEBREW_TAP_TOKEN secret as GH_TOKEN.
set -euo pipefail
tap=M-Kalanithi-14/homebrew-butler
repo="repos/$tap"
if [[ -z ${GH_TOKEN:-} ]]; then
    echo 'Skipped Homebrew tap PR: HOMEBREW_TAP_TOKEN is not set.'
    exit 0
fi

# Only a 404 means an optional repository, branch or file is absent.
lookup() {
    local result
    if result=$(gh api "$@" 2>&1); then
        printf '%s\n' "$result"
    elif [[ $result != *'(HTTP 404)'* ]]; then
        printf '%s\n' "$result" >&2
        return 1
    fi
}

base=$(lookup "$repo" --jq .default_branch)
if [[ -z $base ]]; then
    echo "Skipped Homebrew tap PR: $tap was not found or is inaccessible."
    exit 0
fi

release=${1:?directory of signed release assets}
if [[ ! ${GITHUB_REF_NAME:-} =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]]; then
    echo 'Expected a Butler release tag (vX.Y.Z).' >&2
    exit 1
fi
version=${BASH_REMATCH[1]}
archive="$release/butler-$version-linux-x64.tar.gz"
if [[ ! -f $archive || ! -s $archive || -L $archive ]]; then
    echo "Missing or invalid release archive: $archive" >&2
    exit 1
fi
sha=$(sha256sum < "$archive" | cut -d' ' -f1)
formula=$(sed "s/REPLACE_WITH_VERSION/$version/g; s/REPLACE_WITH_SHA256/$sha/g" "$(dirname "$0")/butler.rb")
blob=$(printf '%s\n' "$formula" | git hash-object --stdin)
file="$repo/contents/Formula/butler.rb"
branch="update-butler-$version"
[[ $branch != "$base" ]] || { echo 'Refusing to update the default branch.' >&2; exit 1; }

# A retry may find the update already merged, pushed or awaiting review.
current=$(lookup "$file" -X GET -f "ref=$base" --jq .sha)
if [[ $current == "$blob" ]]; then
    echo "$tap already contains the formula for Butler $version."
    exit 0
fi
head=$(lookup "$repo/git/ref/heads/$branch" --jq .object.sha)
if [[ -z $head ]]; then
    start=$(gh api "$repo/git/ref/heads/$base" --jq .object.sha)
    gh api "$repo/git/refs" -f "ref=refs/heads/$branch" -f "sha=$start" --silent
else
    current=$(lookup "$file" -X GET -f "ref=$branch" --jq .sha)
fi
if [[ $current != "$blob" ]]; then
    args=()
    if [[ -n $current ]]; then args+=(-f "sha=$current"); fi
    content=$(printf '%s\n' "$formula" | base64 -w0)
    gh api "$file" -X PUT -f "branch=$branch" -f "message=butler $version" \
        -f "content=$content" "${args[@]}" --silent
fi

pr=$(gh api "$repo/pulls" -X GET -f "head=${tap%/*}:$branch" -f "base=$base" --jq '.[0].html_url // empty')
if [[ -n $pr ]]; then
    echo "Homebrew tap PR: $pr"
else
    gh pr create --repo "$tap" --base "$base" --head "$branch" --title "butler $version" \
        --body "Update the Linux x86_64 formula from https://github.com/M-Kalanithi-14/butler/releases/tag/$GITHUB_REF_NAME. Archive SHA-256: $sha"
fi
