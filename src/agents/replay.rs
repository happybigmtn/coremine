use super::{runner::Runner, AgentError, Evidence, FinalState};
/// Re-executes recorded keys against fresh sessions, with no recorded outcome injection.
/// # Errors
/// Any malformed identity, time, input, event/observation difference or final-state mismatch.
pub fn replay(evidence: &Evidence) -> Result<FinalState, AgentError> {
    if evidence.format != super::transcript::FORMAT {
        return Err(AgentError::Config("unsupported transcript format".into()));
    }
    evidence.config.validate()?;
    let end = evidence.config.genesis + i64::from(evidence.config.hours) * 3600;
    if !evidence.transcript.last().is_some_and(|last| {
        last.identity.is_none() && last.key.is_none() && last.elapsed_ms == 0 && last.time == end
    }) {
        return Err(AgentError::Config(
            "transcript must close at its declared duration".into(),
        ));
    }
    let mut runner = Runner::new(&evidence.config)?;
    if runner
        .sessions
        .iter()
        .map(|s| &s.identity)
        .ne(evidence.identities.iter())
    {
        return Err(AgentError::Config(
            "identity table differs from deterministic setup".into(),
        ));
    }
    for expected in &evidence.transcript {
        let actual = runner.dispatch(
            expected.identity,
            expected.time,
            expected.key.as_deref(),
            expected.elapsed_ms,
        )?;
        if actual != *expected {
            return Err(AgentError::Diverged {
                input: expected.ordinal,
                detail: "key/tick result, events or public screen differs".into(),
            });
        }
    }
    let actual = runner.evidence()?;
    if actual != *evidence {
        return Err(AgentError::Diverged {
            input: evidence.transcript.len(),
            detail: "final accounts, aggregate, event log, coverage or invariant report differs"
                .into(),
        });
    }
    Ok(actual.final_state)
}
