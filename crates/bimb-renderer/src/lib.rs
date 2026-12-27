use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

/// Validates `index.html` in `project_dir` using `npx hyperframes check`.
pub fn check_composition(project_dir: &Path) -> Result<String> {
    let output = Command::new("npx")
        .args(["--yes", "hyperframes", "check"])
        .current_dir(project_dir)
        .output()
        .context("failed to execute `npx hyperframes check`")?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        bail!("hyperframes check failed:\n{combined}");
    }
    Ok(combined)
}

/// Renders a deterministic 9:16 MP4 via `npx hyperframes render` and verifies
/// the resulting video with `ffprobe`.
pub fn export_mp4(project_dir: &Path, output_mp4: &Path) -> Result<bimb_media::MediaProbe> {
    let abs_out = if output_mp4.is_absolute() {
        output_mp4.to_path_buf()
    } else {
        std::env::current_dir()?.join(output_mp4)
    };

    let output = Command::new("npx")
        .args(["--yes", "hyperframes", "render", "--output"])
        .arg(&abs_out)
        .current_dir(project_dir)
        .output()
        .context("failed to execute `npx hyperframes render`")?;

    if !output.status.success() {
        bail!(
            "hyperframes render failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    bimb_media::probe_media(&abs_out)
        .with_context(|| format!("rendered file verification failed: {}", abs_out.display()))
}

/// Option A preview hook: captures a deterministic frame snapshot from the
/// HyperFrames composition via headless Chromium for GPU compositing in GPUI.
pub fn render_preview_snapshot(
    project_dir: &Path,
    timestamp_s: f64,
    out_dir: &Path,
) -> Result<()> {
    let output = Command::new("npx")
        .args([
            "--yes",
            "hyperframes",
            "snapshot",
            "--at",
            &format!("{timestamp_s:.3}"),
            "--output",
        ])
        .arg(out_dir)
        .current_dir(project_dir)
        .output()
        .context("failed to execute `npx hyperframes snapshot`")?;

    if !output.status.success() {
        bail!(
            "hyperframes snapshot failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}
