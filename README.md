# Rippy! [![Test](https://github.com/ElGraz/rippy/actions/workflows/test.yml/badge.svg)](https://github.com/ElGraz/rippy/actions/workflows/test.yml) [![Release](https://img.shields.io/github/v/release/ElGraz/rippy)](https://github.com/ElGraz/rippy/releases/latest)

Fast, minimalist **Linux & macOS CLI audio CD to lossless FLAC ripper** written in Rust, with `libcdio`/`cdparanoia` error correction and automatic **MusicBrainz** metadata tagging.

I like my physical media, but sometimes it is convenient to have a digital copy at hand.

Current available software for Linux and macOS can be "too much" or "too old".

This should be easy — all you need is to glue together what's already available, the Unix way.

So I made it simple: `Rippy`!

## Features

Rips audio CDs (CDDA) to lossless FLAC with automatic MusicBrainz metadata tagging — just what's needed, simple and efficient:

- **Accurate CDDA extraction** via `libcdio` and `cdparanoia` error correction (handles jitter, scratches, and Enhanced / multisession CDs).
- **Automatic MusicBrainz lookup** using the computed Disc ID, with interactive selection for multi-release matches, CDStub fallback, and a direct submission URL for unknown discs.
- **Rich Picard-compatible FLAC tags** (Vorbis comments) written automatically — artist & sort names, release/original dates, genres, labels, catalog numbers, multi-disc info, compilation flags, and MusicBrainz IDs.
- **Safe & atomic output**: writes to `.part` files before renaming so an interrupted rip (`Ctrl+C`) never leaves half-written FLACs behind, with sanitized cross-platform filenames.
- **Smooth terminal UI**: live spinners during drive/lookup steps, smooth progress bar with paranoia status icons, read speed (`x`), and ETA.

## How it Works

Have an audio CD ready? Simply insert it into your drive and run `rippy`!

Rippy will detect your CD drive, read the TOC, compute the MusicBrainz Disc ID, and query MusicBrainz for matching releases. Once confirmed, it rips every track to lossless FLAC and tags it with all available metadata. Done!

Here's an example:

```text
  █▀▄ █ █▀█ █▀█ █ █ █
  █▀▄ █ █▀▀ █▀▀ █▄█ ▀
  ▀ ▀ ▀ ▀   ▀    ▀  ▀
  CDDA to FLAC ripper [v0.7.5]

✔ Drive ready — /dev/sr0 · 6 audio tracks (24:18)
✔ MusicBrainz match found

  ┌─ Disc Summary ───────────────────────────────────────
  │  Album    Example Album
  │  Artist   Example Band
  │  Date     2020-05-01 (orig. 1994)
  │  Label    Example Records · EXCD 01
  │  Genre    Rock, Indie
  │  Tracks   6 (24:18)
  │  Output   /home/user/Music
  │  Disc ID  xxxxxxxxxxxxxxxx.dhWa.0-
  ├──────────────────────────────────────────────────────
  │   1. One  3:42
  │   2. Two  4:15
  │   3. A third song  3:58
  │   4. Followed by another  4:21
  │   5. Almost done  3:50
  │   6. Finishing up  4:12
  └──────────────────────────────────────────────────────

  Ready to rip? [y/N] y

  [1/6] One -> /home/user/Music/Example Band/Example Album/01 - One.flac
  ◜ 💿 ████████████████░░░░░░░░░░░░░░░░░ [ 48%]  14.2x  ETA 0:08
```

Now, confirm and chill. Rippy will do the rest! 😀

Tracks are saved to `<base_path>/<Album Artist>/<Album>/<NN> - <Title>.flac` (with a `Disc_N/` subfolder for multi-disc albums) and tagged automatically with all available MusicBrainz metadata.

## Usage & Configuration

```bash
rippy                     # Autodetect CD drive (or use device from config.toml)
rippy -d /dev/sr1         # Use a specific CD drive
rippy --device=/dev/cdrom # Same, using long flag
rippy --help              # Show usage
rippy --version           # Show version
```

On first run, Rippy prompts for your music directory (defaulting to `$XDG_MUSIC_DIR` or `~/Music`) and saves it to `~/.config/rippy/config.toml`:

```toml
base_path = "/home/user/Music"
# Optional: pin a specific optical drive (leave omitted or empty to autodetect)
device = "/dev/sr0"
```

CLI `-d` / `--device` always overrides `config.toml`.

> **macOS note**: If Finder auto-mounts the audio CD and Rippy cannot open the drive, unmount the disc without ejecting first (`diskutil unmount /dev/diskN`).

## Installation

### Pre-built binaries

Download the latest tarball and `.sha256` checksum from [GitHub Releases](https://github.com/ElGraz/rippy/releases/latest):

- **Linux**: `rippy-linux-x86_64.tar.gz` and `rippy-linux-aarch64.tar.gz` (requires `libcdio` runtime libraries installed)
- **macOS (Apple Silicon)**: `rippy-macos-aarch64.tar.gz` (statically linked with `libcdio`, no extra runtime dependencies)

### System Dependencies (for building from source)

On Linux, Rippy links against `libcdio` (with `cdda` and `paranoia` support):

```bash
# Debian / Ubuntu
sudo apt-get install libcdio-dev libcdio-cdda-dev libcdio-paranoia-dev libclang-dev pkg-config

# Fedora
sudo dnf install libcdio-devel libcdio-paranoia-devel clang-devel pkgconf-pkg-config

# Arch Linux
sudo pacman -S libcdio libcdio-paranoia clang pkgconf
```

On macOS, Xcode Command Line Tools are enough (`libcdio-sys` automatically builds `libcdio` statically if not found via Homebrew):

```bash
xcode-select --install
```

### Building from Source

Requires Rust (2024 edition / `cargo`):

```bash
git clone https://github.com/ElGraz/rippy.git
cd rippy
cargo build --release
./target/release/rippy
```

Or run directly with `cargo run --release`.

## FLAC Metadata Tags

Rippy writes standard Vorbis comments compatible with MusicBrainz Picard and modern players:

- **Core**: `TITLE`, `ARTIST`, `ALBUM`, `ALBUMARTIST`, `ARTISTSORT`, `ALBUMARTISTSORT`, `GENRE`, `DATE`, `ORIGINALDATE`, `ORIGINALYEAR`
- **Track & Disc**: `TRACKNUMBER`, `TRACKTOTAL`, `TOTALTRACKS`, `DISCNUMBER`, `DISCTOTAL`, `TOTALDISCS`, `DISCSUBTITLE`, `COMPILATION`
- **Release info**: `LABEL`, `CATALOGNUMBER`, `BARCODE`, `ASIN`, `MEDIA`, `RELEASETYPE`, `RELEASESTATUS`, `RELEASEPACKAGING`, `RELEASECOUNTRY`, `SCRIPT`, `LANGUAGE`
- **MusicBrainz IDs**: `MUSICBRAINZ_DISCID`, `MUSICBRAINZ_ALBUMID`, `MUSICBRAINZ_RELEASEGROUPID`, `MUSICBRAINZ_TRACKID`, `MUSICBRAINZ_RELEASETRACKID`, `MUSICBRAINZ_ARTISTID`, `MUSICBRAINZ_ALBUMARTISTID`

## Future Enhancements

- Support custom file naming templates.
- Optional cover art embedding from the Cover Art Archive.
