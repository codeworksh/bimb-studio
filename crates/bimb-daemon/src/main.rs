use anyhow::Result;
use bimb_daemon::{DaemonState, serve};

fn main() -> Result<()> {
    let addr = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("BIMB_DAEMON_ADDR").ok())
        .unwrap_or_else(|| "127.0.0.1:7878".to_string());

    let state = DaemonState::load_default();
    println!(
        "bimb-daemon listening on http://{addr} ({} styles, {} catalog items)",
        state.styles.list().len(),
        state.catalog.items().len()
    );
    serve(&addr, state)
}
