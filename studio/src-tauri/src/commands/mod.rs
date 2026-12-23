pub mod llm;
pub mod loc;
pub mod lotest;
pub mod packs;
pub mod parity;

use serde::Serialize;
use tauri::State;

use crate::state::{available, AppState};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainStatus {
    pub repo_root: String,
    pub loc: String,
    pub lotest: String,
    pub python: String,
    pub loc_available: bool,
    pub lotest_available: bool,
    pub python_available: bool,
}

/// What the shell will invoke. The UI can show this instead of failing with
/// an opaque "program not found" on the first action.
#[tauri::command]
pub fn toolchain_status(state: State<'_, AppState>) -> ToolchainStatus {
    ToolchainStatus {
        repo_root: state.repo_root.display().to_string(),
        loc: state.loc.display().to_string(),
        lotest: state.lotest.display().to_string(),
        python: state.python.clone(),
        loc_available: available(&state.loc),
        lotest_available: available(&state.lotest),
        python_available: available(std::path::Path::new(&state.python)),
    }
}
