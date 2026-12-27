use anyhow::{Context, Result};
use bimb_core::{
    MediaAsset, Project, StyleSpec, compile_hyperframes, compute_cut_segments,
    group_words_into_cues, remap_words_to_timeline,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Shared local ingest for the CLI and desktop composer.
pub fn ingest(
    project_dir: &Path,
    input: &Path,
    style_spec: &StyleSpec,
    whisper_model: Option<&Path>,
    skip_transcribe: bool,
) -> Result<Project> {
    fs::create_dir_all(project_dir.join("media"))?;
    fs::create_dir_all(project_dir.join("transcripts"))?;
    fs::create_dir_all(project_dir.join("cache"))?;

    let file_name = input
        .file_name()
        .context("input file must have a filename")?
        .to_string_lossy()
        .to_string();
    let dest_media = project_dir.join("media").join(&file_name);
    fs::copy(input, &dest_media).with_context(|| {
        format!(
            "failed to copy {} to {}",
            input.display(),
            dest_media.display()
        )
    })?;

    println!("Probing {}...", dest_media.display());
    let probe = crate::probe_media(&dest_media)?;
    let peaks = crate::extract_waveform_peaks(&dest_media, 120).unwrap_or_default();

    let _ = crate::extract_preview_frame(
        &dest_media,
        (probe.duration_s * 0.1).min(1.0),
        &project_dir.join("cache/preview.png"),
    );

    println!(
        "Detecting silences (threshold {} dB, min {:.2}s)...",
        style_spec.pacing.silence_threshold_db, style_spec.pacing.min_silence_duration_s
    );
    let silences = if probe.has_audio {
        crate::detect_silences(
            &dest_media,
            style_spec.pacing.silence_threshold_db,
            style_spec.pacing.min_silence_duration_s,
        )?
    } else {
        Vec::new()
    };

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

    project.cuts = compute_cut_segments(&media_id, probe.duration_s, &silences, &style_spec.pacing);

    if probe.has_audio && !skip_transcribe {
        if let Some(model) = resolve_whisper_model(whisper_model) {
            println!("Transcribing with whisper-cli ({})...", model.display());
            let wav = project_dir.join("cache/audio_16k.wav");
            crate::extract_audio_wav(&dest_media, &wav)?;
            let prefix = project_dir.join("transcripts/m1");
            let mut words = crate::transcribe_words(&wav, &model, &prefix)?;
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

    let html = compile_hyperframes(&project, style_spec);
    fs::write(project_dir.join("index.html"), html)?;
    project.save(project_dir)?;
    project.snapshot_version(project_dir, "Initial ingest & auto-cut")?;

    Ok(project)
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
