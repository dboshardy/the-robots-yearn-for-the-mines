#!/bin/sh
# Prints the path of a Godot 4 executable, or nothing if none is found.
# Used by the Makefile when GODOT is not set. Checks PATH first, then the
# usual install folders on Windows (Git Bash paths), macOS and Linux, then
# folders next to this repository.

repo_parent=$(cd "$(dirname "$0")/../.." && pwd)

for name in godot godot4 Godot godot.exe godot4.exe; do
  p=$(command -v "$name" 2>/dev/null) && [ -n "$p" ] && { echo "$p"; exit 0; }
done

to_unix() {
  # C:\Users\me -> /c/Users/me (Git Bash); unchanged elsewhere.
  if command -v cygpath >/dev/null 2>&1 && [ -n "$1" ]; then cygpath -u "$1"; else echo "$1"; fi
}
local_app=$(to_unix "${LOCALAPPDATA:-}")
home=$(to_unix "${USERPROFILE:-$HOME}")

# Globs are listed most likely first. The editor executable is preferred over
# the *_console.exe wrapper.
for pattern in \
  "$local_app/Microsoft/WinGet/Links/godot*.exe" \
  "$local_app/Microsoft/WinGet/Packages/GodotEngine.GodotEngine*/Godot_v4*_win64.exe" \
  "$local_app/Microsoft/WinGet/Packages/GodotEngine.GodotEngine*/*/Godot_v4*_win64.exe" \
  "$home/scoop/shims/godot*.exe" \
  "/c/ProgramData/chocolatey/bin/godot*.exe" \
  "/c/Program Files/Godot*/Godot*_win64.exe" \
  "/c/Program Files/Godot*/godot*.exe" \
  "/c/Program Files (x86)/Steam/steamapps/common/Godot Engine/godot*.exe" \
  "$repo_parent/Godot*_win64.exe" \
  "$repo_parent/Godot*/Godot*_win64.exe" \
  "$home/Downloads/Godot*_win64.exe" \
  "$home/Downloads/Godot*/Godot*_win64.exe" \
  "$home/Desktop/Godot*_win64.exe" \
  "$home/Desktop/Godot*/Godot*_win64.exe" \
  "/Applications/Godot*.app/Contents/MacOS/Godot" \
  "$HOME/Applications/Godot*.app/Contents/MacOS/Godot" \
  "$HOME/.local/bin/godot*" \
  "$repo_parent/Godot*_linux.x86_64"
do
  # Unquoted so the shell expands the glob; IFS is cleared so paths with
  # spaces stay whole.
  old_ifs=$IFS
  IFS=''
  for f in $pattern; do
    case "$f" in *_console.exe) continue ;; esac
    if [ -f "$f" ]; then
      IFS=$old_ifs
      echo "$f"
      exit 0
    fi
  done
  IFS=$old_ifs
done
