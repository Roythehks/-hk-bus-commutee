# iOS 串接說明（UniFFI + SwiftUI）

本文件說明如何把 `commute-ffi` 接到現有的 SwiftUI App。業務邏輯全部留在 Rust；SwiftUI 只負責顯示燈號、羅盤與地圖。

## 1. 建置 XCFramework

在 macOS 專案根目錄執行：

```bash
./scripts/build_ios_xcframework.sh
```

產物：

- `ios-artifacts/CommuteFFI.xcframework`
- `ios-artifacts/swift/commute_ffi.swift`
- `ios/Generated/commute_ffi.swift`

若只驗證 host 綁定：

```bash
cargo build -p commute-ffi --release
cargo run -p commute-ffi --bin uniffi-bindgen -- generate \
  --library target/release/libcommute_ffi.dylib \
  --language swift \
  --out-dir generated/swift
```

Linux 可用 `.so` 取代 `.dylib`。

## 2. 開啟 SwiftUI App

```bash
./scripts/build_ios_xcframework.sh
cd ios
xcodegen generate
open HKBusCommute.xcodeproj
```

或以模擬器建置：

```bash
xcodebuild -project ios/HKBusCommute.xcodeproj -scheme HKBusCommute \
  -destination 'platform=iOS Simulator,name=iPhone 27.2' \
  -configuration Debug CODE_SIGNING_ALLOWED=NO build
```

App 啟動後會：

1. 把內建 `commute.sqlite` 種子庫複製到 Documents（若尚未存在）
2. `CommuteEngine.init(dbPath:)`
3. 站點為空時 `syncStaticData(force: true)`，否則 `syncStaticDataIfNeeded()`
4. 若尚未有通勤檔，畫面提示使用者自行新增起點與終點
5. 有通勤檔時才 `evaluateProfile`

畫面分頁：

- **出門**：目前通勤檔的路線、燈號、即時 ETA
- **搵路**：以目前通勤檔的起終點呼叫 `discoverAndEvaluate`
- **設定**：切換設定檔、生成回程

## 3. 建議呼叫順序

1. `init(dbPath:)`
2. `await syncStaticDataIfNeeded()`（每日 05:00 後最多一次）
3. `await evaluateProfile(profileId: "default")`
4. 畫面依 `PlanEvaluation.status` 顯示綠／黃／紅燈，並列出每程 `alightGuide.stepInstructions`

通用搵路：

```swift
let plans = try await engine.discoverAndEvaluate(
    originLat: lat, originLon: lon,
    destLat: destLat, destLon: destLon,
    deadlineHhmm: "09:00"
)
```

## 4. 落車導引視覺

- **轉車短途羅盤**（`distanceMeters` 介乎 1 至 150，且並非原站等車）：用 `CLHeading` 計算 `targetBearingDeg - currentHeading`，旋轉畫面中央箭咀，並顯示目標月台、剩餘米數與 `landmarkNote`。
- **最後一程街道步導**（`relativeDirection == .followMap` 或最後一段落車去公司）：把 `alightLat/lon` 與 `targetLat/lon` 交給 MapKit `MKDirections` 步行模式。

## 5. 打卡與個人備忘

- `recordActualRide(...)`：寫入 15 分鐘時段 EMA。
- `saveTransferOverride(...)`：覆蓋自動導引文字，適合大欖隧道等大型轉車站。
- `reverseProfile(id:newId:)`：由返工檔生成回程檔。

## 6. 錯誤分類

`CommuteError` 已區分 `Network` 與 `NoUpcomingBus`。UI 應把「暫無班次」與「網絡失敗」分開提示。
