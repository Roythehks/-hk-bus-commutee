use chrono::{DateTime, FixedOffset};

use crate::model::{ArrivalStatus, CommuteProfile, PlanEvaluation, WaitConfidence};
use crate::timeutil::{minutes_between, parse_hhmm_on_date};

pub fn score_plan(
    profile: &CommuteProfile,
    evaluation: &mut PlanEvaluation,
    now: DateTime<FixedOffset>,
    any_service: bool,
    low_confidence_only: bool,
) {
    let transfer_count = evaluation.legs.len().saturating_sub(1) as f32;
    let elapsed = minutes_between(evaluation.eta_typical, now).max(0) as f32;
    let transfer_wait = evaluation.transfer_wait_mins_typical.unwrap_or(0) as f32;
    let uncertainty: f32 = evaluation
        .legs
        .iter()
        .map(|leg| match leg.confidence {
            WaitConfidence::LiveGps => 0.0,
            WaitConfidence::ScheduledOnly => 2.5,
            WaitConfidence::Projected => 4.0,
        })
        .sum();

    evaluation.score = elapsed
        + transfer_count * 5.0
        + (transfer_wait - 10.0).max(0.0) * 0.5
        + uncertainty;

    if let Some(deadline_hhmm) = &profile.deadline_hhmm {
        if let Ok(deadline) = parse_hhmm_on_date(deadline_hhmm, now) {
            evaluation.margin_mins_typical =
                Some(minutes_between(deadline, evaluation.eta_typical));
            evaluation.margin_mins_p85 = Some(minutes_between(deadline, evaluation.eta_p85));
            let buffer = chrono::Duration::minutes(i64::from(profile.safety_buffer_mins));
            let safe_deadline = deadline - buffer;
            evaluation.status = if !any_service || evaluation.eta_typical > deadline {
                ArrivalStatus::Late
            } else if evaluation.eta_p85 <= safe_deadline && !low_confidence_only {
                ArrivalStatus::Safe
            } else {
                ArrivalStatus::Tight
            };
            return;
        }
    }

    evaluation.status = if any_service {
        ArrivalStatus::Safe
    } else {
        ArrivalStatus::Late
    };
}

pub fn sort_evaluations(items: &mut [PlanEvaluation]) {
    items.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal))
    });
}
