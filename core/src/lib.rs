uniffi::setup_scaffolding!();

pub mod agent;
mod apply;
pub mod cli;
mod clock;
pub mod connector;
mod db;
mod error;
mod feed;
pub mod ffi;
mod git;
mod model;
mod restore;
mod search;
mod store;
mod sync;
mod transfer;

pub use error::CoreError;
pub use git::{CommitDetails, GitCommit};
pub use model::{
    AgentSession, Cycle, ItemLink, Lane, LinkKind, Module, NewProject, OutsideLink, Pin, PinKind, Priority, Project,
    TaskChange, TaskItem, TaskKind, TaskLabel, TaskStatus, ThemeMode,
};
pub use search::SearchResults;
pub use store::ProjectStore;
pub use sync::{SyncPeer, SyncService, SyncStatus};
pub use transfer::{ImportMode, ImportSummary};

/// The `openboard` command, for the app's executable when it starts under that name.
#[uniffi::export]
pub fn run_command_line(arguments: Vec<String>) -> i32 {
    cli::run(arguments)
}
