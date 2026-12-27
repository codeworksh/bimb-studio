use anyhow::Result;
use bimb_agent::{
    AgentProvider, AgentTurnRequest, build_turn_prompt, default_system_prompt,
    detect_available_providers, list_versions, rollback_to_version, run_agent_turn,
};
use bimb_core::{Project, compile_hyperframes, group_words_into_cues, remap_words_to_timeline};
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
    /// Show detected local BYO agent CLIs (Claude Code, Codex CLI, Gemini CLI)
    Agents,
    /// Run a BYO agent editing turn on a project with pre/post version snapshots
    Prompt {
        project_dir: PathBuf,
        #[arg(long, default_value = "claude")]
        provider: AgentProvider,
        /// Optional model override passed to the provider CLI
        #[arg(long)]
        model: Option<String>,
        /// Natural-language editing instruction
        instruction: String,
    },
    /// List saved project version snapshots
    Versions { project_dir: PathBuf },
    /// Roll back a project to a prior version snapshot and recompile index.html
    Rollback {
        project_dir: PathBuf,
        #[arg(long)]
        version: u32,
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
        Commands::Agents => {
            let providers = detect_available_providers();
            println!("Detected BYO Agent CLIs:");
            for p in providers {
                let status = if p.available { "available" } else { "not found" };
                let detail = match (&p.path, &p.version) {
                    (Some(path), Some(ver)) => format!("{} ({})", path.display(), ver),
                    (Some(path), None) => path.display().to_string(),
                    (None, _) => format!("install `{}` and ensure it is on PATH", p.binary),
                };
                println!(
                    "  {:<12} ({:<6}) [{:<9}] — {}",
                    p.provider.display_name(),
                    p.provider.id(),
                    status,
                    detail
                );
            }
        }
        Commands::Prompt {
            project_dir,
            provider,
            model,
            instruction,
        } => {
            let mut project = Project::load(&project_dir)?;
            let style_spec = library.get(&project.active_style_id)?;

            let summary_hint = truncate_summary(&instruction, 72);
            let pre_version = snapshot_next_version(
                &mut project,
                &project_dir,
                format!("Pre-turn ({}): {}", provider.id(), summary_hint),
            )?;
            println!(
                "Saved pre-turn snapshot v{} for {}...",
                pre_version,
                provider.display_name()
            );

            let turn_prompt = build_turn_prompt(
                &project,
                style_spec,
                &instruction,
                &project.annotations,
                &[],
            );
            let mut request = AgentTurnRequest::new(provider, &project_dir, turn_prompt);
            request.system_prompt = Some(default_system_prompt());
            request.model = model;

            let result = run_agent_turn(&request)?;

            let mut updated_project = Project::load(&project_dir).unwrap_or(project);
            let post_version = snapshot_next_version(
                &mut updated_project,
                &project_dir,
                format!("Post-turn ({}): {}", provider.id(), summary_hint),
            )?;

            if !result.final_text.trim().is_empty() {
                println!("{}", result.final_text.trim());
            } else if !result.raw_stderr.trim().is_empty() {
                eprintln!("{}", result.raw_stderr.trim());
            }
            println!(
                "Completed {} turn (exit={}, success={}); saved post-turn snapshot v{}",
                provider.display_name(),
                result.exit_code,
                result.success,
                post_version
            );

            if !result.success {
                anyhow::bail!(
                    "{} exited with code {}",
                    provider.display_name(),
                    result.exit_code
                );
            }
        }
        Commands::Versions { project_dir } => {
            let versions = list_versions(&project_dir)?;
            if versions.is_empty() {
                println!("No version snapshots found in {}", project_dir.display());
            } else {
                println!("Version snapshots ({}):", versions.len());
                for snap in versions {
                    println!(
                        "  v{:<3} {} | {:<18} | {:>5.2}s | {} cuts — {}",
                        snap.version,
                        snap.created_at.format("%Y-%m-%d %H:%M:%S UTC"),
                        snap.project.active_style_id,
                        snap.project.total_duration_s(),
                        snap.project.cuts.len(),
                        snap.summary
                    );
                }
            }
        }
        Commands::Rollback {
            project_dir,
            version,
        } => {
            let restored = rollback_to_version(&project_dir, version, &library)?;
            println!(
                "Rolled back to v{} -> saved as v{} ({}) and recompiled {}",
                version,
                restored.version,
                restored.active_style_id,
                project_dir.join("index.html").display()
            );
        }
    }

    Ok(())
}

fn snapshot_next_version(
    project: &mut Project,
    project_dir: &Path,
    summary: String,
) -> Result<u32> {
    let max_existing = list_versions(project_dir)?
        .into_iter()
        .map(|s| s.version)
        .max()
        .unwrap_or(0);
    let next = max_existing.max(project.version) + 1;
    project.version = next;
    project.save(project_dir)?;
    project.snapshot_version(project_dir, summary)?;
    Ok(next)
}

fn truncate_summary(s: &str, max_chars: usize) -> String {
    let compact = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = compact.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_agent_and_version_subcommands() {
        let cli = Cli::try_parse_from(["bimb", "agents"]).unwrap();
        assert!(matches!(cli.command, Commands::Agents));

        let cli = Cli::try_parse_from([
            "bimb",
            "prompt",
            "/tmp/reel",
            "--provider",
            "codex",
            "Tighten the intro",
        ])
        .unwrap();
        match cli.command {
            Commands::Prompt {
                project_dir,
                provider,
                instruction,
                ..
            } => {
                assert_eq!(project_dir, PathBuf::from("/tmp/reel"));
                assert_eq!(provider, AgentProvider::CodexCli);
                assert_eq!(instruction, "Tighten the intro");
            }
            _ => panic!("expected Prompt command"),
        }

        let cli = Cli::try_parse_from(["bimb", "versions", "/tmp/reel"]).unwrap();
        assert!(matches!(cli.command, Commands::Versions { .. }));

        let cli =
            Cli::try_parse_from(["bimb", "rollback", "/tmp/reel", "--version", "2"]).unwrap();
        match cli.command {
            Commands::Rollback {
                project_dir,
                version,
            } => {
                assert_eq!(project_dir, PathBuf::from("/tmp/reel"));
                assert_eq!(version, 2);
            }
            _ => panic!("expected Rollback command"),
        }
    }
}
