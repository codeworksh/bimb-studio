pub mod context;
pub mod providers;
pub mod versions;

pub use context::{build_turn_prompt, default_system_prompt};
pub use providers::{
    AgentProvider, AgentStreamEvent, AgentTurnRequest, AgentTurnResult, DetectedProvider,
    build_codex_rpc_turn_request, build_provider_command, detect_available_providers,
    parse_claude_stream_json, parse_codex_json_events, run_agent_turn,
};
pub use versions::{VersionDiff, diff_versions, list_versions, load_version, rollback_to_version};
