#!/bin/sh
# Puts llama.cpp's server, which runs the built-in summary and answer models
# (S36), into a folder: the official build, checked against its SHA-256. Intel
# Macs have none, so there it is built from the same version's source (needs
# cmake).
#
#   scripts/llama.sh OS ARCH DIR      e.g. scripts/llama.sh Linux x86_64 target/llama
#
# On other systems it does nothing: Blossom then uses a llama-server on PATH.
set -eu

version=b13842
linux_x86_64=0a772665022f125b53fbbdbeec3c20e70b6cc033e94c3af75eddfba43e530495
macos_arm64=521315441466304bd7af15533003b6f95eb5e0ef6e204c7c5f1b9327a756b3bd
source=f32ac2396817d5bc55e0520b2f659a82d5c1caabc84c015c7fb10eb349ffd62d
repo=https://github.com/ggml-org/llama.cpp

os=$1 arch=$2 dir=$3
[ "$arch" = aarch64 ] && [ "$os" = Darwin ] && arch=arm64
case "$os-$arch" in
  Linux-x86_64)
    file=llama-$version-bin-ubuntu-vulkan-x64.tar.gz sha=$linux_x86_64
    url=$repo/releases/download/$version/$file ;;
  Darwin-arm64)
    file=llama-$version-bin-macos-arm64.tar.gz sha=$macos_arm64
    url=$repo/releases/download/$version/$file ;;
  Darwin-x86_64)
    file=llama-$version-source.tar.gz sha=$source
    url=$repo/archive/refs/tags/$version.tar.gz ;;
  *)
    echo "llama.cpp has no build for $os $arch here; Blossom will use llama-server if it is on PATH"
    exit 0 ;;
esac

if [ "$(cat "$dir/VERSION" 2>/dev/null)" = "$version-$os-$arch" ]; then
  exit 0
fi

mkdir -p "$(dirname "$dir")"
work=$(mktemp -d "$(dirname "$dir")/llama-work.XXXXXX")
trap 'rm -rf "$work"' EXIT
# Beside the packages' own sources (makepkg), or downloaded.
if [ -f "${LLAMA_FILE:-}" ]; then
  cp "$LLAMA_FILE" "$work/$file"
else
  curl -fsSL --retry 3 -o "$work/$file" "$url"
fi
if command -v sha256sum >/dev/null; then sum=sha256sum; else sum="shasum -a 256"; fi
echo "$sha  $work/$file" | $sum -c - >/dev/null || {
  echo "error: $file doesn't match its checksum" >&2
  exit 1
}
mkdir "$work/src" "$work/out"
tar -xzf "$work/$file" -C "$work/src" --strip-components=1

if [ "$os-$arch" = Darwin-x86_64 ]; then
  # The oldest processors in Macs that run macOS 11 are Haswell's age.
  cmake -S "$work/src" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_OSX_ARCHITECTURES=x86_64 -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0 \
    -DCMAKE_SYSTEM_NAME=Darwin -DCMAKE_SYSTEM_PROCESSOR=x86_64 \
    -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_METAL=OFF -DGGML_OPENMP=OFF \
    -DGGML_SSE42=ON -DGGML_AVX=ON -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON \
    -DLLAMA_OPENSSL=OFF -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF
  cmake --build "$work/build" --config Release --target llama-server -j "$(sysctl -n hw.ncpu)"
  cp "$work/build/bin/llama-server" "$work/out/"
else
  # The server and the libraries it needs, not the other programs.
  for f in "$work/src"/llama-server "$work/src"/lib*; do
    case "${f##*/}" in
      *-impl.*) [ "${f##*/libllama-server-impl.}" != "$f" ] || continue ;;
      # Computing on other computers: a plug-in on Linux, linked in on macOS.
      libggml-rpc*.so*) continue ;;
    esac
    cp -P "$f" "$work/out/"
  done
fi
cp "$work/src/LICENSE" "$work/out/"
echo "$version-$os-$arch" > "$work/out/VERSION"
rm -rf "$dir"
mv "$work/out" "$dir"
echo "$dir: llama.cpp $version"
