//! Validate mcp-server.toml parses, passes SDK validation, has the right tool
//! count, and gates the distribution writes.

use adk_mcp_sdk::manifest::ServerManifest;
use std::path::Path;

fn manifest() -> ServerManifest {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("mcp-server.toml");
    ServerManifest::from_file(&path).expect("manifest should parse")
}

#[test]
fn manifest_parses_and_validates() {
    let m = manifest();
    assert!(m.validate().is_empty(), "validation errors: {:?}", m.validate());
    assert_eq!(m.server_id, "mcp_survey");
    assert_eq!(m.domain, "research");
    assert_eq!(m.tools.len(), 21, "expected 21 declared tools");
}

#[test]
fn distribution_writes_are_gated() {
    let m = manifest();
    for name in ["set_survey_status", "send_invitations"] {
        let t = m.tools.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} present"));
        assert!(t.requires_approval, "{name} must require approval");
    }
}

#[test]
fn send_invitations_is_external_write() {
    use adk_mcp_sdk::risk::RiskClass;
    let m = manifest();
    let t = m.tools.iter().find(|t| t.name == "send_invitations").unwrap();
    assert_eq!(t.risk_class, RiskClass::ExternalWrite);
}

#[test]
fn measurement_reads_are_read_only() {
    use adk_mcp_sdk::risk::RiskClass;
    let m = manifest();
    for name in ["response_summary", "question_results", "nps", "csat", "cross_tab", "list_responses", "audit_log"] {
        let t = m.tools.iter().find(|t| t.name == name).unwrap();
        assert_eq!(t.risk_class, RiskClass::ReadOnly, "{name} should be read_only");
    }
}
