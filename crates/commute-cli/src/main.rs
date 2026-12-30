use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, FixedOffset};
use clap::{Parser, Subcommand};
use commute_core::default_profile::{
    install_hub_guides, resolve_default_profile, reverse_profile, DefaultProfileTemplate,
    HubGuideFile,
};
use commute_core::model::{ArrivalStatus, Operator, PlanEvaluation, WaitConfidence};
use commute_core::provider::BusProvider;
use commute_core::timeutil::hk_offset;
use commute_core::CommuteService;

#[derive(Parser)]
#[command(name = "commute-cli", about = "香港純巴士通勤決策 CLI")]
struct Cli {
    /// SQLite 路徑
    #[arg(long, global = true, default_value = "data/commute.sqlite")]
    db: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 同步全港九巴靜態路線／站點／站序
    Sync {
        #[arg(long)]
        force: bool,
    },
    /// 以站名或 stop_id 查詢本地站點
    Lookup {
        query: String,
    },
    /// 列印指定路線的實時 ETA
    Eta {
        #[arg(long)]
        route: String,
        #[arg(long, default_value = "O")]
        direction: String,
        #[arg(long, default_value = "1")]
        service_type: String,
    },
    /// 由本地 SQLite 解析真實 stop_id 並寫入 1 號預設檔
    InitDefault {
        #[arg(long, default_value = "configs/default_profile.template.json")]
        template: PathBuf,
        #[arg(long, default_value = "configs/transfer_hub_guides.json")]
        guides: PathBuf,
        /// 略過互動確認
        #[arg(long)]
        yes: bool,
    },
    /// 評估指定 Profile 並輸出決策儀表板
    Run {
        #[arg(long, default_value = "default")]
        profile: String,
    },
    /// 任意起終點離線搵路並即時評分
    Discover {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        deadline: Option<String>,
    },
    /// 離線列出最多 5 條差異化候選路線，有實時 ETA 時一併顯示
    Candidates {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long, default_value_t = 5)]
        limit: u8,
        /// 只做離線搜尋，不查實時 ETA
        #[arg(long)]
        offline: bool,
    },
    /// 列出已儲存 Profile
    Profiles,
    /// 反轉路線產生回程 Profile
    ReverseProfile {
        #[arg(long)]
        id: String,
        #[arg(long)]
        new_id: String,
    },
    /// 打卡實際車程並以 EMA 更新時段校準
    RecordRide {
        #[arg(long, default_value = "KMB")]
        operator: String,
        #[arg(long)]
        route: String,
        #[arg(long)]
        board: String,
        #[arg(long)]
        alight: String,
        #[arg(long)]
        mins: u16,
        #[arg(long, default_value = "40")]
        fallback_typical: u16,
        #[arg(long, default_value = "52")]
        fallback_p85: u16,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let db = cli.db.to_string_lossy().to_string();
    let service = CommuteService::open(&db).map_err(|e| anyhow!(e))?;

    match cli.command {
        Commands::Sync { force } => {
            let updated = service
                .sync_static_data(force)
                .await
                .map_err(|e| anyhow!(e))?;
            let stops = service.store.stop_count().map_err(|e| anyhow!(e))?;
            let route_stops = service.store.route_stop_count().map_err(|e| anyhow!(e))?;
            if updated {
                println!("已同步九巴靜態資料：站點 {stops} 個，路線站序 {route_stops} 筆。");
            } else {
                println!("靜態資料仍在今日 05:00 週期內，略過同步。站點 {stops} 個，站序 {route_stops} 筆。");
            }
        }
        Commands::Lookup { query } => {
            let rows = service
                .store
                .lookup_stops_by_name(&query)
                .map_err(|e| anyhow!(e))?;
            if rows.is_empty() {
                println!("找不到符合「{query}」的站點。");
            } else {
                for stop in rows {
                    println!(
                        "{}  {}  ({:.6},{:.6})  {}",
                        stop.stop_id,
                        stop.name_tc,
                        stop.lat,
                        stop.lon,
                        stop.bay_code.unwrap_or_default()
                    );
                }
            }
        }
        Commands::Eta {
            route,
            direction,
            service_type,
        } => {
            let dir = commute_core::Direction::parse(&direction)
                .ok_or_else(|| anyhow!("direction 須為 O/I 或 outbound/inbound"))?;
            let seq = service
                .store
                .route_stops(Operator::Kmb, &route, dir, &service_type)
                .map_err(|e| anyhow!(e))?;
            if seq.is_empty() {
                return Err(anyhow!("本地資料庫沒有路線 {route}，請先 sync"));
            }
            let mut printed = false;
            for row in &seq {
                let stop = service
                    .store
                    .get_stop(Operator::Kmb, &row.stop_id)
                    .map_err(|e| anyhow!(e))?
                    .ok_or_else(|| anyhow!("missing stop {}", row.stop_id))?;
                let snapshot = service
                    .kmb
                    .fetch_stop_etas(&[stop.stop_id.clone()])
                    .await
                    .map_err(|e| anyhow!(e))?;
                let etas = snapshot.etas_for(&stop.stop_id, &route, dir, &service_type);
                let has_live = etas.iter().any(|e| e.eta.is_some());
                if !has_live && row.seq != seq.last().map(|s| s.seq).unwrap_or(row.seq) {
                    continue;
                }
                println!(
                    "路線 {route} 第{}站：{} ({})",
                    row.seq, stop.name_tc, stop.stop_id
                );
                if etas.is_empty() {
                    println!("此站暫未回傳路線 {route} 的 ETA。");
                }
                for eta_row in etas {
                    let eta = eta_row
                        .eta
                        .map(|t| t.format("%H:%M:%S").to_string())
                        .unwrap_or_else(|| "暫無班次".into());
                    let flag = if eta_row.eta.is_none() {
                        "暫無班次"
                    } else if eta_row.is_scheduled_only {
                        "原定班次"
                    } else {
                        "實時"
                    };
                    println!(
                        "  第{}班  {}  {}  往{}  [{}] {}",
                        eta_row.eta_seq, eta, eta_row.route, eta_row.dest_tc, flag, eta_row.remark_tc
                    );
                }
                printed = true;
                if has_live {
                    break;
                }
            }
            if !printed {
                println!("路線 {route} 目前暫無班次。");
            }
        }
        Commands::InitDefault {
            template,
            guides,
            yes,
        } => {
            if service.store.stop_count().map_err(|e| anyhow!(e))? == 0 {
                return Err(anyhow!("本地資料庫尚未同步，請先執行 commute-cli sync"));
            }
            let template_path = resolve_config(&template);
            let guides_path = resolve_config(&guides);
            let template: DefaultProfileTemplate = serde_json::from_str(
                &std::fs::read_to_string(&template_path)
                    .with_context(|| format!("讀取 {}", template_path.display()))?,
            )?;
            let (profile, choices) =
                resolve_default_profile(&service.store, &template).map_err(|e| anyhow!(e))?;
            println!("即將寫入預設檔 {}（{}）", profile.id, profile.name);
            println!("起點 {}  終點 {}", profile.origin.label, profile.destination.label);
            for choice in &choices {
                println!(
                    "  {} {:?}  上：{} ({})  落：{} ({})",
                    choice.route,
                    choice.direction,
                    choice.board_name,
                    choice.board_stop_id,
                    choice.alight_name,
                    choice.alight_stop_id
                );
            }
            if !yes && !confirm("確認以上站名與轉乘月台並寫入 profiles？[y/N] ")? {
                println!("已取消。");
                return Ok(());
            }
            service
                .store
                .save_profile(&profile)
                .map_err(|e| anyhow!(e))?;
            if guides_path.exists() {
                let file: HubGuideFile =
                    serde_json::from_str(&std::fs::read_to_string(&guides_path)?)?;
                let n = install_hub_guides(&service.store, &file).map_err(|e| anyhow!(e))?;
                println!("已預載 {n} 筆轉車站微觀導引。");
            }
            println!("已寫入 profile `{}`。", profile.id);
        }
        Commands::Run { profile } => {
            let now = CommuteService::now_hk();
            let evals = service
                .evaluate_profile_at(&profile, now)
                .await
                .map_err(|e| anyhow!(e))?;
            print_dashboard(&profile, now, &evals);
        }
        Commands::Candidates {
            from,
            to,
            limit,
            offline,
        } => {
            let (olat, olon) = parse_latlon(&from)?;
            let (dlat, dlon) = parse_latlon(&to)?;
            let origin = commute_core::PlaceAnchor {
                id: "origin".into(),
                label: "起點".into(),
                lat: olat,
                lon: olon,
            };
            let dest = commute_core::PlaceAnchor {
                id: "dest".into(),
                label: "終點".into(),
                lat: dlat,
                lon: dlon,
            };
            let candidates = if offline {
                let graph = service.store.load_graph().map_err(|e| anyhow!(e))?;
                commute_core::discover_candidate_plans(&graph, olat, olon, dlat, dlon, limit)
            } else {
                service
                    .discover_top_candidates(&origin, &dest, limit)
                    .await
                    .map_err(|e| anyhow!(e))?
            };
            if candidates.is_empty() {
                println!("附近找不到純巴士候選路線。");
            }
            for (idx, item) in candidates.iter().enumerate() {
                let live = item
                    .live_eta_preview
                    .clone()
                    .unwrap_or_else(|| "暫無實時班次".into());
                println!(
                    "{}. [{}] {}  約{}分鐘  步行{}m  {}  分數 {:.1}",
                    idx + 1,
                    item.badge_text,
                    item.summary_line,
                    item.estimated_total_mins,
                    item.total_walk_meters,
                    live,
                    item.score
                );
                for (leg_idx, leg) in item.plan.legs.iter().enumerate() {
                    for opt in &leg.options {
                        let board = service
                            .store
                            .get_stop(opt.operator, &opt.board_stop_id)
                            .ok()
                            .flatten();
                        let alight = service
                            .store
                            .get_stop(opt.operator, &opt.alight_stop_id)
                            .ok()
                            .flatten();
                        println!(
                            "    第{}程 {}{}  {} → {}  車程{}分",
                            leg_idx + 1,
                            opt.route,
                            opt.direction.as_bound(),
                            board.map(|s| s.name_tc).unwrap_or(opt.board_stop_id.clone()),
                            alight.map(|s| s.name_tc).unwrap_or(opt.alight_stop_id.clone()),
                            opt.ride_mins_typical
                        );
                    }
                }
            }
        }
        Commands::Discover { from, to, deadline } => {
            let (olat, olon) = parse_latlon(&from)?;
            let (dlat, dlon) = parse_latlon(&to)?;
            let now = CommuteService::now_hk();
            let evals = service
                .discover_and_evaluate(olat, olon, dlat, dlon, deadline, now)
                .await
                .map_err(|e| anyhow!(e))?;
            print_dashboard("discover", now, &evals);
        }
        Commands::Profiles => {
            for (id, name, updated) in service.store.list_profiles().map_err(|e| anyhow!(e))? {
                println!("{id}\t{name}\t{updated}");
            }
        }
        Commands::ReverseProfile { id, new_id } => {
            let source = service.store.load_profile(&id).map_err(|e| anyhow!(e))?;
            let reversed =
                reverse_profile(&service.store, &source, &new_id).map_err(|e| anyhow!(e))?;
            service
                .store
                .save_profile(&reversed)
                .map_err(|e| anyhow!(e))?;
            println!("已生成回程設定檔 `{new_id}`，共 {} 個方案。", reversed.pinned_plans.len());
            for plan in &reversed.pinned_plans {
                println!("  {} {}", plan.id, plan.name);
                for (i, leg) in plan.legs.iter().enumerate() {
                    for opt in &leg.options {
                        let board = service
                            .store
                            .get_stop(opt.operator, &opt.board_stop_id)
                            .ok()
                            .flatten();
                        let alight = service
                            .store
                            .get_stop(opt.operator, &opt.alight_stop_id)
                            .ok()
                            .flatten();
                        println!(
                            "    第{}程 {} {:?}  {} → {}",
                            i + 1,
                            opt.route,
                            opt.direction,
                            board.map(|s| s.name_tc).unwrap_or(opt.board_stop_id.clone()),
                            alight.map(|s| s.name_tc).unwrap_or(opt.alight_stop_id.clone())
                        );
                    }
                }
            }
        }
        Commands::RecordRide {
            operator,
            route,
            board,
            alight,
            mins,
            fallback_typical,
            fallback_p85,
        } => {
            let op = Operator::parse(&operator).ok_or_else(|| anyhow!("unknown operator"))?;
            let now = CommuteService::now_hk();
            let stats = service
                .store
                .record_actual_ride(
                    op,
                    &route,
                    &board,
                    &alight,
                    mins,
                    now,
                    fallback_typical,
                    fallback_p85,
                )
                .map_err(|e| anyhow!(e))?;
            println!(
                "已更新 EMA：typical={:.2}  p85={:.2}  samples={}",
                stats.typical_mins, stats.p85_mins, stats.sample_count
            );
        }
    }
    Ok(())
}

fn resolve_config(path: &Path) -> PathBuf {
    if path.exists() {
        return path.to_path_buf();
    }
    let alt = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    if alt.exists() {
        alt
    } else {
        path.to_path_buf()
    }
}

fn confirm(prompt: &str) -> Result<bool> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut buf = String::new();
    io::stdin().read_line(&mut buf)?;
    Ok(matches!(buf.trim(), "y" | "Y" | "yes" | "YES"))
}

fn parse_latlon(raw: &str) -> Result<(f64, f64)> {
    let mut parts = raw.split(',');
    let lat: f64 = parts
        .next()
        .ok_or_else(|| anyhow!("座標格式應為 lat,lon"))?
        .trim()
        .parse()?;
    let lon: f64 = parts
        .next()
        .ok_or_else(|| anyhow!("座標格式應為 lat,lon"))?
        .trim()
        .parse()?;
    Ok((lat, lon))
}

fn print_dashboard(profile_id: &str, now: DateTime<FixedOffset>, evals: &[PlanEvaluation]) {
    println!("════════════════════════════════════════");
    println!(" 通勤決策  profile={profile_id}");
    println!(" 評估時間  {}", now.with_timezone(&hk_offset()).format("%Y-%m-%d %H:%M:%S HKT"));
    println!("════════════════════════════════════════");
    if evals.is_empty() {
        println!("沒有可評估方案。");
        return;
    }
    let best = &evals[0];
    println!(
        "最佳路線：{}  {}  分數 {:.1}",
        best.plan_name,
        status_label(best.status),
        best.score
    );
    if let Some(margin) = best.margin_mins_typical {
        println!(
            "預計抵達 {}   達標餘裕 {} 分鐘（保守 {} 分鐘）",
            best.eta_typical.format("%H:%M"),
            margin,
            best.margin_mins_p85.unwrap_or(margin)
        );
    } else {
        println!("預計抵達 {}", best.eta_typical.format("%H:%M"));
    }
    println!();
    for eval in evals {
        print_plan(eval);
        println!("----------------------------------------");
    }
}

fn print_plan(eval: &PlanEvaluation) {
    println!(
        "【{}】{}  典型抵達 {}  保守抵達 {}",
        eval.plan_name,
        status_label(eval.status),
        eval.eta_typical.format("%H:%M"),
        eval.eta_p85.format("%H:%M")
    );
    if let Some(wait) = eval.transfer_wait_mins_typical {
        println!(
            "轉車等候：典型 {wait} 分鐘／保守 {} 分鐘",
            eval.transfer_wait_mins_p85.unwrap_or(wait)
        );
    }
    for (i, leg) in eval.legs.iter().enumerate() {
        if !leg.served {
            println!(
                "第{}程  {}  暫無班次",
                i + 1,
                leg.pool_routes.join("／")
            );
            continue;
        }
        println!(
            "第{}程  選乘 {}（併線 {}）  信心 {}",
            i + 1,
            leg.chosen_route,
            leg.pool_routes.join("／"),
            confidence_label(leg.confidence)
        );
        println!(
            "  上車站：{}  上車 {}  等候 {}／{} 分鐘  車程 {}／{} 分鐘",
            leg.board_stop_name,
            leg.boarding_time.format("%H:%M"),
            leg.wait_mins_typical,
            leg.wait_mins_p85,
            leg.ride_mins_typical,
            leg.ride_mins_p85
        );
        println!("  導引：{}", leg.alight_guide.headline);
        for step in &leg.alight_guide.step_instructions {
            println!("    • {step}");
        }
    }
    if !eval.warnings.is_empty() {
        println!("警告：{}", eval.warnings.join("；"));
    }
}

fn status_label(status: ArrivalStatus) -> &'static str {
    match status {
        ArrivalStatus::Safe => "🟢 穩陣",
        ArrivalStatus::Tight => "🟡 抆水",
        ArrivalStatus::Late => "🔴 會遲到",
    }
}

fn confidence_label(c: WaitConfidence) -> &'static str {
    match c {
        WaitConfidence::LiveGps => "實時GPS",
        WaitConfidence::ScheduledOnly => "原定班次",
        WaitConfidence::Projected => "班距推算",
    }
}
