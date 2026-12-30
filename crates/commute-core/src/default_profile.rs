use serde::Deserialize;

use crate::error::{CommuteError, Result};
use crate::geo::haversine_m;
use crate::model::{
    BusOption, CommutePlan, CommuteProfile, CrossingType, Direction, Leg, Operator, PlaceAnchor,
    TransferOverride,
};
use crate::router::discover_candidate_plans;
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
    let origin = source.destination.clone();
    let destination = source.origin.clone();
    let graph = store.load_graph()?;
    let candidates = discover_candidate_plans(
        &graph,
        origin.lat,
        origin.lon,
        destination.lat,
        destination.lon,
        5,
    );
    if candidates.is_empty() {
        return Err(CommuteError::NoUpcomingBus(
            "回程找不到可用的純巴士方案，未生成回程設定檔".into(),
        ));
    }

    let mut plans: Vec<CommutePlan> = candidates
        .iter()
        .filter(|candidate| candidate.is_recommended_default)
        .map(|candidate| candidate.plan.clone())
        .collect();
    if plans.is_empty() {
        plans = candidates.into_iter().map(|candidate| candidate.plan).collect();
    }

    Ok(CommuteProfile {
        id: new_id.to_string(),
        name: reverse_profile_name(source),
        origin,
        destination,
        deadline_hhmm: None,
        safety_buffer_mins: source.safety_buffer_mins,
        pinned_plans: plans,
        allow_auto_discover: source.allow_auto_discover,
    })
}

fn reverse_profile_name(source: &CommuteProfile) -> String {
    let origin = source.origin.label.trim();
    let destination = source.destination.label.trim();
    let auto = format!("{origin} to {destination}");
    let arrow = format!("{origin} ➔ {destination}");
    let name = source.name.trim();
    if name.is_empty() || name == auto || name == arrow {
        format!("{destination} to {origin}")
    } else if let Some(base) = name.strip_suffix("（回程）") {
        let base = base.trim();
        if base.is_empty() {
            format!("{destination} to {origin}")
        } else {
            base.to_string()
        }
    } else {
        format!("{name}（回程）")
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Direction, Operator, RouteStopRecord, StopRecord};

    fn place(id: &str, label: &str, lat: f64, lon: f64) -> PlaceAnchor {
        PlaceAnchor {
            id: id.into(),
            label: label.into(),
            lat,
            lon,
        }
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

    fn route_stop(route: &str, seq: u32, stop_id: &str) -> RouteStopRecord {
        RouteStopRecord {
            operator: Operator::Kmb,
            route: route.into(),
            direction: Direction::Outbound,
            service_type: "1".into(),
            seq,
            stop_id: stop_id.into(),
        }
    }

    fn seed_one_way(store: &Store) {
        store.insert_stop(&stop("N", "北區", 22.5817, 114.1774)).unwrap();
        store.insert_stop(&stop("S", "西九", 22.4170, 114.1970)).unwrap();
        store
            .insert_route("11B", Direction::Outbound, "1", "北區", "西九")
            .unwrap();
        store.insert_route_stop(&route_stop("11B", 1, "N")).unwrap();
        store.insert_route_stop(&route_stop("11B", 2, "S")).unwrap();
    }

    fn seed_return(store: &Store) {
        store
            .insert_route("296D", Direction::Outbound, "1", "西九", "北區")
            .unwrap();
        store.insert_route_stop(&route_stop("296D", 1, "S")).unwrap();
        store.insert_route_stop(&route_stop("296D", 2, "N")).unwrap();
    }

    fn outbound_profile() -> CommuteProfile {
        CommuteProfile {
            id: "work".into(),
            name: "北區 to 西九".into(),
            origin: place("o", "北區", 22.5820, 114.1780),
            destination: place("d", "西九", 22.4175, 114.1990),
            deadline_hhmm: None,
            safety_buffer_mins: 10,
            pinned_plans: vec![CommutePlan {
                id: "old".into(),
                name: "37X".into(),
                legs: vec![Leg {
                    walk_before_mins: 4,
                    options: vec![BusOption {
                        operator: Operator::Kmb,
                        route: "37X".into(),
                        direction: Direction::Inbound,
                        service_type: "1".into(),
                        board_stop_id: "N".into(),
                        alight_stop_id: "S".into(),
                        ride_mins_typical: 40,
                        ride_mins_p85: 50,
                        fallback_headway_mins: 15,
                    }],
                    transfer_override_key: None,
                }],
                walk_after_mins: 5,
                final_walk_note: None,
            }],
            allow_auto_discover: true,
        }
    }

    #[test]
    fn reverse_does_not_save_when_return_search_has_no_bus() {
        let store = Store::open_in_memory().unwrap();
        seed_one_way(&store);
        let err = reverse_profile(&store, &outbound_profile(), "homebound").unwrap_err();
        assert!(
            matches!(err, CommuteError::NoUpcomingBus(_)),
            "expected no-match refusal, got {err:?}"
        );
    }

    #[test]
    fn reverse_swaps_places_and_keeps_only_rediscovered_buses() {
        let store = Store::open_in_memory().unwrap();
        seed_one_way(&store);
        seed_return(&store);
        let source = outbound_profile();
        let reversed = reverse_profile(&store, &source, "homebound").unwrap();

        assert_eq!(reversed.origin.label, "西九");
        assert_eq!(reversed.destination.label, "北區");
        assert_eq!(reversed.name, "西九 to 北區");
        assert!(!reversed.pinned_plans.is_empty());
        let routes: Vec<_> = reversed
            .pinned_plans
            .iter()
            .flat_map(|plan| plan.legs.iter())
            .flat_map(|leg| leg.options.iter())
            .map(|opt| opt.route.as_str())
            .collect();
        assert!(routes.contains(&"296D"), "return search should keep 296D: {routes:?}");
        assert!(!routes.contains(&"37X"), "old one-way option must not be inverted: {routes:?}");
        assert!(!routes.contains(&"11B"), "outbound-only 11B is the wrong direction: {routes:?}");
    }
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
