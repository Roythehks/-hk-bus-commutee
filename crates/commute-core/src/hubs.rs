use std::collections::HashMap;

use crate::geo::haversine_m;
use crate::model::{StopRecord, TransferCategory};

const HUB_LINK_M: f64 = 280.0;

#[derive(Debug, Clone)]
pub struct HubTag {
    pub hub_id: String,
    pub hub_name: String,
    pub is_major_bbi: bool,
}

#[derive(Debug, Clone)]
struct HubRule {
    hub_id: &'static str,
    hub_name: &'static str,
    keywords: &'static [&'static str],
}

/// Built-in Kowloon Motor Bus / Long Win interchange registry.
const HUB_RULES: &[HubRule] = &[
    HubRule {
        hub_id: "tai_lam",
        hub_name: "大欖隧道轉車站",
        keywords: &["大欖隧道"],
    },
    HubRule {
        hub_id: "tuen_mun_road",
        hub_name: "屯門公路轉車站",
        keywords: &["屯門公路轉車站"],
    },
    HubRule {
        hub_id: "fanling_highway",
        hub_name: "粉嶺公路轉車站",
        keywords: &["粉嶺公路轉車站"],
    },
    HubRule {
        hub_id: "sheung_shui",
        hub_name: "上水轉車站",
        keywords: &["上水轉車站"],
    },
    HubRule {
        hub_id: "lantau_link",
        hub_name: "青嶼幹線轉車站",
        keywords: &["青嶼幹線轉車站"],
    },
    HubRule {
        hub_id: "shing_mun",
        hub_name: "城門隧道轉車站",
        keywords: &["城門隧道轉車站"],
    },
    HubRule {
        hub_id: "lion_rock",
        hub_name: "獅子山隧道",
        keywords: &["獅子山隧道"],
    },
    HubRule {
        hub_id: "tate_cairn",
        hub_name: "大老山隧道",
        keywords: &["大老山隧道"],
    },
    HubRule {
        hub_id: "tsing_sha",
        hub_name: "青沙公路轉車站",
        keywords: &["青沙公路轉車站"],
    },
    HubRule {
        hub_id: "tseung_kwan_o",
        hub_name: "將軍澳隧道轉車站",
        keywords: &["將軍澳隧道轉車站"],
    },
    HubRule {
        hub_id: "kwun_tong",
        hub_name: "觀塘轉車站",
        keywords: &["觀塘轉車站"],
    },
    HubRule {
        hub_id: "cross_harbour",
        hub_name: "海底隧道",
        keywords: &["紅隧", "海底隧道轉車站"],
    },
    HubRule {
        hub_id: "western_harbour",
        hub_name: "西區海底隧道",
        keywords: &["西隧", "西區海底隧道"],
    },
    HubRule {
        hub_id: "eastern_harbour",
        hub_name: "東區海底隧道",
        keywords: &["東隧", "東區海底隧道"],
    },
];

#[derive(Debug, Clone, Default)]
pub struct BbiHubRegistry {
    by_stop: HashMap<String, HubTag>,
}

impl BbiHubRegistry {
    pub fn from_stops<'a>(stops: impl IntoIterator<Item = &'a StopRecord>) -> Self {
        let stops: Vec<&StopRecord> = stops.into_iter().collect();
        let mut assigned: Vec<(usize, &'static HubRule)> = Vec::new();
        for (idx, stop) in stops.iter().enumerate() {
            if let Some(rule) = match_rule(&stop.name_tc) {
                assigned.push((idx, rule));
            }
        }

        // Union platforms of the same named hub when they sit within interchange walking range.
        let mut parent: Vec<usize> = (0..assigned.len()).collect();
        for i in 0..assigned.len() {
            for j in (i + 1)..assigned.len() {
                if assigned[i].1.hub_id != assigned[j].1.hub_id {
                    continue;
                }
                let a = stops[assigned[i].0];
                let b = stops[assigned[j].0];
                if haversine_m(a.lat, a.lon, b.lat, b.lon) <= HUB_LINK_M {
                    union(&mut parent, i, j);
                }
            }
        }

        let mut cluster_ids: HashMap<(String, usize), String> = HashMap::new();
        let mut by_stop = HashMap::new();
        for (slot, (stop_idx, rule)) in assigned.iter().enumerate() {
            let root = find(&mut parent, slot);
            let cluster = cluster_ids
                .entry((rule.hub_id.to_string(), root))
                .or_insert_with(|| format!("{}:{}", rule.hub_id, root))
                .clone();
            by_stop.insert(
                stops[*stop_idx].stop_id.clone(),
                HubTag {
                    hub_id: cluster,
                    hub_name: rule.hub_name.to_string(),
                    is_major_bbi: true,
                },
            );
        }
        Self { by_stop }
    }

    pub fn tag(&self, stop_id: &str) -> Option<&HubTag> {
        self.by_stop.get(stop_id)
    }

    pub fn same_major_hub(&self, a: &str, b: &str) -> Option<&HubTag> {
        let left = self.tag(a)?;
        let right = self.tag(b)?;
        if left.is_major_bbi && right.is_major_bbi && left.hub_id == right.hub_id {
            Some(left)
        } else {
            None
        }
    }

    pub fn classify_transfer(&self, alight_id: &str, board_id: &str, distance_m: f64) -> TransferCategory {
        if distance_m <= HUB_LINK_M {
            if let Some(tag) = self.same_major_hub(alight_id, board_id) {
                return TransferCategory::MajorBbiHub {
                    hub_name: tag.hub_name.clone(),
                };
            }
        }
        TransferCategory::StreetTransfer
    }
}

fn match_rule(name_tc: &str) -> Option<&'static HubRule> {
    HUB_RULES
        .iter()
        .find(|rule| rule.keywords.iter().any(|key| name_tc.contains(key)))
}

fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let ra = find(parent, a);
    let rb = find(parent, b);
    if ra != rb {
        parent[rb] = ra;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Operator;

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

    #[test]
    fn groups_tai_lam_platforms_and_marks_street_transfer() {
        let stops = vec![
            stop("A1", "大欖隧道轉車站 (A1)", 22.4207, 114.0644),
            stop("A6", "大欖隧道轉車站 (A6)", 22.4205, 114.0641),
            stop("S1", "海旁道", 22.3180, 114.1730),
            stop("TM", "八鄉路總站 (大欖隧道轉車站)", 22.4213, 114.0639),
        ];
        let registry = BbiHubRegistry::from_stops(stops.iter());
        let hub = registry.same_major_hub("A1", "A6").expect("same hub");
        assert_eq!(hub.hub_name, "大欖隧道轉車站");
        assert!(registry.same_major_hub("A1", "TM").is_some());
        assert!(matches!(
            registry.classify_transfer("A1", "A6", 40.0),
            TransferCategory::MajorBbiHub { .. }
        ));
        assert_eq!(
            registry.classify_transfer("A1", "S1", 80.0),
            TransferCategory::StreetTransfer
        );
    }

    #[test]
    fn covers_required_major_hubs() {
        let names = [
            "大欖隧道轉車站",
            "屯門公路轉車站",
            "粉嶺公路轉車站",
            "上水轉車站 - 上水站",
            "青嶼幹線轉車站",
            "城門隧道轉車站",
            "獅子山隧道",
            "大老山隧道",
            "青沙公路轉車站",
            "將軍澳隧道轉車站",
            "觀塘轉車站 - 創紀之城",
            "紅隧轉車站",
            "西隧轉車站",
            "東隧轉車站",
        ];
        for name in names {
            assert!(match_rule(name).is_some(), "missing hub rule for {name}");
        }
    }
}
