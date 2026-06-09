# Changelog

## [1.0.0] - 2026-06-09

Initial release — a broad survey platform: create, deliver, and measure.

### Added
- **Authoring** — surveys + 7 question types (single_choice, multi_choice, text, rating, nps, number, boolean) with authoring-time validation; questions editable only while draft
  (`create_survey`, `get_survey`, `list_surveys`, `add_question`, `list_questions`, `set_survey_status`)
- **Distribution** — collectors (web_link/email/api) with response quotas; deduplicated email invitations with delivery/response tracking
  (`create_collector`, `list_collectors`, `set_collector_status`, `add_invitations`, `send_invitations`, `list_invitations`)
- **Collection** — type-validated responses with required-question enforcement, quota/closed-state guards, partial responses, and anonymity
  (`submit_response`, `get_response`, `list_responses`)
- **Measurement** — response funnel + rates, per-question aggregation by type, NPS, CSAT/top-box, and cross-tabs
  (`response_summary`, `question_results`, `nps`, `csat`, `cross_tab`, `audit_log`)
- 21 tools total; opening a survey and sending invitations are gated (`send_invitations` is `external_write`); full audit trail.
- 16 tests (12 integration + 4 manifest); verified end-to-end over MCP stdio.
