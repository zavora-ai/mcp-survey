//! Survey platform domain model.
//!
//! Broad feedback/research platform: surveys with versioned questions of several
//! types, distribution via collectors (web link, email invitations) with quotas
//! and open/closed state, response collection (partial + completed), and a
//! measurement layer (completion rates, NPS, CSAT/CES, rating distributions,
//! cross-tabs). Any agent that needs to ask people questions and act on the
//! answers is a client of this platform.

use chrono::{DateTime, NaiveDate, Utc};
use rmcp::schemars;
use serde::{Deserialize, Serialize};

// ─── surveys & questions ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SurveyStatus {
    Draft,
    Open,
    Closed,
    Archived,
}

/// Question types the platform understands. Scoring/aggregation depends on type.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QuestionType {
    /// Pick one of `choices`.
    SingleChoice,
    /// Pick any of `choices`.
    MultiChoice,
    /// Free text.
    Text,
    /// Integer in [scale_min, scale_max] (e.g. 1–5 satisfaction).
    Rating,
    /// 0–10 likelihood-to-recommend (Net Promoter Score).
    Nps,
    /// Numeric value.
    Number,
    /// Yes/No.
    Boolean,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Question {
    pub id: String,
    pub survey_id: String,
    pub prompt: String,
    pub qtype: QuestionType,
    pub required: bool,
    pub position: u32,
    /// For single/multi choice.
    pub choices: Vec<String>,
    /// For rating questions.
    pub scale_min: Option<i64>,
    pub scale_max: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Survey {
    pub id: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub status: SurveyStatus,
    pub anonymous: bool,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub opened_at: Option<DateTime<Utc>>,
    pub closed_at: Option<DateTime<Utc>>,
}

// ─── distribution ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CollectorType {
    /// Anonymous open web link.
    WebLink,
    /// Tracked email invitations.
    Email,
    /// Programmatic/API ingestion (e.g. in-product, kiosk).
    Api,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CollectorStatus {
    Open,
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Collector {
    pub id: String,
    pub survey_id: String,
    pub name: String,
    pub ctype: CollectorType,
    pub status: CollectorStatus,
    /// Optional cap on completed responses.
    pub response_quota: Option<u32>,
    /// Shareable token (the "link") for web/api collectors.
    pub token: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InvitationStatus {
    Pending,
    Sent,
    Opened,
    Responded,
    Bounced,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Invitation {
    pub id: String,
    pub collector_id: String,
    pub email: String,
    pub status: InvitationStatus,
    /// Per-recipient token tying a response back to the invite.
    pub token: String,
    pub sent_at: Option<DateTime<Utc>>,
    pub responded_at: Option<DateTime<Utc>>,
}

// ─── responses ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Answer {
    pub question_id: String,
    /// Raw answer value: string, number, bool, or array of strings (multi-choice).
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResponseStatus {
    Partial,
    Completed,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Response {
    pub id: String,
    pub survey_id: String,
    pub collector_id: String,
    pub status: ResponseStatus,
    /// Respondent reference (omitted/empty for anonymous surveys).
    pub respondent: Option<String>,
    pub answers: Vec<Answer>,
    pub started_at: DateTime<Utc>,
    pub submitted_at: Option<DateTime<Utc>>,
}

// ─── audit trail ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AuditEntry {
    pub at: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub detail: String,
}

/// Helper carried in analytics output for date-bounded queries.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DateRange {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}
