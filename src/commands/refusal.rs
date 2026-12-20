//! A run that workers refuse: their code does not replay its history, so
//! each hands its activations back instead of failing it. The engine reports
//! the latest refusal on the run's status, description and listing, and the
//! CLI shows the run as blocked rather than as an idle RUNNING one.

use console::style;
use orcher_proto::ActivationRefusal;

use crate::render;

/// The status cell for a run in a list: `BLOCKED` when workers refuse it.
pub fn status_cell(status: i32, refusal: Option<&ActivationRefusal>) -> String {
    match refusal {
        Some(_) => format!("{} {}", style("⊘").red(), style("Blocked").red()),
        None => render::status_cell(status),
    }
}

/// What is wrong, in a few words: "non-deterministic: task type at task-0".
pub fn summary(refusal: &ActivationRefusal) -> String {
    let divergence = refusal.divergence.as_ref();
    let kind = divergence
        .map(|d| d.kind.as_str())
        .filter(|k| !k.is_empty())
        .unwrap_or("non-determinism");
    let mut said = if kind == "non-determinism" {
        "non-deterministic".to_string()
    } else {
        format!("non-deterministic: {kind}")
    };
    if let Some(step) = divergence
        .map(|d| d.step_id.as_str())
        .filter(|s| !s.is_empty())
    {
        said.push_str(&format!(" at {step}"));
    }
    said
}

/// The refusal as `-o json` and `-o yaml` carry it.
pub fn json(refusal: &ActivationRefusal) -> serde_json::Value {
    let divergence = refusal.divergence.clone().unwrap_or_default();
    let non_empty = |s: &str| (!s.is_empty()).then(|| s.to_string());
    serde_json::json!({
        "divergence": {
            "kind": divergence.kind,
            "stepId": non_empty(&divergence.step_id),
            "entryId": (divergence.entry_id > 0).then_some(divergence.entry_id),
            "description": divergence.description,
            "expected": non_empty(&divergence.expected),
            "actual": non_empty(&divergence.actual),
        },
        "attempts": refusal.attempts,
        "firstRefusedAt": refusal.first_refused_at.as_ref().map(|t| t.seconds),
        "lastRefusedAt": refusal.last_refused_at.as_ref().map(|t| t.seconds),
        "workerIdentity": refusal.worker_identity,
        "versionId": non_empty(&refusal.version_id),
    })
}

/// The lines `orcher workflow get` prints under a blocked run's status: what
/// the code disagrees with, how long workers have refused it, and what to do.
pub fn lines(refusal: &ActivationRefusal) -> Vec<String> {
    let divergence = refusal.divergence.clone().unwrap_or_default();
    let mut lines = vec![
        "Workers refuse this run: their code does not replay its history. It stays open and \
         is retried until code that replays it takes it."
            .to_string(),
    ];
    let mut at = String::new();
    if !divergence.step_id.is_empty() {
        at.push_str(&format!("step {}", divergence.step_id));
    }
    if divergence.entry_id > 0 {
        if at.is_empty() {
            at.push_str(&format!("journal entry {}", divergence.entry_id));
        } else {
            at.push_str(&format!(" (journal entry {})", divergence.entry_id));
        }
    }
    if !divergence.kind.is_empty() {
        if at.is_empty() {
            at.push_str(&divergence.kind);
        } else {
            at.push_str(&format!(", {}", divergence.kind));
        }
    }
    if !at.is_empty() {
        lines.push(format!("Diverges at:  {at}"));
    }
    if !divergence.description.is_empty() {
        lines.push(format!("              {}", divergence.description));
    }
    if !divergence.expected.is_empty() {
        lines.push(format!("History has:  {}", divergence.expected));
    }
    if !divergence.actual.is_empty() {
        lines.push(format!("Code issues:  {}", divergence.actual));
    }
    let times = if refusal.attempts == 1 {
        "once".to_string()
    } else {
        format!("{} times", refusal.attempts)
    };
    lines.push(format!(
        "Refused:      {times}, first {}, last {}",
        render::relative_time(refusal.first_refused_at.as_ref().map(|t| t.seconds)),
        render::relative_time(refusal.last_refused_at.as_ref().map(|t| t.seconds)),
    ));
    let by = if refusal.version_id.is_empty() {
        refusal.worker_identity.clone()
    } else {
        format!(
            "{} (release {})",
            refusal.worker_identity, refusal.version_id
        )
    };
    if !by.is_empty() {
        lines.push(format!("Last by:      {by}"));
    }
    lines.push(
        "To unblock:   run code that replays this history: roll back to the code that \
         recorded it, or guard the change with `patched`. `orcher release check` shows which \
         runs a release replays."
            .to_string(),
    );
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use orcher_proto::ReplayDiverged;

    fn refusal() -> ActivationRefusal {
        ActivationRefusal {
            divergence: Some(ReplayDiverged {
                kind: "task type".into(),
                step_id: "task-0".into(),
                entry_id: 4,
                description: "the code schedules `validate` where the history has `charge`".into(),
                expected: "charge".into(),
                actual: "validate".into(),
            }),
            attempts: 3,
            worker_identity: "worker-1".into(),
            version_id: "v3".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_blocked_run_says_where_its_code_diverges() {
        assert_eq!(
            summary(&refusal()),
            "non-deterministic: task type at task-0"
        );
        let lines = lines(&refusal());
        assert!(lines
            .iter()
            .any(|l| l == "Diverges at:  step task-0 (journal entry 4), task type"));
        assert!(lines.iter().any(|l| l == "History has:  charge"));
        assert!(lines.iter().any(|l| l == "Code issues:  validate"));
        assert!(lines.iter().any(|l| l.starts_with("Refused:      3 times")));
        assert!(lines
            .iter()
            .any(|l| l == "Last by:      worker-1 (release v3)"));
    }

    #[test]
    fn a_refusal_the_sdk_reported_itself_says_less() {
        let refusal = ActivationRefusal {
            divergence: Some(ReplayDiverged {
                kind: "non-determinism".into(),
                description: "the workflow raised NonDeterminism".into(),
                ..Default::default()
            }),
            attempts: 1,
            worker_identity: "worker-2".into(),
            ..Default::default()
        };
        assert_eq!(summary(&refusal), "non-deterministic");
        let lines = lines(&refusal);
        assert!(lines.iter().any(|l| l == "Diverges at:  non-determinism"));
        assert!(lines.iter().any(|l| l.starts_with("Refused:      once")));
        assert!(lines.iter().any(|l| l == "Last by:      worker-2"));
    }

    #[test]
    fn json_leaves_out_what_is_not_known() {
        let value = json(&ActivationRefusal {
            divergence: Some(ReplayDiverged {
                kind: "non-determinism".into(),
                description: "d".into(),
                ..Default::default()
            }),
            attempts: 1,
            ..Default::default()
        });
        assert_eq!(value["divergence"]["stepId"], serde_json::Value::Null);
        assert_eq!(value["divergence"]["entryId"], serde_json::Value::Null);
        assert_eq!(value["versionId"], serde_json::Value::Null);
        assert_eq!(value["attempts"], 1);
    }
}
