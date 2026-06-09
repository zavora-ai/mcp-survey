//! Integration tests: authoring lifecycle, validation, collection gating, and
//! the measurement engines (completion, NPS, CSAT, cross-tab).

use mcp_survey::store::SurveyStore;
use mcp_survey::types::*;

fn store() -> SurveyStore {
    SurveyStore::new()
}

fn ans(qid: &str, v: serde_json::Value) -> Answer {
    Answer { question_id: qid.to_string(), value: v }
}

#[test]
fn seed_has_open_cx_survey_with_responses() {
    let s = store();
    let cx = s.list_surveys(Some("customer-experience"), None).into_iter().next().unwrap();
    assert_eq!(cx.status, SurveyStatus::Open);
    assert_eq!(s.responses_for(&cx.id, true).len(), 10);
}

#[test]
fn cannot_open_survey_without_questions() {
    let s = store();
    let sv = s.create_survey("Empty", "", "general", true, "t");
    let err = s.set_survey_status(&sv.id, SurveyStatus::Open, "t").unwrap_err();
    assert!(err.contains("no questions"), "got: {err}");
}

#[test]
fn questions_only_editable_in_draft() {
    let s = store();
    let sv = s.create_survey("Q", "", "general", true, "t");
    s.add_question(&sv.id, "Rate us", QuestionType::Rating, true, vec![], Some(1), Some(5), "t").unwrap();
    s.set_survey_status(&sv.id, SurveyStatus::Open, "t").unwrap();
    let err = s.add_question(&sv.id, "late", QuestionType::Text, false, vec![], None, None, "t").unwrap_err();
    assert!(err.contains("draft"), "got: {err}");
}

#[test]
fn choice_and_rating_validation_at_authoring() {
    let s = store();
    let sv = s.create_survey("V", "", "general", true, "t");
    assert!(s.add_question(&sv.id, "pick", QuestionType::SingleChoice, true, vec!["only".into()], None, None, "t").is_err());
    assert!(s.add_question(&sv.id, "rate", QuestionType::Rating, true, vec![], None, None, "t").is_err());
    assert!(s.add_question(&sv.id, "rate", QuestionType::Rating, true, vec![], Some(5), Some(1), "t").is_err());
    // nps auto-sets 0..10
    let nps = s.add_question(&sv.id, "recommend", QuestionType::Nps, true, vec![], None, None, "t").unwrap();
    assert_eq!((nps.scale_min, nps.scale_max), (Some(0), Some(10)));
}

#[test]
fn response_validation_enforced() {
    let s = store();
    let sv = s.create_survey("R", "", "general", false, "t");
    let q_rate = s.add_question(&sv.id, "rate", QuestionType::Rating, true, vec![], Some(1), Some(5), "t").unwrap();
    let q_ch = s.add_question(&sv.id, "ch", QuestionType::SingleChoice, true, vec!["a".into(), "b".into()], None, None, "t").unwrap();
    s.set_survey_status(&sv.id, SurveyStatus::Open, "t").unwrap();
    let col = s.create_collector(&sv.id, "link", CollectorType::WebLink, None, "t").unwrap();

    // out-of-range rating rejected
    assert!(s.submit_response(&col.id, None, vec![ans(&q_rate.id, serde_json::json!(9))], true, "t").is_err());
    // invalid choice rejected
    assert!(s.submit_response(&col.id, None, vec![ans(&q_rate.id, serde_json::json!(4)), ans(&q_ch.id, serde_json::json!("z"))], true, "t").is_err());
    // missing required question rejected on complete
    assert!(s.submit_response(&col.id, None, vec![ans(&q_rate.id, serde_json::json!(4))], true, "t").is_err());
    // valid completes
    let ok = s.submit_response(&col.id, None, vec![ans(&q_rate.id, serde_json::json!(4)), ans(&q_ch.id, serde_json::json!("a"))], true, "t").unwrap();
    assert_eq!(ok.status, ResponseStatus::Completed);
}

#[test]
fn closed_collector_and_quota_block_responses() {
    let s = store();
    let sv = s.create_survey("Q", "", "general", true, "t");
    let q = s.add_question(&sv.id, "n", QuestionType::Number, false, vec![], None, None, "t").unwrap();
    s.set_survey_status(&sv.id, SurveyStatus::Open, "t").unwrap();
    let col = s.create_collector(&sv.id, "c", CollectorType::WebLink, Some(1), "t").unwrap();
    s.submit_response(&col.id, None, vec![ans(&q.id, serde_json::json!(1))], true, "t").unwrap();
    // quota of 1 reached
    let err = s.submit_response(&col.id, None, vec![ans(&q.id, serde_json::json!(2))], true, "t").unwrap_err();
    assert!(err.contains("quota"), "got: {err}");
    // closing the collector blocks too
    s.set_collector_status(&col.id, CollectorStatus::Closed, "t").unwrap();
    assert!(s.submit_response(&col.id, None, vec![ans(&q.id, serde_json::json!(3))], false, "t").is_err());
}

#[test]
fn anonymous_drops_respondent() {
    let s = store();
    let sv = s.create_survey("A", "", "general", true, "t");
    let q = s.add_question(&sv.id, "n", QuestionType::Number, false, vec![], None, None, "t").unwrap();
    s.set_survey_status(&sv.id, SurveyStatus::Open, "t").unwrap();
    let col = s.create_collector(&sv.id, "c", CollectorType::WebLink, None, "t").unwrap();
    let r = s.submit_response(&col.id, Some("alice@x.com".into()), vec![ans(&q.id, serde_json::json!(1))], true, "t").unwrap();
    assert!(r.respondent.is_none(), "anonymous survey must drop identity");
}

#[test]
fn nps_computation() {
    let s = store();
    // seed CX survey: NPS scores 10,9,8,7,6,10,9,5,3,8
    // promoters(>=9): 10,9,10,9 = 4 ; detractors(<=6): 6,5,3 = 3 ; n=10
    // NPS = (4-3)/10*100 = 10
    let cx = s.list_surveys(Some("customer-experience"), None).into_iter().next().unwrap();
    let nps = s.nps(&cx.id, None).unwrap();
    assert_eq!(nps["nps"]["score"], 10.0);
    assert_eq!(nps["nps"]["promoters"], 4);
    assert_eq!(nps["nps"]["detractors"], 3);
}

#[test]
fn csat_top_box() {
    let s = store();
    let cx = s.list_surveys(Some("customer-experience"), None).into_iter().next().unwrap();
    let csat_q = s.questions_for(&cx.id).into_iter().find(|q| q.qtype == QuestionType::Rating).unwrap();
    // CSAT ratings: 5,5,4,4,3,5,4,2,1,4 ; >=4 -> 5,5,4,4,5,4,4 = 7 of 10 = 70%
    let csat = s.csat(&cx.id, &csat_q.id, 4).unwrap();
    assert_eq!(csat["responses"], 10);
    assert_eq!(csat["csat_pct"], 70.0);
}

#[test]
fn response_summary_rates() {
    let s = store();
    let cx = s.list_surveys(Some("customer-experience"), None).into_iter().next().unwrap();
    let sum = s.response_summary(&cx.id).unwrap();
    assert_eq!(sum["started"], 10);
    assert_eq!(sum["completed"], 10);
    assert_eq!(sum["completion_rate_pct"], 100.0);
}

#[test]
fn cross_tab_csat_by_channel() {
    let s = store();
    let cx = s.list_surveys(Some("customer-experience"), None).into_iter().next().unwrap();
    let qs = s.questions_for(&cx.id);
    let csat_q = qs.iter().find(|q| q.qtype == QuestionType::Rating).unwrap();
    let seg_q = qs.iter().find(|q| q.qtype == QuestionType::SingleChoice).unwrap();
    let xt = s.cross_tab(&cx.id, &seg_q.id, &csat_q.id).unwrap();
    assert_eq!(xt["numeric_metric"], true);
    let cells = xt["cells"].as_object().unwrap();
    // three channels present
    assert!(cells.contains_key("online") && cells.contains_key("in_store") && cells.contains_key("phone"));
}

#[test]
fn invitations_require_email_collector_and_dedupe() {
    let s = store();
    let sv = s.create_survey("I", "", "general", false, "t");
    s.add_question(&sv.id, "n", QuestionType::Number, false, vec![], None, None, "t").unwrap();
    s.set_survey_status(&sv.id, SurveyStatus::Open, "t").unwrap();
    let web = s.create_collector(&sv.id, "web", CollectorType::WebLink, None, "t").unwrap();
    assert!(s.add_invitations(&web.id, vec!["a@x.com".into()], "t").is_err());
    let email = s.create_collector(&sv.id, "email", CollectorType::Email, None, "t").unwrap();
    let added = s.add_invitations(&email.id, vec!["a@x.com".into(), "a@x.com".into(), "b@x.com".into()], "t").unwrap();
    assert_eq!(added.len(), 2, "duplicates removed");
    let sent = s.send_invitations(&email.id, "t").unwrap();
    assert_eq!(sent, 2);
}
