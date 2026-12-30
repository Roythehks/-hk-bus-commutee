use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Operator {
    Kmb,
    Citybus,
}

impl Operator {
    pub fn as_str(self) -> &'static str {
        match self {
            Operator::Kmb => "KMB",
            Operator::Citybus => "CTB",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "KMB" | "kmb" | "LWB" => Some(Operator::Kmb),
            "CTB" | "Citybus" | "citybus" => Some(Operator::Citybus),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Outbound, // "O"
    Inbound,  // "I"
}

impl Direction {
    pub fn as_bound(self) -> &'static str {
        match self {
            Direction::Outbound => "O",
            Direction::Inbound => "I",
        }
    }

    pub fn as_url(self) -> &'static str {
        match self {
            Direction::Outbound => "outbound",
            Direction::Inbound => "inbound",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "O" | "outbound" | "Outbound" => Some(Direction::Outbound),
            "I" | "inbound" | "Inbound" => Some(Direction::Inbound),
            _ => None,
        }
    }

    pub fn reverse(self) -> Self {
        match self {
            Direction::Outbound => Direction::Inbound,
            Direction::Inbound => Direction::Outbound,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaceAnchor {
    pub id: String,
    pub label: String,
    pub lat: f64,
    pub lon: f64,
}

/// Generic commute profile: switching routes means switching profiles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommuteProfile {
    pub id: String,
    pub name: String,
    pub origin: PlaceAnchor,
    pub destination: PlaceAnchor,
    pub deadline_hhmm: Option<String>,
    pub safety_buffer_mins: u16,
    pub pinned_plans: Vec<CommutePlan>,
    pub allow_auto_discover: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommutePlan {
    pub id: String,
    pub name: String,
    pub legs: Vec<Leg>,
    pub walk_after_mins: u16,
    pub final_walk_note: Option<String>,
}

/// One ride segment. Multiple `BusOption`s can be pooled (e.g. 11D+11B).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Leg {
    pub walk_before_mins: u16,
    pub options: Vec<BusOption>,
    pub transfer_override_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BusOption {
    pub operator: Operator,
    pub route: String,
    pub direction: Direction,
    pub service_type: String,
    pub board_stop_id: String,
    pub alight_stop_id: String,
    pub ride_mins_typical: u16,
    pub ride_mins_p85: u16,
    pub fallback_headway_mins: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelativeDirection {
    SameStop,
    WalkForward,
    WalkBackward,
    TurnLeft,
    CrossRoad,
    FollowMap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrossingType {
    SameSide,
    RoadCrossing,
    FootbridgeOrSubway,
    Unknown,
}

impl CrossingType {
    pub fn as_str(self) -> &'static str {
        match self {
            CrossingType::SameSide => "SameSide",
            CrossingType::RoadCrossing => "RoadCrossing",
            CrossingType::FootbridgeOrSubway => "FootbridgeOrSubway",
            CrossingType::Unknown => "Unknown",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "SameSide" => CrossingType::SameSide,
            "RoadCrossing" => CrossingType::RoadCrossing,
            "FootbridgeOrSubway" => CrossingType::FootbridgeOrSubway,
            _ => CrossingType::Unknown,
        }
    }
}

/// Alighting / transfer / final-walk guidance. Primary user-facing output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlightAndWalkGuide {
    pub prev_stop_name: Option<String>,
    pub alight_stop_name: String,
    pub alight_bay_code: Option<String>,
    pub target_label: String,
    pub target_bay_code: Option<String>,
    pub alight_lat: f64,
    pub alight_lon: f64,
    pub target_lat: f64,
    pub target_lon: f64,
    pub target_bearing_deg: f64,
    pub distance_meters: u32,
    pub estimated_walk_mins: u16,
    pub relative_direction: RelativeDirection,
    pub crossing_type: CrossingType,
    pub headline: String,
    pub step_instructions: Vec<String>,
    pub landmark_note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ArrivalStatus {
    Safe = 0,
    Tight = 1,
    Late = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitConfidence {
    LiveGps,
    ScheduledOnly,
    Projected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluatedLeg {
    pub chosen_route: String,
    pub pool_routes: Vec<String>,
    pub board_stop_name: String,
    pub board_bay_code: Option<String>,
    pub boarding_time: DateTime<FixedOffset>,
    pub wait_mins_typical: u16,
    pub wait_mins_p85: u16,
    pub ride_mins_typical: u16,
    pub ride_mins_p85: u16,
    pub confidence: WaitConfidence,
    pub served: bool,
    pub alight_guide: AlightAndWalkGuide,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanEvaluation {
    pub plan_id: String,
    pub plan_name: String,
    pub is_direct: bool,
    pub legs: Vec<EvaluatedLeg>,
    pub transfer_wait_mins_typical: Option<u16>,
    pub transfer_wait_mins_p85: Option<u16>,
    pub eta_typical: DateTime<FixedOffset>,
    pub eta_p85: DateTime<FixedOffset>,
    pub margin_mins_typical: Option<i32>,
    pub margin_mins_p85: Option<i32>,
    pub status: ArrivalStatus,
    pub score: f32,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StopRecord {
    pub operator: Operator,
    pub stop_id: String,
    pub name_tc: String,
    pub name_en: String,
    pub lat: f64,
    pub lon: f64,
    pub bay_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteStopRecord {
    pub operator: Operator,
    pub route: String,
    pub direction: Direction,
    pub service_type: String,
    pub seq: u32,
    pub stop_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteRecord {
    pub route: String,
    pub direction: Direction,
    pub service_type: String,
    pub orig_tc: String,
    pub dest_tc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EtaRecord {
    pub operator: Operator,
    pub route: String,
    pub direction: Direction,
    pub service_type: String,
    pub seq: u32,
    pub stop_id: String,
    pub dest_tc: String,
    pub eta_seq: u8,
    pub eta: Option<DateTime<FixedOffset>>,
    pub is_scheduled_only: bool,
    pub remark_tc: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EtaSnapshot {
    pub by_stop: std::collections::HashMap<String, Vec<EtaRecord>>,
}

impl EtaSnapshot {
    pub fn etas_for(
        &self,
        stop_id: &str,
        route: &str,
        direction: Direction,
        service_type: &str,
    ) -> Vec<&EtaRecord> {
        let mut rows: Vec<&EtaRecord> = self
            .by_stop
            .get(stop_id)
            .into_iter()
            .flatten()
            .filter(|e| {
                e.route == route && e.direction == direction && e.service_type == service_type
            })
            .collect();
        rows.sort_by_key(|e| e.eta_seq);
        rows
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferOverride {
    pub from_stop_id: String,
    pub to_stop_id: String,
    pub crossing_type: CrossingType,
    pub walk_mins: u16,
    pub headline_override: Option<String>,
    pub landmark_note: String,
}

/// How a one-transfer plan changes buses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferCategory {
    Direct,
    MajorBbiHub { hub_name: String },
    StreetTransfer,
}

/// Offline candidate returned by Top 5 discovery. `plan` can be pinned as-is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredPlanCandidate {
    pub plan: CommutePlan,
    pub category: TransferCategory,
    pub badge_text: String,
    pub summary_line: String,
    pub estimated_total_mins: u16,
    pub live_eta_preview: Option<String>,
    pub total_walk_meters: u32,
    pub is_recommended_default: bool,
    pub score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteSummary {
    pub operator: Operator,
    pub route: String,
    pub direction: Direction,
    pub service_type: String,
    pub origin_tc: String,
    pub dest_tc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StopWithDistance {
    pub seq: u32,
    pub stop_id: String,
    pub name_tc: String,
    pub bay_code: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub distance_meters: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommuteProfileSummary {
    pub id: String,
    pub name: String,
    pub origin_label: String,
    pub destination_label: String,
    pub deadline_hhmm: Option<String>,
    pub plan_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentStats {
    pub typical_mins: f64,
    pub p85_mins: f64,
    pub sample_count: i64,
}

#[derive(Debug, Clone)]
pub struct RideTimes {
    pub typical: u16,
    pub p85: u16,
}
