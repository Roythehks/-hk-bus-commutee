use chrono::{DateTime, Duration, FixedOffset, Timelike};

use crate::error::{CommuteError, Result};
use crate::guide::{build_alight_guide, GuideRequest};
use crate::model::{
    BusOption, CommutePlan, CommuteProfile, EtaRecord, EtaSnapshot, EvaluatedLeg, Leg,
    PlanEvaluation, WaitConfidence,
};
use crate::scorer::score_plan;
use crate::store::GraphView;
use crate::timeutil::{add_minutes, ceil_minutes_until, resolve_hhmm};

pub struct EvalInput<'a> {
    pub now: DateTime<FixedOffset>,
    pub snapshot: &'a EtaSnapshot,
    pub graph: &'a dyn GraphView,
}

pub fn evaluate_profile(
    profile: &CommuteProfile,
    input: &EvalInput<'_>,
) -> Result<Vec<PlanEvaluation>> {
    let mut out = Vec::new();
    for plan in &profile.pinned_plans {
        out.push(evaluate_plan(profile, plan, input)?);
    }
    crate::scorer::sort_evaluations(&mut out);
    Ok(out)
}

pub fn evaluate_plan(
    profile: &CommuteProfile,
    plan: &CommutePlan,
    input: &EvalInput<'_>,
) -> Result<PlanEvaluation> {
    if plan.legs.is_empty() {
        return Err(CommuteError::InvalidArgument(format!(
            "plan {} has no legs",
            plan.id
        )));
    }

    let mut warnings = Vec::new();
    let mut legs_out = Vec::new();
    let mut t_typical = input.now;
    let mut t_p85 = input.now;
    let mut transfer_wait_typical = None;
    let mut transfer_wait_p85 = None;
    let mut any_service = false;
    let mut low_confidence_only = true;

    for (idx, leg) in plan.legs.iter().enumerate() {
        t_typical = add_minutes(t_typical, leg.walk_before_mins);
        t_p85 = add_minutes(t_p85, leg.walk_before_mins);

        let next_board = plan
            .legs
            .get(idx + 1)
            .and_then(|next| next.options.first())
            .map(|o| o.board_stop_id.as_str());
        let is_last = idx + 1 == plan.legs.len();

        match evaluate_leg(leg, t_typical, input, profile, next_board, is_last, plan)? {
            LegEval::Served(eval) => {
                any_service = true;
                if eval.confidence == WaitConfidence::LiveGps {
                    low_confidence_only = false;
                }
                if eval.confidence == WaitConfidence::ScheduledOnly {
                    warnings.push(if idx == 0 {
                        "首程僅原定班次".into()
                    } else {
                        format!("第{}程僅原定班次", idx + 1)
                    });
                }
                if eval.confidence == WaitConfidence::Projected {
                    warnings.push(if idx == 0 {
                        "首程屬班距推算".into()
                    } else {
                        "第二程屬班距推算".into()
                    });
                }
                if idx > 0 {
                    transfer_wait_typical = Some(eval.wait_mins_typical);
                    transfer_wait_p85 = Some(eval.wait_mins_p85);
                }
                t_typical = add_minutes(eval.boarding_time, eval.ride_mins_typical);
                t_p85 = add_minutes(
                    add_minutes(t_p85, eval.wait_mins_p85),
                    eval.ride_mins_p85,
                );
                legs_out.push(eval);
            }
            LegEval::NoService { warning } => {
                warnings.push(warning);
                let dummy = dummy_late_eval(leg, t_typical, input, profile, next_board, is_last, plan);
                legs_out.push(dummy);
                t_typical = add_minutes(t_typical, 180);
                t_p85 = add_minutes(t_p85, 180);
            }
        }
    }

    t_typical = add_minutes(t_typical, plan.walk_after_mins);
    t_p85 = add_minutes(t_p85, plan.walk_after_mins);

    let mut evaluation = PlanEvaluation {
        plan_id: plan.id.clone(),
        plan_name: plan.name.clone(),
        is_direct: plan.legs.len() == 1,
        legs: legs_out,
        transfer_wait_mins_typical: transfer_wait_typical,
        transfer_wait_mins_p85: transfer_wait_p85,
        eta_typical: t_typical,
        eta_p85: t_p85,
        margin_mins_typical: None,
        margin_mins_p85: None,
        status: crate::model::ArrivalStatus::Late,
        score: 0.0,
        warnings,
    };
    score_plan(profile, &mut evaluation, input.now, any_service, low_confidence_only);
    Ok(evaluation)
}

enum LegEval {
    Served(EvaluatedLeg),
    NoService { warning: String },
}

fn evaluate_leg(
    leg: &Leg,
    arrive_at_stop: DateTime<FixedOffset>,
    input: &EvalInput<'_>,
    profile: &CommuteProfile,
    next_board: Option<&str>,
    is_last: bool,
    plan: &CommutePlan,
) -> Result<LegEval> {
    let pool_routes: Vec<String> = leg.options.iter().map(|o| o.route.clone()).collect();
    let mut live_candidates: Vec<Candidate> = Vec::new();
    let mut projected_routes: Vec<ProjectedRoute> = Vec::new();
    let mut saw_any_eta_row = false;
    let mut all_null = true;

    for option in &leg.options {
        let rows = input.snapshot.etas_for(
            &option.board_stop_id,
            &option.route,
            option.direction,
            &option.service_type,
        );
        if !rows.is_empty() {
            saw_any_eta_row = true;
        }
        let live: Vec<&EtaRecord> = rows
            .iter()
            .copied()
            .filter(|e| e.eta.is_some())
            .collect();
        if !live.is_empty() {
            all_null = false;
        }

        let catchable: Vec<&EtaRecord> = live
            .iter()
            .copied()
            .filter(|e| e.eta.unwrap() >= arrive_at_stop)
            .collect();

        if !catchable.is_empty() {
            for eta in catchable {
                let ride = input.graph.ride_times(option, eta.eta.unwrap());
                live_candidates.push(Candidate {
                    option: option.clone(),
                    boarding_time: eta.eta.unwrap(),
                    scheduled: eta.is_scheduled_only,
                    ride_typical: ride.typical,
                    ride_p85: ride.p85,
                });
            }
            continue;
        }

        // No catchable live ETA: either missed the visible 3, or no live ETA at all.
        // After the last trip, do not invent another bus from headway.
        if service_finished(&rows) || last_trip_only(&live) {
            continue;
        }
        if live.len() >= 2 {
            let last_eta = live.iter().filter_map(|e| e.eta).max().unwrap();
            if arrive_at_stop > last_eta {
                projected_routes.push(ProjectedRoute {
                    option: option.clone(),
                    headway: observed_headway(&live, option.fallback_headway_mins),
                    scheduled_only: live.iter().all(|e| e.is_scheduled_only),
                });
            }
        } else if live.len() == 1 {
            let only = live[0].eta.unwrap();
            if arrive_at_stop > only {
                projected_routes.push(ProjectedRoute {
                    option: option.clone(),
                    headway: clamp_headway(option.fallback_headway_mins),
                    scheduled_only: live[0].is_scheduled_only,
                });
            }
        } else if rows.iter().all(|e| e.eta.is_none()) {
            // Null ETA or missing snapshot rows: no upcoming trip for this route.
        }
    }

    if !live_candidates.is_empty() {
        live_candidates.sort_by_key(|c| add_minutes(c.boarding_time, c.ride_typical));
        let best = &live_candidates[0];
        let all_scheduled = live_candidates.iter().all(|c| c.scheduled);
        let confidence = if all_scheduled {
            WaitConfidence::ScheduledOnly
        } else {
            WaitConfidence::LiveGps
        };
        let wait = ceil_minutes_until(best.boarding_time, arrive_at_stop);
        let guide = build_alight_guide(
            input.graph,
            GuideRequest {
                option: &best.option,
                destination: &profile.destination,
                next_board_stop_id: next_board,
                is_last_leg: is_last,
                final_walk_note: if is_last {
                    plan.final_walk_note.as_deref()
                } else {
                    None
                },
            },
        );
        let board_stop = input.graph.stop(&best.option.board_stop_id);
        return Ok(LegEval::Served(EvaluatedLeg {
            chosen_route: best.option.route.clone(),
            pool_routes,
            board_stop_name: board_stop
                .as_ref()
                .map(|s| s.name_tc.clone())
                .unwrap_or_else(|| best.option.board_stop_id.clone()),
            board_bay_code: board_stop.and_then(|s| s.bay_code),
            boarding_time: best.boarding_time,
            wait_mins_typical: wait,
            wait_mins_p85: wait,
            ride_mins_typical: best.ride_typical,
            ride_mins_p85: best.ride_p85,
            confidence,
            served: true,
            alight_guide: guide,
        }));
    }

    if !projected_routes.is_empty() {
        let combined = combined_headway(&projected_routes);
        let wait_typical = (combined / 2.0).ceil() as u16;
        let wait_p85 = combined.ceil() as u16;
        let best = projected_routes
            .iter()
            .min_by_key(|p| p.option.ride_mins_typical)
            .unwrap();
        let boarding = add_minutes(arrive_at_stop, wait_typical);
        let ride = input.graph.ride_times(&best.option, boarding);
        let guide = build_alight_guide(
            input.graph,
            GuideRequest {
                option: &best.option,
                destination: &profile.destination,
                next_board_stop_id: next_board,
                is_last_leg: is_last,
                final_walk_note: if is_last {
                    plan.final_walk_note.as_deref()
                } else {
                    None
                },
            },
        );
        let board_stop = input.graph.stop(&best.option.board_stop_id);
        let confidence = if projected_routes.iter().all(|p| p.scheduled_only) {
            WaitConfidence::ScheduledOnly
        } else {
            WaitConfidence::Projected
        };
        return Ok(LegEval::Served(EvaluatedLeg {
            chosen_route: best.option.route.clone(),
            pool_routes,
            board_stop_name: board_stop
                .as_ref()
                .map(|s| s.name_tc.clone())
                .unwrap_or_else(|| best.option.board_stop_id.clone()),
            board_bay_code: board_stop.and_then(|s| s.bay_code),
            boarding_time: boarding,
            wait_mins_typical: wait_typical.max(1),
            wait_mins_p85: wait_p85.max(wait_typical.max(1)),
            ride_mins_typical: ride.typical,
            ride_mins_p85: ride.p85,
            confidence,
            served: true,
            alight_guide: guide,
        }));
    }

    let last_bus_gone = leg.options.iter().any(|option| {
        let rows = input.snapshot.etas_for(
            &option.board_stop_id,
            &option.route,
            option.direction,
            &option.service_type,
        );
        service_finished(&rows) || last_trip_only(&rows.iter().copied().filter(|e| e.eta.is_some()).collect::<Vec<_>>())
    });
    let warning = if last_bus_gone {
        "暫無班次：最後班次已過".into()
    } else if all_null || !saw_any_eta_row {
        "暫無班次：實時 ETA 為空或未有班次資料".into()
    } else {
        "暫無班次：可見班次均已無法趕上".into()
    };
    Ok(LegEval::NoService { warning })
}

fn dummy_late_eval(
    leg: &Leg,
    arrive_at_stop: DateTime<FixedOffset>,
    input: &EvalInput<'_>,
    profile: &CommuteProfile,
    next_board: Option<&str>,
    is_last: bool,
    plan: &CommutePlan,
) -> EvaluatedLeg {
    let option = &leg.options[0];
    let guide = build_alight_guide(
        input.graph,
        GuideRequest {
            option,
            destination: &profile.destination,
            next_board_stop_id: next_board,
            is_last_leg: is_last,
            final_walk_note: plan.final_walk_note.as_deref(),
        },
    );
    EvaluatedLeg {
        chosen_route: option.route.clone(),
        pool_routes: leg.options.iter().map(|o| o.route.clone()).collect(),
        board_stop_name: input
            .graph
            .stop(&option.board_stop_id)
            .map(|s| s.name_tc)
            .unwrap_or_else(|| option.board_stop_id.clone()),
        board_bay_code: None,
        boarding_time: arrive_at_stop,
        wait_mins_typical: 0,
        wait_mins_p85: 0,
        ride_mins_typical: option.ride_mins_typical,
        ride_mins_p85: option.ride_mins_p85,
        confidence: WaitConfidence::Projected,
        served: false,
        alight_guide: guide,
    }
}

fn service_finished(rows: &[&EtaRecord]) -> bool {
    rows.iter().any(|row| {
        let remark = row.remark_tc.as_str();
        remark.contains("最後班次已過") || remark.contains("服務時間已過")
    })
}

fn last_trip_only(live: &[&EtaRecord]) -> bool {
    !live.is_empty() && live.iter().all(|row| row.remark_tc.contains("最後班次"))
}

#[derive(Clone)]
struct Candidate {
    option: BusOption,
    boarding_time: DateTime<FixedOffset>,
    scheduled: bool,
    ride_typical: u16,
    ride_p85: u16,
}

struct ProjectedRoute {
    option: BusOption,
    headway: f64,
    scheduled_only: bool,
}

pub fn observed_headway(live: &[&EtaRecord], fallback: u16) -> f64 {
    let mut times: Vec<DateTime<FixedOffset>> = live.iter().filter_map(|e| e.eta).collect();
    times.sort();
    times.dedup();
    if times.len() >= 2 {
        let mut gaps = Vec::new();
        for pair in times.windows(2) {
            let mins = pair[1].signed_duration_since(pair[0]).num_seconds() as f64 / 60.0;
            if mins > 0.0 {
                gaps.push(mins);
            }
        }
        if !gaps.is_empty() {
            let avg = gaps.iter().sum::<f64>() / gaps.len() as f64;
            return clamp_headway_f(avg);
        }
    }
    clamp_headway(fallback)
}

fn combined_headway(routes: &[ProjectedRoute]) -> f64 {
    let sum: f64 = routes.iter().map(|r| 1.0 / r.headway.max(1.0)).sum();
    if sum <= 0.0 {
        15.0
    } else {
        1.0 / sum
    }
}

fn clamp_headway(mins: u16) -> f64 {
    clamp_headway_f(f64::from(mins))
}

fn clamp_headway_f(mins: f64) -> f64 {
    mins.clamp(3.0, 45.0)
}

const LIVE_HORIZON_MINS: i64 = 90;
const ARRIVE_EARLY_MINS: i64 = 40;
const ARRIVE_LATE_MINS: i64 = 10;

/// Evaluate a plan for a chosen arrival time.
/// Live ETA is used when it can already see a trip that arrives near `target`.
/// When the target boarding is beyond the live window, daytime or night service
/// is projected from the route's usual hours and marked as scheduled.
pub fn evaluate_plan_for_arrival(
    profile: &CommuteProfile,
    plan: &CommutePlan,
    input: &EvalInput<'_>,
    target: DateTime<FixedOffset>,
) -> Result<PlanEvaluation> {
    let live = evaluate_plan(profile, plan, input)?;
    if arrival_matches_target(&live, target) {
        return Ok(live);
    }

    let planned_board = target - Duration::minutes(estimated_trip_mins(plan));
    if planned_board > input.now + Duration::minutes(LIVE_HORIZON_MINS) {
        if let Some(projected) = project_plan_for_arrival(profile, plan, input, target)? {
            return Ok(projected);
        }
    }

    Ok(no_service_for_target(profile, plan, input, target))
}

pub fn evaluate_profile_for_arrival(
    profile: &CommuteProfile,
    input: &EvalInput<'_>,
    deadline_hhmm: &str,
) -> Result<Vec<PlanEvaluation>> {
    let target = resolve_hhmm(deadline_hhmm, input.now)?;
    let mut out = Vec::new();
    for plan in &profile.pinned_plans {
        out.push(evaluate_plan_for_arrival(profile, plan, input, target)?);
    }
    let matched = out.iter().any(|eval| arrival_matches_target(eval, target));
    if matched {
        out.retain(|eval| arrival_matches_target(eval, target));
    }
    out.sort_by(|a, b| {
        let da = (a.eta_typical - target).num_minutes().abs();
        let db = (b.eta_typical - target).num_minutes().abs();
        da.cmp(&db).then_with(|| {
            a.score
                .partial_cmp(&b.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    Ok(out)
}

fn arrival_matches_target(eval: &PlanEvaluation, target: DateTime<FixedOffset>) -> bool {
    if eval.legs.is_empty() || eval.legs.iter().any(|leg| !leg.served) {
        return false;
    }
    let delta = (eval.eta_typical - target).num_minutes();
    delta >= -ARRIVE_EARLY_MINS && delta <= ARRIVE_LATE_MINS
}

fn estimated_trip_mins(plan: &CommutePlan) -> i64 {
    let mut mins = i64::from(plan.walk_after_mins);
    for leg in &plan.legs {
        mins += i64::from(leg.walk_before_mins);
        let ride = leg
            .options
            .iter()
            .map(|option| option.ride_mins_typical)
            .min()
            .unwrap_or(20);
        let headway = leg
            .options
            .iter()
            .map(|option| option.fallback_headway_mins)
            .min()
            .unwrap_or(12);
        mins += i64::from(ride) + i64::from(headway.max(1) / 2).max(1);
    }
    mins.max(1)
}

fn project_plan_for_arrival(
    profile: &CommuteProfile,
    plan: &CommutePlan,
    input: &EvalInput<'_>,
    target: DateTime<FixedOffset>,
) -> Result<Option<PlanEvaluation>> {
    let total = estimated_trip_mins(plan);
    let mut cursor = target - Duration::minutes(total);
    let mut legs_out = Vec::new();
    let mut transfer_wait = None;

    for (idx, leg) in plan.legs.iter().enumerate() {
        cursor += Duration::minutes(i64::from(leg.walk_before_mins));
        let Some(option) = leg
            .options
            .iter()
            .find(|option| route_in_service_window(&option.route, cursor))
        else {
            return Ok(None);
        };
        let headway = clamp_headway(option.fallback_headway_mins);
        let wait = ((headway / 2.0).ceil() as u16).max(1);
        let boarding = cursor + Duration::minutes(i64::from(wait));
        if !route_in_service_window(&option.route, boarding) {
            return Ok(None);
        }
        let ride = input.graph.ride_times(option, boarding);
        let next_board = plan
            .legs
            .get(idx + 1)
            .and_then(|next| next.options.first())
            .map(|option| option.board_stop_id.as_str());
        let is_last = idx + 1 == plan.legs.len();
        let guide = build_alight_guide(
            input.graph,
            GuideRequest {
                option,
                destination: &profile.destination,
                next_board_stop_id: next_board,
                is_last_leg: is_last,
                final_walk_note: if is_last {
                    plan.final_walk_note.as_deref()
                } else {
                    None
                },
            },
        );
        let board_stop = input.graph.stop(&option.board_stop_id);
        if idx > 0 {
            transfer_wait = Some(wait);
        }
        legs_out.push(EvaluatedLeg {
            chosen_route: option.route.clone(),
            pool_routes: leg.options.iter().map(|item| item.route.clone()).collect(),
            board_stop_name: board_stop
                .as_ref()
                .map(|stop| stop.name_tc.clone())
                .unwrap_or_else(|| option.board_stop_id.clone()),
            board_bay_code: board_stop.and_then(|stop| stop.bay_code),
            boarding_time: boarding,
            wait_mins_typical: wait,
            wait_mins_p85: (headway.ceil() as u16).max(wait),
            ride_mins_typical: ride.typical,
            ride_mins_p85: ride.p85,
            confidence: WaitConfidence::ScheduledOnly,
            served: true,
            alight_guide: guide,
        });
        cursor = boarding + Duration::minutes(i64::from(ride.typical));
    }

    cursor += Duration::minutes(i64::from(plan.walk_after_mins));
    let mut evaluation = PlanEvaluation {
        plan_id: plan.id.clone(),
        plan_name: plan.name.clone(),
        is_direct: plan.legs.len() == 1,
        legs: legs_out,
        transfer_wait_mins_typical: transfer_wait,
        transfer_wait_mins_p85: transfer_wait,
        eta_typical: cursor,
        eta_p85: cursor,
        margin_mins_typical: None,
        margin_mins_p85: None,
        status: crate::model::ArrivalStatus::Late,
        score: 0.0,
        warnings: vec!["按到達時間推算，出發前請再核對實時班次".into()],
    };
    score_plan(profile, &mut evaluation, input.now, true, true);
    if !arrival_matches_target(&evaluation, target) {
        return Ok(None);
    }
    Ok(Some(evaluation))
}

fn no_service_for_target(
    profile: &CommuteProfile,
    plan: &CommutePlan,
    input: &EvalInput<'_>,
    target: DateTime<FixedOffset>,
) -> PlanEvaluation {
    let mut evaluation = evaluate_plan(profile, plan, input).unwrap_or_else(|_| PlanEvaluation {
        plan_id: plan.id.clone(),
        plan_name: plan.name.clone(),
        is_direct: plan.legs.len() == 1,
        legs: Vec::new(),
        transfer_wait_mins_typical: None,
        transfer_wait_mins_p85: None,
        eta_typical: target,
        eta_p85: target,
        margin_mins_typical: None,
        margin_mins_p85: None,
        status: crate::model::ArrivalStatus::Late,
        score: 0.0,
        warnings: vec!["暫無班次：這個到達時間未有合適班次".into()],
    });
    if evaluation.legs.iter().any(|leg| leg.served) {
        // Live buses exist, but they arrive too early or too late for the chosen time.
        for leg in &mut evaluation.legs {
            leg.served = false;
        }
        evaluation.warnings = vec!["暫無班次：這個到達時間未有合適班次".into()];
        evaluation.status = crate::model::ArrivalStatus::Late;
    }
    evaluation
}

fn route_in_service_window(route: &str, when: DateTime<FixedOffset>) -> bool {
    let mins = when.hour() as i32 * 60 + when.minute() as i32;
    if is_night_route(route) {
        mins >= 23 * 60 || mins < 6 * 60
    } else {
        mins >= 5 * 60 + 30 || mins < 45
    }
}

fn is_night_route(route: &str) -> bool {
    let mut chars = route.chars();
    matches!(chars.next(), Some('N' | 'n'))
        && chars
            .next()
            .map(|ch| ch.is_ascii_alphanumeric())
            .unwrap_or(false)
}

pub fn collect_board_stop_ids(plans: &[CommutePlan]) -> Vec<String> {
    let mut ids = Vec::new();
    for plan in plans {
        for leg in &plan.legs {
            for option in &leg.options {
                ids.push(option.board_stop_id.clone());
            }
        }
    }
    ids
}

#[allow(dead_code)]
fn _keep_duration() -> Duration {
    Duration::minutes(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        ArrivalStatus, CommutePlan, CommuteProfile, Direction, EtaRecord, Leg, Operator, PlaceAnchor,
        RouteStopRecord, StopRecord,
    };
    use crate::store::StaticGraph;
    use crate::timeutil::parse_eta;
    use std::collections::HashMap;

    fn ts(raw: &str) -> DateTime<FixedOffset> {
        parse_eta(raw).unwrap()
    }

    fn stop(id: &str, name: &str, lat: f64, lon: f64) -> StopRecord {
        StopRecord {
            operator: Operator::Kmb,
            stop_id: id.into(),
            name_tc: name.into(),
            name_en: name.into(),
            lat,
            lon,
            bay_code: None,
        }
    }

    fn option(
        route: &str,
        board: &str,
        alight: &str,
        ride: u16,
        ride_p85: u16,
        headway: u16,
    ) -> BusOption {
        BusOption {
            operator: Operator::Kmb,
            route: route.into(),
            direction: Direction::Outbound,
            service_type: "1".into(),
            board_stop_id: board.into(),
            alight_stop_id: alight.into(),
            ride_mins_typical: ride,
            ride_mins_p85: ride_p85,
            fallback_headway_mins: headway,
        }
    }

    fn eta(
        stop: &str,
        route: &str,
        seq: u8,
        when: Option<&str>,
        scheduled: bool,
    ) -> EtaRecord {
        EtaRecord {
            operator: Operator::Kmb,
            route: route.into(),
            direction: Direction::Outbound,
            service_type: "1".into(),
            seq: 1,
            stop_id: stop.into(),
            dest_tc: "目的地".into(),
            eta_seq: seq,
            eta: when.map(ts),
            is_scheduled_only: scheduled,
            remark_tc: if scheduled {
                "原定班次".into()
            } else {
                "".into()
            },
        }
    }

    fn graph() -> StaticGraph {
        StaticGraph::new(
            vec![
                stop("HOME_11B", "北區轉車站", 22.450, 114.170),
                stop("HOME_11D", "北區東公路轉車站", 22.440, 114.180),
                stop("SSP", "海旁街", 22.320, 114.175),
                stop("TL_PREV", "園景閣", 22.449, 114.165),
                stop("TL_A2", "大欖隧道轉車站", 22.4207, 114.0644),
                stop("TL_A5", "大欖隧道轉車站", 22.4199, 114.0644),
                stop("LCK", "西九站", 22.319, 114.171),
                stop("HOME_18X", "北區轉車站 - 北區站", 22.449, 114.169),
            ],
            vec![
                RouteStopRecord {
                    operator: Operator::Kmb,
                    route: "11B".into(),
                    direction: Direction::Outbound,
                    service_type: "1".into(),
                    seq: 1,
                    stop_id: "HOME_11B".into(),
                },
                RouteStopRecord {
                    operator: Operator::Kmb,
                    route: "11B".into(),
                    direction: Direction::Outbound,
                    service_type: "1".into(),
                    seq: 2,
                    stop_id: "SSP".into(),
                },
            ],
        )
    }

    fn profile_with(plan: CommutePlan, deadline: Option<&str>) -> CommuteProfile {
        CommuteProfile {
            id: "default".into(),
            name: "返工".into(),
            origin: PlaceAnchor {
                id: "home".into(),
                label: "家".into(),
                lat: 22.450,
                lon: 114.170,
            },
            destination: PlaceAnchor {
                id: "office".into(),
                label: "公司".into(),
                lat: 22.319,
                lon: 114.172,
            },
            deadline_hhmm: deadline.map(str::to_string),
            safety_buffer_mins: 5,
            pinned_plans: vec![plan],
            allow_auto_discover: true,
        }
    }

    fn snapshot(records: Vec<EtaRecord>) -> EtaSnapshot {
        let mut by_stop: HashMap<String, Vec<EtaRecord>> = HashMap::new();
        for rec in records {
            by_stop.entry(rec.stop_id.clone()).or_default().push(rec);
        }
        EtaSnapshot { by_stop }
    }

    /// 1. Direct pooling: 11D leaves later but rides faster, should win on arrival time.
    #[test]
    fn direct_pooling_picks_earliest_arrival() {
        let plan = CommutePlan {
            id: "direct_11".into(),
            name: "直達".into(),
            walk_after_mins: 5,
            final_walk_note: None,
            legs: vec![Leg {
                walk_before_mins: 0,
                transfer_override_key: None,
                options: vec![
                    option("11B", "HOME_11B", "SSP", 40, 50, 12),
                    option("11D", "HOME_11D", "SSP", 30, 38, 15),
                ],
            }],
        };
        let profile = profile_with(plan.clone(), Some("09:00"));
        let snap = snapshot(vec![
            eta("HOME_11B", "11B", 1, Some("2026-12-30T08:05:00+08:00"), false),
            eta("HOME_11D", "11D", 1, Some("2026-12-30T08:10:00+08:00"), false),
        ]);
        let g = graph();
        let eval = evaluate_plan(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
        )
        .unwrap();
        // 11B: 08:05+40=08:45; 11D: 08:10+30=08:40 → 11D
        assert_eq!(eval.legs[0].chosen_route, "11D");
        assert_eq!(eval.legs[0].confidence, WaitConfidence::LiveGps);
    }

    /// 2. Transfer live lock: catch the 2nd connecting bus and compute wait minutes.
    #[test]
    fn transfer_live_lock_catches_second_bus() {
        let plan = CommutePlan {
            id: "transfer_18".into(),
            name: "轉乘".into(),
            walk_after_mins: 5,
            final_walk_note: None,
            legs: vec![
                Leg {
                    walk_before_mins: 0,
                    transfer_override_key: None,
                    options: vec![option("18X", "HOME_18X", "TL_A2", 20, 25, 15)],
                },
                Leg {
                    walk_before_mins: 2,
                    transfer_override_key: None,
                    options: vec![option("12X", "TL_A5", "LCK", 20, 26, 10)],
                },
            ],
        };
        let profile = profile_with(plan.clone(), Some("09:00"));
        let snap = snapshot(vec![
            eta("HOME_18X", "18X", 1, Some("2026-12-30T08:00:00+08:00"), false),
            eta("TL_A5", "12X", 1, Some("2026-12-30T08:20:00+08:00"), false),
            eta("TL_A5", "12X", 2, Some("2026-12-30T08:28:00+08:00"), false),
            eta("TL_A5", "12X", 3, Some("2026-12-30T08:40:00+08:00"), false),
        ]);
        let g = graph();
        let eval = evaluate_plan(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
        )
        .unwrap();
        // Arrive Tai Lam 08:20, walk 2 → 08:22, first 12X 08:20 missed, catch 08:28, wait 6.
        assert_eq!(eval.legs[1].boarding_time, ts("2026-12-30T08:28:00+08:00"));
        assert_eq!(eval.legs[1].wait_mins_typical, 6);
        assert_eq!(eval.transfer_wait_mins_typical, Some(6));
        assert_eq!(eval.legs[1].confidence, WaitConfidence::LiveGps);
    }

    /// 3. Arrive 1 minute early but walk takes 2 minutes: skip that bus.
    #[test]
    fn transfer_walk_boundary_skips_uncatchable_bus() {
        let plan = CommutePlan {
            id: "transfer_18".into(),
            name: "轉乘".into(),
            walk_after_mins: 0,
            final_walk_note: None,
            legs: vec![
                Leg {
                    walk_before_mins: 0,
                    transfer_override_key: None,
                    options: vec![option("18X", "HOME_18X", "TL_A2", 20, 25, 15)],
                },
                Leg {
                    walk_before_mins: 2,
                    transfer_override_key: None,
                    options: vec![option("12X", "TL_A5", "LCK", 20, 26, 10)],
                },
            ],
        };
        let profile = profile_with(plan.clone(), Some("09:00"));
        let snap = snapshot(vec![
            eta("HOME_18X", "18X", 1, Some("2026-12-30T08:00:00+08:00"), false),
            // Arrive alight 08:20; bus at 08:21 is only 1 min later, walk needs 2.
            eta("TL_A5", "12X", 1, Some("2026-12-30T08:21:00+08:00"), false),
            eta("TL_A5", "12X", 2, Some("2026-12-30T08:30:00+08:00"), false),
        ]);
        let g = graph();
        let eval = evaluate_plan(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
        )
        .unwrap();
        assert_eq!(eval.legs[1].boarding_time, ts("2026-12-30T08:30:00+08:00"));
        assert_eq!(eval.legs[1].wait_mins_typical, 8);
    }

    /// 4. Arrive after the 3rd live ETA → Projected using observed headway.
    #[test]
    fn blind_zone_projects_from_observed_headway() {
        let plan = CommutePlan {
            id: "transfer_18".into(),
            name: "轉乘".into(),
            walk_after_mins: 0,
            final_walk_note: None,
            legs: vec![
                Leg {
                    walk_before_mins: 0,
                    transfer_override_key: None,
                    options: vec![option("18X", "HOME_18X", "TL_A2", 25, 30, 15)],
                },
                Leg {
                    walk_before_mins: 0,
                    transfer_override_key: None,
                    options: vec![option("12X", "TL_A5", "LCK", 20, 26, 18)],
                },
            ],
        };
        let profile = profile_with(plan.clone(), Some("09:00"));
        let snap = snapshot(vec![
            eta("HOME_18X", "18X", 1, Some("2026-12-30T08:00:00+08:00"), false),
            eta("TL_A5", "12X", 1, Some("2026-12-30T08:00:00+08:00"), false),
            eta("TL_A5", "12X", 2, Some("2026-12-30T08:10:00+08:00"), false),
            eta("TL_A5", "12X", 3, Some("2026-12-30T08:20:00+08:00"), false),
        ]);
        let g = graph();
        let eval = evaluate_plan(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
        )
        .unwrap();
        // Arrive transfer 08:25, after 3rd ETA 08:20. Headway 10 → wait typical 5, p85 10.
        assert_eq!(eval.legs[1].confidence, WaitConfidence::Projected);
        assert_eq!(eval.legs[1].wait_mins_typical, 5);
        assert_eq!(eval.legs[1].wait_mins_p85, 10);
        assert!(eval.warnings.iter().any(|w| w.contains("班距推算")));
    }

    /// 5. Pooled 12X+12B both in blind zone: combined headway shortens wait.
    #[test]
    fn pooled_blind_zone_combined_headway() {
        let plan = CommutePlan {
            id: "transfer_18".into(),
            name: "轉乘".into(),
            walk_after_mins: 0,
            final_walk_note: None,
            legs: vec![
                Leg {
                    walk_before_mins: 0,
                    transfer_override_key: None,
                    options: vec![option("18X", "HOME_18X", "TL_A2", 25, 30, 15)],
                },
                Leg {
                    walk_before_mins: 0,
                    transfer_override_key: None,
                    options: vec![
                        option("12X", "TL_A5", "LCK", 20, 26, 12),
                        option("12B", "TL_A5", "LCK", 20, 26, 12),
                    ],
                },
            ],
        };
        let profile = profile_with(plan.clone(), Some("09:00"));
        let snap = snapshot(vec![
            eta("HOME_18X", "18X", 1, Some("2026-12-30T08:00:00+08:00"), false),
            eta("TL_A5", "12X", 1, Some("2026-12-30T08:00:00+08:00"), false),
            eta("TL_A5", "12X", 2, Some("2026-12-30T08:12:00+08:00"), false),
            eta("TL_A5", "12X", 3, Some("2026-12-30T08:24:00+08:00"), false),
            eta("TL_A5", "12B", 1, Some("2026-12-30T08:01:00+08:00"), false),
            eta("TL_A5", "12B", 2, Some("2026-12-30T08:13:00+08:00"), false),
            eta("TL_A5", "12B", 3, Some("2026-12-30T08:24:00+08:00"), false),
        ]);
        let g = graph();
        let eval = evaluate_plan(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
        )
        .unwrap();
        // Arrive 08:25, both past 3rd ETA. Each headway 12, combined = 6.
        // wait typical ceil(3)=3, p85 ceil(6)=6.
        assert_eq!(eval.legs[1].confidence, WaitConfidence::Projected);
        assert_eq!(eval.legs[1].wait_mins_typical, 3);
        assert_eq!(eval.legs[1].wait_mins_p85, 6);
    }

    /// 6. All ETAs null or scheduled-only: degrade with warnings.
    #[test]
    fn null_or_scheduled_only_degrades_with_warning() {
        let plan_null = CommutePlan {
            id: "direct_11".into(),
            name: "直達".into(),
            walk_after_mins: 0,
            final_walk_note: None,
            legs: vec![Leg {
                walk_before_mins: 0,
                transfer_override_key: None,
                options: vec![option("11D", "HOME_11D", "SSP", 30, 38, 15)],
            }],
        };
        let profile = profile_with(plan_null.clone(), Some("09:00"));
        let snap_null = snapshot(vec![eta("HOME_11D", "11D", 1, None, false)]);
        let g = graph();
        let eval_null = evaluate_plan(
            &profile,
            &plan_null,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap_null,
                graph: &g,
            },
        )
        .unwrap();
        assert_eq!(eval_null.status, ArrivalStatus::Late);
        assert!(!eval_null.legs[0].served);
        assert!(eval_null.warnings.iter().any(|w| w.contains("暫無班次")));

        let plan_sched = plan_null.clone();
        let profile_s = profile_with(plan_sched.clone(), Some("09:00"));
        let snap_s = snapshot(vec![
            eta(
                "HOME_11D",
                "11D",
                1,
                Some("2026-12-30T08:10:00+08:00"),
                true,
            ),
            eta(
                "HOME_11D",
                "11D",
                2,
                Some("2026-12-30T08:25:00+08:00"),
                true,
            ),
        ]);
        let eval_s = evaluate_plan(
            &profile_s,
            &plan_sched,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap_s,
                graph: &g,
            },
        )
        .unwrap();
        assert_eq!(eval_s.legs[0].confidence, WaitConfidence::ScheduledOnly);
        assert!(eval_s.legs[0].served);
        assert!(eval_s.warnings.iter().any(|w| w.contains("原定班次")));
        assert_ne!(eval_s.status, ArrivalStatus::Safe);
    }

    #[test]
    fn missed_last_bus_is_not_projected_as_another_trip() {
        let plan = CommutePlan {
            id: "direct_11".into(),
            name: "直達".into(),
            walk_after_mins: 0,
            final_walk_note: None,
            legs: vec![Leg {
                walk_before_mins: 0,
                transfer_override_key: None,
                options: vec![option("11D", "HOME_11D", "SSP", 30, 38, 15)],
            }],
        };
        let profile = profile_with(plan.clone(), None);
        let mut last = eta(
            "HOME_11D",
            "11D",
            1,
            Some("2026-12-30T01:02:00+08:00"),
            false,
        );
        last.remark_tc = "最後班次".into();
        let snap = snapshot(vec![last]);
        let g = graph();
        let eval = evaluate_plan(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T01:07:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
        )
        .unwrap();
        assert!(!eval.legs[0].served);
        assert!(eval.warnings.iter().any(|w| w.contains("最後班次已過")));
        assert_eq!(eval.status, ArrivalStatus::Late);
    }

    #[test]
    fn overnight_null_eta_is_no_service() {
        let plan = CommutePlan {
            id: "direct_11".into(),
            name: "直達".into(),
            walk_after_mins: 0,
            final_walk_note: None,
            legs: vec![Leg {
                walk_before_mins: 3,
                transfer_override_key: None,
                options: vec![option("11D", "HOME_11D", "SSP", 30, 38, 15)],
            }],
        };
        let profile = profile_with(plan.clone(), None);
        let mut row = eta("HOME_11D", "11D", 1, None, false);
        row.remark_tc = "最後班次已過".into();
        let snap = snapshot(vec![row]);
        let g = graph();
        let eval = evaluate_plan(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T01:07:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
        )
        .unwrap();
        assert!(!eval.legs[0].served);
        assert_eq!(eval.legs[0].wait_mins_typical, 0);
        assert!(eval.warnings.iter().any(|w| w.contains("暫無班次")));
    }

    /// 7. 09:00 three-level lights and score ordering.
    #[test]
    fn arrival_status_and_score_order() {
        let g = graph();
        let mk = |id: &str, ride: u16, ride_p85: u16, eta_s: &str| {
            let plan = CommutePlan {
                id: id.into(),
                name: id.into(),
                walk_after_mins: 0,
                final_walk_note: None,
                legs: vec![Leg {
                    walk_before_mins: 0,
                    transfer_override_key: None,
                    options: vec![option("11D", "HOME_11D", "SSP", ride, ride_p85, 15)],
                }],
            };
            let profile = profile_with(plan.clone(), Some("09:00"));
            let snap = snapshot(vec![eta("HOME_11D", "11D", 1, Some(eta_s), false)]);
            evaluate_plan(
                &profile,
                &plan,
                &EvalInput {
                    now: ts("2026-12-30T08:00:00+08:00"),
                    snapshot: &snap,
                    graph: &g,
                },
            )
            .unwrap()
        };

        // Board 08:00, ride 40 / p85 50 → typical 08:40, p85 08:50 ≤ 08:55 → Safe
        let safe = mk("safe", 40, 50, "2026-12-30T08:00:00+08:00");
        assert_eq!(safe.status, ArrivalStatus::Safe);

        // typical 08:50 ≤ 09:00, p85 09:05 > 08:55 → Tight
        let tight = mk("tight", 50, 65, "2026-12-30T08:00:00+08:00");
        assert_eq!(tight.status, ArrivalStatus::Tight);

        // typical 09:10 > 09:00 → Late
        let late = mk("late", 70, 80, "2026-12-30T08:00:00+08:00");
        assert_eq!(late.status, ArrivalStatus::Late);

        let mut list = vec![late.clone(), tight.clone(), safe.clone()];
        crate::scorer::sort_evaluations(&mut list);
        assert_eq!(list[0].plan_id, "safe");
        assert_eq!(list[1].plan_id, "tight");
        assert_eq!(list[2].plan_id, "late");
        assert!(safe.score < late.score);
    }

    fn daytime_plan(route: &str) -> CommutePlan {
        CommutePlan {
            id: format!("direct_{route}"),
            name: "直達".into(),
            walk_after_mins: 4,
            final_walk_note: None,
            legs: vec![Leg {
                walk_before_mins: 3,
                transfer_override_key: None,
                options: vec![option(route, "HOME_11D", "SSP", 30, 38, 12)],
            }],
        }
    }

    #[test]
    fn overnight_target_arrival_projects_daytime_bus() {
        let plan = daytime_plan("11D");
        let profile = profile_with(plan.clone(), Some("11:00"));
        let mut row = eta("HOME_11D", "11D", 1, None, false);
        row.remark_tc = "最後班次已過".into();
        let snap = snapshot(vec![row]);
        let g = graph();
        let eval = evaluate_plan_for_arrival(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T02:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
            ts("2026-12-30T11:00:00+08:00"),
        )
        .unwrap();
        assert!(eval.legs[0].served);
        assert_eq!(eval.legs[0].confidence, WaitConfidence::ScheduledOnly);
        let delta = (eval.eta_typical - ts("2026-12-30T11:00:00+08:00"))
            .num_minutes()
            .abs();
        assert!(delta <= 40, "arrival drifted by {delta} minutes");
        assert!(eval.legs[0].boarding_time > ts("2026-12-30T09:00:00+08:00"));
    }

    #[test]
    fn overnight_target_hides_night_route_for_late_morning() {
        let plan = daytime_plan("N11");
        let profile = profile_with(plan.clone(), Some("11:00"));
        let snap = snapshot(vec![eta("HOME_11D", "N11", 1, None, false)]);
        let g = graph();
        let eval = evaluate_plan_for_arrival(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T02:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
            ts("2026-12-30T11:00:00+08:00"),
        )
        .unwrap();
        assert!(!eval.legs[0].served);
    }

    #[test]
    fn early_live_bus_is_hidden_when_target_is_later() {
        let plan = daytime_plan("11D");
        let profile = profile_with(plan.clone(), Some("11:00"));
        let snap = snapshot(vec![eta(
            "HOME_11D",
            "11D",
            1,
            Some("2026-12-30T08:05:00+08:00"),
            false,
        )]);
        let g = graph();
        let mut evals = evaluate_profile_for_arrival(
            &profile,
            &EvalInput {
                now: ts("2026-12-30T08:00:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
            "11:00",
        )
        .unwrap();
        assert_eq!(evals.len(), 1);
        let eval = evals.pop().unwrap();
        assert!(eval.legs[0].served);
        assert!(eval.eta_typical >= ts("2026-12-30T10:20:00+08:00"));
        assert!(eval.eta_typical <= ts("2026-12-30T11:10:00+08:00"));
    }

    #[test]
    fn live_bus_near_target_is_kept() {
        let plan = daytime_plan("11D");
        let profile = profile_with(plan.clone(), Some("11:00"));
        let snap = snapshot(vec![eta(
            "HOME_11D",
            "11D",
            1,
            Some("2026-12-30T10:20:00+08:00"),
            false,
        )]);
        let g = graph();
        let eval = evaluate_plan_for_arrival(
            &profile,
            &plan,
            &EvalInput {
                now: ts("2026-12-30T10:10:00+08:00"),
                snapshot: &snap,
                graph: &g,
            },
            ts("2026-12-30T11:00:00+08:00"),
        )
        .unwrap();
        // board 10:20 + ride 30 + walk 4 = 10:54
        assert!(eval.legs[0].served);
        assert_eq!(eval.legs[0].confidence, WaitConfidence::LiveGps);
        assert_eq!(eval.eta_typical, ts("2026-12-30T10:54:00+08:00"));
    }
}
