//! Placeholder so the server crate compiles: BL4777 committed `mod hr_api;`
//! in main.rs without the module file itself, so origin/main does not build.
//! The HR row owns the real endpoints; this only ships an empty router that
//! merges cleanly under /api and keeps the tree green.

use axum::Router;

use crate::AppState;

/// Build the HR sub-router (state not yet applied; nest under `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
}
