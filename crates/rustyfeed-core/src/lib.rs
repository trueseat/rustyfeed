//! rustyfeed pure feed engine (Rust port of the 0.2.x Java core).
//!
//! No Android, no network, no dependencies: sources, RSS/Atom/JSON
//! Feed parsing, Wykop API v3 response parsing, timeline ranking,
//! settings (de)serialisation for the SharedPreferences bridge,
//! OPML. Host-tested with `cargo test -p rustyfeed-core`.

pub mod date;
pub mod json;
pub mod model;
pub mod ontology;
pub mod opml;
pub mod parser;
pub mod ranker;
pub mod settings;
pub mod source;
pub mod wykop;

pub use model::{Category, FeedItem};
pub use ontology::{AgentStore, GateError, Guideline, Outcome, StoreItem, TypedItem};
pub use ranker::{rank, Options as RankOptions, SourceFilter, DEFAULT_WINDOW_HOURS, WINDOW_HOURS};
pub use settings::Settings;
pub use source::{merge, FeedSource, Kind as SourceKind};
