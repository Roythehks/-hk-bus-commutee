use std::collections::{HashMap, HashSet};

use crate::geo::{bbox_delta_deg, haversine_m, walk_mins_from_meters};
use crate::hubs::BbiHubRegistry;
use crate::model::{
    BusOption, CommutePlan, Direction, DiscoveredPlanCandidate, Leg, Operator, RouteStopRecord,
    StopRecord, TransferCategory,
};
use crate::store::StaticGraph;

const SEARCH_RADIUS_M: f64 = 450.0;
const SEARCH_RADIUS_WIDE_M: f64 = 750.0;
const HUB_TRANSFER_M: f64 = 280.0;
const STREET_TRANSFER_M: f64 = 200.0;
const POOL_RADIUS_M: f64 = 120.0;
const LONG_HAUL_M: f64 = 8_000.0;
const SHORT_OD_M: f64 = 3_000.0;
const DETOUR_FACTOR: f64 = 1.75;
const DETOUR_FACTOR_SHORT: f64 = 2.2;
const HIGHWAY_HOP_M: f64 = 1_200.0;
const ALT_SLACK_MINS: u16 = 25;

pub fn discover_plans(
    graph: &StaticGraph,
    origin_lat: f64,
    origin_lon: f64,
    dest_lat: f64,
    dest_lon: f64,
) -> Vec<CommutePlan> {
    discover_candidate_plans(graph, origin_lat, origin_lon, dest_lat, dest_lon, 5)
        .into_iter()
        .map(|candidate| candidate.plan)
        .collect()
}

/// Offline Top-N bus search. Live ETA is intentionally not required.
pub fn discover_candidate_plans(
    graph: &StaticGraph,
    origin_lat: f64,
    origin_lon: f64,
    dest_lat: f64,
    dest_lon: f64,
    max_results: u8,
) -> Vec<DiscoveredPlanCandidate> {
    let limit = max_results.max(1) as usize;
    let origin_stops = nearby_stops_expanding(graph, origin_lat, origin_lon);
    let dest_stops = nearby_stops_expanding(graph, dest_lat, dest_lon);
    if origin_stops.is_empty() || dest_stops.is_empty() {
        return Vec::new();
    }

    let registry = BbiHubRegistry::from_stops(graph.stops.values());
    let origin_ids: HashSet<String> = origin_stops.iter().map(|s| s.stop_id.clone()).collect();
    let dest_ids: HashSet<String> = dest_stops.iter().map(|s| s.stop_id.clone()).collect();
    let od_m = haversine_m(origin_lat, origin_lon, dest_lat, dest_lon);
    let detour_factor = if od_m < SHORT_OD_M {
        DETOUR_FACTOR_SHORT
    } else {
        DETOUR_FACTOR
    };

    let mut directs = Vec::new();
    let mut origin_reach = Vec::new();
    let mut dest_feed = Vec::new();

    for (route, direction, service_type, seq) in graph.route_sequences() {
        let boards: Vec<&RouteStopRecord> = seq
            .iter()
            .filter(|row| origin_ids.contains(&row.stop_id))
            .collect();
        let alights: Vec<&RouteStopRecord> = seq
            .iter()
            .filter(|row| dest_ids.contains(&row.stop_id))
            .collect();

        for board in &boards {
            for alight in &alights {
                if board.seq < alight.seq {
                    if let Some(plan) = build_direct(
                        graph,
                        route,
                        direction,
                        service_type,
                        board,
                        alight,
                        origin_lat,
                        origin_lon,
                        dest_lat,
                        dest_lon,
                        od_m,
                        detour_factor,
                    ) {
                        directs.push(plan);
                    }
                }
            }
        }

        for board in &boards {
            for alight in seq.iter().filter(|row| row.seq > board.seq) {
                if dest_ids.contains(&alight.stop_id) || origin_ids.contains(&alight.stop_id) {
                    continue;
                }
                if let Some(stop) = graph.stop(&alight.stop_id) {
                    origin_reach.push(MidAlight {
                        route: route.to_string(),
                        direction,
                        service_type: service_type.to_string(),
                        board_stop_id: board.stop_id.clone(),
                        board_seq: board.seq,
                        alight_stop: stop.clone(),
                        alight_seq: alight.seq,
                    });
                }
            }
        }

        for alight in &alights {
            for board in seq.iter().filter(|row| row.seq < alight.seq) {
                if origin_ids.contains(&board.stop_id) || dest_ids.contains(&board.stop_id) {
                    continue;
                }
                if let Some(stop) = graph.stop(&board.stop_id) {
                    dest_feed.push(MidBoard {
                        route: route.to_string(),
                        direction,
                        service_type: service_type.to_string(),
                        board_stop: stop.clone(),
                        board_seq: board.seq,
                        alight_stop_id: alight.stop_id.clone(),
                        alight_seq: alight.seq,
                    });
                }
            }
        }
    }

    let feed_index = index_boards(&dest_feed);
    let mut transfers = Vec::new();
    for first in &origin_reach {
        for second in nearby_boards(&feed_index, &dest_feed, &first.alight_stop) {
            if first.route == second.route {
                continue;
            }
            let dist = haversine_m(
                first.alight_stop.lat,
                first.alight_stop.lon,
                second.board_stop.lat,
                second.board_stop.lon,
            );
            let category = registry.classify_transfer(
                &first.alight_stop.stop_id,
                &second.board_stop.stop_id,
                dist,
            );
            let allowed = match &category {
                TransferCategory::MajorBbiHub { .. } => dist <= HUB_TRANSFER_M,
                TransferCategory::StreetTransfer => dist <= STREET_TRANSFER_M,
                TransferCategory::Direct => false,
            };
            if !allowed {
                continue;
            }
            let via_m = haversine_m(
                origin_lat,
                origin_lon,
                first.alight_stop.lat,
                first.alight_stop.lon,
            ) + haversine_m(
                first.alight_stop.lat,
                first.alight_stop.lon,
                dest_lat,
                dest_lon,
            );
            if via_m > od_m * detour_factor {
                continue;
            }
            if let Some(plan) = build_transfer(
                graph,
                first,
                second,
                origin_lat,
                origin_lon,
                dest_lat,
                dest_lon,
                dist,
                category,
                od_m,
            ) {
                transfers.push(plan);
            }
        }
    }

    let direct_routes: HashSet<String> = directs
        .iter()
        .flat_map(|plan| plan.plan.legs.iter())
        .flat_map(|leg| leg.options.iter().map(|opt| opt.route.clone()))
        .collect();
    transfers.retain(|plan| {
        plan.plan.legs.get(1).is_some_and(|leg| {
            leg.options
                .iter()
                .all(|opt| !direct_routes.contains(&opt.route))
        })
    });
    for plan in &mut transfers {
        prune_through_routes(graph, &dest_ids, plan);
    }
    transfers.retain(|plan| {
        plan.plan
            .legs
            .first()
            .is_some_and(|leg| !leg.options.is_empty())
    });

    let mut pooled = pool_candidates(graph, &registry, &dest_ids, directs);
    pooled.extend(pool_candidates(graph, &registry, &dest_ids, transfers));
    pooled = collapse_same_hub_onward(pooled);
    for plan in &mut pooled {
        trim_slow_options(plan);
    }
    pooled = dedupe_street_feeders(pooled);
    pooled = dedupe_by_routes(pooled);
    for candidate in &mut pooled {
        apply_bbi_weight(candidate, od_m);
    }
    pooled.sort_by(|a, b| {
        a.score
            .partial_cmp(&b.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.estimated_total_mins.cmp(&b.estimated_total_mins))
    });

    select_diverse(pooled, limit)
}

fn nearby_stops_expanding(graph: &StaticGraph, lat: f64, lon: f64) -> Vec<StopRecord> {
    let close = nearby_stops(graph, lat, lon, SEARCH_RADIUS_M);
    if close.is_empty() {
        nearby_stops(graph, lat, lon, SEARCH_RADIUS_WIDE_M)
    } else {
        close
    }
}

fn nearby_stops(graph: &StaticGraph, lat: f64, lon: f64, radius_m: f64) -> Vec<StopRecord> {
    let (d_lat, d_lon) = bbox_delta_deg(lat, radius_m);
    let mut hits = Vec::new();
    for stop in graph.stops.values() {
        if (stop.lat - lat).abs() > d_lat || (stop.lon - lon).abs() > d_lon {
            continue;
        }
        if haversine_m(lat, lon, stop.lat, stop.lon) <= radius_m {
            hits.push(stop.clone());
        }
    }
    hits
}

fn build_direct(
    graph: &StaticGraph,
    route: &str,
    direction: Direction,
    service_type: &str,
    board: &RouteStopRecord,
    alight: &RouteStopRecord,
    origin_lat: f64,
    origin_lon: f64,
    dest_lat: f64,
    dest_lon: f64,
    od_m: f64,
    detour_factor: f64,
) -> Option<ScoredPlan> {
    let board_stop = graph.stop(&board.stop_id)?;
    let alight_stop = graph.stop(&alight.stop_id)?;
    let ride_m = haversine_m(board_stop.lat, board_stop.lon, alight_stop.lat, alight_stop.lon);
    if ride_m > od_m * detour_factor + 600.0 {
        return None;
    }
    let walk_before_m = haversine_m(origin_lat, origin_lon, board_stop.lat, board_stop.lon);
    let walk_after_m = haversine_m(alight_stop.lat, alight_stop.lon, dest_lat, dest_lon);
    let ride = estimate_ride_mins(graph, route, direction, service_type, board.seq, alight.seq);
    let walk_before = walk_mins_from_meters(walk_before_m);
    let walk_after = walk_mins_from_meters(walk_after_m);
    let total = walk_before.saturating_add(ride).saturating_add(walk_after);
    let option = bus_option(route, direction, service_type, &board.stop_id, &alight.stop_id, ride);
    Some(ScoredPlan {
        score: f32::from(total) + (walk_before_m + walk_after_m) as f32 / 250.0,
        estimated_total_mins: total,
        total_walk_meters: (walk_before_m + walk_after_m).round() as u32,
        category: TransferCategory::Direct,
        hub_name: None,
        plan: CommutePlan {
            id: format!("direct_{route}_{}_{}", board.stop_id, alight.stop_id),
            name: format!("直達 {route}"),
            walk_after_mins: walk_after,
            final_walk_note: None,
            legs: vec![Leg {
                walk_before_mins: walk_before,
                options: vec![option],
                transfer_override_key: None,
            }],
        },
    })
}

fn build_transfer(
    graph: &StaticGraph,
    first: &MidAlight,
    second: &MidBoard,
    origin_lat: f64,
    origin_lon: f64,
    dest_lat: f64,
    dest_lon: f64,
    transfer_m: f64,
    category: TransferCategory,
    _od_m: f64,
) -> Option<ScoredPlan> {
    let board1 = graph.stop(&first.board_stop_id)?;
    let alight2 = graph.stop(&second.alight_stop_id)?;
    let walk_before_m = haversine_m(origin_lat, origin_lon, board1.lat, board1.lon);
    let walk_after_m = haversine_m(alight2.lat, alight2.lon, dest_lat, dest_lon);
    let walk_before = walk_mins_from_meters(walk_before_m);
    let walk_transfer = walk_mins_from_meters(transfer_m).max(1);
    let walk_after = walk_mins_from_meters(walk_after_m);
    let ride1 = estimate_ride_mins(
        graph,
        &first.route,
        first.direction,
        &first.service_type,
        first.board_seq,
        first.alight_seq,
    );
    let ride2 = estimate_ride_mins(
        graph,
        &second.route,
        second.direction,
        &second.service_type,
        second.board_seq,
        second.alight_seq,
    );
    let total = walk_before
        .saturating_add(ride1)
        .saturating_add(walk_transfer)
        .saturating_add(4)
        .saturating_add(ride2)
        .saturating_add(walk_after);
    let hub_name = match &category {
        TransferCategory::MajorBbiHub { hub_name } => Some(hub_name.clone()),
        _ => None,
    };
    Some(ScoredPlan {
        score: f32::from(total) + (walk_before_m + transfer_m + walk_after_m) as f32 / 250.0,
        estimated_total_mins: total,
        total_walk_meters: (walk_before_m + transfer_m + walk_after_m).round() as u32,
        category,
        hub_name,
        plan: CommutePlan {
            id: format!(
                "xfer_{}_{}_{}",
                first.route, second.route, first.alight_stop.stop_id
            ),
            name: format!("{} 轉 {}", first.route, second.route),
            walk_after_mins: walk_after,
            final_walk_note: None,
            legs: vec![
                Leg {
                    walk_before_mins: walk_before,
                    options: vec![bus_option(
                        &first.route,
                        first.direction,
                        &first.service_type,
                        &first.board_stop_id,
                        &first.alight_stop.stop_id,
                        ride1,
                    )],
                    transfer_override_key: None,
                },
                Leg {
                    walk_before_mins: walk_transfer,
                    options: vec![bus_option(
                        &second.route,
                        second.direction,
                        &second.service_type,
                        &second.board_stop.stop_id,
                        &second.alight_stop_id,
                        ride2,
                    )],
                    transfer_override_key: Some(format!(
                        "{}>{}",
                        first.alight_stop.stop_id, second.board_stop.stop_id
                    )),
                },
            ],
        },
    })
}

fn bus_option(
    route: &str,
    direction: Direction,
    service_type: &str,
    board: &str,
    alight: &str,
    ride: u16,
) -> BusOption {
    BusOption {
        operator: Operator::Kmb,
        route: route.to_string(),
        direction,
        service_type: service_type.to_string(),
        board_stop_id: board.to_string(),
        alight_stop_id: alight.to_string(),
        ride_mins_typical: ride,
        ride_mins_p85: ride.saturating_add(ride / 4).saturating_add(3),
        fallback_headway_mins: 12,
    }
}

fn estimate_ride_mins(
    graph: &StaticGraph,
    route: &str,
    direction: Direction,
    service_type: &str,
    board_seq: u32,
    alight_seq: u32,
) -> u16 {
    let seq = graph.sequence(route, direction, service_type);
    let mut mins = 0.0;
    let mut hops = 0u32;
    for window in seq.windows(2) {
        if window[0].seq < board_seq || window[1].seq > alight_seq {
            continue;
        }
        let (Some(a), Some(b)) = (graph.stop(&window[0].stop_id), graph.stop(&window[1].stop_id))
        else {
            continue;
        };
        let dist = haversine_m(a.lat, a.lon, b.lat, b.lon);
        // Highway / tunnel hops are sparse; urban hops are slow and stop-dense.
        let speed_m_per_min = if dist > HIGHWAY_HOP_M { 780.0 } else { 280.0 };
        mins += dist / speed_m_per_min + 0.35;
        hops += 1;
    }
    if hops == 0 {
        let stops = alight_seq.saturating_sub(board_seq).max(1);
        mins = f64::from(stops) * 2.2 + 6.0;
    }
    mins.round().clamp(6.0, 120.0) as u16
}

fn apply_bbi_weight(candidate: &mut ScoredPlan, od_m: f64) {
    match &candidate.category {
        TransferCategory::MajorBbiHub { .. } => {
            candidate.score -= if od_m > LONG_HAUL_M { 10.0 } else { 3.0 };
        }
        TransferCategory::StreetTransfer if od_m > LONG_HAUL_M => {
            candidate.score += 6.0;
        }
        _ => {}
    }
}

fn pool_candidates(
    graph: &StaticGraph,
    registry: &BbiHubRegistry,
    dest_ids: &HashSet<String>,
    mut plans: Vec<ScoredPlan>,
) -> Vec<ScoredPlan> {
    plans.sort_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut groups: Vec<ScoredPlan> = Vec::new();
    'outer: for plan in plans {
        for existing in &mut groups {
            if can_pool(graph, registry, dest_ids, &existing.plan, &plan.plan)
                && plan.estimated_total_mins <= existing.estimated_total_mins.saturating_add(10)
            {
                merge_plan(&mut existing.plan, &plan.plan);
                if plan.score < existing.score {
                    existing.score = plan.score;
                    existing.estimated_total_mins = plan.estimated_total_mins;
                    existing.total_walk_meters = plan.total_walk_meters;
                }
                continue 'outer;
            }
        }
        groups.push(plan);
    }
    groups
}

fn can_pool(
    graph: &StaticGraph,
    registry: &BbiHubRegistry,
    dest_ids: &HashSet<String>,
    a: &CommutePlan,
    b: &CommutePlan,
) -> bool {
    if a.legs.len() != b.legs.len() {
        return false;
    }
    a.legs.iter().zip(b.legs.iter()).all(|(la, lb)| {
        let (Some(oa), Some(ob)) = (la.options.first(), lb.options.first()) else {
            return false;
        };
        let same_dest_cluster =
            dest_ids.contains(&oa.alight_stop_id) && dest_ids.contains(&ob.alight_stop_id);
        stops_close_or_same_hub(graph, registry, &oa.board_stop_id, &ob.board_stop_id)
            && (same_dest_cluster
                || stops_close_or_same_hub(graph, registry, &oa.alight_stop_id, &ob.alight_stop_id))
    })
}

/// Same interchange and same onward routes are one corridor, even if the feeder stops differ.
fn collapse_same_hub_onward(mut plans: Vec<ScoredPlan>) -> Vec<ScoredPlan> {
    plans.sort_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut groups: Vec<ScoredPlan> = Vec::new();
    'outer: for plan in plans {
        if plan.plan.legs.len() == 2 {
            let onward = plan_summary(&plan.plan.legs[1..]);
            for existing in &mut groups {
                if existing.plan.legs.len() == 2
                    && existing.hub_name.is_some()
                    && existing.hub_name == plan.hub_name
                    && plan_summary(&existing.plan.legs[1..]) == onward
                {
                    merge_plan(&mut existing.plan, &plan.plan);
                    continue 'outer;
                }
            }
        }
        groups.push(plan);
    }
    groups
}

fn stops_close_or_same_hub(
    graph: &StaticGraph,
    registry: &BbiHubRegistry,
    a: &str,
    b: &str,
) -> bool {
    if a == b || registry.same_major_hub(a, b).is_some() {
        return true;
    }
    match (graph.stop(a), graph.stop(b)) {
        (Some(sa), Some(sb)) => haversine_m(sa.lat, sa.lon, sb.lat, sb.lon) <= POOL_RADIUS_M,
        _ => false,
    }
}

fn merge_plan(base: &mut CommutePlan, extra: &CommutePlan) {
    for (leg, extra_leg) in base.legs.iter_mut().zip(extra.legs.iter()) {
        for opt in &extra_leg.options {
            if let Some(existing) = leg.options.iter_mut().find(|existing| {
                existing.route == opt.route && existing.direction == opt.direction
            }) {
                if opt.ride_mins_typical < existing.ride_mins_typical {
                    *existing = opt.clone();
                }
            } else {
                leg.options.push(opt.clone());
            }
        }
        leg.options.sort_by(|a, b| a.route.cmp(&b.route));
    }
    base.name = plan_summary(&base.legs);
    base.id = format!("pool_{}", base.name.replace([' ', '／', '➔'], "_"));
}

fn plan_summary(legs: &[Leg]) -> String {
    legs.iter()
        .map(|leg| {
            let mut routes = Vec::new();
            for opt in &leg.options {
                if !routes.iter().any(|route| route == &opt.route) {
                    routes.push(opt.route.clone());
                }
            }
            routes.join(" / ")
        })
        .collect::<Vec<_>>()
        .join(" ➔ ")
}

fn prune_through_routes(graph: &StaticGraph, dest_ids: &HashSet<String>, plan: &mut ScoredPlan) {
    let Some(first) = plan.plan.legs.first_mut() else {
        return;
    };
    first.options.retain(|opt| {
        let seq = graph.sequence(&opt.route, opt.direction, &opt.service_type);
        let Some(alight_seq) = seq
            .iter()
            .find(|row| row.stop_id == opt.alight_stop_id)
            .map(|row| row.seq)
        else {
            return true;
        };
        !seq.iter()
            .any(|row| row.seq > alight_seq && dest_ids.contains(&row.stop_id))
    });
    plan.plan.name = plan_summary(&plan.plan.legs);
}

fn trim_slow_options(plan: &mut ScoredPlan) {
    for leg in &mut plan.plan.legs {
        let Some(best) = leg.options.iter().map(|opt| opt.ride_mins_typical).min() else {
            continue;
        };
        leg.options
            .retain(|opt| opt.ride_mins_typical <= best.saturating_add(8));
    }
    plan.plan.name = plan_summary(&plan.plan.legs);
}

fn dedupe_street_feeders(mut plans: Vec<ScoredPlan>) -> Vec<ScoredPlan> {
    plans.sort_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for plan in plans {
        if matches!(plan.category, TransferCategory::StreetTransfer) {
            let feeder = plan
                .plan
                .legs
                .first()
                .and_then(|leg| leg.options.first())
                .map(|opt| opt.route.clone())
                .unwrap_or_default();
            if !seen.insert(feeder) {
                continue;
            }
        }
        out.push(plan);
    }
    out
}

fn dedupe_by_routes(mut plans: Vec<ScoredPlan>) -> Vec<ScoredPlan> {
    plans.sort_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for plan in plans {
        let key = plan_summary(&plan.plan.legs);
        if seen.insert(key) {
            out.push(plan);
        }
    }
    out
}

fn select_diverse(sorted: Vec<ScoredPlan>, limit: usize) -> Vec<DiscoveredPlanCandidate> {
    let fastest = sorted
        .first()
        .map(|plan| plan.estimated_total_mins)
        .unwrap_or(0);
    let mut picked: Vec<ScoredPlan> = Vec::new();
    let mut used = HashSet::new();

    let directs: Vec<usize> = sorted
        .iter()
        .enumerate()
        .filter(|(_, plan)| plan.plan.legs.len() == 1)
        .map(|(idx, _)| idx)
        .take(2)
        .collect();
    for idx in directs {
        take(&sorted, &mut picked, &mut used, idx);
    }

    let mut hubs_taken = HashSet::new();
    for (idx, plan) in sorted.iter().enumerate() {
        if hubs_taken.len() >= 2 || picked.len() >= limit {
            break;
        }
        if let TransferCategory::MajorBbiHub { hub_name } = &plan.category {
            if hubs_taken.insert(hub_name.clone()) {
                take(&sorted, &mut picked, &mut used, idx);
            }
        }
    }
    // If only one hub exists, still keep a second major-hub pattern when available.
    if hubs_taken.len() < 2 {
        for (idx, plan) in sorted.iter().enumerate() {
            if picked.iter().filter(|p| matches!(p.category, TransferCategory::MajorBbiHub { .. })).count() >= 2
            {
                break;
            }
            if matches!(plan.category, TransferCategory::MajorBbiHub { .. }) {
                take(&sorted, &mut picked, &mut used, idx);
            }
        }
    }

    let street = sorted.iter().enumerate().find(|(_, plan)| {
        matches!(plan.category, TransferCategory::StreetTransfer)
            && plan.estimated_total_mins <= fastest.saturating_add(ALT_SLACK_MINS)
    });
    if let Some((idx, _)) = street {
        take(&sorted, &mut picked, &mut used, idx);
    } else if let Some((idx, _)) = sorted.iter().enumerate().find(|(idx, plan)| {
        !used.contains(idx) && plan.estimated_total_mins <= fastest.saturating_add(ALT_SLACK_MINS)
    }) {
        take(&sorted, &mut picked, &mut used, idx);
    }

    for idx in 0..sorted.len() {
        if picked.len() >= limit {
            break;
        }
        let direct_count = picked.iter().filter(|plan| plan.plan.legs.len() == 1).count();
        if sorted[idx].plan.legs.len() == 1 && direct_count >= 2 && picked.len() + 1 < limit {
            // Leave room for a transfer alternative before adding a third direct.
            let has_unused_transfer = sorted.iter().enumerate().any(|(other, plan)| {
                !used.contains(&other) && plan.plan.legs.len() > 1
            });
            if has_unused_transfer {
                continue;
            }
        }
        take(&sorted, &mut picked, &mut used, idx);
    }

    picked.sort_by(|a, b| {
        a.score
            .partial_cmp(&b.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    picked.truncate(limit);

    let best_direct_mins = picked
        .iter()
        .filter(|plan| plan.plan.legs.len() == 1)
        .map(|plan| plan.estimated_total_mins)
        .min();

    picked
        .into_iter()
        .enumerate()
        .map(|(idx, plan)| {
            let summary = plan_summary(&plan.plan.legs);
            let badge = badge_text(&plan, best_direct_mins);
            DiscoveredPlanCandidate {
                plan: plan.plan,
                category: plan.category,
                badge_text: badge,
                summary_line: summary,
                estimated_total_mins: plan.estimated_total_mins,
                live_eta_preview: None,
                total_walk_meters: plan.total_walk_meters,
                is_recommended_default: idx < 3,
                score: plan.score,
            }
        })
        .collect()
}

fn take(sorted: &[ScoredPlan], picked: &mut Vec<ScoredPlan>, used: &mut HashSet<usize>, idx: usize) {
    if used.insert(idx) {
        picked.push(sorted[idx].clone());
    }
}

fn badge_text(plan: &ScoredPlan, best_direct_mins: Option<u16>) -> String {
    match &plan.category {
        TransferCategory::Direct => {
            if best_direct_mins == Some(plan.estimated_total_mins) {
                "直達最快".into()
            } else {
                "直達".into()
            }
        }
        TransferCategory::MajorBbiHub { hub_name } => format!("{hub_name} · 優惠"),
        TransferCategory::StreetTransfer => "非轉車站 · 留意車費".into(),
    }
}

fn index_boards(boards: &[MidBoard]) -> HashMap<(i32, i32), Vec<usize>> {
    let mut index: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (idx, board) in boards.iter().enumerate() {
        index
            .entry(cell(board.board_stop.lat, board.board_stop.lon))
            .or_default()
            .push(idx);
    }
    index
}

fn nearby_boards<'a>(
    index: &HashMap<(i32, i32), Vec<usize>>,
    boards: &'a [MidBoard],
    stop: &StopRecord,
) -> Vec<&'a MidBoard> {
    let (cx, cy) = cell(stop.lat, stop.lon);
    let mut out = Vec::new();
    for dx in -1..=1 {
        for dy in -1..=1 {
            if let Some(ids) = index.get(&(cx + dx, cy + dy)) {
                for idx in ids {
                    out.push(&boards[*idx]);
                }
            }
        }
    }
    out
}

fn cell(lat: f64, lon: f64) -> (i32, i32) {
    // 300 m cells: a 280 m neighbour is always inside the surrounding 3x3 window.
    let y = (lat * 111_000.0 / 300.0).floor() as i32;
    let x = (lon * 111_000.0 * lat.to_radians().cos() / 300.0).floor() as i32;
    (x, y)
}

#[derive(Clone)]
struct ScoredPlan {
    score: f32,
    estimated_total_mins: u16,
    total_walk_meters: u32,
    category: TransferCategory,
    #[allow(dead_code)]
    hub_name: Option<String>,
    plan: CommutePlan,
}

struct MidAlight {
    route: String,
    direction: Direction,
    service_type: String,
    board_stop_id: String,
    board_seq: u32,
    alight_stop: StopRecord,
    alight_seq: u32,
}

struct MidBoard {
    route: String,
    direction: Direction,
    service_type: String,
    board_stop: StopRecord,
    board_seq: u32,
    alight_stop_id: String,
    alight_seq: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StopRecord;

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

    fn rs(route: &str, seq: u32, stop_id: &str) -> RouteStopRecord {
        RouteStopRecord {
            operator: Operator::Kmb,
            route: route.into(),
            direction: Direction::Outbound,
            service_type: "1".into(),
            seq,
            stop_id: stop_id.into(),
        }
    }

    fn long_haul_graph() -> StaticGraph {
        StaticGraph::new(
            vec![
                stop("O1", "北區轉車站 - 北區站", 22.5817, 114.1774),
                stop("O2", "北區轉車站 - 北區總站", 22.5824, 114.1778),
                stop("M1", "大欖隧道轉車站 (A3)", 22.5006, 114.1142),
                stop("M2", "大欖隧道轉車站 (A5)", 22.5004, 114.1140),
                stop("S1", "青山公路", 22.5250, 114.0800),
                stop("S2", "青山公路", 22.5251, 114.0802),
                stop("D1", "西九站", 22.4170, 114.1970),
                stop("D2", "西九龍", 22.4172, 114.1975),
            ],
            vec![
                rs("11B", 1, "O1"),
                rs("11B", 2, "D2"),
                rs("11D", 1, "O2"),
                rs("11D", 2, "D1"),
                rs("18X", 1, "O1"),
                rs("18X", 2, "M1"),
                rs("12X", 1, "M2"),
                rs("12X", 2, "D1"),
                rs("76K", 1, "O1"),
                rs("76K", 2, "S1"),
                rs("52X", 1, "S2"),
                rs("52X", 2, "D2"),
            ],
        )
    }

    #[test]
    fn discovers_direct_and_transfer() {
        let graph = long_haul_graph();
        let plans = discover_plans(&graph, 22.5820, 114.1780, 22.4175, 114.1990);
        assert!(
            plans.iter().any(|plan| plan.legs.len() == 1
                && plan.legs[0]
                    .options
                    .iter()
                    .any(|opt| opt.route == "11B" || opt.route == "11D")),
            "expected pooled direct, got {:?}",
            plans.iter().map(|plan| &plan.name).collect::<Vec<_>>()
        );
        assert!(
            plans.iter().any(|plan| plan.legs.len() == 2
                && plan.legs[0].options.iter().any(|opt| opt.route == "18X")),
            "expected 18X transfer, got {:?}",
            plans.iter().map(|plan| &plan.name).collect::<Vec<_>>()
        );
    }

    #[test]
    fn long_haul_prefers_major_hub_but_keeps_street_transfer() {
        let graph = long_haul_graph();
        let found = discover_candidate_plans(&graph, 22.5820, 114.1780, 22.4175, 114.1990, 5);
        assert!(!found.is_empty());
        let hub = found.iter().position(|item| {
            matches!(item.category, TransferCategory::MajorBbiHub { .. })
        });
        let street = found.iter().position(|item| {
            matches!(item.category, TransferCategory::StreetTransfer)
        });
        let hub = hub.expect("major hub transfer");
        let street = street.expect("street transfer kept");
        assert!(
            found[hub].score < found[street].score,
            "hub {:?} should rank above street {:?}",
            found[hub].badge_text,
            found[street].badge_text
        );
        assert!(found[street].badge_text.contains("留意車費"));
        assert!(found[hub].badge_text.contains("優惠"));
    }

    #[test]
    fn corridor_pooling_merges_11d_and_11b() {
        let graph = long_haul_graph();
        let found = discover_candidate_plans(&graph, 22.5820, 114.1780, 22.4175, 114.1990, 5);
        let directs: Vec<_> = found
            .iter()
            .filter(|item| item.plan.legs.len() == 1)
            .collect();
        assert_eq!(directs.len(), 1, "11D and 11B should share one slot: {directs:?}");
        let routes: HashSet<_> = directs[0].plan.legs[0]
            .options
            .iter()
            .map(|opt| opt.route.as_str())
            .collect();
        assert!(routes.contains("11B") && routes.contains("11D"));
    }

    #[test]
    fn offline_search_returns_candidates_without_eta() {
        let graph = long_haul_graph();
        let found = discover_candidate_plans(&graph, 22.5820, 114.1780, 22.4175, 114.1990, 5);
        assert!(!found.is_empty());
        assert!(found.len() <= 5);
        assert!(found.iter().all(|item| item.live_eta_preview.is_none()));
        assert!(found.iter().any(|item| item.is_recommended_default));
    }
}
