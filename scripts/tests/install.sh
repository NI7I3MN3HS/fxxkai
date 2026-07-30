#!/bin/sh

set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPOSITORY_ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)
BOOTSTRAP=$REPOSITORY_ROOT/scripts/install.sh
TEST_ROOT=$(mktemp -d "${TMPDIR:-/tmp}/fxxkai-bootstrap-tests.XXXXXX")
CASE_NUMBER=0
PASSED=0
ACTUAL_HASH=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa

cleanup() {
    rm -rf "$TEST_ROOT"
}

trap cleanup 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
    printf 'not ok - %s\n' "$1" >&2
    exit 1
}

pass() {
    PASSED=$((PASSED + 1))
    printf 'ok %s - %s\n' "$PASSED" "$1"
}

assert_contains() {
    _needle=$1
    _file=$2
    _description=$3
    if ! grep -F -- "$_needle" "$_file" >/dev/null 2>&1; then
        printf '%s\n' "--- $_file" >&2
        sed -n '1,200p' "$_file" >&2
        fail "$_description"
    fi
}

assert_not_exists() {
    if [ -e "$1" ] || [ -L "$1" ]; then
        fail "$2"
    fi
}

assert_temp_clean() {
    for _path in "$CASE_TMP"/fxxkai-install.*; do
        if [ -e "$_path" ] || [ -L "$_path" ]; then
            fail "bootstrap temporary directory was not removed: $_path"
        fi
    done
}

link_required_tool() {
    _tool_path=$(command -v "$1") || fail "required test utility is missing: $1"
    ln -s "$_tool_path" "$CASE_BIN/$1"
}

write_binary_fixture() {
    _version=$1
    cat > "$CASE_BINARY" <<EOF
#!/bin/sh
set -eu
if [ "\${1:-}" != "--version" ]; then
    exit 2
fi
printf '%s\n' "fxxkai $_version"
EOF
    chmod 0755 "$CASE_BINARY"
}

setup_case() {
    CASE_NUMBER=$((CASE_NUMBER + 1))
    CASE_DIR=$TEST_ROOT/case-$CASE_NUMBER
    CASE_BIN=$CASE_DIR/bin
    CASE_HOME=$CASE_DIR/home
    CASE_TMP=$CASE_DIR/tmp
    CASE_INSTALL_DIR=$CASE_DIR/install-dir-with-spaces
    CASE_OUTPUT=$CASE_DIR/output
    CASE_URL_LOG=$CASE_DIR/url
    CASE_CURL_LOG=$CASE_DIR/curl-args
    CASE_INSTALLER_LOG=$CASE_DIR/installer
    CASE_VERIFIER_LOG=$CASE_DIR/verifier
    CASE_INSTALLER=$CASE_DIR/generated-installer.sh
    CASE_BINARY=$CASE_DIR/fxxkai-fixture
    CASE_PAYLOAD=$CASE_DIR/archive-fixture
    CASE_PROFILE=$CASE_HOME/.profile

    mkdir -p "$CASE_BIN" "$CASE_HOME" "$CASE_TMP"
    printf '%s\n' "user-owned startup bytes" > "$CASE_PROFILE"
    printf '%s\n' "--output $CASE_DIR/curlrc-owned-output" > "$CASE_HOME/.curlrc"
    cp "$CASE_PROFILE" "$CASE_PROFILE.before"
    printf '%s\n' "archive bytes" > "$CASE_PAYLOAD"
    write_binary_fixture "0.1.0"

    for _tool in sh mktemp rm mkdir chmod cat cp mv sed; do
        link_required_tool "$_tool"
    done

    cat > "$CASE_BIN/curl" <<'EOF'
#!/bin/sh
set -eu

_output=
_url=
printf '%s\n' "CALL" >> "$FXXKAI_TEST_CURL_LOG"
while [ "$#" -gt 0 ]; do
    printf '%s\n' "$1" >> "$FXXKAI_TEST_CURL_LOG"
    case "$1" in
        --output)
            [ "$#" -ge 2 ] || exit 64
            _output=$2
            printf '%s\n' "$2" >> "$FXXKAI_TEST_CURL_LOG"
            shift 2
            ;;
        --disable)
            shift
            ;;
        --proto|--proto-redir)
            [ "$#" -ge 2 ] || exit 64
            printf '%s\n' "$2" >> "$FXXKAI_TEST_CURL_LOG"
            shift 2
            ;;
        --tlsv1.2|--location|--fail|--silent|--show-error)
            shift
            ;;
        https://*)
            _url=$1
            shift
            ;;
        *)
            exit 64
            ;;
    esac
done

[ -n "$_output" ] || exit 64
[ -n "$_url" ] || exit 64
printf '%s\n' "$_url" >> "$FXXKAI_TEST_URL_LOG"

if [ "${FXXKAI_TEST_CURL_FAIL:-0}" = "1" ]; then
    printf '%s\n' "partial download" > "$_output"
    exit 22
fi

cp "$FXXKAI_TEST_INSTALLER" "$_output"
EOF
    chmod 0755 "$CASE_BIN/curl"

    cat > "$CASE_INSTALLER" <<'EOF'
#!/bin/sh
set -eu

{
    printf 'FXXKAI_INSTALL_DIR=%s\n' "${FXXKAI_INSTALL_DIR:-}"
    printf 'FXXKAI_NO_MODIFY_PATH=%s\n' "${FXXKAI_NO_MODIFY_PATH:-}"
    printf 'INSTALLER_NO_MODIFY_PATH=%s\n' "${INSTALLER_NO_MODIFY_PATH:-}"
    printf 'target=%s\n' "${FXXKAI_TEST_TARGET:-}"
} > "$FXXKAI_TEST_INSTALLER_LOG"

[ "${FXXKAI_NO_MODIFY_PATH:-}" = "1" ] || exit 65
[ "${INSTALLER_NO_MODIFY_PATH:-}" = "1" ] || exit 65
[ -n "${FXXKAI_INSTALL_DIR:-}" ] || exit 65

case "${FXXKAI_TEST_TARGET:-}" in
    x86_64-apple-darwin|aarch64-apple-darwin|x86_64-unknown-linux-musl|aarch64-unknown-linux-musl)
        ;;
    *)
        exit 65
        ;;
esac

if [ "${FXXKAI_TEST_INSTALLER_FAIL:-0}" = "1" ]; then
    exit 23
fi

mkdir -p "$FXXKAI_INSTALL_DIR"
curl --output "$FXXKAI_INSTALL_DIR/.archive-download" https://example.invalid/archive
rm "$FXXKAI_INSTALL_DIR/.archive-download"

_checksum_output=$(sha256sum -b "$FXXKAI_TEST_PAYLOAD")
set -- $_checksum_output
[ "$#" -ge 1 ] || exit 66
if [ "$1" != "$FXXKAI_TEST_EXPECTED_HASH" ]; then
    printf '%s\n' "checksum mismatch" >&2
    exit 66
fi

cp "$FXXKAI_TEST_BINARY" "$FXXKAI_INSTALL_DIR/.fxxkai.tmp"
chmod 0755 "$FXXKAI_INSTALL_DIR/.fxxkai.tmp"
mv "$FXXKAI_INSTALL_DIR/.fxxkai.tmp" "$FXXKAI_INSTALL_DIR/fxxkai"
EOF
    chmod 0755 "$CASE_INSTALLER"

    TEST_VERSION=
    TEST_LANGUAGE=en
    TEST_EXPECTED_HASH=$ACTUAL_HASH
    TEST_CURL_FAIL=0
    TEST_INSTALLER_FAIL=0
    TEST_TARGET=aarch64-apple-darwin
}

add_sha256sum_fixture() {
    cat > "$CASE_BIN/sha256sum" <<'EOF'
#!/bin/sh
set -eu
[ "$#" -eq 2 ] || exit 64
[ "$1" = "-b" ] || exit 64
printf '%s\n' "-b $2" > "$FXXKAI_TEST_VERIFIER_LOG"
printf '%s  %s\n' "$FXXKAI_TEST_ACTUAL_HASH" "$2"
EOF
    chmod 0755 "$CASE_BIN/sha256sum"
}

add_shasum_fixture() {
    cat > "$CASE_BIN/shasum" <<'EOF'
#!/bin/sh
set -eu
[ "$#" -eq 3 ] || exit 64
[ "$1" = "-a" ] || exit 64
[ "$2" = "256" ] || exit 64
printf '%s\n' "-a 256 $3" > "$FXXKAI_TEST_VERIFIER_LOG"
printf '%s  %s\n' "$FXXKAI_TEST_ACTUAL_HASH" "$3"
EOF
    chmod 0755 "$CASE_BIN/shasum"
}

run_bootstrap() {
    (
        PATH=$CASE_BIN
        HOME=$CASE_HOME
        TMPDIR=$CASE_TMP
        FXXKAI_INSTALL_DIR=$CASE_INSTALL_DIR
        FXXKAI_LANG=$TEST_LANGUAGE
        FXXKAI_TEST_ACTUAL_HASH=$ACTUAL_HASH
        FXXKAI_TEST_BINARY=$CASE_BINARY
        FXXKAI_TEST_CURL_FAIL=$TEST_CURL_FAIL
        FXXKAI_TEST_CURL_LOG=$CASE_CURL_LOG
        FXXKAI_TEST_EXPECTED_HASH=$TEST_EXPECTED_HASH
        FXXKAI_TEST_INSTALLER=$CASE_INSTALLER
        FXXKAI_TEST_INSTALLER_FAIL=$TEST_INSTALLER_FAIL
        FXXKAI_TEST_INSTALLER_LOG=$CASE_INSTALLER_LOG
        FXXKAI_TEST_PAYLOAD=$CASE_PAYLOAD
        FXXKAI_TEST_TARGET=$TEST_TARGET
        FXXKAI_TEST_URL_LOG=$CASE_URL_LOG
        FXXKAI_TEST_VERIFIER_LOG=$CASE_VERIFIER_LOG
        export PATH HOME TMPDIR FXXKAI_INSTALL_DIR FXXKAI_LANG
        export FXXKAI_TEST_ACTUAL_HASH FXXKAI_TEST_BINARY
        export FXXKAI_TEST_CURL_FAIL FXXKAI_TEST_CURL_LOG
        export FXXKAI_TEST_EXPECTED_HASH FXXKAI_TEST_INSTALLER
        export FXXKAI_TEST_INSTALLER_FAIL FXXKAI_TEST_INSTALLER_LOG
        export FXXKAI_TEST_PAYLOAD FXXKAI_TEST_TARGET
        export FXXKAI_TEST_URL_LOG FXXKAI_TEST_VERIFIER_LOG
        if [ -n "$TEST_VERSION" ]; then
            FXXKAI_VERSION=$TEST_VERSION
            export FXXKAI_VERSION
        else
            unset FXXKAI_VERSION
        fi
        sh "$BOOTSTRAP"
    ) > "$CASE_OUTPUT" 2>&1
}

assert_installed_version() {
    _expected=$1
    _actual=$("$CASE_INSTALL_DIR/fxxkai" --version)
    if [ "$_actual" != "fxxkai $_expected" ]; then
        fail "installed fixture version mismatch: $_actual"
    fi
}

assert_unchanged_profile() {
    if ! cmp "$CASE_PROFILE.before" "$CASE_PROFILE"; then
        fail "bootstrap modified a shell startup file"
    fi
}

assert_every_curl_call_disables_config() {
    _calls=$(grep -c '^CALL$' "$CASE_CURL_LOG")
    [ "$_calls" -eq 2 ] || fail "expected bootstrap and generated-installer curl calls"
    if ! awk '
        /^CALL$/ {
            if (getline <= 0 || $0 != "--disable") {
                exit 1
            }
        }
    ' "$CASE_CURL_LOG"
    then
        fail "a curl call could load the user-owned .curlrc"
    fi
    assert_not_exists "$CASE_DIR/curlrc-owned-output" "a curl call loaded the user-owned .curlrc"
}

test_invalid_install_directories() {
    for _invalid in relative /tmp/../escape '/tmp/unsafe&receipt' '/tmp/unsafe,receipt'; do
        setup_case
        add_sha256sum_fixture
        CASE_INSTALL_DIR=$_invalid
        if run_bootstrap; then
            fail "unsafe installation directory was accepted: $_invalid"
        fi
        assert_not_exists "$CASE_URL_LOG" "unsafe installation directory reached curl: $_invalid"
        assert_temp_clean
    done
    pass "unsafe or receipt-ambiguous installation directories fail before download"
}

test_invalid_versions() {
    for _invalid in 1.2.3 v1.2 v1.2.3-rc.1 v01.2.3 v1.02.3 v1.2.03 v1.2.3.4; do
        setup_case
        TEST_VERSION=$_invalid
        if run_bootstrap; then
            fail "invalid version was accepted: $_invalid"
        fi
        assert_not_exists "$CASE_URL_LOG" "invalid version reached curl: $_invalid"
        assert_not_exists "$CASE_INSTALL_DIR/fxxkai" "invalid version installed a binary: $_invalid"
        assert_temp_clean
    done
    pass "invalid and prerelease version overrides fail before download"
}

test_latest_sha256sum_install_and_update() {
    setup_case
    add_sha256sum_fixture
    if ! run_bootstrap; then
        sed -n '1,200p' "$CASE_OUTPUT" >&2
        fail "latest stable install failed"
    fi
    assert_contains "https://github.com/NI7I3MN3HS/fxxkai/releases/latest/download/fxxkai-installer.sh" "$CASE_URL_LOG" "latest installer URL mismatch"
    _first_curl_log_line=$(sed -n '1p' "$CASE_CURL_LOG")
    [ "$_first_curl_log_line" = "CALL" ] || fail "curl call log is malformed"
    assert_every_curl_call_disables_config
    assert_contains "--proto" "$CASE_CURL_LOG" "curl protocol restriction missing"
    assert_contains "=https" "$CASE_CURL_LOG" "curl HTTPS-only value missing"
    assert_contains "--proto-redir" "$CASE_CURL_LOG" "curl redirect protocol restriction missing"
    assert_contains "--tlsv1.2" "$CASE_CURL_LOG" "curl TLS floor missing"
    assert_contains "FXXKAI_NO_MODIFY_PATH=1" "$CASE_INSTALLER_LOG" "app no-PATH flag missing"
    assert_contains "INSTALLER_NO_MODIFY_PATH=1" "$CASE_INSTALLER_LOG" "generic no-PATH flag missing"
    assert_contains "Installed version: fxxkai 0.1.0" "$CASE_OUTPUT" "English success output missing version"
    assert_contains "fxxkai uninstall --keep-config" "$CASE_OUTPUT" "English keep-config guidance missing"
    assert_installed_version "0.1.0"
    assert_unchanged_profile
    assert_temp_clean

    write_binary_fixture "0.2.0"
    if ! run_bootstrap; then
        fail "rerun update failed"
    fi
    assert_installed_version "0.2.0"
    assert_temp_clean
    pass "latest SHA-256 install disables .curlrc and reruns atomically as an update"
}

test_exact_version() {
    setup_case
    add_sha256sum_fixture
    TEST_VERSION=v0.1.0
    if ! run_bootstrap; then
        fail "exact-version install failed"
    fi
    assert_contains "https://github.com/NI7I3MN3HS/fxxkai/releases/download/v0.1.0/fxxkai-installer.sh" "$CASE_URL_LOG" "exact-version installer URL mismatch"
    assert_installed_version "0.1.0"
    assert_temp_clean
    pass "exact stable version selects the versioned installer"
}

test_shasum_compatibility() {
    setup_case
    add_shasum_fixture
    TEST_LANGUAGE=zh-CN
    if ! run_bootstrap; then
        sed -n '1,200p' "$CASE_OUTPUT" >&2
        fail "shasum compatibility install failed"
    fi
    assert_contains "-a 256 $CASE_PAYLOAD" "$CASE_VERIFIER_LOG" "compatibility shim did not call shasum -a 256"
    assert_contains "安装版本：fxxkai 0.1.0" "$CASE_OUTPUT" "Chinese success output missing version"
    assert_contains "完整卸载：" "$CASE_OUTPUT" "Chinese uninstall guidance missing"
    assert_installed_version "0.1.0"
    assert_temp_clean
    pass "macOS shasum compatibility enforces SHA-256 and localizes output"
}

test_missing_verifier() {
    setup_case
    if run_bootstrap; then
        fail "install succeeded without a checksum verifier"
    fi
    assert_contains "sha256sum or shasum is required" "$CASE_OUTPUT" "missing-verifier error is not actionable"
    assert_not_exists "$CASE_URL_LOG" "missing verifier reached curl"
    assert_not_exists "$CASE_INSTALL_DIR/fxxkai" "missing verifier installed a binary"
    assert_temp_clean
    pass "missing checksum verifier fails before download"
}

test_checksum_mismatch() {
    setup_case
    add_sha256sum_fixture
    TEST_EXPECTED_HASH=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
    if run_bootstrap; then
        fail "checksum mismatch was accepted"
    fi
    assert_contains "checksum mismatch" "$CASE_OUTPUT" "checksum mismatch detail missing"
    assert_not_exists "$CASE_INSTALL_DIR/fxxkai" "checksum mismatch installed a binary"
    assert_temp_clean
    pass "checksum mismatch fails without a partial executable"
}

test_interrupted_update_preserves_existing_binary() {
    setup_case
    add_sha256sum_fixture
    if ! run_bootstrap; then
        fail "initial install for interrupted-update test failed"
    fi
    write_binary_fixture "0.2.0"
    TEST_CURL_FAIL=1
    if run_bootstrap; then
        fail "interrupted download was accepted"
    fi
    assert_installed_version "0.1.0"
    assert_contains "existing installation was not changed" "$CASE_OUTPUT" "interrupted-download guidance missing"
    assert_temp_clean
    pass "interrupted update preserves the existing executable"
}

test_generated_installer_failure() {
    setup_case
    add_sha256sum_fixture
    TEST_INSTALLER_FAIL=1
    if run_bootstrap; then
        fail "generated installer failure was ignored"
    fi
    assert_contains "installation failed" "$CASE_OUTPUT" "installer failure guidance missing"
    assert_not_exists "$CASE_INSTALL_DIR/fxxkai" "failed generated installer left an executable"
    assert_temp_clean
    pass "generated installer failure propagates and cleans temporary files"
}

test_supported_target_delegation() {
    for _target in \
        x86_64-apple-darwin \
        aarch64-apple-darwin \
        x86_64-unknown-linux-musl \
        aarch64-unknown-linux-musl
    do
        setup_case
        add_sha256sum_fixture
        TEST_TARGET=$_target
        if ! run_bootstrap; then
            fail "delegated target fixture failed: $_target"
        fi
        assert_contains "target=$_target" "$CASE_INSTALLER_LOG" "target was not delegated to generated installer: $_target"
        assert_installed_version "0.1.0"
        assert_temp_clean
    done
    pass "all four supported targets delegate installation to the generated installer"
}

printf '%s\n' "1..10"
test_invalid_install_directories
test_invalid_versions
test_latest_sha256sum_install_and_update
test_exact_version
test_shasum_compatibility
test_missing_verifier
test_checksum_mismatch
test_interrupted_update_preserves_existing_binary
test_generated_installer_failure
test_supported_target_delegation
