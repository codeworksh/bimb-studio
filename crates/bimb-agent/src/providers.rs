use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::env;
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentProvider {
    ClaudeCode,
    CodexCli,
    GeminiCli,
}

impl AgentProvider {
    pub fn all() -> &'static [AgentProvider] {
        &[
            AgentProvider::ClaudeCode,
            AgentProvider::CodexCli,
            AgentProvider::GeminiCli,
        ]
    }

    pub fn id(&self) -> &'static str {
        match self {
            AgentProvider::ClaudeCode => "claude",
            AgentProvider::CodexCli => "codex",
            AgentProvider::GeminiCli => "gemini",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            AgentProvider::ClaudeCode => "Claude Code",
            AgentProvider::CodexCli => "Codex CLI",
            AgentProvider::GeminiCli => "Gemini CLI",
        }
    }

    pub fn binary_name(&self) -> &'static str {
        match self {
            AgentProvider::ClaudeCode => "claude",
            AgentProvider::CodexCli => "codex",
            AgentProvider::GeminiCli => "gemini",
        }
    }
}

impl fmt::Display for AgentProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

impl FromStr for AgentProvider {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claudecode" => Ok(AgentProvider::ClaudeCode),
            "codex" | "codex-cli" | "codexcli" => Ok(AgentProvider::CodexCli),
            "gemini" | "gemini-cli" | "geminicli" => Ok(AgentProvider::GeminiCli),
            other => Err(anyhow!(
                "unknown agent provider '{}' (expected: claude, codex, gemini)",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedProvider {
    pub provider: AgentProvider,
    pub binary: String,
    pub path: Option<PathBuf>,
    pub available: bool,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTurnRequest {
    pub provider: AgentProvider,
    pub project_dir: PathBuf,
    pub prompt: String,
    pub system_prompt: Option<String>,
    pub model: Option<String>,
    pub extra_args: Vec<String>,
}

impl AgentTurnRequest {
    pub fn new(
        provider: AgentProvider,
        project_dir: impl Into<PathBuf>,
        prompt: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            project_dir: project_dir.into(),
            prompt: prompt.into(),
            system_prompt: None,
            model: None,
            extra_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentStreamEvent {
    System {
        subtype: Option<String>,
        session_id: Option<String>,
    },
    AssistantText {
        text: String,
    },
    ToolUse {
        name: String,
        input_summary: Option<String>,
    },
    ToolResult {
        output_summary: Option<String>,
        is_error: bool,
    },
    Result {
        text: Option<String>,
        is_error: bool,
        session_id: Option<String>,
        cost_usd: Option<String>,
    },
    Raw {
        line: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTurnResult {
    pub provider: AgentProvider,
    pub exit_code: i32,
    pub success: bool,
    pub final_text: String,
    pub events: Vec<AgentStreamEvent>,
    pub raw_stdout: String,
    pub raw_stderr: String,
    pub session_id: Option<String>,
}

/// Detects locally installed BYO agent CLIs (`claude`, `codex`, `gemini`) on `PATH`.
pub fn detect_available_providers() -> Vec<DetectedProvider> {
    AgentProvider::all()
        .iter()
        .copied()
        .map(|provider| {
            let binary = provider.binary_name();
            let path = find_binary_in_path(binary);
            let available = path.is_some();
            let version = path.as_deref().and_then(probe_binary_version);
            DetectedProvider {
                provider,
                binary: binary.to_string(),
                path,
                available,
                version,
            }
        })
        .collect()
}

fn find_binary_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if is_executable(&candidate) {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{binary}.{ext}"));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn probe_binary_version(path: &Path) -> Option<String> {
    let output = Command::new(path).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ToOwned::to_owned)
}

/// Builds the CLI invocation `(binary, args, optional_stdin)` for a provider turn.
pub fn build_provider_command(request: &AgentTurnRequest) -> (String, Vec<String>, Option<String>) {
    let binary = request.provider.binary_name().to_string();
    let mut args = Vec::new();

    match request.provider {
        AgentProvider::ClaudeCode => {
            args.push("-p".to_string());
            args.push("--output-format".to_string());
            args.push("stream-json".to_string());
            args.push("--verbose".to_string());
            if let Some(sys) = request
                .system_prompt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                args.push("--append-system-prompt".to_string());
                args.push(sys.to_string());
            }
            if let Some(model) = request
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.extend(request.extra_args.iter().cloned());
            (binary, args, Some(request.prompt.clone()))
        }
        AgentProvider::CodexCli => {
            args.push("exec".to_string());
            args.push("--json".to_string());
            if let Some(model) = request
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.extend(request.extra_args.iter().cloned());
            let combined_prompt = combine_system_and_user(&request.system_prompt, &request.prompt);
            args.push(combined_prompt);
            (binary, args, None)
        }
        AgentProvider::GeminiCli => {
            if let Some(model) = request
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                args.push("-m".to_string());
                args.push(model.to_string());
            }
            args.extend(request.extra_args.iter().cloned());
            let combined_prompt = combine_system_and_user(&request.system_prompt, &request.prompt);
            args.push("-p".to_string());
            args.push(combined_prompt);
            (binary, args, None)
        }
    }
}

fn combine_system_and_user(system_prompt: &Option<String>, user_prompt: &str) -> String {
    match system_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sys) => format!("{sys}\n\n{user_prompt}"),
        None => user_prompt.to_string(),
    }
}

/// Helper for building a `codex app-server` JSON-RPC 2.0 request payload.
pub fn build_codex_rpc_turn_request(id: u64, prompt: &str, cwd: &Path) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "turn/start",
        "params": {
            "cwd": cwd.display().to_string(),
            "input": [
                {
                    "type": "text",
                    "text": prompt,
                }
            ]
        }
    })
}

/// Runs a single BYO agent turn as a subprocess with `current_dir = request.project_dir`.
pub fn run_agent_turn(request: &AgentTurnRequest) -> Result<AgentTurnResult> {
    if !request.project_dir.is_dir() {
        return Err(anyhow!(
            "project directory does not exist: {}",
            request.project_dir.display()
        ));
    }

    let (binary, args, stdin_payload) = build_provider_command(request);
    let mut cmd = Command::new(&binary);
    cmd.args(&args)
        .current_dir(&request.project_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if stdin_payload.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd.spawn().with_context(|| {
        format!(
            "failed to launch {} ('{}') in {}. Is it installed and on PATH?",
            request.provider.display_name(),
            binary,
            request.project_dir.display()
        )
    })?;

    if let Some(payload) = stdin_payload {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(payload.as_bytes())
                .context("failed to write prompt to agent stdin")?;
        }
    }

    let output = child
        .wait_with_output()
        .with_context(|| format!("failed waiting for {} process", request.provider))?;

    let raw_stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let raw_stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let exit_code = output.status.code().unwrap_or(-1);

    let (events, final_text, session_id) = match request.provider {
        AgentProvider::ClaudeCode => parse_claude_stream_json(&raw_stdout),
        AgentProvider::CodexCli => parse_codex_json_events(&raw_stdout),
        AgentProvider::GeminiCli => {
            let trimmed = raw_stdout.trim().to_string();
            let events = if trimmed.is_empty() {
                Vec::new()
            } else {
                vec![AgentStreamEvent::AssistantText {
                    text: trimmed.clone(),
                }]
            };
            (events, trimmed, None)
        }
    };

    let result_flagged_error = events.iter().any(|ev| {
        matches!(
            ev,
            AgentStreamEvent::Result {
                is_error: true,
                ..
            }
        )
    });

    Ok(AgentTurnResult {
        provider: request.provider,
        exit_code,
        success: output.status.success() && !result_flagged_error,
        final_text,
        events,
        raw_stdout,
        raw_stderr,
        session_id,
    })
}

/// Parses Claude Code `--output-format stream-json --verbose` NDJSON stdout into structured events.
pub fn parse_claude_stream_json(stdout: &str) -> (Vec<AgentStreamEvent>, String, Option<String>) {
    let mut events = Vec::new();
    let mut assistant_chunks = Vec::new();
    let mut result_text: Option<String> = None;
    let mut session_id: Option<String> = None;

    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            events.push(AgentStreamEvent::Raw {
                line: line.to_string(),
            });
            continue;
        };

        if let Some(sid) = val.get("session_id").and_then(Value::as_str) {
            if !sid.is_empty() {
                session_id = Some(sid.to_string());
            }
        }

        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "system" => {
                events.push(AgentStreamEvent::System {
                    subtype: val
                        .get("subtype")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    session_id: val
                        .get("session_id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                });
            }
            "assistant" => {
                if let Some(content) = val
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for item in content {
                        match item.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text" => {
                                if let Some(text) = item.get("text").and_then(Value::as_str) {
                                    if !text.is_empty() {
                                        assistant_chunks.push(text.to_string());
                                        events.push(AgentStreamEvent::AssistantText {
                                            text: text.to_string(),
                                        });
                                    }
                                }
                            }
                            "tool_use" => {
                                let name = item
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("unknown")
                                    .to_string();
                                let input_summary = item
                                    .get("input")
                                    .map(|v| truncate_compact(&v.to_string(), 160));
                                events.push(AgentStreamEvent::ToolUse {
                                    name,
                                    input_summary,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
            "user" => {
                if let Some(content) = val
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for item in content {
                        if item.get("type").and_then(Value::as_str) == Some("tool_result") {
                            let is_error = item
                                .get("is_error")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let output_summary = item.get("content").map(|c| match c {
                                Value::String(s) => truncate_compact(s, 160),
                                other => truncate_compact(&other.to_string(), 160),
                            });
                            events.push(AgentStreamEvent::ToolResult {
                                output_summary,
                                is_error,
                            });
                        }
                    }
                }
            }
            "result" => {
                let text = val
                    .get("result")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let is_error = val
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let cost_usd = val
                    .get("total_cost_usd")
                    .or_else(|| val.get("cost_usd"))
                    .and_then(Value::as_f64)
                    .map(|c| format!("{c:.6}"));
                let sid = val
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                if let Some(ref t) = text {
                    if !t.trim().is_empty() {
                        result_text = Some(t.clone());
                    }
                }
                events.push(AgentStreamEvent::Result {
                    text,
                    is_error,
                    session_id: sid,
                    cost_usd,
                });
            }
            _ => {
                events.push(AgentStreamEvent::Raw {
                    line: line.to_string(),
                });
            }
        }
    }

    let final_text = result_text.unwrap_or_else(|| assistant_chunks.join("\n"));
    (events, final_text, session_id)
}

/// Parses `codex exec --json` NDJSON stdout into structured events.
pub fn parse_codex_json_events(stdout: &str) -> (Vec<AgentStreamEvent>, String, Option<String>) {
    let mut events = Vec::new();
    let mut assistant_chunks = Vec::new();
    let mut session_id: Option<String> = None;

    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            events.push(AgentStreamEvent::Raw {
                line: line.to_string(),
            });
            continue;
        };

        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "thread.started" => {
                let tid = val
                    .get("thread_id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                if tid.is_some() {
                    session_id = tid.clone();
                }
                events.push(AgentStreamEvent::System {
                    subtype: Some("thread.started".to_string()),
                    session_id: tid,
                });
            }
            "item.completed" => {
                if let Some(item) = val.get("item") {
                    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                    match item_type {
                        "agent_message" => {
                            if let Some(text) = item.get("text").and_then(Value::as_str) {
                                if !text.is_empty() {
                                    assistant_chunks.push(text.to_string());
                                    events.push(AgentStreamEvent::AssistantText {
                                        text: text.to_string(),
                                    });
                                }
                            }
                        }
                        "command_execution" | "file_change" => {
                            let summary = item
                                .get("command")
                                .or_else(|| item.get("changes"))
                                .map(|v| truncate_compact(&v.to_string(), 160));
                            events.push(AgentStreamEvent::ToolUse {
                                name: item_type.to_string(),
                                input_summary: summary,
                            });
                        }
                        _ => {
                            events.push(AgentStreamEvent::Raw {
                                line: line.to_string(),
                            });
                        }
                    }
                }
            }
            "turn.completed" => {
                events.push(AgentStreamEvent::Result {
                    text: assistant_chunks.last().cloned(),
                    is_error: false,
                    session_id: session_id.clone(),
                    cost_usd: None,
                });
            }
            "error" | "turn.failed" => {
                let msg = val
                    .get("message")
                    .or_else(|| val.get("error").and_then(|e| e.get("message")))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                events.push(AgentStreamEvent::Result {
                    text: msg,
                    is_error: true,
                    session_id: session_id.clone(),
                    cost_usd: None,
                });
            }
            _ => {
                events.push(AgentStreamEvent::Raw {
                    line: line.to_string(),
                });
            }
        }
    }

    let final_text = if assistant_chunks.is_empty() {
        stdout.trim().to_string()
    } else {
        assistant_chunks.join("\n")
    };
    (events, final_text, session_id)
}

fn truncate_compact(s: &str, max_chars: usize) -> String {
    let single_line = s.replace(['\n', '\r'], " ");
    let mut chars = single_line.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        truncated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_provider_aliases() {
        assert_eq!(
            "claude".parse::<AgentProvider>().unwrap(),
            AgentProvider::ClaudeCode
        );
        assert_eq!(
            "claude-code".parse::<AgentProvider>().unwrap(),
            AgentProvider::ClaudeCode
        );
        assert_eq!(
            "codex".parse::<AgentProvider>().unwrap(),
            AgentProvider::CodexCli
        );
        assert_eq!(
            "GEMINI".parse::<AgentProvider>().unwrap(),
            AgentProvider::GeminiCli
        );
        assert!("unknown".parse::<AgentProvider>().is_err());
    }

    #[test]
    fn builds_expected_cli_commands() {
        let mut req = AgentTurnRequest::new(
            AgentProvider::ClaudeCode,
            "/tmp/project",
            "Tighten the intro cut",
        );
        req.system_prompt = Some("Use HyperFrames contract.".into());
        let (bin, args, stdin) = build_provider_command(&req);
        assert_eq!(bin, "claude");
        assert_eq!(
            args,
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--append-system-prompt",
                "Use HyperFrames contract."
            ]
        );
        assert_eq!(stdin.as_deref(), Some("Tighten the intro cut"));

        let codex_req =
            AgentTurnRequest::new(AgentProvider::CodexCli, "/tmp/project", "Add punch-in");
        let (bin, args, stdin) = build_provider_command(&codex_req);
        assert_eq!(bin, "codex");
        assert_eq!(args, vec!["exec", "--json", "Add punch-in"]);
        assert!(stdin.is_none());

        let gemini_req =
            AgentTurnRequest::new(AgentProvider::GeminiCli, "/tmp/project", "Fix caption");
        let (bin, args, stdin) = build_provider_command(&gemini_req);
        assert_eq!(bin, "gemini");
        assert_eq!(args, vec!["-p", "Fix caption"]);
        assert!(stdin.is_none());
    }

    #[test]
    fn parses_claude_stream_json_events() {
        let ndjson = r#"
{"type":"system","subtype":"init","session_id":"sess-123"}
{"type":"assistant","message":{"content":[{"type":"text","text":"Checking project.json..."},{"type":"tool_use","name":"Edit","input":{"file_path":"index.html"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","content":"Updated index.html","is_error":false}]}}
{"type":"result","subtype":"success","is_error":false,"result":"Updated captions and recompiled.","session_id":"sess-123","total_cost_usd":0.0145}
"#;

        let (events, final_text, session_id) = parse_claude_stream_json(ndjson);
        assert_eq!(session_id.as_deref(), Some("sess-123"));
        assert_eq!(final_text, "Updated captions and recompiled.");
        assert_eq!(events.len(), 5);
        assert!(matches!(
            &events[0],
            AgentStreamEvent::System {
                subtype: Some(s),
                session_id: Some(sid)
            } if s == "init" && sid == "sess-123"
        ));
        assert!(matches!(
            &events[1],
            AgentStreamEvent::AssistantText { text } if text == "Checking project.json..."
        ));
        assert!(matches!(
            &events[2],
            AgentStreamEvent::ToolUse { name, .. } if name == "Edit"
        ));
        assert!(matches!(
            &events[3],
            AgentStreamEvent::ToolResult {
                is_error: false,
                ..
            }
        ));
        assert!(matches!(
            &events[4],
            AgentStreamEvent::Result {
                is_error: false,
                cost_usd: Some(c),
                ..
            } if c == "0.014500"
        ));
    }

    #[test]
    fn parses_codex_ndjson_events() {
        let ndjson = r#"
{"type":"thread.started","thread_id":"thr-9"}
{"type":"item.completed","item":{"type":"command_execution","command":"ls -la"}}
{"type":"item.completed","item":{"type":"agent_message","text":"Done tightening the cuts."}}
{"type":"turn.completed"}
"#;
        let (events, final_text, session_id) = parse_codex_json_events(ndjson);
        assert_eq!(session_id.as_deref(), Some("thr-9"));
        assert_eq!(final_text, "Done tightening the cuts.");
        assert_eq!(events.len(), 4);
    }

    #[test]
    fn builds_codex_rpc_payload() {
        let payload = build_codex_rpc_turn_request(7, "Make captions pop", Path::new("/tmp/reel"));
        assert_eq!(payload["jsonrpc"], "2.0");
        assert_eq!(payload["id"], 7);
        assert_eq!(payload["method"], "turn/start");
        assert_eq!(payload["params"]["cwd"], "/tmp/reel");
    }
}
