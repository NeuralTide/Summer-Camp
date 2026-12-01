//! Standalone native MCP transport for integration and agent registration.
#[tokio::main]
async fn main() {
    if let Err(e) = camp_engine::mcp::stdio().await {
        eprintln!("MCP: {e}");
        std::process::exit(1);
    }
}
