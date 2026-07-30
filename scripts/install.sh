#!/bin/sh

# fxxkai's public bootstrap for the dist 0.32.0 shell installer.
#
# dist owns platform detection, archive selection, archive checksums, receipts,
# extraction, and atomic binary replacement. This wrapper closes dist's stock
# macOS checksum gap and deliberately leaves PATH and shell startup files alone.

set -eu

REPOSITORY="NI7I3MN3HS/fxxkai"
BOOTSTRAP_URL="https://github.com/$REPOSITORY/releases/latest/download/fxxkai-bootstrap.sh"
INSTALLER_NAME="fxxkai-installer.sh"
TEMP_DIR=

resolve_language() {
    _preference=${FXXKAI_LANG:-}
    case "$_preference" in
        ""|auto)
            _preference=${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}
            ;;
    esac

    case "$_preference" in
        zh|zh-*|zh_*|zh.*)
            printf '%s\n' "zh-CN"
            ;;
        *)
            printf '%s\n' "en"
            ;;
    esac
}

LANGUAGE=$(resolve_language)

fail() {
    printf 'fxxkai: %s\n' "$1" >&2
    exit 1
}

is_semver_number() {
    case "$1" in
        ""|*[!0-9]*)
            return 1
            ;;
        0)
            return 0
            ;;
        0*)
            return 1
            ;;
        *)
            return 0
            ;;
    esac
}

is_stable_version() {
    case "$1" in
        v*)
            _version=${1#v}
            ;;
        *)
            return 1
            ;;
    esac

    case "$_version" in
        ""|*[!0-9.]*)
            return 1
            ;;
    esac

    _old_ifs=$IFS
    IFS=.
    # The character check above prevents pathname expansion here.
    set -- $_version
    IFS=$_old_ifs

    [ "$#" -eq 3 ] &&
        is_semver_number "$1" &&
        is_semver_number "$2" &&
        is_semver_number "$3"
}

cleanup() {
    if [ -n "$TEMP_DIR" ] && [ -d "$TEMP_DIR" ]; then
        rm -rf "$TEMP_DIR"
    fi
}

shell_quote() {
    printf "'"
    printf '%s' "$1" | sed "s/'/'\\\\''/g"
    printf "'"
}

VERSION=${FXXKAI_VERSION:-}
if [ -n "$VERSION" ] && ! is_stable_version "$VERSION"; then
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "FXXKAI_VERSION 必须是稳定版本标签 vX.Y.Z（数字不得有多余前导零）。"
    else
        fail "FXXKAI_VERSION must be a stable vX.Y.Z tag without leading zeroes."
    fi
fi

if [ -n "${FXXKAI_INSTALL_DIR:-}" ]; then
    INSTALL_DIR=$FXXKAI_INSTALL_DIR
elif [ -n "${HOME:-}" ]; then
    INSTALL_DIR=$HOME/.local/bin
else
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "HOME 未设置；请将 FXXKAI_INSTALL_DIR 设为可写的绝对路径。"
    else
        fail "HOME is unset; set FXXKAI_INSTALL_DIR to a writable absolute path."
    fi
fi

case "$INSTALL_DIR" in
    /*)
        ;;
    *)
        if [ "$LANGUAGE" = "zh-CN" ]; then
            fail "安装目录必须是绝对路径：$INSTALL_DIR"
        else
            fail "the installation directory must be an absolute path: $INSTALL_DIR"
        fi
        ;;
esac

case "/${INSTALL_DIR#/}/" in
    */../*|*/./*)
        if [ "$LANGUAGE" = "zh-CN" ]; then
            fail "安装目录不能包含 . 或 .. 路径段：$INSTALL_DIR"
        else
            fail "the installation directory must not contain . or .. path components: $INSTALL_DIR"
        fi
        ;;
esac
_newline='
'
_tab=$(printf '\t')
_carriage_return=$(printf '\r')
case "$INSTALL_DIR" in
    *'"'*|*\\*|*','*|*'&'*|*"$_newline"*|*"$_tab"*|*"$_carriage_return"*)
        if [ "$LANGUAGE" = "zh-CN" ]; then
            fail "安装目录包含 dist 0.32.0 收据无法安全编码的字符：$INSTALL_DIR"
        else
            fail "the installation directory contains a character dist 0.32.0 cannot safely encode in its receipt: $INSTALL_DIR"
        fi
        ;;
esac

if ! CURL_PROGRAM=$(command -v curl 2>/dev/null); then
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "安装需要 curl。"
    else
        fail "curl is required to install fxxkai."
    fi
fi
case "$CURL_PROGRAM" in
    /*)
        ;;
    *)
        if [ "$LANGUAGE" = "zh-CN" ]; then
            fail "无法确定 curl 的绝对路径：$CURL_PROGRAM"
        else
            fail "could not resolve curl to an absolute executable path: $CURL_PROGRAM"
        fi
        ;;
esac

if command -v sha256sum >/dev/null 2>&1; then
    CHECKSUM_TOOL=sha256sum
elif command -v shasum >/dev/null 2>&1; then
    CHECKSUM_TOOL=shasum
else
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "无法校验下载内容：需要 sha256sum 或 shasum。"
    else
        fail "cannot verify downloads: sha256sum or shasum is required."
    fi
fi

umask 077
TEMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/fxxkai-install.XXXXXX") || {
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "无法创建私有临时目录。"
    else
        fail "could not create a private temporary directory."
    fi
}
trap cleanup 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

SHIM_DIR=$TEMP_DIR/command-bin
mkdir "$SHIM_DIR"
if [ "$CHECKSUM_TOOL" = "shasum" ]; then
    cat > "$SHIM_DIR/sha256sum" <<'EOF'
#!/bin/sh
set -eu

# dist 0.32.0 invokes exactly: sha256sum -b <archive>
if [ "$#" -ne 2 ] || [ "$1" != "-b" ]; then
    printf '%s\n' "fxxkai: unsupported sha256sum compatibility invocation" >&2
    exit 2
fi

exec shasum -a 256 "$2"
EOF
    chmod 0700 "$SHIM_DIR/sha256sum"
fi

if [ -n "$VERSION" ]; then
    INSTALLER_URL="https://github.com/$REPOSITORY/releases/download/$VERSION/$INSTALLER_NAME"
else
    INSTALLER_URL="https://github.com/$REPOSITORY/releases/latest/download/$INSTALLER_NAME"
fi

INSTALLER_FILE=$TEMP_DIR/$INSTALLER_NAME
if ! "$CURL_PROGRAM" \
    --disable \
    --proto '=https' \
    --proto-redir '=https' \
    --tlsv1.2 \
    --location \
    --fail \
    --silent \
    --show-error \
    --output "$INSTALLER_FILE" \
    "$INSTALLER_URL"
then
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "下载安装器失败；未改动现有安装。"
    else
        fail "failed to download the installer; the existing installation was not changed."
    fi
fi

# dist 0.32.0 invokes curl without --disable. Route archive downloads through
# a private wrapper so a user-owned .curlrc cannot alter installer behavior.
cat > "$SHIM_DIR/curl" <<'EOF'
#!/bin/sh
set -eu

exec "$FXXKAI_REAL_CURL" --disable "$@"
EOF
chmod 0700 "$SHIM_DIR/curl"
FXXKAI_REAL_CURL=$CURL_PROGRAM
PATH=$SHIM_DIR${PATH:+:$PATH}
export FXXKAI_REAL_CURL PATH

# Keep the dist receipt enabled: fxxkai uninstall uses it to prove ownership.
# Both flags are set because dist 0.32.0 accepts the app-branded name first and
# the generic installer compatibility name second.
if ! FXXKAI_INSTALL_DIR=$INSTALL_DIR \
    FXXKAI_NO_MODIFY_PATH=1 \
    INSTALLER_NO_MODIFY_PATH=1 \
    sh "$INSTALLER_FILE"
then
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "安装失败；请查看上方校验或安装器错误。"
    else
        fail "installation failed; review the checksum or installer error above."
    fi
fi

BINARY_PATH=$INSTALL_DIR/fxxkai
if [ ! -x "$BINARY_PATH" ]; then
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "安装器成功退出，但未找到可执行文件：$BINARY_PATH"
    else
        fail "the installer succeeded but no executable was found at $BINARY_PATH"
    fi
fi

if ! INSTALLED_VERSION=$("$BINARY_PATH" --version); then
    if [ "$LANGUAGE" = "zh-CN" ]; then
        fail "已安装文件无法执行：$BINARY_PATH --version"
    else
        fail "the installed file could not run: $BINARY_PATH --version"
    fi
fi

DISCOVERED=$(command -v fxxkai 2>/dev/null || true)

if [ "$LANGUAGE" = "zh-CN" ]; then
    printf '安装版本：%s\n' "$INSTALLED_VERSION"
    printf '安装位置：%s\n' "$BINARY_PATH"
    if [ "$DISCOVERED" != "$BINARY_PATH" ]; then
        printf '%s\n' "当前 PATH 尚未找到此文件；请按需运行："
        printf '  export PATH='
        shell_quote "$INSTALL_DIR"
        printf ':"$PATH"\n'
    fi
    printf '%s\n' "启用 Shell 集成（选择 bash、zsh 或 fish）："
    printf '%s\n' "  fxxkai shell install <bash|zsh|fish>"
    printf '%s\n' "更新到最新稳定版："
    printf '  %s\n' "curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 -LsSf $BOOTSTRAP_URL | sh"
    printf '%s\n' "完整卸载："
    printf '%s\n' "  fxxkai uninstall"
    printf '%s\n' "卸载但保留配置："
    printf '%s\n' "  fxxkai uninstall --keep-config"
else
    printf 'Installed version: %s\n' "$INSTALLED_VERSION"
    printf 'Installed at: %s\n' "$BINARY_PATH"
    if [ "$DISCOVERED" != "$BINARY_PATH" ]; then
        printf '%s\n' "The executable is not yet discoverable on PATH; run if needed:"
        printf '  export PATH='
        shell_quote "$INSTALL_DIR"
        printf ':"$PATH"\n'
    fi
    printf '%s\n' "Enable shell integration (choose bash, zsh, or fish):"
    printf '%s\n' "  fxxkai shell install <bash|zsh|fish>"
    printf '%s\n' "Update to the latest stable release:"
    printf '  %s\n' "curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 -LsSf $BOOTSTRAP_URL | sh"
    printf '%s\n' "Clean uninstall:"
    printf '%s\n' "  fxxkai uninstall"
    printf '%s\n' "Uninstall while keeping configuration:"
    printf '%s\n' "  fxxkai uninstall --keep-config"
fi
