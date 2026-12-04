#!/bin/bash
# Builds xrizer as an ARM64EC Windows DLL (vrclient_x64.dll), for x86_64 games under neutron's Wine
# on Apple silicon. Needs nightly with rust-src (std is rebuilt for a target without static TLS,
# see src/nox18.rs), glslc, and Microsoft's SDK and CRT from xwin
# (xwin --accept-license --arch aarch64,x86_64 splat --output $XWIN).
# Output: target/arm64ec-pc-windows-msvc-nox18/release/xrizer.dll
here=$(cd "$(dirname "$0")" && pwd)
# xwin-sdk is found next to this repo unless XWIN says otherwise.
XWIN=${XWIN:-$(dirname "$here")/xwin-sdk/splat}
cd "$here"
export XRIZER_VERSION=${XRIZER_VERSION:-mac}
# The x64 UCRT import lib: the aarch64 one has no ARM64EC symbols. It has no #sin/#cos either.
export RUSTFLAGS="-Clinker=rust-lld -Lnative=$XWIN/crt/lib/aarch64 -Lnative=$XWIN/sdk/lib/um/aarch64 -Lnative=$XWIN/sdk/lib/ucrt/x86_64 -Clink-arg=/ENTRY:nox18_entry -Clink-arg=vcruntime.lib -Clink-arg=ucrt.lib -Clink-arg=/alternatename:#sin=sin -Clink-arg=/alternatename:#cos=cos -Clink-arg=/alternatename:#sinf=sinf -Clink-arg=/alternatename:#cosf=cosf"
export BINDGEN_EXTRA_CLANG_ARGS="--target=arm64ec-pc-windows-msvc -isystem $XWIN/crt/include -isystem $XWIN/sdk/include/ucrt -isystem $XWIN/sdk/include/um -isystem $XWIN/sdk/include/shared -fms-compatibility -fms-extensions"
exec cargo +nightly build --release -Zjson-target-spec -Zbuild-std=std,panic_unwind --target targets/arm64ec-pc-windows-msvc-nox18.json --no-default-features --features monado "$@"
