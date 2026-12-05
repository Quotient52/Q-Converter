# Q-Converter

> A lightweight, fast, all-in-one **file & data converter** for Windows.
> Built with Rust + [egui](https://github.com/emilk/egui) (GPU/OpenGL) — no Electron, no webview, no Qt runtime.

**Maintainer:** Quotient · **Repository:** https://github.com/Quotient52/Q-Converter

---

## Why Rust + egui?

| | Q-Converter | Electron-based converters |
|---|---|---|
| Install size | ~13 MB single `.exe` (+ 6 MB installer) | 150–250 MB |
| Idle RAM | ~40–60 MB | 300–600 MB |
| Startup | under 1 second | 2–5 seconds |
| Renderer | GPU-accelerated immediate mode | HTML/DOM |
| Extra runtime | none | Chromium + Node.js |

Conversions run on a **worker thread pool** (default: logical cores, max 8), so the UI never freezes. Images are encoded with `image` + `resvg` (pure Rust); audio/video is delegated to a local FFmpeg binary.

---

## Features

- **Drag & drop**, “Choose Files” and “Choose Folder”
- **Simple / Advanced modes** — Simple only asks *what to what*; Advanced exposes every knob
- **Animated modern UI** — gradient call-to-action, smooth transitions, live progress, ambient glow, dark/light theme, 5 accent colours
- **System font** (Segoe UI on Windows) used both in the UI and **embedded into generated PDFs**, giving full Turkish/Unicode support
- **Batch conversion** (up to 500 files) with per-file progress bars
- **Settings** persisted in `%APPDATA%\Q-Converter\settings.json`
- **GitHub Releases auto-update** — version check, download, silent install
- **Explorer context menu** (“Open with Q-Converter”) and command-line file arguments
- **Crash log** at `%APPDATA%\Q-Converter\crash.log`

### Supported conversions

| Category | Input | Output |
|---|---|---|
| **Images** | PNG, JPG/JPEG, WEBP, BMP, GIF, TIFF, ICO, SVG, TGA, PNM, QOI | PNG, JPG, WEBP, BMP, GIF, TIFF, ICO, TGA, PNM, QOI, SVG\*, **PDF** |
| **Documents** | PDF, DOCX, TXT, MD, HTML, RTF | PDF, TXT, MD, HTML, DOCX |
| **Data / Tables** | JSON, YAML, XML, CSV, TSV, XLSX, XLS, XLSB, ODS | JSON, YAML, XML, CSV, TSV, XLSX |
| **Audio / Video** | MP3, WAV, FLAC, AAC, M4A, OGG, OPUS, MP4, MKV, AVI, MOV, WEBM, WMV, FLV, TS, GIF | MP3, WAV, FLAC, AAC, M4A, OGG, OPUS, MP4, MKV, WEBM, AVI, MOV, GIF, PNG/JPG frame |
| **Archives** | ZIP, JAR, TAR, TAR.GZ, TGZ, GZ | ZIP, TAR, TAR.GZ + **extraction** (zip-slip safe) |

\* Raster → SVG wraps the PNG in a base64 `<image>` inside a valid SVG document (no fake vectorisation).

Image conversions support optional **resizing** (longest edge) and **quality**; audio supports **bitrate**, video **CRF**, archives a **compression level**.

---

## Architecture

```
src/
├── main.rs              # window, icon, panic log, CLI file arguments
├── app.rs               # egui UI, job queue, drag & drop, Simple/Advanced modes
├── theme.rs             # palette, typography, animated widgets, glows
├── fonts.rs             # system font discovery (UI + PDF embedding)
├── settings.rs          # JSON settings (%APPDATA%)
├── update.rs            # GitHub Releases check + download + silent install
├── formats.rs           # format registry (categories, sources, targets)
└── engine/
    ├── mod.rs           # JobSpec, dispatcher, collision-free output names
    ├── image_conv.rs    # image + resvg + PDF embedding
    ├── doc_conv.rs      # PDF/DOCX/TXT/MD/HTML/RTF text extraction
    ├── docx.rs          # dependency-free DOCX reader/writer (zip + XML)
    ├── pdf_font.rs      # minimal TrueType parser (cmap/hmtx metrics)
    ├── pdf_writer.rs    # A4 PDF writer: Type0 embedded font + JPEG pages
    ├── html_md.rs       # Markdown ⇄ HTML ⇄ plain text
    ├── data_conv.rs     # JSON ⇄ YAML ⇄ XML ⇄ CSV/TSV ⇄ XLSX
    ├── media_conv.rs    # FFmpeg wrapper with real progress parsing
    ├── archive_conv.rs  # ZIP/TAR/GZ read-write and safe extraction
    └── text_util.rs     # UTF-8/UTF-16/CP1254 decoding, wrapping
```

Flow: `app.rs` builds a `JobSpec` per file → worker threads call `engine::run_job` → progress is streamed over an `mpsc` channel → the UI polls it every frame.


---

## Requirements

| Tool | Version | Notes |
|---|---|---|
| Rust | 1.80+ (stable) | install with `rustup` |
| Windows | 10 / 11 | MSVC toolchain recommended |
| FFmpeg | 6+ | **audio/video only**, optional |
| Inno Setup | 6 | only for building `Setup.exe` |

```powershell
winget install Gyan.FFmpeg
```

FFmpeg lookup order: path from Settings → `PATH` → `ffmpeg.exe` next to the app / `ffmpeg\bin\ffmpeg.exe`.

---

## Build

### MSVC (recommended, used by CI)

```powershell
rustup default stable-x86_64-pc-windows-msvc
cargo build --release
# output: target\release\q-converter.exe
```

### MSYS2 / MinGW (verified configuration)

```powershell
rustup default stable-x86_64-pc-windows-gnu
$env:Path = "C:\msys64\ucrt64\bin;$env:Path"   # gcc + windres
cargo build --release
```

> `.cargo/config.toml` selects `gcc` as the linker for the GNU target. Delete it when building with MSVC.

### Development

```powershell
cargo run
cargo test        # 44 unit tests (PDF, DOCX, CSV/XLSX, archives, fonts, ...)
```

Regenerate the app icon:

```powershell
powershell -ExecutionPolicy Bypass -File tools\make-icon.ps1
```

---

## Packaging (`Setup.exe`)

```powershell
cargo build --release
$env:QCONV_VERSION = "1.1.0"
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\q-converter.iss
# output: installer\Output\Q-Converter-1.1.0-Setup.exe
```

The installer ships `q-converter.exe`, shortcuts, an optional desktop icon and an “Open with Q-Converter” context-menu entry. No administrator rights are required (per-user install).

---

## Auto-update

- On startup (unless disabled in Settings) or via the **Updates** button, the app calls
  `https://api.github.com/repos/Quotient52/Q-Converter/releases/latest`.
- If `tag_name` is newer than the running version, release notes are shown.
- **Download & Install** fetches the `*-Setup.exe` asset into the temp folder (with progress),
  then launches Inno Setup silently (`/VERYSILENT /CLOSEAPPLICATIONS /NORESTART`) and exits.

Publishing a new version is just a tag:

```powershell
git tag v1.1.0
git push origin v1.1.0
```

`.github/workflows/release.yml` runs the tests, builds the release binary, produces
`Q-Converter-<version>-Setup.exe` with Inno Setup and attaches both files to the GitHub Release.
`.github/workflows/ci.yml` validates formatting, clippy, tests and the release build on every push/PR.

---

## Settings & files

| Path | Content |
|---|---|
| `%APPDATA%\Q-Converter\settings.json` | theme, accent, worker threads, quality, FFmpeg path, mode |
| `%APPDATA%\Q-Converter\crash.log` | unexpected error log |

Settings are human-readable JSON; deleting the file restores defaults.

---

## Notes & limitations

- **PDF output** embeds the system TrueType font (Segoe UI on Windows) as a Type0/Identity-H font with a
  ToUnicode map. Turkish characters (`ş ğ ı İ ç ö ü ₺`) are written correctly and text stays selectable.
  If no system font is found, a Helvetica/WinAnsi transliteration fallback is used.
- **DOCX** conversion is text/paragraph level (tables, images and styles are not carried over).
- **PDF → DOCX/TXT** extracts the embedded text layer only; scanned PDFs need OCR.
- **Archives**: ZIP, TAR and TAR.GZ; 7z/RAR require an external tool.
- **Audio/Video**: disabled when FFmpeg is not installed; the UI shows this status.
- **Animated GIF**: still-image targets use the first frame.

---

## License

MIT — see [LICENSE](LICENSE).
