#!/usr/bin/env bash
# Fetch the contracts that other people wrote, at the commits in docs/deployments/others.md, and build
# them to WASM for demo/testnet/others.mjs.
# Usage: scripts/build-others.sh [OUT_DIR]   (default: target/others)
set -euo pipefail
cd "$(dirname "$0")/.."

out="$(pwd)/${1:-target/others}"
# Outside this repository, or cargo would take the sources for members of its workspace and use its
# toolchain file. Set OTHERS_SRC to keep them somewhere else.
src="${OTHERS_SRC:-${TMPDIR:-/tmp}/strayauth-others-src}"

command -v stellar >/dev/null || {
  echo "stellar-cli is missing: https://developers.stellar.org/docs/tools/cli/install-cli" >&2
  exit 1
}

# name, repository, commit. Each is checked out exactly; a moved branch changes nothing here.
fetch() {
  local dir="$src/$1"
  if [ ! -d "$dir/.git" ]; then
    mkdir -p "$dir"
    git -C "$dir" init -q
    git -C "$dir" remote add origin "$2"
  fi
  git -C "$dir" fetch -q --depth 1 origin "$3"
  git -C "$dir" checkout -q --detach FETCH_HEAD
  [ "$(git -C "$dir" rev-parse HEAD)" = "$3" ] || { echo "$1: not at $3" >&2; exit 1; }
}
fetch openzeppelin https://github.com/OpenZeppelin/stellar-contracts.git e330dec8ca6091cb837e7ce86ac49cf4e006f4b7
fetch soroban-examples https://github.com/stellar/soroban-examples.git 2c482d3eafba836731fcde04569bf07aeac0aeaa
fetch soroswap https://github.com/soroswap/core.git 6438eb78a5470a82bb857ab029fa5da58135b6dd

mkdir -p "$out"

# OpenZeppelin and soroban-examples use soroban-sdk 30 and build as their READMEs say.
(cd "$src/openzeppelin" && stellar contract build --package fungible-vault-example --optimize --out-dir "$out")
for name in token atomic_swap atomic_multiswap; do
  # atomic_multiswap imports atomic_swap's WASM from atomic_swap/target, so each keeps its own target.
  (cd "$src/soroban-examples/$name" && CARGO_TARGET_DIR=target stellar contract build --optimize --out-dir "$out")
done

# Soroswap is on soroban-sdk 20.2. Its dependencies deny all warnings, and newer compilers warn about
# cfg names that the old macros use, so lints are capped at warnings. That changes no code. Its old
# `ethnum` does not compile on the newest compilers, so it is built with this repository's toolchain.
toolchain=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)
# Each crate imports the WASM of the one before it, at the path its Makefile puts it.
for name in token pair factory router; do
  dir="$src/soroswap/contracts/$name"
  (cd "$dir" && RUSTFLAGS="--cap-lints=warn" cargo "+$toolchain" build -q --locked --target wasm32v1-none --release)
  built=$(ls "$dir"/target/wasm32v1-none/release/*.wasm)
  mkdir -p "$dir/target/wasm32-unknown-unknown/release"
  cp "$built" "$dir/target/wasm32-unknown-unknown/release/"
  stellar contract optimize --wasm "$built" \
    --wasm-out "$dir/target/wasm32-unknown-unknown/release/$(basename "$built" .wasm).optimized.wasm" >/dev/null 2>&1
done
for name in pair factory router; do
  cp "$src/soroswap/contracts/$name/target/wasm32-unknown-unknown/release/soroswap_$name.optimized.wasm" \
    "$out/soroswap_$name.wasm"
done

for file in "$out"/*.wasm; do
  echo "$(basename "$file" .wasm) $(wc -c <"$file" | tr -d ' ') bytes $(sha256sum "$file" | cut -d' ' -f1)"
done
