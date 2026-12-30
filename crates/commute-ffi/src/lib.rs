uniffi::setup_scaffolding!();

use std::sync::Mutex;

use commute_core::model::{
    ArrivalStatus as CoreArrivalStatus, BusOption as CoreBusOption, CommutePlan as CoreCommutePlan,
    CommuteProfile as CoreCommuteProfile, CrossingType as CoreCrossingType,
    Direction as CoreDirection, DiscoveredPlanCandidate as CoreCandidate, Leg as CoreLeg,
    Operator as CoreOperator, PlaceAnchor as CorePlaceAnchor, PlanEvaluation as CorePlanEvaluation,
    RelativeDirection as CoreRelativeDirection, RouteSummary as CoreRouteSummary,
    StopWithDistance as CoreStopWithDistance, TransferCategory as CoreTransferCategory,
    WaitConfidence as CoreWaitConfidence,
};
use commute_core::{CommuteService, Store};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CommuteError {
    #[error("network: {0}")]
    Network(String),
    #[error("no upcoming bus: {0}")]
    NoUpcomingBus(String),
    #[error("data: {0}")]
    Data(String),
    #[error("store: {0}")]
    Store(String),
    #[error("profile: {0}")]
    Profile(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}

impl From<commute_core::CommuteError> for CommuteError {
    fn from(value: commute_core::CommuteError) -> Self {
        match value {
            commute_core::CommuteError::Network(s) => Self::Network(s),
            commute_core::CommuteError::NoUpcomingBus(s) => Self::NoUpcomingBus(s),
            commute_core::CommuteError::Data(s) => Self::Data(s),
            commute_core::CommuteError::Store(s) => Self::Store(s),
            commute_core::CommuteError::Profile(s) => Self::Profile(s),
            commute_core::CommuteError::InvalidArgument(s) => Self::InvalidArgument(s),
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Operator {
    Kmb,
    Citybus,
}

impl From<Operator> for CoreOperator {
    fn from(value: Operator) -> Self {
        match value {
            Operator::Kmb => CoreOperator::Kmb,
            Operator::Citybus => CoreOperator::Citybus,
        }
    }
}

impl From<CoreOperator> for Operator {
    fn from(value: CoreOperator) -> Self {
        match value {
            CoreOperator::Kmb => Operator::Kmb,
            CoreOperator::Citybus => Operator::Citybus,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Direction {
    Outbound,
    Inbound,
}

impl From<Direction> for CoreDirection {
    fn from(value: Direction) -> Self {
        match value {
            Direction::Outbound => CoreDirection::Outbound,
            Direction::Inbound => CoreDirection::Inbound,
        }
    }
}

impl From<CoreDirection> for Direction {
    fn from(value: CoreDirection) -> Self {
        match value {
            CoreDirection::Outbound => Direction::Outbound,
            CoreDirection::Inbound => Direction::Inbound,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum TransferCategory {
    Direct,
    MajorBbiHub { hub_name: String },
    StreetTransfer,
}

impl From<CoreTransferCategory> for TransferCategory {
    fn from(value: CoreTransferCategory) -> Self {
        match value {
            CoreTransferCategory::Direct => TransferCategory::Direct,
            CoreTransferCategory::MajorBbiHub { hub_name } => {
                TransferCategory::MajorBbiHub { hub_name }
            }
            CoreTransferCategory::StreetTransfer => TransferCategory::StreetTransfer,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PlaceAnchor {
    pub id: String,
    pub label: String,
    pub lat: f64,
    pub lon: f64,
}

impl From<PlaceAnchor> for CorePlaceAnchor {
    fn from(value: PlaceAnchor) -> Self {
        CorePlaceAnchor {
            id: value.id,
            label: value.label,
            lat: value.lat,
            lon: value.lon,
        }
    }
}

impl From<CorePlaceAnchor> for PlaceAnchor {
    fn from(value: CorePlaceAnchor) -> Self {
        PlaceAnchor {
            id: value.id,
            label: value.label,
            lat: value.lat,
            lon: value.lon,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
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

impl From<BusOption> for CoreBusOption {
    fn from(value: BusOption) -> Self {
        CoreBusOption {
            operator: value.operator.into(),
            route: value.route,
            direction: value.direction.into(),
            service_type: value.service_type,
            board_stop_id: value.board_stop_id,
            alight_stop_id: value.alight_stop_id,
            ride_mins_typical: value.ride_mins_typical,
            ride_mins_p85: value.ride_mins_p85,
            fallback_headway_mins: value.fallback_headway_mins,
        }
    }
}

impl From<CoreBusOption> for BusOption {
    fn from(value: CoreBusOption) -> Self {
        BusOption {
            operator: value.operator.into(),
            route: value.route,
            direction: value.direction.into(),
            service_type: value.service_type,
            board_stop_id: value.board_stop_id,
            alight_stop_id: value.alight_stop_id,
            ride_mins_typical: value.ride_mins_typical,
            ride_mins_p85: value.ride_mins_p85,
            fallback_headway_mins: value.fallback_headway_mins,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Leg {
    pub walk_before_mins: u16,
    pub options: Vec<BusOption>,
    pub transfer_override_key: Option<String>,
}

impl From<Leg> for CoreLeg {
    fn from(value: Leg) -> Self {
        CoreLeg {
            walk_before_mins: value.walk_before_mins,
            options: value.options.into_iter().map(Into::into).collect(),
            transfer_override_key: value.transfer_override_key,
        }
    }
}

impl From<CoreLeg> for Leg {
    fn from(value: CoreLeg) -> Self {
        Leg {
            walk_before_mins: value.walk_before_mins,
            options: value.options.into_iter().map(Into::into).collect(),
            transfer_override_key: value.transfer_override_key,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CommutePlan {
    pub id: String,
    pub name: String,
    pub legs: Vec<Leg>,
    pub walk_after_mins: u16,
    pub final_walk_note: Option<String>,
}

impl From<CommutePlan> for CoreCommutePlan {
    fn from(value: CommutePlan) -> Self {
        CoreCommutePlan {
            id: value.id,
            name: value.name,
            legs: value.legs.into_iter().map(Into::into).collect(),
            walk_after_mins: value.walk_after_mins,
            final_walk_note: value.final_walk_note,
        }
    }
}

impl From<CoreCommutePlan> for CommutePlan {
    fn from(value: CoreCommutePlan) -> Self {
        CommutePlan {
            id: value.id,
            name: value.name,
            legs: value.legs.into_iter().map(Into::into).collect(),
            walk_after_mins: value.walk_after_mins,
            final_walk_note: value.final_walk_note,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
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

impl From<CommuteProfile> for CoreCommuteProfile {
    fn from(value: CommuteProfile) -> Self {
        CoreCommuteProfile {
            id: value.id,
            name: value.name,
            origin: value.origin.into(),
            destination: value.destination.into(),
            deadline_hhmm: value.deadline_hhmm,
            safety_buffer_mins: value.safety_buffer_mins,
            pinned_plans: value.pinned_plans.into_iter().map(Into::into).collect(),
            allow_auto_discover: value.allow_auto_discover,
        }
    }
}

impl From<CoreCommuteProfile> for CommuteProfile {
    fn from(value: CoreCommuteProfile) -> Self {
        CommuteProfile {
            id: value.id,
            name: value.name,
            origin: value.origin.into(),
            destination: value.destination.into(),
            deadline_hhmm: value.deadline_hhmm,
            safety_buffer_mins: value.safety_buffer_mins,
            pinned_plans: value.pinned_plans.into_iter().map(Into::into).collect(),
            allow_auto_discover: value.allow_auto_discover,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiscoveredPlanCandidate {
    pub plan: CommutePlan,
    pub category: TransferCategory,
    pub badge_text: String,
    pub summary_line: String,
    pub estimated_total_mins: u16,
    pub live_eta_preview: Option<String>,
    pub total_walk_meters: u32,
    pub is_recommended_default: bool,
}

impl From<CoreCandidate> for DiscoveredPlanCandidate {
    fn from(value: CoreCandidate) -> Self {
        DiscoveredPlanCandidate {
            plan: value.plan.into(),
            category: value.category.into(),
            badge_text: value.badge_text,
            summary_line: value.summary_line,
            estimated_total_mins: value.estimated_total_mins,
            live_eta_preview: value.live_eta_preview,
            total_walk_meters: value.total_walk_meters,
            is_recommended_default: value.is_recommended_default,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct RouteSummary {
    pub operator: Operator,
    pub route: String,
    pub direction: Direction,
    pub service_type: String,
    pub origin_tc: String,
    pub dest_tc: String,
}

impl From<CoreRouteSummary> for RouteSummary {
    fn from(value: CoreRouteSummary) -> Self {
        RouteSummary {
            operator: value.operator.into(),
            route: value.route,
            direction: value.direction.into(),
            service_type: value.service_type,
            origin_tc: value.origin_tc,
            dest_tc: value.dest_tc,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct StopWithDistance {
    pub seq: u32,
    pub stop_id: String,
    pub name_tc: String,
    pub bay_code: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub distance_meters: Option<u32>,
}

impl From<CoreStopWithDistance> for StopWithDistance {
    fn from(value: CoreStopWithDistance) -> Self {
        StopWithDistance {
            seq: value.seq,
            stop_id: value.stop_id,
            name_tc: value.name_tc,
            bay_code: value.bay_code,
            lat: value.lat,
            lon: value.lon,
            distance_meters: value.distance_meters,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum CrossingType {
    SameSide,
    RoadCrossing,
    FootbridgeOrSubway,
    Unknown,
}

impl From<CrossingType> for CoreCrossingType {
    fn from(value: CrossingType) -> Self {
        match value {
            CrossingType::SameSide => CoreCrossingType::SameSide,
            CrossingType::RoadCrossing => CoreCrossingType::RoadCrossing,
            CrossingType::FootbridgeOrSubway => CoreCrossingType::FootbridgeOrSubway,
            CrossingType::Unknown => CoreCrossingType::Unknown,
        }
    }
}

impl From<CoreCrossingType> for CrossingType {
    fn from(value: CoreCrossingType) -> Self {
        match value {
            CoreCrossingType::SameSide => CrossingType::SameSide,
            CoreCrossingType::RoadCrossing => CrossingType::RoadCrossing,
            CoreCrossingType::FootbridgeOrSubway => CrossingType::FootbridgeOrSubway,
            CoreCrossingType::Unknown => CrossingType::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum RelativeDirection {
    SameStop,
    WalkForward,
    WalkBackward,
    TurnLeft,
    CrossRoad,
    FollowMap,
}

impl From<CoreRelativeDirection> for RelativeDirection {
    fn from(value: CoreRelativeDirection) -> Self {
        match value {
            CoreRelativeDirection::SameStop => RelativeDirection::SameStop,
            CoreRelativeDirection::WalkForward => RelativeDirection::WalkForward,
            CoreRelativeDirection::WalkBackward => RelativeDirection::WalkBackward,
            CoreRelativeDirection::TurnLeft => RelativeDirection::TurnLeft,
            CoreRelativeDirection::CrossRoad => RelativeDirection::CrossRoad,
            CoreRelativeDirection::FollowMap => RelativeDirection::FollowMap,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum ArrivalStatus {
    Safe,
    Tight,
    Late,
}

impl From<CoreArrivalStatus> for ArrivalStatus {
    fn from(value: CoreArrivalStatus) -> Self {
        match value {
            CoreArrivalStatus::Safe => ArrivalStatus::Safe,
            CoreArrivalStatus::Tight => ArrivalStatus::Tight,
            CoreArrivalStatus::Late => ArrivalStatus::Late,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum WaitConfidence {
    LiveGps,
    ScheduledOnly,
    Projected,
}

impl From<CoreWaitConfidence> for WaitConfidence {
    fn from(value: CoreWaitConfidence) -> Self {
        match value {
            CoreWaitConfidence::LiveGps => WaitConfidence::LiveGps,
            CoreWaitConfidence::ScheduledOnly => WaitConfidence::ScheduledOnly,
            CoreWaitConfidence::Projected => WaitConfidence::Projected,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct EvaluatedLeg {
    pub chosen_route: String,
    pub pool_routes: Vec<String>,
    pub board_stop_name: String,
    pub board_bay_code: Option<String>,
    pub boarding_time_iso: String,
    pub wait_mins_typical: u16,
    pub wait_mins_p85: u16,
    pub ride_mins_typical: u16,
    pub ride_mins_p85: u16,
    pub confidence: WaitConfidence,
    pub served: bool,
    pub alight_guide: AlightAndWalkGuide,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PlanEvaluation {
    pub plan_id: String,
    pub plan_name: String,
    pub is_direct: bool,
    pub legs: Vec<EvaluatedLeg>,
    pub transfer_wait_mins_typical: Option<u16>,
    pub transfer_wait_mins_p85: Option<u16>,
    pub eta_typical_iso: String,
    pub eta_p85_iso: String,
    pub margin_mins_typical: Option<i32>,
    pub margin_mins_p85: Option<i32>,
    pub status: ArrivalStatus,
    pub score: f32,
    pub warnings: Vec<String>,
}

fn map_eval(eval: CorePlanEvaluation) -> PlanEvaluation {
    PlanEvaluation {
        plan_id: eval.plan_id,
        plan_name: eval.plan_name,
        is_direct: eval.is_direct,
        legs: eval
            .legs
            .into_iter()
            .map(|leg| EvaluatedLeg {
                chosen_route: leg.chosen_route,
                pool_routes: leg.pool_routes,
                board_stop_name: leg.board_stop_name,
                board_bay_code: leg.board_bay_code,
                boarding_time_iso: leg.boarding_time.to_rfc3339(),
                wait_mins_typical: leg.wait_mins_typical,
                wait_mins_p85: leg.wait_mins_p85,
                ride_mins_typical: leg.ride_mins_typical,
                ride_mins_p85: leg.ride_mins_p85,
                confidence: leg.confidence.into(),
                served: leg.served,
                alight_guide: AlightAndWalkGuide {
                    prev_stop_name: leg.alight_guide.prev_stop_name,
                    alight_stop_name: leg.alight_guide.alight_stop_name,
                    alight_bay_code: leg.alight_guide.alight_bay_code,
                    target_label: leg.alight_guide.target_label,
                    target_bay_code: leg.alight_guide.target_bay_code,
                    alight_lat: leg.alight_guide.alight_lat,
                    alight_lon: leg.alight_guide.alight_lon,
                    target_lat: leg.alight_guide.target_lat,
                    target_lon: leg.alight_guide.target_lon,
                    target_bearing_deg: leg.alight_guide.target_bearing_deg,
                    distance_meters: leg.alight_guide.distance_meters,
                    estimated_walk_mins: leg.alight_guide.estimated_walk_mins,
                    relative_direction: leg.alight_guide.relative_direction.into(),
                    crossing_type: leg.alight_guide.crossing_type.into(),
                    headline: leg.alight_guide.headline,
                    step_instructions: leg.alight_guide.step_instructions,
                    landmark_note: leg.alight_guide.landmark_note,
                },
            })
            .collect(),
        transfer_wait_mins_typical: eval.transfer_wait_mins_typical,
        transfer_wait_mins_p85: eval.transfer_wait_mins_p85,
        eta_typical_iso: eval.eta_typical.to_rfc3339(),
        eta_p85_iso: eval.eta_p85.to_rfc3339(),
        margin_mins_typical: eval.margin_mins_typical,
        margin_mins_p85: eval.margin_mins_p85,
        status: eval.status.into(),
        score: eval.score,
        warnings: eval.warnings,
    }
}

#[derive(uniffi::Object)]
pub struct CommuteEngine {
    inner: CommuteService,
    db_path: Mutex<String>,
}

#[uniffi::export]
impl CommuteEngine {
    #[uniffi::constructor]
    pub fn init(db_path: String) -> Result<Self, CommuteError> {
        let inner = CommuteService::open(&db_path)?;
        Ok(Self {
            inner,
            db_path: Mutex::new(db_path),
        })
    }

    pub fn db_path(&self) -> String {
        self.db_path.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl CommuteEngine {
    pub async fn sync_static_data_if_needed(&self) -> Result<bool, CommuteError> {
        Ok(self.inner.sync_static_data_if_needed().await?)
    }

    pub async fn sync_static_data(&self, force: bool) -> Result<bool, CommuteError> {
        Ok(self.inner.sync_static_data(force).await?)
    }

    pub async fn evaluate_profile(
        &self,
        profile_id: String,
    ) -> Result<Vec<PlanEvaluation>, CommuteError> {
        let now = CommuteService::now_hk();
        let evals = self.inner.evaluate_profile_at(&profile_id, now).await?;
        Ok(evals.into_iter().map(map_eval).collect())
    }

    pub async fn discover_top_candidates(
        &self,
        origin: PlaceAnchor,
        dest: PlaceAnchor,
        max_results: u8,
    ) -> Result<Vec<DiscoveredPlanCandidate>, CommuteError> {
        let found = self
            .inner
            .discover_top_candidates(&origin.into(), &dest.into(), max_results)
            .await?;
        Ok(found.into_iter().map(Into::into).collect())
    }

    pub async fn discover_and_evaluate(
        &self,
        origin_lat: f64,
        origin_lon: f64,
        dest_lat: f64,
        dest_lon: f64,
        deadline_hhmm: Option<String>,
    ) -> Result<Vec<PlanEvaluation>, CommuteError> {
        let now = CommuteService::now_hk();
        let evals = self
            .inner
            .discover_and_evaluate(
                origin_lat,
                origin_lon,
                dest_lat,
                dest_lon,
                deadline_hhmm,
                now,
            )
            .await?;
        Ok(evals.into_iter().map(map_eval).collect())
    }
}

#[uniffi::export]
impl CommuteEngine {
    pub fn save_transfer_override(
        &self,
        from_stop_id: String,
        to_stop_id: String,
        crossing: CrossingType,
        walk_mins: u16,
        landmark_note: String,
    ) -> Result<(), CommuteError> {
        self.inner
            .store
            .upsert_transfer_override(&commute_core::TransferOverride {
                from_stop_id,
                to_stop_id,
                crossing_type: crossing.into(),
                walk_mins,
                headline_override: None,
                landmark_note,
            })?;
        Ok(())
    }

    pub fn stop_count(&self) -> Result<u32, CommuteError> {
        Ok(self.inner.store.stop_count()? as u32)
    }

    pub fn list_profiles(&self) -> Result<Vec<CommuteProfile>, CommuteError> {
        Ok(self
            .inner
            .store
            .list_loaded_profiles()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn save_profile(&self, profile: CommuteProfile) -> Result<(), CommuteError> {
        self.inner.store.save_profile(&profile.into())?;
        Ok(())
    }

    pub fn delete_profile(&self, profile_id: String) -> Result<(), CommuteError> {
        self.inner.store.delete_profile(&profile_id)?;
        Ok(())
    }

    pub fn search_routes(&self, query: String, limit: u32) -> Result<Vec<RouteSummary>, CommuteError> {
        Ok(self
            .inner
            .store
            .search_routes(&query, limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn get_route_stops(
        &self,
        operator: Operator,
        route: String,
        direction: Direction,
        service_type: String,
        near_lat: Option<f64>,
        near_lon: Option<f64>,
    ) -> Result<Vec<StopWithDistance>, CommuteError> {
        Ok(self
            .inner
            .store
            .get_route_stops_with_proximity(
                operator.into(),
                &route,
                direction.into(),
                &service_type,
                near_lat,
                near_lon,
            )?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn list_profile_ids(&self) -> Result<Vec<String>, CommuteError> {
        Ok(self
            .inner
            .store
            .list_profiles()?
            .into_iter()
            .map(|(id, _, _)| id)
            .collect())
    }

    pub fn init_default_profile(
        &self,
        template_json: String,
        guides_json: String,
    ) -> Result<(), CommuteError> {
        let template: commute_core::default_profile::DefaultProfileTemplate =
            serde_json::from_str(&template_json).map_err(|e| {
                CommuteError::Data(format!("invalid default profile template: {e}"))
            })?;
        let (profile, _) =
            commute_core::default_profile::resolve_default_profile(&self.inner.store, &template)
                .map_err(CommuteError::from)?;
        self.inner.store.save_profile(&profile)?;
        if !guides_json.trim().is_empty() {
            let guides: commute_core::default_profile::HubGuideFile =
                serde_json::from_str(&guides_json).map_err(|e| {
                    CommuteError::Data(format!("invalid transfer hub guides: {e}"))
                })?;
            commute_core::default_profile::install_hub_guides(&self.inner.store, &guides)?;
        }
        Ok(())
    }

    pub fn reverse_profile(&self, id: String, new_id: String) -> Result<(), CommuteError> {
        let source = self.inner.store.load_profile(&id)?;
        let reversed =
            commute_core::default_profile::reverse_profile(&self.inner.store, &source, &new_id)?;
        self.inner.store.save_profile(&reversed)?;
        Ok(())
    }

    pub fn record_actual_ride(
        &self,
        operator: Operator,
        route: String,
        board_stop_id: String,
        alight_stop_id: String,
        actual_mins: u16,
    ) -> Result<(), CommuteError> {
        let now = CommuteService::now_hk();
        self.inner.store.record_actual_ride(
            operator.into(),
            &route,
            &board_stop_id,
            &alight_stop_id,
            actual_mins,
            now,
            actual_mins,
            actual_mins.saturating_add(8),
        )?;
        Ok(())
    }
}

// Keep Store linked for documentation of the App Group SQLite path contract.
#[allow(dead_code)]
fn _store_type_check(store: &Store) -> usize {
    store.stop_count().unwrap_or(0) as usize
}
