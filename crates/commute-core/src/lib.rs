pub mod default_profile;
pub mod engine;
pub mod error;
pub mod geo;
pub mod guide;
pub mod hubs;
pub mod model;
pub mod provider;
pub mod router;
pub mod scorer;
pub mod store;
pub mod timeutil;

pub use engine::{
    collect_board_stop_ids, evaluate_plan, evaluate_plan_for_arrival, evaluate_profile,
    evaluate_profile_for_arrival, EvalInput,
};
pub use error::{CommuteError, Result};
pub use model::*;
pub use provider::kmb::KmbProvider;
pub use provider::{BusProvider, CitybusProvider};
pub use router::{discover_candidate_plans, discover_plans};
pub use store::{StaticGraph, Store, StoreGraph};

use chrono::{DateTime, FixedOffset};

use crate::timeutil::hk_offset;

/// High-level service used by CLI and FFI. Network stays outside the pure engine.
pub struct CommuteService {
    pub store: Store,
    pub kmb: KmbProvider,
}

impl CommuteService {
    pub fn open(db_path: &str) -> Result<Self> {
        Ok(Self {
            store: Store::open(db_path)?,
            kmb: KmbProvider::new()?,
        })
    }

    pub async fn sync_static_data_if_needed(&self) -> Result<bool> {
        self.store.sync_kmb_static(&self.kmb, false).await
    }

    pub async fn sync_static_data(&self, force: bool) -> Result<bool> {
        self.store.sync_kmb_static(&self.kmb, force).await
    }

    pub async fn evaluate_profile_at(
        &self,
        profile_id: &str,
        now: DateTime<FixedOffset>,
    ) -> Result<Vec<PlanEvaluation>> {
        let profile = self.store.load_profile(profile_id)?;
        self.evaluate_loaded_profile(&profile, now).await
    }

    pub async fn evaluate_loaded_profile(
        &self,
        profile: &CommuteProfile,
        now: DateTime<FixedOffset>,
    ) -> Result<Vec<PlanEvaluation>> {
        let stop_ids = collect_board_stop_ids(&profile.pinned_plans);
        let snapshot = self.kmb.fetch_stop_etas(&stop_ids).await?;
        let graph = self.store.load_graph()?;
        let view = StoreGraph {
            store: &self.store,
            graph,
        };
        evaluate_profile(
            profile,
            &EvalInput {
                now,
                snapshot: &snapshot,
                graph: &view,
            },
        )
    }

    /// Offline Top-N search, then overlay a live ETA preview when the network answers.
    pub async fn discover_top_candidates(
        &self,
        origin: &PlaceAnchor,
        dest: &PlaceAnchor,
        max_results: u8,
    ) -> Result<Vec<crate::model::DiscoveredPlanCandidate>> {
        let graph = self.store.load_graph()?;
        let mut candidates = discover_candidate_plans(
            &graph,
            origin.lat,
            origin.lon,
            dest.lat,
            dest.lon,
            max_results,
        );
        if candidates.is_empty() {
            return Ok(candidates);
        }
        let mut stop_ids = Vec::new();
        for candidate in &candidates {
            if let Some(option) = candidate.plan.legs.first().and_then(|leg| leg.options.first()) {
                stop_ids.push(option.board_stop_id.clone());
            }
        }
        stop_ids.sort();
        stop_ids.dedup();
        if let Ok(snapshot) = self.kmb.fetch_stop_etas(&stop_ids).await {
            let now = Self::now_hk();
            for candidate in &mut candidates {
                candidate.live_eta_preview = live_preview(&snapshot, candidate, now);
            }
        }
        Ok(candidates)
    }

    pub async fn discover_and_evaluate(
        &self,
        origin_lat: f64,
        origin_lon: f64,
        dest_lat: f64,
        dest_lon: f64,
        deadline_hhmm: Option<String>,
        now: DateTime<FixedOffset>,
    ) -> Result<Vec<PlanEvaluation>> {
        let graph = self.store.load_graph()?;
        let plans = discover_plans(&graph, origin_lat, origin_lon, dest_lat, dest_lon);
        if plans.is_empty() {
            return Err(CommuteError::NoUpcomingBus(
                "附近找不到可用的純巴士直達或一轉方案".into(),
            ));
        }
        let profile = CommuteProfile {
            id: "discover".into(),
            name: "即時搵路".into(),
            origin: PlaceAnchor {
                id: "origin".into(),
                label: "起點".into(),
                lat: origin_lat,
                lon: origin_lon,
            },
            destination: PlaceAnchor {
                id: "dest".into(),
                label: "終點".into(),
                lat: dest_lat,
                lon: dest_lon,
            },
            deadline_hhmm,
            safety_buffer_mins: 5,
            pinned_plans: plans,
            allow_auto_discover: true,
        };
        if let Some(deadline) = profile.deadline_hhmm.clone() {
            let stop_ids = collect_board_stop_ids(&profile.pinned_plans);
            let snapshot = self.kmb.fetch_stop_etas(&stop_ids).await?;
            let graph = self.store.load_graph()?;
            let view = StoreGraph {
                store: &self.store,
                graph,
            };
            return evaluate_profile_for_arrival(
                &profile,
                &EvalInput {
                    now,
                    snapshot: &snapshot,
                    graph: &view,
                },
                &deadline,
            );
        }
        self.evaluate_loaded_profile(&profile, now).await
    }

    pub fn now_hk() -> DateTime<FixedOffset> {
        chrono::Utc::now().with_timezone(&hk_offset())
    }
}

fn live_preview(
    snapshot: &crate::model::EtaSnapshot,
    candidate: &crate::model::DiscoveredPlanCandidate,
    now: DateTime<FixedOffset>,
) -> Option<String> {
    let leg = candidate.plan.legs.first()?;
    let mut best: Option<i64> = None;
    for option in &leg.options {
        for eta in snapshot.etas_for(
            &option.board_stop_id,
            &option.route,
            option.direction,
            &option.service_type,
        ) {
            let Some(when) = eta.eta else { continue };
            let mins = (when - now).num_minutes();
            if mins >= 0 && best.map(|current| mins < current).unwrap_or(true) {
                best = Some(mins);
            }
        }
    }
    best.map(|mins| {
        if mins <= 0 {
            "即將到站".into()
        } else {
            format!("{mins} 分鐘後有車")
        }
    })
}
