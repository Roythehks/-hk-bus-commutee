# HK Bus Commute Engine — 執行規格

本文件為專案單一事實來源。實作順序：Milestone 1 → 5。

## 紅線

1. 純巴士，不含港鐵／小巴／渡輪。
2. `reqwest` 使用 `rustls-tls`；`rusqlite` 使用 `bundled`。
3. 九巴 `stop_id` 必須由 Open Data 同步至 SQLite 後查表取得。
4. `engine.rs`、`scorer.rs`、`guide.rs` 為純函數，時間與 ETA 由參數注入。
5. API 封裝於 `BusProvider`；Phase 1 實作 `KmbProvider`。
6. UniFFI 只匯出扁平 Struct／Enum／基本型別。

## 驗收

- M1：`cargo check --workspace`、`Cargo.lock` 不含 `openssl-sys`、`sync`、`eta --route 1A`
- M2：`cargo test -p commute-core` 含 7 個引擎案例
- M3：guide 六向測試、`init-default`、`run --profile default`
- M4：`discover`、`reverse-profile`、`record-ride`
- M5：UniFFI Swift／header 產出與 iOS 建置腳本

完整欄位、演算法與 iOS 契約以開發啟動規格為準，並已落實於本倉庫程式碼。
