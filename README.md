# Rippy — CLI Audio CD to Lossless FLAC Ripper for Linux & macOS

**Rippy** is a fast, minimalist **command-line audio CD (CDDA) to lossless FLAC ripper** for **Linux and macOS**, written in Rust. It combines **`libcdio` / `cdparanoia` error correction** with automatic **MusicBrainz** Disc ID lookup and **Picard-compatible Vorbis tagging** in a single binary — zero shell-script glue or bloated GUI required.

[![Test](https://github.com/ElGraz/rippy-cd/actions/workflows/test.yml/badge.svg)](https://github.com/ElGraz/rippy-cd/actions/workflows/test.yml)
[![Release](https://img.shields.io/github/v/release/ElGraz/rippy-cd)](https://github.com/ElGraz/rippy-cd/releases/latest)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](https://github.com/ElGraz/rippy-cd/blob/main/LICENSE)

## Why Rippy?

I like my physical media, but sometimes it is convenient to have a lossless digital copy at hand.

Existing CD ripping software on Linux and macOS is often either "too much" (heavy desktop GUIs) or "too old" (fragile chains of Perl/Python/shell wrappers like `abcde`, `whipper`, or `morituri` that break across distro upgrades, or Windows-only tools like Exact Audio Copy / EAC and dBpoweramp).

Ripping an audio CD to properly tagged FLAC files should be effortless — insert a disc, run one command, confirm, and get clean, accurately extracted, MusicBrainz-tagged `.flac` tracks. So I built **Rippy**.

## Features

Rips audio CDs (CDDA) to lossless FLAC with automatic MusicBrainz metadata tagging — just what's needed, simple and efficient:

- **Accurate CDDA extraction** via `libcdio` and `cdparanoia` error correction (handles jitter, scratches, Mixed-Mode, and Enhanced / multisession CDs).
- **Automatic MusicBrainz lookup** using the computed Disc ID, with interactive selection for multi-release matches, CDStub fallback, and a direct submission URL for unknown discs.
- **Rich Picard-compatible FLAC tags** (Vorbis comments) written automatically — artist & sort names, release/original dates, genres, labels, catalog numbers, multi-disc info, compilation flags, and MusicBrainz IDs.
- **Pipelined & atomic output**: overlaps CDDA sector reads with background FLAC encoding, writing to `.part` files before renaming so an interrupted rip (`Ctrl+C`) never leaves half-written FLACs behind, with sanitized cross-platform filenames.
- **Smooth terminal UI**: live spinners during drive/lookup steps, smooth progress bar with paranoia status icons, read speed (`x`), ETA, and a post-rip health summary.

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
# Optional: customize directory layout under base_path (default shown)
disc_path_pattern = "{album_artist}/{album}/{disc_dir}"
# Optional: customize song filename stem without .flac (default shown)
track_filename_pattern = "{number:02} - {title}"
```

CLI `-d` / `--device` always overrides `config.toml`.

#### Naming Pattern Placeholders

Both `disc_path_pattern` and `track_filename_pattern` use `{field}` placeholders drawn from Rippy's track and album metadata (numeric fields also accept zero-padding like `{number:02}` or `{disc_number:02}`; empty directory segments such as `{disc_dir}` on single-disc albums are omitted automatically):

- **Track**: `number`, `title`, `artist`, `artist_sort`, `track_id`, `release_track_id`
- **Album**: `album` (`album_title`), `album_artist`, `album_artist_sort`, `disc_number`, `disc_count`, `disc_dir` (`Disc_<N>` when `disc_count > 1`), `disc_subtitle`, `date`, `year`, `original_date`, `original_year`, `genre`, `label`, `catalog_number`, `country`, `media_format`, `packaging`, `release_status`, `release_type`, `barcode`, `asin`, `script`, `language`, `album_id`, `disc_id`, `release_group_id`

> **macOS note**: If Finder auto-mounts the audio CD and Rippy cannot open the drive, unmount the disc without ejecting first (`diskutil unmount /dev/diskN`).

## Installation

### Pre-built binaries

Download the latest tarball and `.sha256` checksum from [GitHub Releases](https://github.com/ElGraz/rippy-cd/releases/latest):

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

### Install with Cargo

Once system dependencies are installed (see above), you can install `rippy` directly with Cargo:

```bash
cargo install --git https://github.com/ElGraz/rippy-cd
```

### Building from Source

Requires Rust (2024 edition / `cargo`):

```bash
git clone https://github.com/ElGraz/rippy-cd.git
cd rippy-cd
cargo build --release
./target/release/rippy
```

Or run directly with `cargo run --release`.

## FLAC Metadata Tags

Rippy writes standard Vorbis comments compatible with MusicBrainz Picard, Navidrome, Jellyfin, Plex, MPD, and modern audio players:

- **Core**: `TITLE`, `ARTIST`, `ALBUM`, `ALBUMARTIST`, `ARTISTSORT`, `ALBUMARTISTSORT`, `GENRE`, `DATE`, `ORIGINALDATE`, `ORIGINALYEAR`
- **Track & Disc**: `TRACKNUMBER`, `TRACKTOTAL`, `TOTALTRACKS`, `DISCNUMBER`, `DISCTOTAL`, `TOTALDISCS`, `DISCSUBTITLE`, `COMPILATION`
- **Release info**: `LABEL`, `CATALOGNUMBER`, `BARCODE`, `ASIN`, `MEDIA`, `RELEASETYPE`, `RELEASESTATUS`, `RELEASEPACKAGING`, `RELEASECOUNTRY`, `SCRIPT`, `LANGUAGE`
- **MusicBrainz IDs**: `MUSICBRAINZ_DISCID`, `MUSICBRAINZ_ALBUMID`, `MUSICBRAINZ_RELEASEGROUPID`, `MUSICBRAINZ_TRACKID`, `MUSICBRAINZ_RELEASETRACKID`, `MUSICBRAINZ_ARTISTID`, `MUSICBRAINZ_ALBUMARTISTID`

## Rippy vs. Other Linux & macOS CD Rippers

| Tool | Interface | Language | Paranoia Error Correction | Automatic MusicBrainz FLAC Tagging | Setup Complexity |
| --- | --- | --- | --- | --- | --- |
| **Rippy** | CLI / TUI | Rust | Yes (`libcdio-paranoia`) | Built-in (Picard-compatible Vorbis tags + CDStub fallback) | Single binary, zero config needed |
| `abcde` | CLI | Shell / Perl | External (`cdparanoia`) | External tools & config scripts | Large `.abcde.conf` + many helper binaries |
| `whipper` | CLI | Python | External (`cd-paranoia`) | Built-in | Python runtime + `cd-paranoia` + `cdrdao` |
| Fre:ac / Asunder | GUI | C++ / C | Yes | Partial / CDDB / MusicBrainz | Full desktop GUI environment |

## FAQ

### How do I rip an audio CD to lossless FLAC on Linux or macOS from the terminal?
Install `rippy`, insert an audio CD into your optical drive, and run `rippy`. It automatically detects your drive (e.g. `/dev/sr0` on Linux or `/dev/diskN` on macOS), computes the MusicBrainz Disc ID, fetches track and album metadata, and encodes every track to highest-compression lossless FLAC.

### Does Rippy handle scratched CDs, Enhanced CDs (CD-Extra), and multi-disc albums?
Yes. Rippy uses `libcdio-paranoia` to correct jitter and recover from scratches (reporting any sector issues in a post-rip summary), handles Enhanced / multisession CDs without reading into trailing data tracks, and automatically organizes multi-disc releases into `Disc_N/` subfolders with `DISCNUMBER` and `DISCTOTAL` tags.

## Future Enhancements

- Optional cover art embedding from the Cover Art Archive.

## License

Licensed under the [GNU General Public License v3.0 or later (`GPL-3.0-or-later`)](LICENSE).
