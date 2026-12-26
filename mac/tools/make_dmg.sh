#!/bin/zsh
set -euo pipefail

if [[ $# -lt 2 ]]; then
  echo "usage: ${0:t} <app-path> <output-dmg> [volname] [scratch-dir]" >&2
  exit 1
fi

here=${0:A:h}
app=${1:A}
out_dmg=${2:A}
volname=${3:-OpenBoard}
scratch=${4:-"$HOME/Library/Developer/OpenBoard/build"}
app_name=${app:t}

win_w=640
win_h=380
titlebar_h=28
win_x=200
win_y=360
icon_size=104
text_size=13
app_x=144
app_y=172
apps_x=496
apps_y=172

mkdir -p "$scratch" "${out_dmg:h}"

tool="$scratch/make_dmg"
tool_src="$here/make_dmg.swift"
if [[ ! -x "$tool" || "$tool_src" -nt "$tool" ]]; then
  swiftc -parse-as-library -O "$tool_src" -o "$tool"
fi

work=$(mktemp -d)
mount_dir=""
device=""

cleanup() {
  if [[ -n "$device" ]]; then
    hdiutil detach "$device" -quiet 2>/dev/null || hdiutil detach "$device" -force -quiet 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

"$tool" --background "$work/bg"
/usr/bin/tiffutil -cathidpicheck \
  "$work/bg/background.png" "$work/bg/background@2x.png" \
  -out "$work/background.tiff" >/dev/null 2>&1

stage="$work/stage"
mkdir -p "$stage/.background"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
cp "$work/background.tiff" "$stage/.background/background.tiff"

vol_icon="$app/Contents/Resources/AppIcon.icns"
if [[ -f "$vol_icon" ]]; then
  cp "$vol_icon" "$stage/.VolumeIcon.icns"
fi

stage_kb=$(du -sk "$stage" | awk '{print $1}')
dmg_mb=$(( stage_kb / 1024 + 24 ))
rw_dmg="$work/$volname-rw.dmg"

hdiutil create -quiet \
  -volname "$volname" \
  -srcfolder "$stage" \
  -fs HFS+ \
  -fsargs "-c c=64,a=16,e=16" \
  -size "${dmg_mb}m" \
  -format UDRW \
  -ov "$rw_dmg"

attach_plist=$(hdiutil attach -readwrite -noverify -noautoopen -plist "$rw_dmg")
IFS=$'\t' read -r device mount_dir <<< "$(/usr/bin/python3 -c '
import plistlib, sys
data = plistlib.loads(sys.stdin.buffer.read())
for ent in data.get("system-entities", []):
    mp = ent.get("mount-point")
    if mp:
        print(ent["dev-entry"], mp, sep="\t")
        break
' <<< "$attach_plist")"

if [[ -z "$device" || -z "$mount_dir" ]]; then
  echo "make_dmg.sh: failed to mount temporary DMG" >&2
  exit 1
fi

if [[ -f "$mount_dir/.VolumeIcon.icns" ]] && command -v SetFile >/dev/null 2>&1; then
  SetFile -a C "$mount_dir"
  SetFile -a V "$mount_dir/.VolumeIcon.icns"
fi
if command -v SetFile >/dev/null 2>&1; then
  SetFile -a V "$mount_dir/.background"
fi

"$tool" --dsstore \
  "$mount_dir" ".background/background.tiff" "$app_name" \
  "$win_x" "$win_y" "$win_w" "$((win_h + titlebar_h))" \
  "$icon_size" "$text_size" \
  "$app_x" "$app_y" "$apps_x" "$apps_y"

chmod -Rf go-w "$mount_dir" 2>/dev/null || true
rm -rf "$mount_dir/.fseventsd" 2>/dev/null || true
sync

detached=0
for _ in {1..5}; do
  if hdiutil detach "$device" -quiet 2>/dev/null; then
    detached=1
    device=""
    break
  fi
  sleep 1
done
if [[ $detached -eq 0 ]]; then
  hdiutil detach "$device" -force -quiet
  device=""
fi

rm -f "$out_dmg"
hdiutil convert -quiet "$rw_dmg" -format UDZO -imagekey zlib-level=9 -o "$out_dmg"
