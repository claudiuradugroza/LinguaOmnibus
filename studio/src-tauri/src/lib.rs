use tauri_plugin_sql::{Migration, MigrationKind};

mod commands;
mod error;
mod process;
mod state;
mod temp;

use state::AppState;

/// Local persistence for preferences, cached verification results, and
/// session history. See `studio/src/lib/db.ts`.
fn migrations() -> Vec<Migration> {
    vec![Migration {
        version: 1,
        description: "studio persistence",
        sql: "
            CREATE TABLE IF NOT EXISTS kv (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
            );
            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
                action TEXT NOT NULL,
                language TEXT NOT NULL,
                mode TEXT NOT NULL,
                source TEXT NOT NULL,
                summary TEXT
            );
        ",
        kind: MigrationKind::Up,
    }]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_sql::Builder::default()
                .add_migrations("sqlite:lingua-studio.db", migrations())
                .build(),
        )
        .manage(AppState::discover())
        .invoke_handler(tauri::generate_handler![
            commands::toolchain_status,
            commands::llm::explain,
            commands::loc::loc_check,
            commands::loc::loc_run,
            commands::loc::loc_dump_ast,
            commands::loc::loc_emit_lir,
            commands::lotest::lotest_run,
            commands::parity::verify_lir_parity,
            commands::parity::verify_semantic_parity,
            commands::parity::verify_backend_equivalence,
            commands::packs::list_packs,
            commands::packs::keyword_collisions,
        ])
        .run(tauri::generate_context!())
        .expect("error while building the Lingua Omnibus Studio application");
}
