pub mod kmb;

use async_trait::async_trait;

use crate::error::Result;
use crate::model::{EtaSnapshot, Operator, RouteRecord, RouteStopRecord, StopRecord};

/// Operator-agnostic bus data access. Phase 1 implements KMB/LWB; Citybus can plug in later.
#[async_trait]
pub trait BusProvider: Send + Sync {
    fn operator(&self) -> Operator;

    async fn fetch_routes(&self) -> Result<Vec<RouteRecord>>;
    async fn fetch_stops(&self) -> Result<Vec<StopRecord>>;
    async fn fetch_route_stops(&self) -> Result<Vec<RouteStopRecord>>;
    async fn fetch_stop_etas(&self, stop_ids: &[String]) -> Result<EtaSnapshot>;
}

/// Placeholder so a future Citybus client can sit behind the same trait.
pub struct CitybusProvider;

#[async_trait]
impl BusProvider for CitybusProvider {
    fn operator(&self) -> Operator {
        Operator::Citybus
    }

    async fn fetch_routes(&self) -> Result<Vec<RouteRecord>> {
        Err(crate::error::CommuteError::Data(
            "CitybusProvider is reserved for a later phase".into(),
        ))
    }

    async fn fetch_stops(&self) -> Result<Vec<StopRecord>> {
        Err(crate::error::CommuteError::Data(
            "CitybusProvider is reserved for a later phase".into(),
        ))
    }

    async fn fetch_route_stops(&self) -> Result<Vec<RouteStopRecord>> {
        Err(crate::error::CommuteError::Data(
            "CitybusProvider is reserved for a later phase".into(),
        ))
    }

    async fn fetch_stop_etas(&self, _stop_ids: &[String]) -> Result<EtaSnapshot> {
        Err(crate::error::CommuteError::Data(
            "CitybusProvider is reserved for a later phase".into(),
        ))
    }
}
