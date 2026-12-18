#[test]
fn curiosity_creates_a_user_handoff_without_executing_external_research() {
    let candidate = candidate("research-candidate", "research-key");
    let request = ResearchRequest::from_candidate(
        "request-1",
        &candidate,
        "The answer depends on current external information.",
        100,
        500,
    )
    .unwrap();

    let research_enabled = std::hint::black_box(AUTONOMOUS_EXTERNAL_RESEARCH_ENABLED);
    assert!(!research_enabled);
    assert_eq!(request.status, ResearchRequestStatus::Pending);
    assert_eq!(request.question, candidate.question);
    let prompt = request.user_prompt();
    assert!(prompt.contains("¿Puedes buscar o proporcionar"));
    assert!(prompt.contains(&candidate.question));
    assert!(prompt.contains("current external information"));
}

#[test]
fn research_request_rejects_invalid_and_unbounded_inputs() {
    let candidate = candidate("research-candidate", "research-key");
    assert!(ResearchRequest::from_candidate("", &candidate, "reason", 1, 10).is_err());
    assert!(ResearchRequest::from_candidate("id", &candidate, " ", 1, 10).is_err());
    assert!(ResearchRequest::from_candidate("id", &candidate, "reason", 1, 0).is_err());
    assert!(ResearchRequest::from_candidate("id", &candidate, "reason", 1, MAX_RESEARCH_REQUEST_LIFETIME_MS + 1).is_err());
    assert!(ResearchRequest::from_candidate("id", &candidate, "reason", u64::MAX, 1).is_err());
}

#[test]
fn research_request_can_only_be_fulfilled_or_declined_once_before_expiry() {
    let candidate = candidate("research-candidate", "research-key");
    let mut supplied = ResearchRequest::from_candidate("request-a", &candidate, "reason", 100, 50).unwrap();
    supplied.mark_supplied(149).unwrap();
    assert_eq!(supplied.status, ResearchRequestStatus::Supplied);
    assert!(supplied.decline(149).is_err());

    let mut declined = ResearchRequest::from_candidate("request-b", &candidate, "reason", 100, 50).unwrap();
    declined.decline(149).unwrap();
    assert_eq!(declined.status, ResearchRequestStatus::Declined);

    let mut expired = ResearchRequest::from_candidate("request-c", &candidate, "reason", 100, 50).unwrap();
    assert!(expired.mark_supplied(150).is_err());
    assert_eq!(expired.status, ResearchRequestStatus::Expired);

    let mut expired_decline = ResearchRequest::from_candidate(
        "request-d", &candidate, "reason", 100, 50,
    ).unwrap();
    assert!(expired_decline.decline(150).is_err());
    assert_eq!(expired_decline.status, ResearchRequestStatus::Expired);
}
