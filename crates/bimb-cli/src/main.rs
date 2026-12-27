use anyhow::Result;
use bimb_core::{Project, compile_hyperframes, group_words_into_cues, remap_words_to_timeline};
use bimb_library::StyleLibrary;
use clap::{Parser, Subcommand};
use std::fs;
use std::path::PathBuf;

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
            let project = bimb_media::ingest(
                &project_dir,
                &input,
                &style_spec,
                whisper_model.as_deref(),
                skip_transcribe,
            )?;
            println!(
                "Initialized Bimb project at {} ({} cuts, {:.2}s -> {:.2}s, {} caption cues)",
                project_dir.display(),
                project.cuts.len(),
                project.media[0].duration_s,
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
