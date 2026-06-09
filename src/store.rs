//! In-memory survey store with seeded data and measurement engines.
//!
//! Thread-safe via per-collection `Mutex`. IDs come from a monotonic sequence
//! (`PREFIX-{n}` from 1000). Every state change appends to an audit trail.
//! Analytics (completion, NPS, CSAT/CES, distributions, cross-tabs) are computed
//! on read from the response set.

use crate::types::*;
use chrono::Utc;
use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;

pub struct SurveyStore {
    surveys: Mutex<HashMap<String, Survey>>,
    questions: Mutex<HashMap<String, Question>>,
    collectors: Mutex<HashMap<String, Collector>>,
    invitations: Mutex<HashMap<String, Invitation>>,
    responses: Mutex<HashMap<String, Response>>,
    audit_log: Mutex<Vec<AuditEntry>>,
    seq: Mutex<u64>,
}

impl Default for SurveyStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SurveyStore {
    pub fn new() -> Self {
        let s = SurveyStore {
            surveys: Mutex::new(HashMap::new()),
            questions: Mutex::new(HashMap::new()),
            collectors: Mutex::new(HashMap::new()),
            invitations: Mutex::new(HashMap::new()),
            responses: Mutex::new(HashMap::new()),
            audit_log: Mutex::new(Vec::new()),
            seq: Mutex::new(1000),
        };
        s.seed();
        s
    }

    fn next(&self, prefix: &str) -> String {
        let mut n = self.seq.lock().unwrap();
        *n += 1;
        format!("{prefix}-{n}")
    }

    fn token() -> String {
        Uuid::new_v4().simple().to_string()[..16].to_string()
    }

    fn audit(&self, actor: &str, action: &str, detail: impl Into<String>) {
        self.audit_log.lock().unwrap().push(AuditEntry {
            at: Utc::now(),
            actor: actor.to_string(),
            action: action.to_string(),
            detail: detail.into(),
        });
    }

    pub fn survey_exists(&self, id: &str) -> bool {
        self.surveys.lock().unwrap().contains_key(id)
    }

    // ─── authoring ─────────────────────────────────────────────────────────

    pub fn create_survey(&self, title: &str, description: &str, category: &str, anonymous: bool, actor: &str) -> Survey {
        let now = Utc::now();
        let s = Survey {
            id: self.next("SRV"),
            title: title.to_string(),
            description: description.to_string(),
            category: category.to_string(),
            status: SurveyStatus::Draft,
            anonymous,
            created_by: actor.to_string(),
            created_at: now,
            updated_at: now,
            opened_at: None,
            closed_at: None,
        };
        self.surveys.lock().unwrap().insert(s.id.clone(), s.clone());
        self.audit(actor, "create_survey", s.id.clone());
        s
    }

    pub fn get_survey(&self, id: &str) -> Option<Survey> {
        self.surveys.lock().unwrap().get(id).cloned()
    }

    pub fn list_surveys(&self, category: Option<&str>, status: Option<SurveyStatus>) -> Vec<Survey> {
        let mut v: Vec<Survey> = self.surveys.lock().unwrap().values()
            .filter(|s| category.is_none_or(|c| s.category.eq_ignore_ascii_case(c)))
            .filter(|s| status.is_none_or(|st| s.status == st))
            .cloned().collect();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        v
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_question(&self, survey_id: &str, prompt: &str, qtype: QuestionType, required: bool, choices: Vec<String>, scale_min: Option<i64>, scale_max: Option<i64>, actor: &str) -> Result<Question, String> {
        let surveys = self.surveys.lock().unwrap();
        let s = surveys.get(survey_id).ok_or_else(|| format!("Survey not found: {survey_id}"))?;
        if s.status != SurveyStatus::Draft {
            return Err(format!("Survey {survey_id} is {:?}; questions can only be edited while draft", s.status));
        }
        drop(surveys);
        // Validate by type.
        match qtype {
            QuestionType::SingleChoice | QuestionType::MultiChoice if choices.len() < 2 =>
                return Err("choice questions need at least 2 choices".into()),
            QuestionType::Rating if scale_min.is_none() || scale_max.is_none() =>
                return Err("rating questions need scale_min and scale_max".into()),
            QuestionType::Rating if scale_min >= scale_max =>
                return Err("scale_min must be < scale_max".into()),
            _ => {}
        }
        let position = self.questions.lock().unwrap().values().filter(|q| q.survey_id == survey_id).count() as u32 + 1;
        let (smin, smax) = match qtype {
            QuestionType::Nps => (Some(0), Some(10)),
            QuestionType::Rating => (scale_min, scale_max),
            _ => (None, None),
        };
        let q = Question {
            id: self.next("QN"),
            survey_id: survey_id.to_string(),
            prompt: prompt.to_string(),
            qtype,
            required,
            position,
            choices,
            scale_min: smin,
            scale_max: smax,
        };
        self.questions.lock().unwrap().insert(q.id.clone(), q.clone());
        self.audit(actor, "add_question", format!("{survey_id}/{}", q.id));
        Ok(q)
    }

    pub fn questions_for(&self, survey_id: &str) -> Vec<Question> {
        let mut v: Vec<Question> = self.questions.lock().unwrap().values().filter(|q| q.survey_id == survey_id).cloned().collect();
        v.sort_by_key(|q| q.position);
        v
    }

    /// Transition a survey's status. Opening requires at least one question.
    pub fn set_survey_status(&self, survey_id: &str, status: SurveyStatus, actor: &str) -> Result<Survey, String> {
        if status == SurveyStatus::Open {
            let n = self.questions.lock().unwrap().values().filter(|q| q.survey_id == survey_id).count();
            if n == 0 { return Err("cannot open a survey with no questions".into()); }
        }
        let mut surveys = self.surveys.lock().unwrap();
        let s = surveys.get_mut(survey_id).ok_or_else(|| format!("Survey not found: {survey_id}"))?;
        let now = Utc::now();
        match status {
            SurveyStatus::Open => s.opened_at = Some(now),
            SurveyStatus::Closed => s.closed_at = Some(now),
            _ => {}
        }
        s.status = status;
        s.updated_at = now;
        let out = s.clone();
        drop(surveys);
        self.audit(actor, "set_survey_status", format!("{survey_id} -> {status:?}"));
        Ok(out)
    }

    // ─── distribution ────────────────────────────────────────────────────

    pub fn create_collector(&self, survey_id: &str, name: &str, ctype: CollectorType, quota: Option<u32>, actor: &str) -> Result<Collector, String> {
        if !self.survey_exists(survey_id) { return Err(format!("Survey not found: {survey_id}")); }
        let c = Collector {
            id: self.next("COL"),
            survey_id: survey_id.to_string(),
            name: name.to_string(),
            ctype,
            status: CollectorStatus::Open,
            response_quota: quota,
            token: Self::token(),
            created_at: Utc::now(),
        };
        self.collectors.lock().unwrap().insert(c.id.clone(), c.clone());
        self.audit(actor, "create_collector", format!("{survey_id}/{}", c.id));
        Ok(c)
    }

    pub fn get_collector(&self, id: &str) -> Option<Collector> {
        self.collectors.lock().unwrap().get(id).cloned()
    }

    pub fn collectors_for(&self, survey_id: &str) -> Vec<Collector> {
        self.collectors.lock().unwrap().values().filter(|c| c.survey_id == survey_id).cloned().collect()
    }

    pub fn set_collector_status(&self, collector_id: &str, status: CollectorStatus, actor: &str) -> Result<Collector, String> {
        let mut cols = self.collectors.lock().unwrap();
        let c = cols.get_mut(collector_id).ok_or_else(|| format!("Collector not found: {collector_id}"))?;
        c.status = status;
        let out = c.clone();
        drop(cols);
        self.audit(actor, "set_collector_status", format!("{collector_id} -> {status:?}"));
        Ok(out)
    }

    /// Add email invitations to an email collector (deduplicates by address).
    pub fn add_invitations(&self, collector_id: &str, emails: Vec<String>, actor: &str) -> Result<Vec<Invitation>, String> {
        let col = self.get_collector(collector_id).ok_or_else(|| format!("Collector not found: {collector_id}"))?;
        if col.ctype != CollectorType::Email {
            return Err(format!("Collector {collector_id} is {:?}; invitations require an email collector", col.ctype));
        }
        let mut invs = self.invitations.lock().unwrap();
        let mut existing: std::collections::HashSet<String> = invs.values().filter(|i| i.collector_id == collector_id).map(|i| i.email.to_lowercase()).collect();
        let mut created = Vec::new();
        for email in emails {
            if !existing.insert(email.to_lowercase()) { continue; }
            let inv = Invitation {
                id: self.next("INV"),
                collector_id: collector_id.to_string(),
                email: email.clone(),
                status: InvitationStatus::Pending,
                token: Self::token(),
                sent_at: None,
                responded_at: None,
            };
            invs.insert(inv.id.clone(), inv.clone());
            created.push(inv);
        }
        drop(invs);
        self.audit(actor, "add_invitations", format!("{collector_id} +{}", created.len()));
        Ok(created)
    }

    /// "Send" pending invitations on a collector (marks them Sent). Returns count.
    pub fn send_invitations(&self, collector_id: &str, actor: &str) -> Result<usize, String> {
        if self.get_collector(collector_id).is_none() { return Err(format!("Collector not found: {collector_id}")); }
        let mut invs = self.invitations.lock().unwrap();
        let now = Utc::now();
        let mut n = 0;
        for inv in invs.values_mut().filter(|i| i.collector_id == collector_id && i.status == InvitationStatus::Pending) {
            inv.status = InvitationStatus::Sent;
            inv.sent_at = Some(now);
            n += 1;
        }
        drop(invs);
        self.audit(actor, "send_invitations", format!("{collector_id} sent {n}"));
        Ok(n)
    }

    pub fn invitations_for(&self, collector_id: &str) -> Vec<Invitation> {
        self.invitations.lock().unwrap().values().filter(|i| i.collector_id == collector_id).cloned().collect()
    }

    // ─── response collection ─────────────────────────────────────────────

    /// Submit a response. Validates the survey is open, the collector is open and
    /// within quota, required questions are answered, and answers fit their type.
    pub fn submit_response(&self, collector_id: &str, respondent: Option<String>, answers: Vec<Answer>, complete: bool, actor: &str) -> Result<Response, String> {
        let col = self.get_collector(collector_id).ok_or_else(|| format!("Collector not found: {collector_id}"))?;
        if col.status != CollectorStatus::Open { return Err(format!("Collector {collector_id} is closed")); }
        let survey = self.get_survey(&col.survey_id).ok_or("survey missing")?;
        if survey.status != SurveyStatus::Open { return Err(format!("Survey {} is not open", col.survey_id)); }

        // Quota check on completed responses.
        if complete {
            if let Some(q) = col.response_quota {
                let done = self.responses.lock().unwrap().values().filter(|r| r.collector_id == collector_id && r.status == ResponseStatus::Completed).count() as u32;
                if done >= q { return Err(format!("Collector {collector_id} has reached its quota of {q}")); }
            }
        }

        let questions = self.questions_for(&col.survey_id);
        let qmap: HashMap<&str, &Question> = questions.iter().map(|q| (q.id.as_str(), q)).collect();

        // Validate each answer against its question type.
        for a in &answers {
            let q = qmap.get(a.question_id.as_str()).ok_or_else(|| format!("Unknown question: {}", a.question_id))?;
            validate_answer(q, &a.value)?;
        }
        // Required-question check on completion.
        if complete {
            let answered: std::collections::HashSet<&str> = answers.iter().map(|a| a.question_id.as_str()).collect();
            for q in &questions {
                if q.required && !answered.contains(q.id.as_str()) {
                    return Err(format!("Required question unanswered: {} ({})", q.id, q.prompt));
                }
            }
        }

        let now = Utc::now();
        let resp = Response {
            id: self.next("RSP"),
            survey_id: col.survey_id.clone(),
            collector_id: collector_id.to_string(),
            status: if complete { ResponseStatus::Completed } else { ResponseStatus::Partial },
            respondent: if survey.anonymous { None } else { respondent.clone() },
            answers,
            started_at: now,
            submitted_at: if complete { Some(now) } else { None },
        };
        self.responses.lock().unwrap().insert(resp.id.clone(), resp.clone());

        // If a respondent maps to an invitation token/email, mark it responded.
        if complete {
            if let Some(r) = &respondent {
                let mut invs = self.invitations.lock().unwrap();
                if let Some(inv) = invs.values_mut().find(|i| i.collector_id == collector_id && (i.token == *r || i.email.eq_ignore_ascii_case(r))) {
                    inv.status = InvitationStatus::Responded;
                    inv.responded_at = Some(now);
                }
            }
        }
        self.audit(actor, "submit_response", format!("{} {:?}", resp.id, resp.status));
        Ok(resp)
    }

    pub fn get_response(&self, id: &str) -> Option<Response> {
        self.responses.lock().unwrap().get(id).cloned()
    }

    pub fn responses_for(&self, survey_id: &str, completed_only: bool) -> Vec<Response> {
        let mut v: Vec<Response> = self.responses.lock().unwrap().values()
            .filter(|r| r.survey_id == survey_id && (!completed_only || r.status == ResponseStatus::Completed))
            .cloned().collect();
        v.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        v
    }

    // ─── measurement ───────────────────────────────────────────────────────

    /// Response funnel: invited / started / completed and the derived rates.
    pub fn response_summary(&self, survey_id: &str) -> Option<serde_json::Value> {
        let survey = self.get_survey(survey_id)?;
        let collectors = self.collectors_for(survey_id);
        let collector_ids: std::collections::HashSet<String> = collectors.iter().map(|c| c.id.clone()).collect();
        let invited = self.invitations.lock().unwrap().values().filter(|i| collector_ids.contains(&i.collector_id)).count();
        let responses = self.responses.lock().unwrap();
        let started = responses.values().filter(|r| r.survey_id == survey_id).count();
        let completed = responses.values().filter(|r| r.survey_id == survey_id && r.status == ResponseStatus::Completed).count();
        let completion_rate = if started > 0 { (completed as f64 / started as f64 * 1000.0).round() / 10.0 } else { 0.0 };
        let response_rate = if invited > 0 { (completed as f64 / invited as f64 * 1000.0).round() / 10.0 } else { 0.0 };
        Some(serde_json::json!({
            "survey_id": survey_id,
            "title": survey.title,
            "status": survey.status,
            "invited": invited,
            "started": started,
            "completed": completed,
            "completion_rate_pct": completion_rate,
            "response_rate_pct": if invited > 0 { serde_json::json!(response_rate) } else { serde_json::Value::Null },
        }))
    }

    /// Collect numeric/choice values for a question across completed responses.
    fn answer_values(&self, survey_id: &str, question_id: &str) -> Vec<serde_json::Value> {
        self.responses.lock().unwrap().values()
            .filter(|r| r.survey_id == survey_id && r.status == ResponseStatus::Completed)
            .filter_map(|r| r.answers.iter().find(|a| a.question_id == question_id).map(|a| a.value.clone()))
            .collect()
    }

    /// Aggregate a single question appropriately for its type.
    pub fn question_results(&self, question_id: &str) -> Option<serde_json::Value> {
        let q = self.questions.lock().unwrap().get(question_id).cloned()?;
        let values = self.answer_values(&q.survey_id, question_id);
        let n = values.len();
        let base = serde_json::json!({"question_id": q.id, "prompt": q.prompt, "qtype": q.qtype, "responses": n});
        let mut out = base.as_object().unwrap().clone();
        match q.qtype {
            QuestionType::SingleChoice | QuestionType::Boolean => {
                let mut counts: HashMap<String, u64> = HashMap::new();
                for v in &values { counts.entry(value_to_label(v)).and_modify(|c| *c += 1).or_insert(1); }
                out.insert("distribution".into(), serde_json::to_value(counts).unwrap());
            }
            QuestionType::MultiChoice => {
                let mut counts: HashMap<String, u64> = HashMap::new();
                for v in &values {
                    if let Some(arr) = v.as_array() {
                        for item in arr { counts.entry(value_to_label(item)).and_modify(|c| *c += 1).or_insert(1); }
                    }
                }
                out.insert("selections".into(), serde_json::to_value(counts).unwrap());
            }
            QuestionType::Rating | QuestionType::Number => {
                let nums: Vec<f64> = values.iter().filter_map(|v| v.as_f64()).collect();
                out.insert("mean".into(), serde_json::json!(mean(&nums)));
                out.insert("min".into(), serde_json::json!(nums.iter().cloned().fold(f64::INFINITY, f64::min).is_finite().then(|| nums.iter().cloned().fold(f64::INFINITY, f64::min))));
                out.insert("max".into(), serde_json::json!(nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max).is_finite().then(|| nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max))));
                let mut dist: HashMap<String, u64> = HashMap::new();
                for x in &nums { dist.entry(format!("{}", *x as i64)).and_modify(|c| *c += 1).or_insert(1); }
                out.insert("distribution".into(), serde_json::to_value(dist).unwrap());
            }
            QuestionType::Nps => {
                if let Some(nps) = compute_nps(&values) { out.insert("nps".into(), nps); }
            }
            QuestionType::Text => {
                let samples: Vec<String> = values.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).take(20).collect();
                out.insert("sample_verbatims".into(), serde_json::to_value(samples).unwrap());
            }
        }
        Some(serde_json::Value::Object(out))
    }

    /// Net Promoter Score for a specific NPS question (or the survey's first one).
    pub fn nps(&self, survey_id: &str, question_id: Option<&str>) -> Option<serde_json::Value> {
        let qid = match question_id {
            Some(q) => q.to_string(),
            None => self.questions_for(survey_id).into_iter().find(|q| q.qtype == QuestionType::Nps)?.id,
        };
        let values = self.answer_values(survey_id, &qid);
        compute_nps(&values).map(|n| serde_json::json!({"survey_id": survey_id, "question_id": qid, "nps": n}))
    }

    /// CSAT: % of rating responses at/above `top_threshold` (default top-2-box).
    pub fn csat(&self, survey_id: &str, question_id: &str, top_threshold: i64) -> Option<serde_json::Value> {
        let q = self.questions.lock().unwrap().get(question_id).cloned()?;
        let values = self.answer_values(survey_id, question_id);
        let nums: Vec<i64> = values.iter().filter_map(|v| v.as_i64()).collect();
        if nums.is_empty() { return Some(serde_json::json!({"survey_id": survey_id, "question_id": question_id, "responses": 0, "csat_pct": serde_json::Value::Null})); }
        let satisfied = nums.iter().filter(|&&x| x >= top_threshold).count();
        let csat = (satisfied as f64 / nums.len() as f64 * 1000.0).round() / 10.0;
        Some(serde_json::json!({
            "survey_id": survey_id,
            "question_id": question_id,
            "scale": format!("{}-{}", q.scale_min.unwrap_or(1), q.scale_max.unwrap_or(5)),
            "top_threshold": top_threshold,
            "responses": nums.len(),
            "mean": mean(&nums.iter().map(|&x| x as f64).collect::<Vec<_>>()),
            "csat_pct": csat,
        }))
    }

    /// Cross-tab: distribution of `metric_qid` answers segmented by `segment_qid`
    /// (single-choice) answer. Powers driver/segment analysis.
    pub fn cross_tab(&self, survey_id: &str, segment_qid: &str, metric_qid: &str) -> Option<serde_json::Value> {
        let responses = self.responses.lock().unwrap();
        let mut segments: HashMap<String, Vec<f64>> = HashMap::new();
        let mut seg_labels: HashMap<String, HashMap<String, u64>> = HashMap::new();
        let metric_q = self.questions.lock().unwrap().get(metric_qid).cloned()?;
        let numeric = matches!(metric_q.qtype, QuestionType::Rating | QuestionType::Number | QuestionType::Nps);
        for r in responses.values().filter(|r| r.survey_id == survey_id && r.status == ResponseStatus::Completed) {
            let seg = r.answers.iter().find(|a| a.question_id == segment_qid).map(|a| value_to_label(&a.value));
            let met = r.answers.iter().find(|a| a.question_id == metric_qid).map(|a| a.value.clone());
            if let (Some(seg), Some(met)) = (seg, met) {
                if numeric {
                    if let Some(x) = met.as_f64() { segments.entry(seg).or_default().push(x); }
                } else {
                    *seg_labels.entry(seg).or_default().entry(value_to_label(&met)).or_insert(0) += 1;
                }
            }
        }
        let cells = if numeric {
            segments.iter().map(|(k, v)| (k.clone(), serde_json::json!({"n": v.len(), "mean": mean(v)}))).collect::<HashMap<_, _>>()
        } else {
            seg_labels.iter().map(|(k, v)| (k.clone(), serde_json::to_value(v).unwrap())).collect::<HashMap<_, _>>()
        };
        Some(serde_json::json!({"survey_id": survey_id, "segment_question": segment_qid, "metric_question": metric_qid, "numeric_metric": numeric, "cells": cells}))
    }

    pub fn audit_log(&self, limit: usize) -> Vec<AuditEntry> {
        let log = self.audit_log.lock().unwrap();
        log.iter().rev().take(limit).cloned().collect()
    }

    // ─── seed ────────────────────────────────────────────────────────────

    fn seed(&self) {
        // A ready-to-analyze customer-experience survey with responses.
        let cx = self.create_survey("Q2 Customer Experience", "Post-purchase experience survey", "customer-experience", true, "system");
        let q_nps = self.add_question(&cx.id, "How likely are you to recommend us to a friend or colleague?", QuestionType::Nps, true, vec![], None, None, "system").unwrap();
        let q_csat = self.add_question(&cx.id, "How satisfied are you with your purchase?", QuestionType::Rating, true, vec![], Some(1), Some(5), "system").unwrap();
        let q_seg = self.add_question(&cx.id, "Which channel did you use?", QuestionType::SingleChoice, true, vec!["online".into(), "in_store".into(), "phone".into()], None, None, "system").unwrap();
        let _q_text = self.add_question(&cx.id, "Any additional comments?", QuestionType::Text, false, vec![], None, None, "system").unwrap();
        self.set_survey_status(&cx.id, SurveyStatus::Open, "system").unwrap();
        let web = self.create_collector(&cx.id, "Email footer link", CollectorType::WebLink, None, "system").unwrap();

        // Seed responses: a spread of NPS, CSAT, channels.
        let data: [(i64, i64, &str); 10] = [
            (10, 5, "online"), (9, 5, "online"), (8, 4, "in_store"), (7, 4, "phone"),
            (6, 3, "phone"), (10, 5, "in_store"), (9, 4, "online"), (5, 2, "phone"),
            (3, 1, "in_store"), (8, 4, "online"),
        ];
        for (nps, csat, ch) in data {
            let answers = vec![
                Answer { question_id: q_nps.id.clone(), value: serde_json::json!(nps) },
                Answer { question_id: q_csat.id.clone(), value: serde_json::json!(csat) },
                Answer { question_id: q_seg.id.clone(), value: serde_json::json!(ch) },
            ];
            self.submit_response(&web.id, None, answers, true, "system").ok();
        }

        // A draft employee-engagement survey (no responses yet).
        let eng = self.create_survey("Annual Employee Engagement", "Yearly engagement pulse", "employee", true, "system");
        self.add_question(&eng.id, "I would recommend this company as a great place to work.", QuestionType::Nps, true, vec![], None, None, "system").ok();
        self.add_question(&eng.id, "I have the resources I need to do my job well.", QuestionType::Rating, true, vec![], Some(1), Some(5), "system").ok();
    }
}

// ─── helpers ───────────────────────────────────────────────────────────────

fn mean(xs: &[f64]) -> Option<f64> {
    if xs.is_empty() { None } else { Some((xs.iter().sum::<f64>() / xs.len() as f64 * 100.0).round() / 100.0) }
}

fn value_to_label(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// Compute NPS from a set of 0–10 answer values: %promoters − %detractors.
fn compute_nps(values: &[serde_json::Value]) -> Option<serde_json::Value> {
    let scores: Vec<i64> = values.iter().filter_map(|v| v.as_i64()).filter(|&x| (0..=10).contains(&x)).collect();
    if scores.is_empty() { return None; }
    let n = scores.len() as f64;
    let promoters = scores.iter().filter(|&&x| x >= 9).count() as f64;
    let passives = scores.iter().filter(|&&x| (7..=8).contains(&x)).count() as f64;
    let detractors = scores.iter().filter(|&&x| x <= 6).count() as f64;
    let nps = ((promoters - detractors) / n * 100.0).round();
    Some(serde_json::json!({
        "score": nps,
        "responses": scores.len(),
        "promoters": promoters as u64,
        "passives": passives as u64,
        "detractors": detractors as u64,
        "promoter_pct": (promoters / n * 1000.0).round() / 10.0,
        "detractor_pct": (detractors / n * 1000.0).round() / 10.0,
    }))
}

/// Validate an answer value against its question type/constraints.
fn validate_answer(q: &Question, v: &serde_json::Value) -> Result<(), String> {
    match q.qtype {
        QuestionType::SingleChoice => {
            let s = v.as_str().ok_or_else(|| format!("{}: expected a single choice string", q.id))?;
            if !q.choices.iter().any(|c| c == s) { return Err(format!("{}: '{s}' is not a valid choice", q.id)); }
        }
        QuestionType::MultiChoice => {
            let arr = v.as_array().ok_or_else(|| format!("{}: expected an array of choices", q.id))?;
            for item in arr {
                let s = item.as_str().ok_or_else(|| format!("{}: choices must be strings", q.id))?;
                if !q.choices.iter().any(|c| c == s) { return Err(format!("{}: '{s}' is not a valid choice", q.id)); }
            }
        }
        QuestionType::Text => { if !v.is_string() { return Err(format!("{}: expected text", q.id)); } }
        QuestionType::Boolean => { if !v.is_boolean() { return Err(format!("{}: expected true/false", q.id)); } }
        QuestionType::Number => { if !v.is_number() { return Err(format!("{}: expected a number", q.id)); } }
        QuestionType::Rating => {
            let x = v.as_i64().ok_or_else(|| format!("{}: expected an integer rating", q.id))?;
            let (lo, hi) = (q.scale_min.unwrap_or(1), q.scale_max.unwrap_or(5));
            if x < lo || x > hi { return Err(format!("{}: rating {x} outside {lo}..{hi}", q.id)); }
        }
        QuestionType::Nps => {
            let x = v.as_i64().ok_or_else(|| format!("{}: expected an integer 0-10", q.id))?;
            if !(0..=10).contains(&x) { return Err(format!("{}: NPS {x} outside 0..10", q.id)); }
        }
    }
    Ok(())
}
