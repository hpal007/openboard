#!/bin/zsh
# Builds the Rust core, regenerates the Swift bindings, builds the SwiftUI app,
# and installs ~/Applications/OpenBoard.app. Build output stays outside the repo, except the DMG,
# which goes to dist/ at the repo root. Runs from anywhere; ./build.sh at the root calls it.
#
# Usage: mac/build.sh            release build, install
#        mac/build.sh --debug    debug Swift build, install
#        mac/build.sh --open     install, then restart the app
#        mac/build.sh --dmg      install, then write dist/OpenBoard-<version>.dmg
#        mac/build.sh --clean    remove all build output and stop (the installed app and your data stay)
#        VERSION=1.2.0 mac/build.sh --dmg   the version to stamp (the release workflow passes the tag)
#        SIGN_IDENTITY=- mac/build.sh      sign ad hoc (see the codesign step for the default)
set -euo pipefail
here=${0:A:h}
root=${here:h}
cd "$here"

name=OpenBoard
version=${VERSION:-0.1.0}
config=release
[[ " $* " == *" --debug "* ]] && config=debug
scratch="$HOME/Library/Developer/$name/build"
rust_lib="$root/core/target/release/libopenboard_core"
dist="$root/dist"

if [[ " $* " == *" --clean "* ]]; then
  [[ -d /opt/homebrew/opt/rustup/bin ]] && path=(/opt/homebrew/opt/rustup/bin $path)
  (cd "$root/core" && cargo clean --quiet)
  rm -rf "$scratch" "$dist" \
    Sources/OpenBoardCore/OpenBoardCore.swift Sources/OpenBoardCoreFFI/include/OpenBoardCoreFFI.h
  echo "cleaned"
  exit 0
fi

# Homebrew's rustup is keg-only, so cargo is not on PATH by default.
[[ -d /opt/homebrew/opt/rustup/bin ]] && path=(/opt/homebrew/opt/rustup/bin $path)

copy_if_changed() {
  mkdir -p "${2:h}"
  cmp -s "$1" "$2" || cp "$1" "$2"
}

echo "rust core"
generated=$(mktemp -d)
# Cargo finds core/.cargo/config.toml (the deployment target) and uniffi-bindgen finds
# core/uniffi.toml only when run from inside core/.
(
  cd "$root/core"
  cargo build --release --quiet --features uniffi-cli --lib
  cargo run --release --quiet --features uniffi-cli --bin uniffi-bindgen -- \
    generate --library "$rust_lib.dylib" --language swift --out-dir "$generated" > /dev/null
)
copy_if_changed "$generated/OpenBoardCore.swift" Sources/OpenBoardCore/OpenBoardCore.swift
copy_if_changed "$generated/OpenBoardCoreFFI.h" Sources/OpenBoardCoreFFI/include/OpenBoardCoreFFI.h
rm -rf "$generated"

echo "swift app ($config)"
# Shipped builds (--dmg) leave out the snapshot and stress runners and sample data; they build in
# their own folder so switching doesn't rebuild everything.
if [[ " $* " == *" --dmg "* ]]; then
  swift_scratch="$scratch/ship"
  test_tools=()
else
  swift_scratch="$scratch"
  test_tools=(-Xswiftc -DTEST_TOOLS)
fi
bin="$swift_scratch/$config/$name"
# SwiftPM does not track the Rust archive, so force a relink when it changed.
[[ -f "$bin" && "$rust_lib.a" -nt "$bin" ]] && rm -f "$bin"
build_log=$(mktemp)
swift_build() { swift build -c "$config" --product "$name" --scratch-path "$swift_scratch" "${test_tools[@]}" > "$build_log" 2>&1; }
if ! swift_build; then
  # A Swift compiler that crashes (a signal) on the size optimizer gets one more try with -O.
  if [[ "$config" == release ]] && grep -q "due to signal" "$build_log"; then
    crash=$(grep -E -m3 "error:|While (evaluating|emitting|type-checking|SILGen|running pass)" "$build_log" | tr '\n' ' ')
    echo "the compiler crashed with -Osize; trying -O ($crash)"
    [[ -n "${CI:-}" ]] && echo "::warning title=Swift compiler crashed with -Osize, retried with -O::$crash"
    export OPENBOARD_SWIFT_OPTIMIZE=-O
    swift_build && build_ok=1
  fi
  if [[ -z "${build_ok:-}" ]]; then
    grep -E "error|warning:" "$build_log" | grep -v "^\[" || tail -20 "$build_log"
    if [[ -n "${CI:-}" ]]; then
      # Annotations show on the run page without signing in; the log doesn't.
      grep -E -m8 "error:|Stack dump|While (evaluating|emitting|type-checking|SILGen|running pass)" "$build_log" | while IFS= read -r line; do echo "::error title=swift build::$line"; done
      tail -150 "$build_log"
    else
      grep -E -A3 "Stack dump|While (evaluating|emitting|type-checking|SILGen|running pass)" "$build_log" | head -40
    fi
    rm -f "$build_log"
    echo "build failed"
    exit 1
  fi
fi
# The Command Line Tools link with Xcode-only search paths; those warnings are harmless.
grep -E "warning:" "$build_log" | grep -v -e "OpenBoardCore/OpenBoardCore.swift" -e "search path '/Library/Developer/CommandLineTools/Developer" || true
rm -f "$build_log"
stale=$(find Sources -name '*.swift' -newer "$bin" | head -1)
[[ -z "$stale" ]] || { echo "build failed: binary is older than $stale"; exit 1; }

# The icon style and look chosen in Settings › Icon, unless APP_ICON and APP_ICON_LOOK name them.
icon_style=${APP_ICON:-$(defaults read com.igorsyrbu.openboard appIcon 2>/dev/null || echo columns)}
icon_look=${APP_ICON_LOOK:-$(defaults read com.igorsyrbu.openboard appIconLook 2>/dev/null || echo light)}
icon_tool="$scratch/make_icon"
if [[ ! -x "$icon_tool" || tools/make_icon.swift -nt "$icon_tool" || Sources/$name/AppIconArt.swift -nt "$icon_tool" ]]; then
  swiftc -parse-as-library -O tools/make_icon.swift Sources/$name/AppIconArt.swift -o "$icon_tool"
fi
icon="$scratch/AppIcon-$icon_style-$icon_look.icns"
if [[ ! -f "$icon" || "$icon_tool" -nt "$icon" ]]; then
  iconset="$scratch/AppIcon.iconset"
  rm -rf "$iconset"
  "$icon_tool" "$icon_style" "$iconset" "$icon_look"
  iconutil -c icns "$iconset" -o "$icon"
fi

app="$HOME/Applications/$name.app"
mkdir -p "$HOME/Applications"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/$name"
# Symbols are only for debugging; nothing looks them up at run time. Dropping them halves the app.
[[ $config == release ]] && /usr/bin/strip "$app/Contents/MacOS/$name"
cp "$icon" "$app/Contents/Resources/AppIcon.icns"
cp -R Resources/TilePictures "$app/Contents/Resources/"
cp -R Resources/*.lproj "$app/Contents/Resources/"
# The command agents use (`openboard help`): a link to the app's own executable, which runs the
# command when started under that name (Entry.swift), so the core ships once. Helpers/, not MacOS/:
# the disk ignores case, and MacOS/openboard would overwrite MacOS/OpenBoard.
mkdir -p "$app/Contents/Helpers"
ln -s "../MacOS/$name" "$app/Contents/Helpers/openboard"
sed -e "s/__VERSION__/$version/" -e "s/__BUILD__/$(date +%Y%m%d%H%M)/" -e "s/__ICON__/$icon_style/" -e "s/__ICON_LOOK__/$icon_look/" Info.plist.in > "$app/Contents/Info.plist"
xattr -cr "$app"
# The Keychain remembers "Always Allow" for the app's signature. An ad hoc one is a hash of the
# binary and changes with every build, so local builds sign with this Mac's Apple Development
# certificate when it has one (a free Apple ID gets one): its signature stays the same from build to
# build. SIGN_IDENTITY names another certificate, or `-` for ad hoc. Shipped builds (--dmg) stay ad
# hoc unless SIGN_IDENTITY says otherwise, so no personal certificate ends up in a DMG.
identity=${SIGN_IDENTITY:-}
if [[ -z $identity && " $* " != *" --dmg "* ]]; then
  identity=$(security find-identity -v -p codesigning 2>/dev/null \
    | sed -n 's/^ *[0-9]*) \([0-9A-F]\{40\}\) "Apple Development: .*"$/\1/p' | head -1)
fi
codesign --force --sign "${identity:--}" "$app" 2>&1 | grep -v "replacing existing signature" || true
echo "installed $app ($(du -sh "$app" | cut -f1))"
# A link on PATH so any shell or agent can run `openboard`.
cli_link="$HOME/.local/bin/openboard"
mkdir -p "${cli_link:h}"
[[ -L "$cli_link" || ! -e "$cli_link" ]] && ln -sf "$app/Contents/Helpers/openboard" "$cli_link"
[[ ":$PATH:" == *":$HOME/.local/bin:"* ]] || echo "note: add ~/.local/bin to PATH to run openboard from anywhere"

if [[ " $* " == *" --dmg "* ]]; then
  mkdir -p "$dist"
  dmg="$dist/$name-$version.dmg"
  "$here/tools/make_dmg.sh" "$app" "$dmg" "$name" "$scratch"
  echo "wrote ${dmg#$root/} ($(du -h "$dmg" | cut -f1))"
fi

if [[ " $* " == *" --open "* ]]; then
  osascript -e "quit app \"$name\"" 2>/dev/null || true
  sleep 0.5
  open "$app"
fi
