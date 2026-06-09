//! Survey MCP Server library surface.
//!
//! A survey platform: authoring (surveys + typed questions with validation),
//! distribution (collectors: web link, email invitations, API; with quotas),
//! response collection (partial + completed, type-validated), and a measurement
//! layer (completion/response rates, NPS, CSAT, distributions, cross-tabs) —
//! with a full audit trail.

pub mod server;
pub mod store;
pub mod types;
