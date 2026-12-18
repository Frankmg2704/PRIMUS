#[derive(Default)]
struct JsonlResearchRequestAccumulator {
    requests: Vec<JsonlResearchRequest>,
    events: Vec<JsonlResearchRequestEvent>,
    request_ids: HashSet<String>,
    event_ids: HashSet<String>,
}

impl JsonlResearchRequestAccumulator {
    fn push_request(&mut self, record: JsonlResearchRequest) -> Result<()> {
        validate_jsonl_text(&record.id, "research_request.id", 128)?;
        validate_jsonl_text(&record.candidate_id, "research_request.candidate_id", 128)?;
        validate_jsonl_text(&record.question, "research_request.question", 2_000)?;
        validate_jsonl_text(&record.rationale, "research_request.rationale", 2_000)?;
        if record.requested_at_ms < 0
            || record.expires_at_ms <= record.requested_at_ms
            || record.updated_at_ms < record.requested_at_ms
            || record.version <= 0
        {
            return Err(anyhow!("invalid research request timestamps or version"));
        }
        let lifetime = u64::try_from(record.expires_at_ms - record.requested_at_ms)?;
        if lifetime > crate::curiosity::MAX_RESEARCH_REQUEST_LIFETIME_MS {
            return Err(anyhow!("JSONL research request exceeds the 30-day lifetime limit"));
        }
        if !matches!(record.status.as_str(), "pending" | "supplied" | "declined" | "expired") {
            return Err(anyhow!("invalid JSONL research request status"));
        }
        if !self.request_ids.insert(record.id.clone()) {
            return Err(anyhow!("duplicate JSONL research request ID"));
        }
        self.requests.push(record);
        Ok(())
    }

    fn push_event(&mut self, record: JsonlResearchRequestEvent) -> Result<()> {
        validate_jsonl_text(&record.event_id, "research_request_event.event_id", 128)?;
        validate_jsonl_text(&record.request_id, "research_request_event.request_id", 128)?;
        validate_jsonl_text(&record.event_type, "research_request_event.event_type", 128)?;
        validate_jsonl_text(&record.actor, "research_request_event.actor", 128)?;
        if !matches!(
            record.event_type.as_str(),
            "request_created" | "request_supplied" | "request_declined" | "request_expired"
        ) {
            return Err(anyhow!("invalid JSONL research request event type"));
        }
        if !matches!(record.actor.as_str(), "host" | "user" | "system") {
            return Err(anyhow!("invalid JSONL research request event actor"));
        }
        if record.occurred_at_ms < 0 || record.details_json.len() > 16_384 {
            return Err(anyhow!("invalid JSONL research request event timestamp or size"));
        }
        let details = serde_json::from_str::<serde_json::Value>(&record.details_json)?;
        let response_text = details.get("response_text");
        if let Some(response) = response_text {
            let response = response.as_str().ok_or_else(|| {
                anyhow!("JSONL research request response_text must be a string")
            })?;
            let expected_target = match record.event_type.as_str() {
                "request_supplied" => Some("supplied"),
                "request_expired" => Some("expired"),
                _ => None,
            };
            if expected_target.is_none()
                || record.actor != "user"
                || details.get("from").and_then(serde_json::Value::as_str) != Some("pending")
                || details.get("to").and_then(serde_json::Value::as_str) != expected_target
                || details
                    .get("requested_transition")
                    .and_then(serde_json::Value::as_str)
                    != Some("supplied")
                || response.trim().is_empty()
                || response.len() > 8_000
                || response.chars().count() > 5_000
                || details.get("trust_state").and_then(serde_json::Value::as_str)
                    != Some("untrusted")
                || details.get("content_type").and_then(serde_json::Value::as_str)
                    != Some("text/plain; charset=utf-8")
            {
                return Err(anyhow!(
                    "JSONL user response must remain bounded, user-supplied, and untrusted"
                ));
            }
        } else if details.get("trust_state").is_some() || details.get("content_type").is_some() {
            return Err(anyhow!(
                "JSONL response metadata cannot exist without response_text"
            ));
        }
        if !self.event_ids.insert(record.event_id.clone()) {
            return Err(anyhow!("duplicate JSONL research request event ID"));
        }
        self.events.push(record);
        Ok(())
    }

    fn validate_references(&self) -> Result<()> {
        for event in &self.events {
            if !self.request_ids.contains(&event.request_id) {
                return Err(anyhow!("research request event references a missing request"));
            }
        }

        for request in &self.requests {
            let events = self
                .events
                .iter()
                .filter(|event| event.request_id == request.id)
                .collect::<Vec<_>>();
            if events.is_empty()
                || events[0].event_type != "request_created"
                || events[0].actor != "host"
                || events[0].occurred_at_ms != request.requested_at_ms
            {
                return Err(anyhow!("research request must begin with a matching creation event"));
            }

            match request.status.as_str() {
                "pending" => {
                    if events.len() != 1
                        || request.version != 1
                        || request.updated_at_ms != request.requested_at_ms
                    {
                        return Err(anyhow!("pending research request has terminal history"));
                    }
                }
                "supplied" | "declined" | "expired" => {
                    if events.len() != 2 || request.version != 2 {
                        return Err(anyhow!("terminal research request must have one decision event"));
                    }
                    let transition = events[1];
                    if transition.occurred_at_ms != request.updated_at_ms
                        || transition.occurred_at_ms < events[0].occurred_at_ms
                    {
                        return Err(anyhow!("research request decision timestamp is inconsistent"));
                    }
                    let expected_event = match request.status.as_str() {
                        "supplied" => "request_supplied",
                        "declined" => "request_declined",
                        "expired" => "request_expired",
                        _ => unreachable!(),
                    };
                    if transition.event_type != expected_event {
                        return Err(anyhow!("research request status does not match its decision event"));
                    }
                    let actor_is_valid = match transition.event_type.as_str() {
                        "request_supplied" | "request_declined" => transition.actor == "user",
                        // A late user decision can materialize expiry; otherwise
                        // the scheduled/read-time expiry transition is system-owned.
                        "request_expired" => {
                            matches!(transition.actor.as_str(), "user" | "system")
                        }
                        _ => false,
                    };
                    if !actor_is_valid {
                        return Err(anyhow!(
                            "research request decision event has an invalid actor"
                        ));
                    }
                    if request.status != "expired"
                        && transition.occurred_at_ms >= request.expires_at_ms
                    {
                        return Err(anyhow!("late research request decision was not marked expired"));
                    }
                    if request.status == "expired"
                        && transition.occurred_at_ms < request.expires_at_ms
                    {
                        return Err(anyhow!("research request expired before its expiry timestamp"));
                    }
                }
                _ => unreachable!(),
            }
        }
        Ok(())
    }
}
