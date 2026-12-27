use anyhow::{Context, Result};
use bimb_core::{
    MediaAsset, Project, compile_hyperframes, compute_cut_segments, group_words_into_cues,
    remap_words_to_timeline,
};
use bimb_library::StyleLibrary;
use clap::{Parser, Subcommand};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "bimb",
    about = "Bimb Studio CLI — local-first AI short-form video engine"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List available #Style presets
    Styles,
    /// Initialize a new Bimb project from raw talking-head footage
    Init {
        project_dir: PathBuf,
        #[arg(short, long)]
        input: PathBuf,
        #[arg(long, default_value = "marker-pop")]
        style: String,
        #[arg(long)]
        whisper_model: Option<PathBuf>,
        #[arg(long, default_value_t = false)]
        skip_transcribe: bool,
    },
    /// Compile project.json + #Style into HyperFrames index.html
    Build {
        project_dir: PathBuf,
        #[arg(long)]
        style: Option<String>,
    },
    /// Validate the generated HyperFrames composition
    Check { project_dir: PathBuf },
    /// Export a 1080x1920 MP4 reel via HyperFrames + FFmpeg
    Export {
        project_dir: PathBuf,
        #[arg(short, long, default_value = "out.mp4")]
        output: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let library = StyleLibrary::load_default();

    match cli.command {
        Commands::Styles => {
            println!("Available #Styles:");
            for s in library.list() {
                println!("  {:<22} ({}) — {}", s.display_name, s.id, s.description);
            }
        }
        Commands::Init {
            project_dir,
            input,
            style,
            whisper_model,
            skip_transcribe,
        } => {
            let style_spec = library.get(&style)?.clone();
            fs::create_dir_all(project_dir.join("media"))?;
            fs::create_dir_all(project_dir.join("transcripts"))?;
            fs::create_dir_all(project_dir.join("cache"))?;

            let file_name = input
                .file_name()
                .context("input file must have a filename")?
                .to_string_lossy()
                .to_string();
            let dest_media = project_dir.join("media").join(&file_name);
            fs::copy(&input, &dest_media).with_context(|| {
                format!(
                    "failed to copy {} to {}",
                    input.display(),
                    dest_media.display()
                )
            })?;

            println!("Probing {}...", dest_media.display());
            let probe = bimb_media::probe_media(&dest_media)?;
            let peaks = bimb_media::extract_waveform_peaks(&dest_media, 120).unwrap_or_default();

            let _ = bimb_media::extract_preview_frame(
                &dest_media,
                (probe.duration_s * 0.1).min(1.0),
                &project_dir.join("cache/preview.png"),
            );

            println!(
                "Detecting silences (threshold {} dB, min {:.2}s)...",
                style_spec.pacing.silence_threshold_db, style_spec.pacing.min_silence_duration_s
            );
            let silences = bimb_media::detect_silences(
                &dest_media,
                style_spec.pacing.silence_threshold_db,
                style_spec.pacing.min_silence_duration_s,
            )?;

            let project_name = project_dir
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "bimb-reel".to_string());

            let mut project = Project::new(project_name, style_spec.id.clone());
            let media_id = "m1".to_string();
            project.media.push(MediaAsset {
                id: media_id.clone(),
                relative_path: format!("media/{file_name}"),
                duration_s: probe.duration_s,
                width: probe.width,
                height: probe.height,
                fps: probe.fps,
                has_audio: probe.has_audio,
                waveform_peaks: peaks,
            });

            project.cuts = compute_cut_segments(
                &media_id,
                probe.duration_s,
                &silences,
                &style_spec.pacing,
            );

            if !skip_transcribe {
                if let Some(model) = resolve_whisper_model(whisper_model.as_deref()) {
                    println!("Transcribing with whisper-cli ({})...", model.display());
                    let wav = project_dir.join("cache/audio_16k.wav");
                    bimb_media::extract_audio_wav(&dest_media, &wav)?;
                    let prefix = project_dir.join("transcripts/m1");
                    let mut words = bimb_media::transcribe_words(&wav, &model, &prefix)?;
                    remap_words_to_timeline(&mut words, &project.cuts);
                    project.captions =
                        group_words_into_cues(&words, style_spec.caption.max_words_per_cue, 2.4);
                    project.words = words;
                } else {
                    println!(
                        "Note: no whisper GGML model found (pass --whisper-model <path> or set BIMB_WHISPER_MODEL). Continuing without transcript."
                    );
                }
            }

            let html = compile_hyperframes(&project, &style_spec);
            fs::write(project_dir.join("index.html"), html)?;
            project.save(&project_dir)?;
            project.snapshot_version(&project_dir, "Initial ingest & auto-cut")?;

            println!(
                "Initialized Bimb project at {} ({} cuts, {:.2}s -> {:.2}s, {} caption cues)",
                project_dir.display(),
                project.cuts.len(),
                probe.duration_s,
                project.total_duration_s(),
                project.captions.len(),
            );
        }
        Commands::Build { project_dir, style } => {
            let mut project = Project::load(&project_dir)?;
            if let Some(style_id) = style {
                project.active_style_id = library.get(&style_id)?.id.clone();
            }
            let style_spec = library.get(&project.active_style_id)?;

            remap_words_to_timeline(&mut project.words, &project.cuts);
            project.captions =
                group_words_into_cues(&project.words, style_spec.caption.max_words_per_cue, 2.4);

            let html = compile_hyperframes(&project, style_spec);
            fs::write(project_dir.join("index.html"), html)?;
            project.version += 1;
            project.save(&project_dir)?;
            project.snapshot_version(
                &project_dir,
                format!("Built with {}", style_spec.display_name),
            )?;

            println!(
                "Built v{} ({}) -> {}",
                project.version,
                style_spec.display_name,
                project_dir.join("index.html").display()
            );
        }
        Commands::Check { project_dir } => {
            let report = bimb_renderer::check_composition(&project_dir)?;
            println!("{report}");
        }
        Commands::Export {
            project_dir,
            output,
        } => {
            println!("Exporting 9:16 MP4 to {}...", output.display());
            let probe = bimb_renderer::export_mp4(&project_dir, &output)?;
            println!(
                "Exported {} ({}x{}, {:.2}s, audio={})",
                output.display(),
                probe.width,
                probe.height,
                probe.duration_s,
                probe.has_audio
            );
        }
    }

    Ok(())
}

fn resolve_whisper_model(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(env_path) = std::env::var("BIMB_WHISPER_MODEL") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let candidates = [
        format!("{home}/.cache/whisper/ggml-base.en.bin"),
        format!("{home}/.cache/whisper/ggml-small.en.bin"),
        "/opt/homebrew/share/whisper-cpp/ggml-base.en.bin".to_string(),
    ];
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}
