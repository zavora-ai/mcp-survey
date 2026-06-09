use mcp_survey::server::SurveyServer;
use mcp_survey::store::SurveyStore;
use rmcp::{ServiceExt, transport::stdio};
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env().add_directive("info".parse().unwrap()),
        )
        .init();
    let store = Arc::new(SurveyStore::new());
    let server = SurveyServer { store };
    let service = server.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
