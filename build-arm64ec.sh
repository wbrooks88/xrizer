#!/bin/bash
# Builds xrizer as an ARM64EC Windows DLL (vrclient_x64.dll), for x86_64 games under Wine on Apple
# silicon: needs rustup's arm64ec-pc-windows-msvc target, glslc, and Microsoft's SDK and CRT from
# xwin (xwin --accept-license --arch aarch64,x86_64 splat --output $XWIN).
XWIN=${XWIN:-$HOME/Source/xwin-sdk/splat}
export XRIZER_VERSION=${XRIZER_VERSION:-mac}
export CARGO_TARGET_ARM64EC_PC_WINDOWS_MSVC_LINKER=rust-lld
export RUSTFLAGS="-Lnative=$XWIN/crt/lib/aarch64 -Lnative=$XWIN/sdk/lib/um/aarch64 -Lnative=$XWIN/sdk/lib/ucrt/x86_64 -Clink-arg=/alternatename:#sin=sin -Clink-arg=/alternatename:#cos=cos -Clink-arg=/alternatename:#sinf=sinf -Clink-arg=/alternatename:#cosf=cosf"
export BINDGEN_EXTRA_CLANG_ARGS="-isystem $XWIN/crt/include -isystem $XWIN/sdk/include/ucrt -isystem $XWIN/sdk/include/um -isystem $XWIN/sdk/include/shared -fms-compatibility -fms-extensions"
exec cargo build --release --target arm64ec-pc-windows-msvc --no-default-features --features monado "$@"
