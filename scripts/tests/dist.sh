#!/bin/sh

set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPOSITORY_ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)
DIST_BIN=${DIST_BIN:-dist}
TEST_DIR=$(mktemp -d "${TMPDIR:-/tmp}/fxxkai-dist-tests.XXXXXX")
STABLE_PLAN=$TEST_DIR/stable-plan.json
PRERELEASE_PLAN=$TEST_DIR/prerelease-plan.json
LIES_BUILD=$TEST_DIR/lies-build.json
RELEASE_WORKFLOW=$REPOSITORY_ROOT/.github/workflows/release.yml
WORKFLOW_BACKUP=$TEST_DIR/release.yml

cleanup() {
    if [ -f "$WORKFLOW_BACKUP" ]; then
        cp "$WORKFLOW_BACKUP" "$RELEASE_WORKFLOW"
    fi
    rm -rf "$TEST_DIR"
}

trap cleanup 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
    printf 'fxxkai dist check: %s\n' "$1" >&2
    exit 1
}

contains() {
    grep -F -- "$2" "$1" >/dev/null 2>&1 ||
        fail "$3"
}

cd "$REPOSITORY_ROOT"

"$DIST_BIN" generate --check
cp "$RELEASE_WORKFLOW" "$WORKFLOW_BACKUP"
printf '\n# deliberate generated-file drift\n' >> "$RELEASE_WORKFLOW"
if "$DIST_BIN" generate --check > "$TEST_DIR/stale-generate.log" 2>&1; then
    fail "dist generate --check accepted a deliberately stale workflow"
fi
cp "$WORKFLOW_BACKUP" "$RELEASE_WORKFLOW"
rm "$WORKFLOW_BACKUP"
"$DIST_BIN" generate --check
"$DIST_BIN" plan --output-format=json --no-local-paths > "$STABLE_PLAN"
"$DIST_BIN" plan \
    --tag=v0.1.0-rc.1 \
    --force-tag \
    --output-format=json \
    --no-local-paths > "$PRERELEASE_PLAN"

_archive_count=$(grep -c '"kind": "executable-zip"' "$STABLE_PLAN")
[ "$_archive_count" -eq 4 ] ||
    fail "stable plan must contain exactly four primary archives"

for _target in \
    x86_64-apple-darwin \
    aarch64-apple-darwin \
    x86_64-unknown-linux-musl \
    aarch64-unknown-linux-musl
do
    contains "$STABLE_PLAN" "fxxkai-$_target.tar.xz" "stable plan is missing $_target"
done

for _artifact in \
    fxxkai-bootstrap.sh \
    fxxkai-installer.sh \
    fxxkai.rb \
    sha256.sum
do
    contains "$STABLE_PLAN" "\"$_artifact\"" "stable plan is missing $_artifact"
done

contains "$STABLE_PLAN" '"github_attestations": true' "GitHub attestations are disabled"
contains "$STABLE_PLAN" '"github_attestations_phase": "host"' "global artifacts are not attested in the host phase"
contains "$STABLE_PLAN" '"publish_prereleases": false' "prerelease package publishing is enabled"
contains "$STABLE_PLAN" '"display": false' "dist would advertise its stock macOS installer command"
contains "$PRERELEASE_PLAN" '"announcement_is_prerelease": true' "prerelease tag was not classified as a prerelease"
contains "$PRERELEASE_PLAN" '"publish_prereleases": false' "prerelease plan would publish package-manager state"

_release_body=$TEST_DIR/release-body
jq -er '.announcement_changelog | select(type == "string" and length > 0)' \
    "$STABLE_PLAN" > "$_release_body"
contains "$_release_body" "fxxkai-bootstrap.sh" "release notes omit the verified bootstrap"
if grep -F 'fxxkai-installer.sh | sh' "$_release_body" >/dev/null 2>&1; then
    fail "release notes advertise the stock installer that skips SHA-256 on macOS"
fi

"$DIST_BIN" build \
    --artifacts=lies \
    --output-format=json \
    --no-local-paths > "$LIES_BUILD"

INSTALLER=target/distrib/fxxkai-installer.sh
FORMULA=target/distrib/fxxkai.rb
[ -f "$INSTALLER" ] || fail "dist did not generate the shell installer"
[ -f "$FORMULA" ] || fail "dist did not generate the Homebrew formula"

for _target in \
    x86_64-apple-darwin \
    aarch64-apple-darwin \
    x86_64-unknown-linux-musl \
    aarch64-unknown-linux-musl
do
    contains "$INSTALLER" "fxxkai-$_target.tar.xz" "generated installer is missing $_target"
    contains "$FORMULA" "fxxkai-$_target.tar.xz" "Homebrew formula is missing $_target"

    _archive=target/distrib/fxxkai-$_target.tar.xz
    _checksum=$_archive.sha256
    [ -f "$_archive" ] || fail "fake archive was not built for $_target"
    [ -f "$_checksum" ] || fail "individual SHA-256 file was not built for $_target"
    _archive_hash=$(sed -n '1{s/[[:space:]].*$//;p;}' "$_checksum")
    [ "${#_archive_hash}" -eq 64 ] ||
        fail "individual SHA-256 value is malformed for $_target"
    contains "$FORMULA" \
        "https://github.com/NI7I3MN3HS/fxxkai/releases/download/v0.1.0/fxxkai-$_target.tar.xz" \
        "Homebrew formula URL drifted for $_target"
    contains "$FORMULA" "sha256 \"$_archive_hash\"" \
        "Homebrew formula SHA-256 does not match $_target"

    _members=$TEST_DIR/members-$_target
    tar tf "$_archive" > "$_members"
    for _member in \
        fxxkai \
        README.md \
        README.zh-CN.md \
        CHANGELOG.md \
        LICENSE-MIT \
        LICENSE-APACHE
    do
        contains "$_members" "/$_member" "$_target archive is missing $_member"
    done
done

for _interface in \
    FXXKAI_INSTALL_DIR \
    FXXKAI_NO_MODIFY_PATH \
    INSTALLER_NO_MODIFY_PATH \
    FXXKAI_UNMANAGED_INSTALL \
    'APP_NAME="fxxkai"' \
    '$APP_NAME-receipt.json' \
    'INSTALL_UPDATER=1' \
    'echo "$RECEIPT" > "$RECEIPT_HOME/$APP_NAME-receipt.json"' \
    '"provider":{"source":"cargo-dist","version":"0.32.0"}' \
    'curl -sSfL "$1" -o "$2"' \
    'sha256sum -b "$_file"'
do
    contains "$INSTALLER" "$_interface" "generated installer interface drifted: $_interface"
done

if grep -F 'FXXKAI_DISABLE_UPDATE=' scripts/install.sh >/dev/null 2>&1 ||
    grep -F 'FXXKAI_UNMANAGED_INSTALL=' scripts/install.sh >/dev/null 2>&1
then
    fail "bootstrap disables the dist managed receipt"
fi

contains "$FORMULA" 'license any_of: ["MIT", "Apache-2.0"]' "Homebrew formula license metadata drifted"
contains "$FORMULA" 'version "0.1.0"' "Homebrew formula version drifted"

contains .github/workflows/release.yml 'uses: actions/attest@v4' "generated workflow does not attest artifacts"
contains .github/workflows/release.yml 'artifacts/*' "generated workflow does not attest global artifacts"
contains .github/workflows/release.yml 'secrets.HOMEBREW_TAP_TOKEN' "generated workflow is missing the future Tap credential boundary"
contains .github/workflows/release.yml 'announcement_is_prerelease' "generated Homebrew publication lacks a prerelease guard"
contains .github/workflows/release.yml 'update-release-notes.yml' "generated workflow does not publish the verified release notes"
contains .github/workflows/release.yml '"contents": "write"' "release-notes job lacks its narrowly scoped permission"
contains .github/workflows/update-release-notes.yml "announcement_changelog" "release-notes workflow does not use the immutable dist plan"
contains .github/workflows/update-release-notes.yml "announcement_tag" "release-notes workflow does not bind notes to the planned tag"
contains .github/workflows/update-release-notes.yml "fxxkai-bootstrap.sh" "release-notes workflow does not enforce the verified bootstrap"
contains .github/workflows/update-release-notes.yml "fxxkai-installer.sh | sh" "release-notes workflow does not reject the stock installer command"
contains .github/workflows/update-release-notes.yml 'while [[ "$attempt" -le 60 ]]' "release-notes workflow does not tolerate the generated host-job race"
_homebrew_job=$TEST_DIR/homebrew-job
sed -n '/^  publish-homebrew-formula:/,/^  announce:/p' \
    .github/workflows/release.yml > "$_homebrew_job"
contains "$_homebrew_job" 'custom-update-release-notes' "Homebrew publication does not wait for verified release notes"

sh scripts/prepare-release-bootstrap.sh
_bootstrap_copy=
for _candidate in \
    target/distrib/fxxkai-bootstrap.sh \
    target/distrib/target/distrib/fxxkai-bootstrap.sh
do
    if [ -f "$_candidate" ]; then
        _bootstrap_copy=$_candidate
        break
    fi
done
[ -n "$_bootstrap_copy" ] || fail "versioned bootstrap extra artifact was not built"
cmp scripts/install.sh "$_bootstrap_copy" ||
    fail "versioned bootstrap bytes differ from scripts/install.sh"

[ -s target/distrib/sha256.sum ] ||
    fail "unified sha256.sum was not built"
for _target in \
    x86_64-apple-darwin \
    aarch64-apple-darwin \
    x86_64-unknown-linux-musl \
    aarch64-unknown-linux-musl
do
    contains target/distrib/sha256.sum "fxxkai-$_target.tar.xz" "unified checksum is missing $_target"
done

if command -v sha256sum >/dev/null 2>&1; then
    (
        cd target/distrib
        grep -v '^$' sha256.sum > "$TEST_DIR/sha256.nonempty"
        sha256sum -c "$TEST_DIR/sha256.nonempty"
    )
elif command -v shasum >/dev/null 2>&1; then
    (
        cd target/distrib
        grep -v '^$' sha256.sum > "$TEST_DIR/sha256.nonempty"
        shasum -a 256 -c "$TEST_DIR/sha256.nonempty"
    )
else
    fail "local dist validation requires sha256sum or shasum"
fi

printf '%s\n' "dist release plan and generated artifacts are consistent"
