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

# Launch Bimb Studio desktop app
cargo run -p bimb-app -- ./my-reel
```
