//! MCP tool surface for the survey platform.
//!
//! Reads (listing, results, NPS/CSAT/cross-tab) are `read_only`. Writes are
//! mostly `internal_write`. Two have real-world weight and are gated
//! (`requires_approval`): opening a survey for collection and sending email
//! invitations (`set_survey_status` to open, `send_invitations`).

use crate::store::SurveyStore;
use crate::types::*;
use adk_mcp_sdk::{HealthCheck, HealthStatus};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;
use std::sync::Arc;

fn dactor() -> String { "agent".into() }

// ─── inputs ───────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateSurveyInput { pub title: String, #[serde(default)] pub description: String, #[serde(default = "dgen")] pub category: String, #[serde(default = "dtrue")] pub anonymous: bool, #[serde(default = "dactor")] pub actor: String }
fn dgen() -> String { "general".into() }
fn dtrue() -> bool { true }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SurveyIdInput { pub survey_id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListSurveysInput { pub category: Option<String>, pub status: Option<SurveyStatus> }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddQuestionInput {
    pub survey_id: String,
    pub prompt: String,
    pub qtype: QuestionType,
    #[serde(default)] pub required: bool,
    #[serde(default)] pub choices: Vec<String>,
    pub scale_min: Option<i64>,
    pub scale_max: Option<i64>,
    #[serde(default = "dactor")] pub actor: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetSurveyStatusInput { pub survey_id: String, pub status: SurveyStatus, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateCollectorInput { pub survey_id: String, #[serde(default = "dcol")] pub name: String, #[serde(default = "dweb")] pub ctype: CollectorType, pub response_quota: Option<u32>, #[serde(default = "dactor")] pub actor: String }
fn dcol() -> String { "Collector".into() }
fn dweb() -> CollectorType { CollectorType::WebLink }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CollectorIdInput { pub collector_id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetCollectorStatusInput { pub collector_id: String, pub status: CollectorStatus, #[serde(default = "dactor")] pub actor: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddInvitationsInput { pub collector_id: String, pub emails: Vec<String>, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AnswerInput { pub question_id: String, pub value: serde_json::Value }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SubmitResponseInput {
    pub collector_id: String,
    pub respondent: Option<String>,
    pub answers: Vec<AnswerInput>,
    #[serde(default = "dtrue")] pub complete: bool,
    #[serde(default = "dactor")] pub actor: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ResponseIdInput { pub response_id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ResponsesForInput { pub survey_id: String, #[serde(default = "dtrue")] pub completed_only: bool }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct QuestionIdInput { pub question_id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NpsInput { pub survey_id: String, pub question_id: Option<String> }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CsatInput { pub survey_id: String, pub question_id: String, #[serde(default = "dfour")] pub top_threshold: i64 }
fn dfour() -> i64 { 4 }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CrossTabInput { pub survey_id: String, pub segment_question_id: String, pub metric_question_id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AuditLogInput { #[serde(default = "dfifty")] pub limit: usize }
fn dfifty() -> usize { 50 }

// ─── server ───────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct SurveyServer { pub store: Arc<SurveyStore> }

#[tool_router]
impl SurveyServer {
    // authoring
    #[tool(description = "Create a new survey (starts in draft). Anonymous surveys drop respondent identity from responses.")]
    fn create_survey(&self, Parameters(i): Parameters<CreateSurveyInput>) -> String {
        let s = self.store.create_survey(&i.title, &i.description, &i.category, i.anonymous, &i.actor);
        serde_json::to_string_pretty(&s).unwrap()
    }

    #[tool(description = "Get a survey by id.")]
    fn get_survey(&self, Parameters(i): Parameters<SurveyIdInput>) -> String {
        match self.store.get_survey(&i.survey_id) {
            Some(s) => serde_json::to_string_pretty(&s).unwrap(), None => format!("Survey not found: {}", i.survey_id) }
    }

    #[tool(description = "List surveys, optionally filtered by category and/or status.")]
    fn list_surveys(&self, Parameters(i): Parameters<ListSurveysInput>) -> String {
        let v = self.store.list_surveys(i.category.as_deref(), i.status);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "surveys": v})).unwrap()
    }

    #[tool(description = "Add a question to a draft survey. Types: single_choice, multi_choice (need choices), text, rating (need scale_min/max), nps (0-10), number, boolean.")]
    fn add_question(&self, Parameters(i): Parameters<AddQuestionInput>) -> String {
        match self.store.add_question(&i.survey_id, &i.prompt, i.qtype, i.required, i.choices, i.scale_min, i.scale_max, &i.actor) {
            Ok(q) => serde_json::to_string_pretty(&q).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "List a survey's questions in order.")]
    fn list_questions(&self, Parameters(i): Parameters<SurveyIdInput>) -> String {
        let v = self.store.questions_for(&i.survey_id);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "questions": v})).unwrap()
    }

    #[tool(description = "Set a survey's status: draft/open/closed/archived. Opening (begins collection) requires at least one question and is gated.")]
    fn set_survey_status(&self, Parameters(i): Parameters<SetSurveyStatusInput>) -> String {
        match self.store.set_survey_status(&i.survey_id, i.status, &i.actor) {
            Ok(s) => serde_json::to_string_pretty(&s).unwrap(), Err(e) => format!("Error: {e}") }
    }

    // distribution
    #[tool(description = "Create a collector (distribution channel) for a survey: web_link, email, or api. Optional response quota caps completed responses.")]
    fn create_collector(&self, Parameters(i): Parameters<CreateCollectorInput>) -> String {
        match self.store.create_collector(&i.survey_id, &i.name, i.ctype, i.response_quota, &i.actor) {
            Ok(c) => serde_json::to_string_pretty(&c).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "List a survey's collectors.")]
    fn list_collectors(&self, Parameters(i): Parameters<SurveyIdInput>) -> String {
        let v = self.store.collectors_for(&i.survey_id);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "collectors": v})).unwrap()
    }

    #[tool(description = "Open or close a collector (a closed collector rejects new responses).")]
    fn set_collector_status(&self, Parameters(i): Parameters<SetCollectorStatusInput>) -> String {
        match self.store.set_collector_status(&i.collector_id, i.status, &i.actor) {
            Ok(c) => serde_json::to_string_pretty(&c).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Add email invitations to an email collector (deduplicated). They start as pending until sent.")]
    fn add_invitations(&self, Parameters(i): Parameters<AddInvitationsInput>) -> String {
        match self.store.add_invitations(&i.collector_id, i.emails, &i.actor) {
            Ok(v) => serde_json::to_string_pretty(&serde_json::json!({"added": v.len(), "invitations": v})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Send all pending invitations on a collector (delivers the survey). External effect — gated.")]
    fn send_invitations(&self, Parameters(i): Parameters<CollectorIdInput>) -> String {
        match self.store.send_invitations(&i.collector_id, "agent") {
            Ok(n) => serde_json::to_string_pretty(&serde_json::json!({"collector_id": i.collector_id, "sent": n})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "List a collector's invitations and their delivery/response status.")]
    fn list_invitations(&self, Parameters(i): Parameters<CollectorIdInput>) -> String {
        let v = self.store.invitations_for(&i.collector_id);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "invitations": v})).unwrap()
    }

    // collection
    #[tool(description = "Submit a response through a collector. Validates survey/collector are open, quota, required questions, and per-type answer validity. Set complete=false to save a partial.")]
    fn submit_response(&self, Parameters(i): Parameters<SubmitResponseInput>) -> String {
        let answers: Vec<Answer> = i.answers.into_iter().map(|a| Answer { question_id: a.question_id, value: a.value }).collect();
        match self.store.submit_response(&i.collector_id, i.respondent, answers, i.complete, &i.actor) {
            Ok(r) => serde_json::to_string_pretty(&r).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Get a single response by id.")]
    fn get_response(&self, Parameters(i): Parameters<ResponseIdInput>) -> String {
        match self.store.get_response(&i.response_id) {
            Some(r) => serde_json::to_string_pretty(&r).unwrap(), None => format!("Response not found: {}", i.response_id) }
    }

    #[tool(description = "List a survey's responses (completed_only defaults true).")]
    fn list_responses(&self, Parameters(i): Parameters<ResponsesForInput>) -> String {
        let v = self.store.responses_for(&i.survey_id, i.completed_only);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "responses": v})).unwrap()
    }

    // measurement
    #[tool(description = "Response funnel for a survey: invited, started, completed, completion rate, and response rate.")]
    fn response_summary(&self, Parameters(i): Parameters<SurveyIdInput>) -> String {
        match self.store.response_summary(&i.survey_id) {
            Some(v) => serde_json::to_string_pretty(&v).unwrap(), None => format!("Survey not found: {}", i.survey_id) }
    }

    #[tool(description = "Aggregate a single question's results, formatted for its type (distributions, mean/min/max, NPS breakdown, or sample verbatims).")]
    fn question_results(&self, Parameters(i): Parameters<QuestionIdInput>) -> String {
        match self.store.question_results(&i.question_id) {
            Some(v) => serde_json::to_string_pretty(&v).unwrap(), None => format!("Question not found: {}", i.question_id) }
    }

    #[tool(description = "Net Promoter Score for a survey: %promoters − %detractors, with breakdown. Uses the given NPS question or the survey's first NPS question.")]
    fn nps(&self, Parameters(i): Parameters<NpsInput>) -> String {
        match self.store.nps(&i.survey_id, i.question_id.as_deref()) {
            Some(v) => serde_json::to_string_pretty(&v).unwrap(), None => format!("No NPS data for survey {}", i.survey_id) }
    }

    #[tool(description = "CSAT/top-box score for a rating question: % of responses at/above top_threshold (default 4), plus mean.")]
    fn csat(&self, Parameters(i): Parameters<CsatInput>) -> String {
        match self.store.csat(&i.survey_id, &i.question_id, i.top_threshold) {
            Some(v) => serde_json::to_string_pretty(&v).unwrap(), None => format!("Question not found: {}", i.question_id) }
    }

    #[tool(description = "Cross-tabulate a metric question by a single-choice segment question (e.g. CSAT by channel) for driver/segment analysis.")]
    fn cross_tab(&self, Parameters(i): Parameters<CrossTabInput>) -> String {
        match self.store.cross_tab(&i.survey_id, &i.segment_question_id, &i.metric_question_id) {
            Some(v) => serde_json::to_string_pretty(&v).unwrap(), None => "Error: metric question not found".into() }
    }

    #[tool(description = "Recent platform audit-trail entries (most recent first).")]
    fn audit_log(&self, Parameters(i): Parameters<AuditLogInput>) -> String {
        let v = self.store.audit_log(i.limit);
        serde_json::to_string_pretty(&serde_json::json!({"count": v.len(), "entries": v})).unwrap()
    }
}

#[async_trait::async_trait]
impl HealthCheck for SurveyServer {
    async fn check_health(&self) -> HealthStatus {
        HealthStatus { healthy: true, message: Some("operational".into()), latency_ms: Some(1) }
    }
}

adk_mcp_sdk::mcp_2026_server! {
    server: SurveyServer,
    task_tools: [],
    approval_tools: ["set_survey_status", "send_invitations"],
    cache_ttl_ms: 60_000,
}
