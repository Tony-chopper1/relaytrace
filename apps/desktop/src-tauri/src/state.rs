use std::sync::Arc;

use relaytrace_core::{BridgeService, CoreError, RelayTraceConfig};

/// Shared application state managed by Tauri.
pub struct AppState {
    pub service: Arc<BridgeService>,
}

impl AppState {
    /// Resolves `RelayTraceConfig`, opens the SQLite database, and constructs `AppState`.
    pub async fn initialize() -> Result<Self, CoreError> {
        let config = RelayTraceConfig::resolve()?;
        let service = BridgeService::open(config).await?;
        Ok(Self {
            service: Arc::new(service),
        })
    }
}
