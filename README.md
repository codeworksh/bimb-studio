# Bimb Studio *(बिंब)*

A local-first, cross-platform AI short-form video studio built in **Rust + GPUI**, powered by **HyperFrames**, **FFmpeg**, **`whisper.cpp`**, and your own **BYO AI Agent CLI** (Claude Code, Codex CLI, or Gemini CLI).

## Workspace Crates

| Crate | Purpose |
| :--- | :--- |
| `bimb-core` | Pure Rust project schema (`project.json`), silence-to-cut math, word timestamp remapping, and HyperFrames 1080×1920 `index.html` compiler |
| `bimb-library` | Loader for portable `#Style` presets (`library/styles/`) |
| `bimb-media` | Local FFmpeg probe, `silencedetect`, waveform peaks, preview frame extraction, and `whisper-cli` transcription |
| `bimb-renderer` | HyperFrames validation (`check`), deterministic MP4 export (`render`), and Option A preview snapshot bridge |
| `bimb-cli` | Headless CLI (`bimb init`, `bimb build`, `bimb check`, `bimb export`, `bimb styles`) |
| `bimb-app` | Native GPU-accelerated **Bimb Studio** desktop shell (macOS / Windows / Linux) |

## Quick Start

```bash
# List starter #Style presets
cargo run -p bimb-cli -- styles

# Ingest a raw talking-head clip (auto-cut silences + optional whisper.cpp transcript)
cargo run -p bimb-cli -- init ./my-reel --input ./raw.mp4 --style marker-pop

# Rebuild HyperFrames index.html with another style
cargo run -p bimb-cli -- build ./my-reel --style neon-kinetic

# Validate & export 1080x1920 MP4
cargo run -p bimb-cli -- check ./my-reel
cargo run -p bimb-cli -- export ./my-reel --output ./my-reel.mp4

# Launch the new video workspace
cargo run -p bimb-app

# Open a saved project directly in the editor
cargo run -p bimb-app -- ./my-reel
```

In **New video**, drop one local clip onto the composer or choose **Media**. Pick a caption preset, click the arrow and choose a new project folder name. Bimb copies the clip there and runs the same local import as `bimb init`. Keep FFmpeg and ffprobe on your PATH. For automatic captions, configure `BIMB_WHISPER_MODEL` and install whisper-cli.

Use **Library** to reopen a project folder or return to the current reel. **Styles** updates the current reel when opened from the editor and the next import when opened from New video. The editor uses a still preview with selectable caption cues. Use **Build HTML** to save changes to a disk project and the CLI to export an MP4.
