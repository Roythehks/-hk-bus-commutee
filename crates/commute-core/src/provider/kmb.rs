use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use super::BusProvider;
use crate::error::{CommuteError, Result};
use crate::guide::parse_bay_code;
use crate::model::{
    Direction, EtaRecord, EtaSnapshot, Operator, RouteRecord, RouteStopRecord, StopRecord,
};
use crate::timeutil::parse_eta;

const BASE: &str = "https://data.etabus.gov.hk";
const ETA_CONCURRENCY: usize = 8;

#[derive(Clone)]
pub struct KmbProvider {
    client: reqwest::Client,
}

impl KmbProvider {
    pub fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .timeout(Duration::from_secs(30))
            .user_agent("hk-bus-commute/0.1")
            .build()?;
        Ok(Self { client })
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T> {
        let url = format!("{BASE}{path}");
        let mut last_err = None;
        for attempt in 0..5 {
            if attempt > 0 {
                let wait_ms = 400u64 * (1 << (attempt - 1));
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
            let response = match self.client.get(&url).send().await {
                Ok(r) => r,
                Err(e) => {
                    last_err = Some(CommuteError::Network(e.to_string()));
                    continue;
                }
            };
            let status = response.status();
            if status.as_u16() == 403 || status.as_u16() == 429 || status.is_server_error() {
                let body = response.text().await.unwrap_or_default();
                last_err = Some(CommuteError::Network(format!(
                    "KMB {path} HTTP {status}: {}",
                    body.chars().take(180).collect::<String>()
                )));
                continue;
            }
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                return Err(CommuteError::Network(format!(
                    "KMB {path} HTTP {status}: {body}"
                )));
            }
            return Ok(response.json::<T>().await?);
        }
        Err(last_err.unwrap_or_else(|| CommuteError::Network(format!("KMB {path} failed"))))
    }
}

impl Default for KmbProvider {
    fn default() -> Self {
        Self::new().expect("reqwest rustls client")
    }
}

#[async_trait]
impl BusProvider for KmbProvider {
    fn operator(&self) -> Operator {
        Operator::Kmb
    }

    async fn fetch_routes(&self) -> Result<Vec<RouteRecord>> {
        let payload: KmbEnvelope<KmbRouteRow> = self.get_json("/v1/transport/kmb/route/").await?;
        payload
            .data
            .into_iter()
            .map(|row| {
                let direction = Direction::parse(&row.bound).ok_or_else(|| {
                    CommuteError::Data(format!("unknown bound {}", row.bound))
                })?;
                Ok(RouteRecord {
                    route: row.route,
                    direction,
                    service_type: stringify_service_type(&row.service_type),
                    orig_tc: row.orig_tc,
                    dest_tc: row.dest_tc,
                })
            })
            .collect()
    }

    async fn fetch_stops(&self) -> Result<Vec<StopRecord>> {
        let payload: KmbEnvelope<KmbStopRow> = self.get_json("/v1/transport/kmb/stop").await?;
        Ok(payload
            .data
            .into_iter()
            .map(|row| {
                let bay_code = parse_bay_code(&row.name_tc);
                StopRecord {
                    operator: Operator::Kmb,
                    stop_id: row.stop,
                    name_tc: row.name_tc,
                    name_en: row.name_en,
                    lat: row.lat,
                    lon: row.long,
                    bay_code,
                }
            })
            .collect())
    }

    async fn fetch_route_stops(&self) -> Result<Vec<RouteStopRecord>> {
        match self.get_json::<KmbEnvelope<KmbRouteStopRow>>("/v1/transport/kmb/route-stop").await {
            Ok(payload) => Self::map_route_stops(payload.data),
            Err(_) => self.fetch_route_stops_per_route().await,
        }
    }

    async fn fetch_stop_etas(&self, stop_ids: &[String]) -> Result<EtaSnapshot> {
        let unique: Vec<String> = stop_ids
            .iter()
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let semaphore = Arc::new(Semaphore::new(ETA_CONCURRENCY));
        let mut tasks = Vec::new();
        for stop_id in unique {
            let provider = self.clone();
            let semaphore = semaphore.clone();
            tasks.push(tokio::spawn(async move {
                let _permit = semaphore.acquire_owned().await.map_err(|e| {
                    CommuteError::Network(format!("eta semaphore closed: {e}"))
                })?;
                provider.fetch_one_stop_eta(&stop_id).await
            }));
        }

        let mut by_stop = HashMap::new();
        for task in tasks {
            let (stop_id, records) = task
                .await
                .map_err(|e| CommuteError::Network(format!("eta task join: {e}")))??;
            by_stop.insert(stop_id, records);
        }
        Ok(EtaSnapshot { by_stop })
    }
}

impl KmbProvider {
    fn map_route_stops(rows: Vec<KmbRouteStopRow>) -> Result<Vec<RouteStopRecord>> {
        rows.into_iter()
            .map(|row| {
                let direction = Direction::parse(&row.bound).ok_or_else(|| {
                    CommuteError::Data(format!("unknown bound {}", row.bound))
                })?;
                Ok(RouteStopRecord {
                    operator: Operator::Kmb,
                    route: row.route,
                    direction,
                    service_type: stringify_service_type(&row.service_type),
                    seq: row.seq,
                    stop_id: row.stop,
                })
            })
            .collect()
    }

    async fn fetch_route_stops_per_route(&self) -> Result<Vec<RouteStopRecord>> {
        let routes = self.fetch_routes().await?;
        let semaphore = Arc::new(Semaphore::new(6));
        let mut tasks = Vec::new();
        for route in routes {
            let provider = self.clone();
            let semaphore = semaphore.clone();
            tasks.push(tokio::spawn(async move {
                let _permit = semaphore.acquire_owned().await.map_err(|e| {
                    CommuteError::Network(format!("route-stop semaphore closed: {e}"))
                })?;
                let path = format!(
                    "/v1/transport/kmb/route-stop/{}/{}/{}",
                    route.route,
                    route.direction.as_url(),
                    route.service_type
                );
                let payload: KmbEnvelope<KmbRouteStopRow> = provider.get_json(&path).await?;
                KmbProvider::map_route_stops(payload.data)
            }));
        }
        let mut all = Vec::new();
        for task in tasks {
            let chunk = task
                .await
                .map_err(|e| CommuteError::Network(format!("route-stop task join: {e}")))??;
            all.extend(chunk);
        }
        if all.is_empty() {
            return Err(CommuteError::Network(
                "KMB route-stop fallback returned no rows".into(),
            ));
        }
        Ok(all)
    }

    async fn fetch_one_stop_eta(&self, stop_id: &str) -> Result<(String, Vec<EtaRecord>)> {
        let path = format!("/v1/transport/kmb/stop-eta/{stop_id}");
        let payload: KmbEnvelope<KmbEtaRow> = self.get_json(&path).await?;
        let mut records = Vec::new();
        for row in payload.data {
            let direction = Direction::parse(&row.dir).ok_or_else(|| {
                CommuteError::Data(format!("unknown dir {}", row.dir))
            })?;
            let scheduled = is_scheduled_only(row.rmk_tc.as_deref(), row.rmk_en.as_deref());
            let eta = match row.eta {
                Some(raw) if !raw.is_empty() => Some(parse_eta(&raw)?),
                _ => None,
            };
            records.push(EtaRecord {
                operator: Operator::Kmb,
                route: row.route,
                direction,
                service_type: stringify_service_type(&row.service_type),
                seq: row.seq,
                stop_id: stop_id.to_string(),
                dest_tc: row.dest_tc.unwrap_or_default(),
                eta_seq: row.eta_seq,
                eta,
                is_scheduled_only: scheduled,
                remark_tc: row.rmk_tc.unwrap_or_default(),
            });
        }
        Ok((stop_id.to_string(), records))
    }
}

pub fn is_scheduled_only(rmk_tc: Option<&str>, rmk_en: Option<&str>) -> bool {
    let tc = rmk_tc.unwrap_or("");
    let en = rmk_en.unwrap_or("");
    tc.contains("原定班次") || en.to_ascii_lowercase().contains("scheduled")
}

fn stringify_service_type(value: &ServiceType) -> String {
    match value {
        ServiceType::Num(n) => n.to_string(),
        ServiceType::Text(s) => s.clone(),
    }
}

#[derive(Debug, Deserialize)]
struct KmbEnvelope<T> {
    data: Vec<T>,
}

#[derive(Debug, Deserialize)]
struct KmbRouteRow {
    route: String,
    bound: String,
    service_type: ServiceType,
    orig_tc: String,
    dest_tc: String,
}

#[derive(Debug, Deserialize)]
struct KmbStopRow {
    stop: String,
    name_en: String,
    name_tc: String,
    #[serde(deserialize_with = "de_f64")]
    lat: f64,
    /// KMB uses `long`, not `lon`/`lng`.
    #[serde(deserialize_with = "de_f64")]
    long: f64,
}

#[derive(Debug, Deserialize)]
struct KmbRouteStopRow {
    route: String,
    bound: String,
    service_type: ServiceType,
    #[serde(deserialize_with = "de_u32")]
    seq: u32,
    stop: String,
}

#[derive(Debug, Deserialize)]
struct KmbEtaRow {
    route: String,
    dir: String,
    service_type: ServiceType,
    #[serde(deserialize_with = "de_u32")]
    seq: u32,
    dest_tc: Option<String>,
    #[serde(deserialize_with = "de_u8")]
    eta_seq: u8,
    eta: Option<String>,
    rmk_tc: Option<String>,
    rmk_en: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum ServiceType {
    Num(u32),
    Text(String),
}

fn de_f64<'de, D>(deserializer: D) -> std::result::Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    struct F64Visitor;
    impl<'de> Visitor<'de> for F64Visitor {
        type Value = f64;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a float or numeric string")
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<f64, E> {
            Ok(v)
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<f64, E> {
            Ok(v as f64)
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<f64, E> {
            Ok(v as f64)
        }
        fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<f64, E> {
            v.parse::<f64>().map_err(E::custom)
        }
    }
    deserializer.deserialize_any(F64Visitor)
}

fn de_u32<'de, D>(deserializer: D) -> std::result::Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    struct U32Visitor;
    impl<'de> Visitor<'de> for U32Visitor {
        type Value = u32;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an integer or numeric string")
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<u32, E> {
            u32::try_from(v).map_err(E::custom)
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<u32, E> {
            u32::try_from(v).map_err(E::custom)
        }
        fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<u32, E> {
            v.parse::<u32>().map_err(E::custom)
        }
    }
    deserializer.deserialize_any(U32Visitor)
}

fn de_u8<'de, D>(deserializer: D) -> std::result::Result<u8, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(de_u32(deserializer)? as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_long_as_string_and_null_eta() {
        let stop: KmbStopRow = serde_json::from_str(
            r#"{"stop":"ABC","name_en":"X","name_tc":"太古廣場 (A1)","lat":"22.3","long":"114.1"}"#,
        )
        .unwrap();
        assert!((stop.long - 114.1).abs() < 1e-9);
        assert_eq!(parse_bay_code(&stop.name_tc).as_deref(), Some("A1"));

        let eta: KmbEtaRow = serde_json::from_str(
            r#"{"route":"11D","dir":"O","service_type":1,"seq":"1","dest_tc":"深水埗","eta_seq":1,"eta":null,"rmk_tc":"原定班次","rmk_en":"Scheduled Bus"}"#,
        )
        .unwrap();
        assert!(eta.eta.is_none());
        assert!(is_scheduled_only(eta.rmk_tc.as_deref(), eta.rmk_en.as_deref()));
    }
}
