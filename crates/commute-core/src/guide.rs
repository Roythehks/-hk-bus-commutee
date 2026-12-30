use regex::Regex;
use std::sync::OnceLock;

use crate::geo::{bearing_deg, haversine_m, lateral_distance_m, signed_delta_deg, walk_mins_from_meters};
use crate::model::{
    AlightAndWalkGuide, BusOption, CrossingType, PlaceAnchor, RelativeDirection, TransferOverride,
};
use crate::store::GraphView;

pub fn parse_bay_code(name: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"(?x)
            (?:轉車站\s*)?\(([A-Za-z]?\d+[A-Za-z]?)\)
            |站位\s*([A-Za-z]?\d+[A-Za-z]?)
            |(?:^|[\s\-])([A-Z]\d{1,2})\s*$
            ",
        )
        .expect("bay regex")
    });
    let caps = re.captures(name)?;
    caps.get(1)
        .or_else(|| caps.get(2))
        .or_else(|| caps.get(3))
        .map(|m| m.as_str().to_ascii_uppercase())
}

pub fn classify_relative_direction(
    bus_heading_deg: f64,
    alight_lat: f64,
    alight_lon: f64,
    target_lat: f64,
    target_lon: f64,
) -> (RelativeDirection, CrossingType, f64, f64) {
    let distance = haversine_m(alight_lat, alight_lon, target_lat, target_lon);
    let target_bearing = bearing_deg(alight_lat, alight_lon, target_lat, target_lon);
    if distance <= 15.0 {
        return (
            RelativeDirection::SameStop,
            CrossingType::SameSide,
            target_bearing,
            distance,
        );
    }
    if distance > 150.0 {
        return (
            RelativeDirection::FollowMap,
            CrossingType::Unknown,
            target_bearing,
            distance,
        );
    }
    let delta = signed_delta_deg(bus_heading_deg, target_bearing);
    let abs_delta = delta.abs();
    if abs_delta <= 45.0 {
        return (
            RelativeDirection::WalkForward,
            CrossingType::SameSide,
            target_bearing,
            distance,
        );
    }
    if abs_delta >= 135.0 {
        return (
            RelativeDirection::WalkBackward,
            CrossingType::SameSide,
            target_bearing,
            distance,
        );
    }
    let lateral = lateral_distance_m(alight_lat, alight_lon, bus_heading_deg, target_lat, target_lon);
    if delta > 45.0 && delta < 135.0 && lateral > 12.0 {
        return (
            RelativeDirection::CrossRoad,
            CrossingType::RoadCrossing,
            target_bearing,
            distance,
        );
    }
    (
        RelativeDirection::TurnLeft,
        CrossingType::SameSide,
        target_bearing,
        distance,
    )
}

pub struct GuideRequest<'a> {
    pub option: &'a BusOption,
    pub destination: &'a PlaceAnchor,
    pub next_board_stop_id: Option<&'a str>,
    pub is_last_leg: bool,
    pub final_walk_note: Option<&'a str>,
}

pub fn build_alight_guide(graph: &dyn GraphView, req: GuideRequest<'_>) -> AlightAndWalkGuide {
    let alight = graph.stop(&req.option.alight_stop_id);
    let prev = graph.prev_stop(
        &req.option.route,
        req.option.direction,
        &req.option.service_type,
        &req.option.alight_stop_id,
    );

    let (alight_name, alight_lat, alight_lon, alight_bay) = match &alight {
        Some(s) => (
            s.name_tc.clone(),
            s.lat,
            s.lon,
            s.bay_code.clone().or_else(|| parse_bay_code(&s.name_tc)),
        ),
        None => (
            req.option.alight_stop_id.clone(),
            req.destination.lat,
            req.destination.lon,
            None,
        ),
    };

    let (target_label, target_lat, target_lon, target_bay, target_stop_id) =
        if let Some(next_id) = req.next_board_stop_id {
            match graph.stop(next_id) {
                Some(s) => (
                    s.name_tc.clone(),
                    s.lat,
                    s.lon,
                    s.bay_code.clone().or_else(|| parse_bay_code(&s.name_tc)),
                    Some(s.stop_id),
                ),
                None => (
                    next_id.to_string(),
                    req.destination.lat,
                    req.destination.lon,
                    None,
                    Some(next_id.to_string()),
                ),
            }
        } else {
            (
                req.destination.label.clone(),
                req.destination.lat,
                req.destination.lon,
                None,
                None,
            )
        };

    let bus_heading = match &prev {
        Some(p) => bearing_deg(p.lat, p.lon, alight_lat, alight_lon),
        None => bearing_deg(alight_lat, alight_lon, target_lat, target_lon),
    };

    let (mut relative, mut crossing, target_bearing, distance) = classify_relative_direction(
        bus_heading,
        alight_lat,
        alight_lon,
        target_lat,
        target_lon,
    );
    let mut walk_mins = walk_mins_from_meters(distance);
    let mut headline = default_headline(relative, distance, &target_label, target_bay.as_deref());
    let mut landmark = req.final_walk_note.map(str::to_string);

    if let Some(to_id) = target_stop_id.as_deref() {
        if let Some(ov) = graph.transfer_override(&req.option.alight_stop_id, to_id) {
            apply_override(
                &ov,
                &mut crossing,
                &mut walk_mins,
                &mut headline,
                &mut landmark,
                &mut relative,
            );
        }
    }

    let prev_name = prev.as_ref().map(|s| s.name_tc.clone());
    let steps = build_steps(
        prev_name.as_deref(),
        &alight_name,
        alight_bay.as_deref(),
        relative,
        distance,
        &target_label,
        target_bay.as_deref(),
        landmark.as_deref(),
        req.is_last_leg,
    );

    AlightAndWalkGuide {
        prev_stop_name: prev_name,
        alight_stop_name: alight_name,
        alight_bay_code: alight_bay,
        target_label,
        target_bay_code: target_bay,
        alight_lat,
        alight_lon,
        target_lat,
        target_lon,
        target_bearing_deg: target_bearing,
        distance_meters: distance.round() as u32,
        estimated_walk_mins: walk_mins,
        relative_direction: relative,
        crossing_type: crossing,
        headline,
        step_instructions: steps,
        landmark_note: landmark,
    }
}

fn apply_override(
    ov: &TransferOverride,
    crossing: &mut CrossingType,
    walk_mins: &mut u16,
    headline: &mut String,
    landmark: &mut Option<String>,
    relative: &mut RelativeDirection,
) {
    *crossing = ov.crossing_type;
    *walk_mins = ov.walk_mins;
    if let Some(h) = &ov.headline_override {
        *headline = h.clone();
    }
    *landmark = Some(ov.landmark_note.clone());
    *relative = match ov.crossing_type {
        CrossingType::SameSide => {
            if *relative == RelativeDirection::CrossRoad {
                RelativeDirection::WalkForward
            } else {
                *relative
            }
        }
        CrossingType::RoadCrossing | CrossingType::FootbridgeOrSubway => RelativeDirection::CrossRoad,
        CrossingType::Unknown => *relative,
    };
}

fn default_headline(
    relative: RelativeDirection,
    distance: f64,
    target_label: &str,
    target_bay: Option<&str>,
) -> String {
    let meters = distance.round() as u32;
    let bay = target_bay
        .map(|b| format!("【{b} 月台】"))
        .unwrap_or_default();
    match relative {
        RelativeDirection::SameStop => "原站等車，無需移動".into(),
        RelativeDirection::WalkForward => {
            format!("落車後沿車頭方向向前行約 {meters} 米至【{target_label}】{bay}")
        }
        RelativeDirection::WalkBackward => {
            format!("落車後轉身向車尾方向行約 {meters} 米至【{target_label}】{bay}")
        }
        RelativeDirection::TurnLeft => {
            format!("落車後向行人路左側內進約 {meters} 米至【{target_label}】{bay}")
        }
        RelativeDirection::CrossRoad => {
            format!("落車後需往車身右側過對面馬路，請使用行人過路處／天橋／隧道，前往【{target_label}】{bay}")
        }
        RelativeDirection::FollowMap => {
            format!("距離較遠（約 {meters} 米），請跟隨步行地圖指引前往【{target_label}】")
        }
    }
}

fn build_steps(
    prev_stop_name: Option<&str>,
    alight_stop_name: &str,
    alight_bay: Option<&str>,
    relative: RelativeDirection,
    distance: f64,
    target_label: &str,
    target_bay: Option<&str>,
    landmark: Option<&str>,
    is_last_leg: bool,
) -> Vec<String> {
    let mut steps = Vec::new();
    if let Some(prev) = prev_stop_name {
        steps.push(format!("留意上一站：【{prev}】，過站後準備按鐘"));
    }
    let alight_bay_txt = alight_bay
        .map(|b| format!(" ({b})"))
        .unwrap_or_default();
    steps.push(format!("於【{alight_stop_name}{alight_bay_txt}】落車"));

    let meters = distance.round() as u32;
    let target_bay_txt = target_bay
        .map(|b| format!("【{b} 月台】"))
        .unwrap_or_else(|| format!("【{target_label}】"));
    let walk_line = match relative {
        RelativeDirection::SameStop => "原站等車，無需移動".into(),
        RelativeDirection::WalkForward => format!(
            "落車後同側沿車頭方向前行約 {meters} 米至{target_bay_txt}（毋須過馬路）"
        ),
        RelativeDirection::WalkBackward => {
            format!("落車後轉身向車尾方向行約 {meters} 米至{target_bay_txt}")
        }
        RelativeDirection::TurnLeft => {
            format!("落車後向行人路左側內進約 {meters} 米至{target_bay_txt}（毋須過馬路）")
        }
        RelativeDirection::CrossRoad => format!(
            "落車後往車身右側過對面馬路，請使用行人過路處／天橋／隧道，前往{target_bay_txt}"
        ),
        RelativeDirection::FollowMap => {
            if is_last_leg {
                format!("落車後請跟隨步行地圖前往【{target_label}】，約 {meters} 米")
            } else {
                format!("轉乘距離較遠（約 {meters} 米），請跟隨步行地圖指引前往{target_bay_txt}")
            }
        }
    };
    steps.push(walk_line);
    if let Some(note) = landmark {
        steps.push(format!("備忘：{note}"));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Operator, StopRecord};
    use crate::store::StaticGraph;

    #[test]
    fn parse_bay_codes() {
        assert_eq!(parse_bay_code("大欖隧道轉車站 (A2)").as_deref(), Some("A2"));
        assert_eq!(parse_bay_code("轉車站 (A5)").as_deref(), Some("A5"));
        assert_eq!(parse_bay_code("站位 C3").as_deref(), Some("C3"));
        assert_eq!(parse_bay_code("太古廣場 (A1)").as_deref(), Some("A1"));
        assert_eq!(parse_bay_code("北區東站轉車站 - 北區東站(C1)").as_deref(), Some("C1"));
        assert_eq!(parse_bay_code("海旁街"), None);
    }

    // Bus heading north: prev stop south of alight stop.
    const ALIGHT_LAT: f64 = 22.42000;
    const ALIGHT_LON: f64 = 114.06400;

    fn offset(lat: f64, lon: f64, north_m: f64, east_m: f64) -> (f64, f64) {
        let d_lat = north_m / 111_000.0;
        let d_lon = east_m / (111_000.0 * lat.to_radians().cos());
        (lat + d_lat, lon + d_lon)
    }

    #[test]
    fn relative_direction_same_stop() {
        let (tlat, tlon) = offset(ALIGHT_LAT, ALIGHT_LON, 5.0, 0.0);
        let (dir, _, _, d) =
            classify_relative_direction(0.0, ALIGHT_LAT, ALIGHT_LON, tlat, tlon);
        assert_eq!(dir, RelativeDirection::SameStop);
        assert!(d <= 15.0);
    }

    #[test]
    fn relative_direction_walk_forward() {
        let (tlat, tlon) = offset(ALIGHT_LAT, ALIGHT_LON, 45.0, 0.0);
        let (dir, cross, _, _) =
            classify_relative_direction(0.0, ALIGHT_LAT, ALIGHT_LON, tlat, tlon);
        assert_eq!(dir, RelativeDirection::WalkForward);
        assert_eq!(cross, CrossingType::SameSide);
    }

    #[test]
    fn relative_direction_walk_backward() {
        let (tlat, tlon) = offset(ALIGHT_LAT, ALIGHT_LON, -45.0, 0.0);
        let (dir, _, _, _) =
            classify_relative_direction(0.0, ALIGHT_LAT, ALIGHT_LON, tlat, tlon);
        assert_eq!(dir, RelativeDirection::WalkBackward);
    }

    #[test]
    fn relative_direction_turn_left_hong_kong_kerb() {
        // heading north, target west = left = pavement side
        let (tlat, tlon) = offset(ALIGHT_LAT, ALIGHT_LON, 0.0, -40.0);
        let (dir, cross, _, _) =
            classify_relative_direction(0.0, ALIGHT_LAT, ALIGHT_LON, tlat, tlon);
        assert_eq!(dir, RelativeDirection::TurnLeft);
        assert_eq!(cross, CrossingType::SameSide);
    }

    #[test]
    fn relative_direction_cross_road_right_side() {
        // heading north, target east = right = carriageway, lateral > 12m
        let (tlat, tlon) = offset(ALIGHT_LAT, ALIGHT_LON, 0.0, 40.0);
        let (dir, cross, _, _) =
            classify_relative_direction(0.0, ALIGHT_LAT, ALIGHT_LON, tlat, tlon);
        assert_eq!(dir, RelativeDirection::CrossRoad);
        assert_eq!(cross, CrossingType::RoadCrossing);
    }

    #[test]
    fn relative_direction_follow_map() {
        let (tlat, tlon) = offset(ALIGHT_LAT, ALIGHT_LON, 200.0, 0.0);
        let (dir, _, _, d) =
            classify_relative_direction(0.0, ALIGHT_LAT, ALIGHT_LON, tlat, tlon);
        assert_eq!(dir, RelativeDirection::FollowMap);
        assert!(d > 150.0);
    }

    #[test]
    fn guide_includes_prev_stop_and_override() {
        let stops = vec![
            StopRecord {
                operator: Operator::Kmb,
                stop_id: "PREV".into(),
                name_tc: "園景閣".into(),
                name_en: "PREV".into(),
                lat: 22.4190,
                lon: 114.0640,
                bay_code: None,
            },
            StopRecord {
                operator: Operator::Kmb,
                stop_id: "ALIGHT".into(),
                name_tc: "大欖隧道轉車站 (A2)".into(),
                name_en: "ALIGHT".into(),
                lat: ALIGHT_LAT,
                lon: ALIGHT_LON,
                bay_code: Some("A2".into()),
            },
            StopRecord {
                operator: Operator::Kmb,
                stop_id: "BOARD".into(),
                name_tc: "大欖隧道轉車站 (A5)".into(),
                name_en: "BOARD".into(),
                lat: ALIGHT_LAT + 0.0003,
                lon: ALIGHT_LON,
                bay_code: Some("A5".into()),
            },
        ];
        let graph = StaticGraph::new(
            stops,
            vec![
                crate::model::RouteStopRecord {
                    operator: Operator::Kmb,
                    route: "18X".into(),
                    direction: crate::model::Direction::Outbound,
                    service_type: "1".into(),
                    seq: 14,
                    stop_id: "PREV".into(),
                },
                crate::model::RouteStopRecord {
                    operator: Operator::Kmb,
                    route: "18X".into(),
                    direction: crate::model::Direction::Outbound,
                    service_type: "1".into(),
                    seq: 15,
                    stop_id: "ALIGHT".into(),
                },
            ],
        );
        let option = BusOption {
            operator: Operator::Kmb,
            route: "18X".into(),
            direction: crate::model::Direction::Outbound,
            service_type: "1".into(),
            board_stop_id: "BOARD0".into(),
            alight_stop_id: "ALIGHT".into(),
            ride_mins_typical: 30,
            ride_mins_p85: 40,
            fallback_headway_mins: 12,
        };
        let dest = PlaceAnchor {
            id: "office".into(),
            label: "公司".into(),
            lat: 22.319,
            lon: 114.172,
        };
        let guide = build_alight_guide(
            &graph,
            GuideRequest {
                option: &option,
                destination: &dest,
                next_board_stop_id: Some("BOARD"),
                is_last_leg: false,
                final_walk_note: None,
            },
        );
        assert_eq!(guide.prev_stop_name.as_deref(), Some("園景閣"));
        assert_eq!(guide.alight_bay_code.as_deref(), Some("A2"));
        assert_eq!(guide.target_bay_code.as_deref(), Some("A5"));
        assert!(!guide.step_instructions.is_empty());
    }
}
