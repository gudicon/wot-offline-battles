# Windows 7 build of the launcher

The upstream release is built with Python 3.11, whose `python311.dll` imports
`api-ms-win-core-path-l1-1-0.dll` (Windows 8 and later), so it cannot start
on Windows 7. Python 3.8 is the last CPython release that supports Windows 7,
and the launcher, the bundled LAN server and their tests run unchanged on it.

## Prerequisites

- Python 3.8.10 **x86** (the last 3.8 installer from python.org). An x86 build
  runs on both 32-bit and 64-bit Windows 7.
- A virtual environment with `pyinstaller<7` (6.22.3 was used).
- The Universal C Runtime redistributable from the Windows 10/11 SDK:
  `C:\Program Files (x86)\Windows Kits\10\Redist\ucrt\DLLs\x86`
  (10.0.10240, the release Microsoft shipped for app-local deployment on
  Windows 7 SP1). Windows 7 without KB2999226 has no UCRT of its own.
- A built 0.9.22 client overlay: either `dist/` from `build_wotmod.py`, or the
  extracted `_internal/client/0.9.22.zip` of the release built from the same
  commit.

## Build

```powershell
launcher\build_launcher.ps1 `
    -Python C:\path\to\venv38\Scripts\python.exe `
    -Client0922 C:\path\to\client-0922 `
    -UcrtRedist "C:\Program Files (x86)\Windows Kits\10\Redist\ucrt\DLLs\x86"
```

The result is `launcher\dist\WoT-Offline-Battles-Launcher\` and its ZIP.

## Classic skin

`classic_skin.py` draws the main window from the PNG files in `skin/`.
`skin_source/build_skin.py` rebuilds those PNGs from the raw generated artwork
described in `skin_source/ART_PROMPT.md`; it needs Pillow and is not part of
the launcher runtime. Text the launcher translates is drawn by Tk, never baked
into an image.
