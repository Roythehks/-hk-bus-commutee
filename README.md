# HK Bus Commute

香港純巴士通勤決策引擎。Rust 核心負責離線搵路、九巴實時 ETA 與出門評分；iOS App 以暖木懶貓介面顯示「而家搭邊班、幾時出門」。

<p align="center">
  <img src="docs/images/home.png" alt="出門首頁：懶貓與今日推薦路線" width="240" />
  <img src="docs/images/candidates.png" alt="候選路線" width="240" />
  <img src="docs/images/navigation.png" alt="出門倒數與逐步導航" width="240" />
</p>

畫面示範使用公開地點「中環 to 尖沙咀」，不含任何私人住址。

## 這是什麼

專案只處理**純巴士**通勤，不含港鐵、小巴或渡輪。核心把九巴 Open Data 同步進本機 SQLite，再依起點、終點、步行距離與實時到站時間，排出可出門的方案。

- **Rust 核心**（`crates/commute-core`）：靜態圖譜、轉車站優先、併線、評分、落車導引
- **CLI**（`crates/commute-cli`）：同步資料、查 ETA、評估通勤檔、任意起終點搵路
- **UniFFI**（`crates/commute-ffi`）：把同一套邏輯匯出給 Swift
- **SwiftUI App**（`ios/HKBusCommute`）：出門、搵路、設定三個分頁

第一次打開 App 不會預載私人通勤。請自行新增起點、終點與路線。

## 畫面介紹

### 出門首頁

尚未設定通勤時，首頁會提示先新增地點。設定完成後，首頁顯示目前通勤檔、懶貓狀態，以及今日可選路線。每張卡片列出預計抵達時間、路線組合，以及穩陣／趕時間等燈號。點一下卡片，就會進入逐步導航。

右上角可重新整理 ETA。左上角膠囊顯示通勤檔名稱：有自訂名字就用名字，否則顯示「起點 to 終點」。

<p align="center">
  <img src="docs/images/home-empty.png" alt="尚未設定通勤的出門首頁" width="280" />
  <img src="docs/images/home.png" alt="已選路線的出門首頁" width="280" />
</p>

### 通勤檔與選點

點左上角通勤檔，可切換、編輯路線、一鍵反轉回程，或新增地點。新增時可用地圖拖動小貓腳印對準門口，也可搜尋屋邨、商場、街道，或貼上地圖連結／座標。

<p align="center">
  <img src="docs/images/profiles.png" alt="通勤檔切換" width="280" />
  <img src="docs/images/location-picker.png" alt="地圖選點" width="280" />
</p>

### 揀路線與手動加路線

編輯路線時，引擎會列出最多 5 條差異化候選，並標示步行距離與預計車程。勾選後儲存到主畫面。若候選都不合用，可手動輸入路線號、揀上落車站，再命名加入通勤檔。

<p align="center">
  <img src="docs/images/candidates.png" alt="候選路線列表" width="240" />
  <img src="docs/images/candidates-save.png" alt="儲存已選路線" width="240" />
</p>

<p align="center">
  <img src="docs/images/custom-builder.png" alt="手動搜尋巴士路線" width="280" />
  <img src="docs/images/custom-stops.png" alt="揀上車站與落車站" width="280" />
</p>

### 出門導航

進入導航後，畫面會顯示目前步驟、步行距離、巴士倒數，以及下一站提示。上車後可按「我上咗車啦」，系統改為提示落車站與準備按鐘的時機。錯過班次時，可用畫面下方連結重新計算下一班。

<p align="center">
  <img src="docs/images/navigation.png" alt="步行往車站與倒數" width="280" />
  <img src="docs/images/navigation-ride.png" alt="乘車中提示落車站" width="280" />
</p>

### 搵路與設定

「搵路」分頁以目前通勤檔的起點與終點，按所選到達時間排出大約那時抵達的純巴士方案。太早到達的班次不會列出。「設定」可切換通勤檔、生成回程檔，並查看最近一次搵路狀態。

<p align="center">
  <img src="docs/images/discover.png" alt="搵路結果" width="280" />
  <img src="docs/images/settings.png" alt="設定頁" width="280" />
</p>

## iOS App 使用方法

1. 依下方「建置 iOS App」安裝並在模擬器或實機打開 **巴士通勤**。
2. 第一次啟動會把內建種子庫複製到 Documents；站點為空時會同步九巴靜態資料。
3. 點 **先新增通勤地點**，設定起點與終點，再揀要顯示的路線。
4. 在 **出門** 查看今日路線。點卡片開始導航，依步行、等車、上車、落車提示前進。
5. 點左上角通勤檔名稱，可切換檔案、編輯路線，或按 **+ 新增通勤地點 / 路線**。
6. 需要指定到達時間時，到 **搵路** 用時間選擇器揀鐘數，再按 **開始搵路**。例如選早上 11:00，會列出大約 11 點到達的巴士。
7. 回程可在通勤檔按 **一鍵反轉回程**，或在設定頁生成回程檔。

## CLI 使用方法

需要 Rust 工具鏈。在專案根目錄執行：

```bash
cargo check --workspace
cargo test -p commute-core
```

### 同步資料與查詢

```bash
# 同步全港九巴路線、站點、站序；--force 會強制重抓
cargo run -p commute-cli -- sync --force

# 以站名或 stop_id 查本地站點
cargo run -p commute-cli -- lookup 中環

# 列印指定路線實時 ETA（預設方向 O、服務類型 1）
cargo run -p commute-cli -- eta --route 1A
```

### 通勤檔

`configs/default_profile.template.json` 只提供公開示範地點，路線清單是空的。請改成自己的起終點後再寫入：

```bash
# 由 SQLite 解析真實 stop_id，寫入預設檔
cargo run -p commute-cli -- init-default --yes

# 列出已儲存通勤檔
cargo run -p commute-cli -- profiles

# 評估指定通勤檔並輸出決策儀表板
cargo run -p commute-cli -- run --profile default
```

### 任意起終點搵路

座標格式為 `lat,lon`。以下例子使用公開示範地點中環與尖沙咀：

```bash
# 列出最多 5 條差異化候選；--offline 只做離線搜尋
cargo run -p commute-cli -- candidates \
  --from 22.281900,114.158900 \
  --to 22.297400,114.172200

# 離線搵路並即時評分，可加上達標時間
cargo run -p commute-cli -- discover \
  --from 22.281900,114.158900 \
  --to 22.297400,114.172200 \
  --deadline 09:00
```

### 回程與車程校準

```bash
# 反轉既有通勤檔，產生回程
cargo run -p commute-cli -- reverse-profile --id default --new-id homebound

# 打卡實際車程，並以 EMA 更新該時段校準
cargo run -p commute-cli -- record-ride \
  --route 1A \
  --board <上車站_stop_id> \
  --alight <落車站_stop_id> \
  --mins 18
```

SQLite 預設路徑是 `data/commute.sqlite`，可用全域參數 `--db` 覆寫。完整參數見 `cargo run -p commute-cli -- <command> --help`。

## 建置 iOS App

需要 macOS、Xcode（iOS 17+）與 [XcodeGen](https://github.com/yonaskolb/XcodeGen)。

```bash
# 建置 XCFramework 與 Swift 綁定
./scripts/build_ios_xcframework.sh

# 產生 Xcode 專案
cd ios && xcodegen generate

# 模擬器建置
xcodebuild -project HKBusCommute.xcodeproj -scheme HKBusCommute \
  -destination 'platform=iOS Simulator,name=iPhone 27.2' \
  CODE_SIGNING_ALLOWED=NO build
```

也可以直接開 `ios/HKBusCommute.xcodeproj`，選模擬器後 Run。產物位置：

- `ios-artifacts/CommuteFFI.xcframework`
- `ios/Generated/commute_ffi.swift`

更完整的呼叫順序與導引契約見 [`IOS_INTEGRATION.md`](IOS_INTEGRATION.md)。

## 專案結構

```text
crates/commute-core/     引擎、圖譜、評分、九巴 Provider、SQLite
crates/commute-cli/      命令列工具
crates/commute-ffi/      UniFFI 匯出
configs/                 公開示範通勤檔範本
ios/HKBusCommute/        SwiftUI App
ios/Generated/           UniFFI 產生的 Swift 綁定
scripts/                 XCFramework 建置腳本
docs/images/             README 畫面截圖
```

## 資料與限制

- 靜態路線、站點、站序與 ETA 來自九巴 Open Data。
- `stop_id` 必須先同步進 SQLite，再查表使用。
- 引擎只組合巴士方案；步行時間用於接駁車站與最後一程。
- 實時 ETA 失敗時，畫面會區分「暫無班次」與「網絡失敗」。
- 倉庫內的示範座標與截圖都使用公開地點。請勿把私人住址寫進將要公開的設定檔。

執行規格見 [`PLAN.md`](PLAN.md)。
