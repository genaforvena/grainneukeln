#!/bin/sh
# Keep the rolling GitHub release `latest` at the newest commit on master whose Rust CI passed.
# This moves the tag `latest`; .github/workflows/rust-release.yml builds it, uploads the archives and
# only then writes "Commit: <sha>" into the release notes, which is what counts as released.
# One line out, the `release` signal. Exit 0 current or building, 2 RED (the build failed, or master has
# been ahead of the release for more than GK_RELEASE_MAX_LAG seconds), 3 UNKNOWN (GitHub not answering).
set -u
repo=$(cd "$(dirname "$0")/.." && pwd)
max=${GK_RELEASE_MAX_LAG:-21600}
unknown() { echo "release UNKNOWN: $*"; exit 3; }
command -v gh >/dev/null 2>&1 || unknown "gh missing"
url=$(git -C "$repo" remote get-url origin) || unknown "no origin"
slug=$(echo "$url" | sed 's#.*github.com[:/]##; s#\.git$##')
head=$(git -C "$repo" ls-remote origin refs/heads/master | cut -f1)
history=$(git -C "$repo" log --format=%H "${head:-none}" 2>/dev/null) || unknown "cannot read origin's master"
green=$(gh run list -R "$slug" --workflow rust.yml --branch master --limit 100 --json headSha,conclusion \
	-q '.[] | select(.conclusion == "success") | .headSha') || unknown "cannot ask GitHub for CI runs"
target=
for sha in $history; do
	if echo "$green" | grep -qx "$sha"; then
		target=$sha
		break
	fi
done
[ -n "$target" ] || unknown "no commit among the newest runs has a passing Rust run"
published=$(gh release view latest -R "$slug" --json body -q .body 2>/dev/null | tr -d '\r' |
	sed -n 's/^Commit: \([0-9a-f]\{40\}\)$/\1/p' | head -1)
tag=$(git -C "$repo" ls-remote origin refs/tags/latest | cut -f1)

# How long master has been ahead: the age of the oldest commit the release does not have. Before the
# first release names a commit, count from the tag.
since=${published:-$tag}
lag=0
if [ -n "$since" ]; then
	oldest=$(git -C "$repo" log --format=%ct "$since..$head" 2>/dev/null | tail -1)
	[ -n "$oldest" ] && lag=$(($(date +%s) - oldest))
fi
finish() {
	if [ "$lag" -gt "$max" ]; then
		echo "release RED: master has been ahead of the release for $((lag / 3600)) h; $*"
		exit 2
	fi
	echo "release $*"
	exit 0
}

[ "$published" = "$target" ] && finish "latest is $target"
builds=$(gh run list -R "$slug" --workflow rust-release.yml --branch latest --limit 20 --json headSha,status,conclusion \
	-q '.[] | "\(.headSha) \(.status) \(.conclusion)"') || unknown "cannot ask GitHub for release builds"
# A build under way is left to finish: moving the tag on every commit would never publish anything.
echo "$builds" | grep -q '^[0-9a-f]\{40\} \(queued\|in_progress\|waiting\|pending\|requested\) ' && finish "building"
conclusion=$(echo "$builds" | grep "^$target " | head -1 | cut -d' ' -f3)
if [ -n "$conclusion" ]; then
	echo "release RED: the build of $target ended '$conclusion' and the release does not name it"
	exit 2
fi
if [ "$tag" = "$target" ]; then
	gh workflow run rust-release.yml -R "$slug" --ref latest >/dev/null || unknown "cannot start the build of $target"
else
	git -C "$repo" push -q -f origin "$target:refs/tags/latest" || unknown "cannot move the tag latest"
fi
finish "building $target"
