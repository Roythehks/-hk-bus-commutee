use serde::Deserialize;

use crate::error::{CommuteError, Result};
use crate::geo::haversine_m;
use crate::model::{
    BusOption, CommutePlan, CommuteProfile, CrossingType, Direction, Leg, Operator, PlaceAnchor,
    TransferOverride,
};
use crate::store::Store;

#[derive(Debug, Deserialize)]
pub struct DefaultProfileTemplate {
    pub id: String,
    pub name: String,
    pub origin: PlaceAnchor,
    pub destination: PlaceAnchor,
    pub deadline_hhmm: Option<String>,
    pub safety_buffer_mins: u16,
    pub allow_auto_discover: bool,
    pub walk_after_mins: u16,
    pub final_walk_note: Option<String>,
    pub plans: Vec<TemplatePlan>,
}

#[derive(Debug, Deserialize)]
pub struct TemplatePlan {
    pub id: String,
    pub name: String,
    pub legs: Vec<TemplateLeg>,
}

#[derive(Debug, Deserialize)]
pub struct TemplateLeg {
    pub walk_before_mins: u16,
    pub hub_name: Option<String>,
    pub routes: Vec<TemplateRoute>,
}

#[derive(Debug, Deserialize)]
pub struct TemplateRoute {
    pub route: String,
    pub direction: Direction,
    pub service_type: String,
    pub ride_mins_typical: u16,
    pub ride_mins_p85: u16,
    pub fallback_headway_mins: u16,
}

#[derive(Debug, Clone)]
pub struct ResolvedStopChoice {
    pub route: String,
    pub direction: Direction,
    pub board_stop_id: String,
    pub board_name: String,
    pub alight_stop_id: String,
    pub alight_name: String,
}

pub fn resolve_default_profile(
    store: &Store,
    template: &DefaultProfileTemplate,
) -> Result<(CommuteProfile, Vec<ResolvedStopChoice>)> {
    let mut choices = Vec::new();
    let mut plans = Vec::new();

    for plan_t in &template.plans {
        let mut legs = Vec::new();
        for (leg_idx, leg_t) in plan_t.legs.iter().enumerate() {
            let is_first = leg_idx == 0;
            let is_last = leg_idx + 1 == plan_t.legs.len();
            let mut options = Vec::new();
            for route_t in &leg_t.routes {
                let seq = store.route_stops(
                    Operator::Kmb,
                    &route_t.route,
                    route_t.direction,
                    &route_t.service_type,
                )?;
                if seq.is_empty() {
                    return Err(CommuteError::Data(format!(
                        "本地資料庫找不到路線 {} {:?} 服務類型 {}，請先執行 sync",
                        route_t.route, route_t.direction, route_t.service_type
                    )));
                }

                let board = if is_first {
                    pick_closest_stop(store, &seq, template.origin.lat, template.origin.lon, None)?
                } else {
                    pick_hub_stop(
                        store,
                        &seq,
                        leg_t.hub_name.as_deref().unwrap_or("轉車站"),
                        true,
                    )?
                };

                let alight = if is_last {
                    pick_closest_stop(
                        store,
                        &seq,
                        template.destination.lat,
                        template.destination.lon,
                        Some(board.seq),
                    )?
                } else {
                    pick_hub_stop(
                        store,
                        &seq,
                        leg_t.hub_name.as_deref().unwrap_or("轉車站"),
                        false,
                    )?
                };

                if board.seq >= alight.seq {
                    return Err(CommuteError::Data(format!(
                        "路線 {} 上車站序 {} 未能早於落車站序 {}",
                        route_t.route, board.seq, alight.seq
                    )));
                }

                let board_stop = store
                    .get_stop(Operator::Kmb, &board.stop_id)?
                    .ok_or_else(|| CommuteError::Data("missing board stop".into()))?;
                let alight_stop = store
                    .get_stop(Operator::Kmb, &alight.stop_id)?
                    .ok_or_else(|| CommuteError::Data("missing alight stop".into()))?;

                choices.push(ResolvedStopChoice {
                    route: route_t.route.clone(),
                    direction: route_t.direction,
                    board_stop_id: board_stop.stop_id.clone(),
                    board_name: board_stop.name_tc.clone(),
                    alight_stop_id: alight_stop.stop_id.clone(),
                    alight_name: alight_stop.name_tc.clone(),
                });

                options.push(BusOption {
                    operator: Operator::Kmb,
                    route: route_t.route.clone(),
                    direction: route_t.direction,
                    service_type: route_t.service_type.clone(),
                    board_stop_id: board_stop.stop_id,
                    alight_stop_id: alight_stop.stop_id,
                    ride_mins_typical: route_t.ride_mins_typical,
                    ride_mins_p85: route_t.ride_mins_p85,
                    fallback_headway_mins: route_t.fallback_headway_mins,
                });
            }
            legs.push(Leg {
                walk_before_mins: leg_t.walk_before_mins,
                options,
                transfer_override_key: None,
            });
        }
        plans.push(CommutePlan {
            id: plan_t.id.clone(),
            name: plan_t.name.clone(),
            legs,
            walk_after_mins: template.walk_after_mins,
            final_walk_note: template.final_walk_note.clone(),
        });
    }

    Ok((
        CommuteProfile {
            id: template.id.clone(),
            name: template.name.clone(),
            origin: template.origin.clone(),
            destination: template.destination.clone(),
            deadline_hhmm: template.deadline_hhmm.clone(),
            safety_buffer_mins: template.safety_buffer_mins,
            pinned_plans: plans,
            allow_auto_discover: template.allow_auto_discover,
        },
        choices,
    ))
}

struct SeqStop {
    seq: u32,
    stop_id: String,
}

fn pick_closest_stop(
    store: &Store,
    seq: &[crate::model::RouteStopRecord],
    lat: f64,
    lon: f64,
    after_seq: Option<u32>,
) -> Result<SeqStop> {
    let mut best: Option<(f64, SeqStop)> = None;
    for row in seq {
        if let Some(min_seq) = after_seq {
            if row.seq <= min_seq {
                continue;
            }
        }
        let stop = store
            .get_stop(Operator::Kmb, &row.stop_id)?
            .ok_or_else(|| CommuteError::Data(format!("stop {} missing", row.stop_id)))?;
        let d = haversine_m(lat, lon, stop.lat, stop.lon);
        if best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
            best = Some((
                d,
                SeqStop {
                    seq: row.seq,
                    stop_id: row.stop_id.clone(),
                },
            ));
        }
    }
    best.map(|(_, s)| s)
        .ok_or_else(|| CommuteError::Data("路線上找不到合適車站".into()))
}

fn pick_hub_stop(
    store: &Store,
    seq: &[crate::model::RouteStopRecord],
    hub_name: &str,
    prefer_first: bool,
) -> Result<SeqStop> {
    let mut matches = Vec::new();
    for row in seq {
        let stop = store
            .get_stop(Operator::Kmb, &row.stop_id)?
            .ok_or_else(|| CommuteError::Data(format!("stop {} missing", row.stop_id)))?;
        if stop.name_tc.contains(hub_name) {
            matches.push(SeqStop {
                seq: row.seq,
                stop_id: row.stop_id.clone(),
            });
        }
    }
    if matches.is_empty() {
        return Err(CommuteError::Data(format!(
            "路線上找不到轉乘樞紐「{hub_name}」"
        )));
    }
    if prefer_first {
        Ok(matches.into_iter().min_by_key(|s| s.seq).unwrap())
    } else {
        // Alight at the first hub stop in travel order (southbound Tai Lam arrival).
        Ok(matches.into_iter().min_by_key(|s| s.seq).unwrap())
    }
}

pub fn reverse_profile(store: &Store, source: &CommuteProfile, new_id: &str) -> Result<CommuteProfile> {
    let mut plans = Vec::new();
    for plan in &source.pinned_plans {
        let mut legs = Vec::new();
        for leg in plan.legs.iter().rev() {
            let mut options = Vec::new();
            for opt in &leg.options {
                let rev_dir = opt.direction.reverse();
                let seq = store.route_stops(opt.operator, &opt.route, rev_dir, &opt.service_type)?;
                if seq.is_empty() {
                    return Err(CommuteError::Data(format!(
                        "反向路線 {} {:?} 不存在，無法自動反轉",
                        opt.route, rev_dir
                    )));
                }
                let orig_alight = store
                    .get_stop(opt.operator, &opt.alight_stop_id)?
                    .ok_or_else(|| CommuteError::Data("missing alight".into()))?;
                let orig_board = store
                    .get_stop(opt.operator, &opt.board_stop_id)?
                    .ok_or_else(|| CommuteError::Data("missing board".into()))?;
                let new_board = pick_closest_stop(store, &seq, orig_alight.lat, orig_alight.lon, None)?;
                let new_alight = pick_closest_stop(
                    store,
                    &seq,
                    orig_board.lat,
                    orig_board.lon,
                    Some(new_board.seq),
                )?;
                options.push(BusOption {
                    operator: opt.operator,
                    route: opt.route.clone(),
                    direction: rev_dir,
                    service_type: opt.service_type.clone(),
                    board_stop_id: new_board.stop_id,
                    alight_stop_id: new_alight.stop_id,
                    ride_mins_typical: opt.ride_mins_typical,
                    ride_mins_p85: opt.ride_mins_p85,
                    fallback_headway_mins: opt.fallback_headway_mins,
                });
            }
            legs.push(Leg {
                walk_before_mins: if legs.is_empty() {
                    plan.walk_after_mins
                } else {
                    leg.walk_before_mins
                },
                options,
                transfer_override_key: None,
            });
        }
        plans.push(CommutePlan {
            id: format!("{}_rev", plan.id),
            name: format!("{}（回程）", plan.name),
            legs,
            walk_after_mins: plan.legs.first().map(|l| l.walk_before_mins).unwrap_or(5),
            final_walk_note: None,
        });
    }

    Ok(CommuteProfile {
        id: new_id.to_string(),
        name: format!("{}（回程）", source.name),
        origin: source.destination.clone(),
        destination: source.origin.clone(),
        deadline_hhmm: None,
        safety_buffer_mins: source.safety_buffer_mins,
        pinned_plans: plans,
        allow_auto_discover: source.allow_auto_discover,
    })
}

#[derive(Debug, Deserialize)]
pub struct HubGuideFile {
    pub pairs: Vec<HubGuidePair>,
}

#[derive(Debug, Deserialize)]
pub struct HubGuidePair {
    pub hub_name: String,
    pub from_route: String,
    pub from_direction: Direction,
    pub to_route: String,
    pub to_direction: Direction,
    pub crossing_type: CrossingType,
    pub walk_mins: u16,
    pub headline_override: Option<String>,
    pub landmark_note: String,
}

pub fn install_hub_guides(store: &Store, file: &HubGuideFile) -> Result<usize> {
    let mut n = 0;
    for pair in &file.pairs {
        let from_seq = store.route_stops(Operator::Kmb, &pair.from_route, pair.from_direction, "1")?;
        let to_seq = store.route_stops(Operator::Kmb, &pair.to_route, pair.to_direction, "1")?;
        let from = pick_hub_stop(store, &from_seq, &pair.hub_name, false)?;
        let to = pick_hub_stop(store, &to_seq, &pair.hub_name, true)?;
        store.upsert_transfer_override(&TransferOverride {
            from_stop_id: from.stop_id,
            to_stop_id: to.stop_id,
            crossing_type: pair.crossing_type,
            walk_mins: pair.walk_mins,
            headline_override: pair.headline_override.clone(),
            landmark_note: pair.landmark_note.clone(),
        })?;
        n += 1;
    }
    Ok(n)
}
