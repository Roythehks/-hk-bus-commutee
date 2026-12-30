import Foundation
import Combine

@MainActor
final class EngineStore: ObservableObject {
    @Published var statusText = "準備啟動引擎…"
    @Published var errorText: String?
    @Published var isBusy = false
    @Published var profileId = "default"
    @Published var profileIds: [String] = []
    @Published var profiles: [CommuteProfile] = []
    @Published var plans: [PlanEvaluation] = []
    @Published var discoverPlans: [PlanEvaluation] = []
    @Published var lastUpdated: Date?

    private var engine: CommuteEngine?

    func bootstrap() async {
        guard engine == nil else { return }
        isBusy = true
        errorText = nil
        do {
            statusText = "開啟本地資料庫…"
            let dbURL = try Self.databaseURL()
            try Self.installSeedDatabaseIfNeeded(at: dbURL)
            let engine = try CommuteEngine.`init`(dbPath: dbURL.path)
            self.engine = engine

            statusText = "同步九巴靜態資料…"
            if try engine.stopCount() == 0 {
                _ = try await engine.syncStaticData(force: true)
            } else {
                _ = try await engine.syncStaticDataIfNeeded()
            }

            statusText = "載入通勤檔…"
            reloadProfiles(engine)
            profileIds = profiles.map(\.id)
            if !profileIds.contains(profileId), let first = profileIds.first {
                profileId = first
            }

            if profiles.isEmpty {
                plans = []
                statusText = "請先新增通勤檔"
            } else {
                try await refresh()
            }
        } catch {
            errorText = Self.describe(error)
            statusText = "啟動失敗"
        }
        isBusy = false
    }

    func refresh() async throws {
        guard let engine else { return }
        isBusy = true
        errorText = nil
        defer { isBusy = false }
        guard profiles.contains(where: { $0.id == profileId }) else {
            plans = []
            statusText = "請先新增通勤檔"
            return
        }
        statusText = "評估即時班次…"
        do {
            plans = try await engine.evaluateProfile(profileId: profileId)
            lastUpdated = Date()
            statusText = plans.isEmpty ? "沒有可評估方案" : "已更新即時決策"
        } catch {
            errorText = Self.describe(error)
            statusText = "評估失敗"
            throw error
        }
    }

    func refreshIgnoringError() async {
        do {
            try await refresh()
        } catch {
            // errorText already set
        }
    }

    func refreshQuietly() async -> [PlanEvaluation] {
        guard let engine, currentProfile != nil else { return plans }
        do {
            let latest = try await engine.evaluateProfile(profileId: profileId)
            plans = latest
            lastUpdated = Date()
            errorText = nil
            return latest
        } catch {
            errorText = Self.describe(error)
            return plans
        }
    }

    func rediscoverQuietly(deadline: String?) async -> [PlanEvaluation] {
        guard let engine, let profile = currentProfile else { return discoverPlans }
        do {
            let latest = try await engine.discoverAndEvaluate(
                originLat: profile.origin.lat,
                originLon: profile.origin.lon,
                destLat: profile.destination.lat,
                destLon: profile.destination.lon,
                deadlineHhmm: deadline
            )
            discoverPlans = latest
            lastUpdated = Date()
            errorText = nil
            return latest
        } catch {
            errorText = Self.describe(error)
            return discoverPlans
        }
    }

    var currentProfile: CommuteProfile? {
        profiles.first { $0.id == profileId }
    }

    func reloadProfiles(_ engine: CommuteEngine? = nil) {
        guard let engine = engine ?? self.engine else { return }
        profiles = (try? engine.listProfiles()) ?? []
        profileIds = profiles.map(\.id)
    }

    func switchProfile(_ id: String) async {
        profileId = id
        await refreshIgnoringError()
    }

    func saveProfile(_ profile: CommuteProfile) async throws {
        guard let engine else { return }
        try engine.saveProfile(profile: profile)
        reloadProfiles(engine)
        profileId = profile.id
        try await refresh()
    }

    func deleteProfile(_ id: String) async throws {
        guard let engine else { return }
        try engine.deleteProfile(profileId: id)
        reloadProfiles(engine)
        if profileId == id {
            profileId = profileIds.first ?? ""
        }
        try await refresh()
    }

    func reverseProfile(id: String) async throws {
        guard let engine else { return }
        let newId = id == "default" ? "homebound" : "\(id)-return"
        try engine.reverseProfile(id: id, newId: newId)
        reloadProfiles(engine)
        profileId = newId
        try await refresh()
    }

    func discoverCandidates(origin: PlaceAnchor, dest: PlaceAnchor) async throws -> [DiscoveredPlanCandidate] {
        guard let engine else { return [] }
        return try await engine.discoverTopCandidates(origin: origin, dest: dest, maxResults: 5)
    }

    func searchRoutes(_ query: String) throws -> [RouteSummary] {
        guard let engine else { return [] }
        return try engine.searchRoutes(query: query, limit: 30)
    }

    func routeStops(_ route: RouteSummary, nearLat: Double?, nearLon: Double?) throws -> [StopWithDistance] {
        guard let engine else { return [] }
        return try engine.getRouteStops(
            operator: route.operator,
            route: route.route,
            direction: route.direction,
            serviceType: route.serviceType,
            nearLat: nearLat,
            nearLon: nearLon
        )
    }

    func makeHomeboundProfile() async {
        guard let engine, let sourceId = currentProfile?.id else { return }
        isBusy = true
        errorText = nil
        do {
            let newId = sourceId == "default" ? "homebound" : "\(sourceId)-return"
            try engine.reverseProfile(id: sourceId, newId: newId)
            reloadProfiles(engine)
            profileId = newId
            try await refresh()
        } catch {
            errorText = Self.describe(error)
            isBusy = false
        }
    }

    func discover(deadline: String?) async {
        guard let engine else { return }
        guard let profile = currentProfile else {
            errorText = "請先新增通勤檔，再開始搵路。"
            statusText = "尚未設定通勤檔"
            return
        }
        isBusy = true
        errorText = nil
        statusText = "搜尋 \(profile.origin.label) 往 \(profile.destination.label) 的純巴士方案…"
        do {
            discoverPlans = try await engine.discoverAndEvaluate(
                originLat: profile.origin.lat,
                originLon: profile.origin.lon,
                destLat: profile.destination.lat,
                destLon: profile.destination.lon,
                deadlineHhmm: deadline
            )
            lastUpdated = Date()
            statusText = "搵路完成，共 \(discoverPlans.count) 個方案"
        } catch {
            errorText = Self.describe(error)
            statusText = "搵路失敗"
        }
        isBusy = false
    }

    func recordRide(route: String, board: String, alight: String, mins: UInt16) {
        guard let engine else { return }
        do {
            try engine.recordActualRide(
                operator: .kmb,
                route: route,
                boardStopId: board,
                alightStopId: alight,
                actualMins: mins
            )
            statusText = "已記錄 \(route) 實際車程 \(mins) 分鐘"
        } catch {
            errorText = Self.describe(error)
        }
    }

    private static func databaseURL() throws -> URL {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        return docs.appendingPathComponent("commute.sqlite")
    }

    private static func installSeedDatabaseIfNeeded(at url: URL) throws {
        if FileManager.default.fileExists(atPath: url.path) { return }
        if let seed = Bundle.main.url(forResource: "commute", withExtension: "sqlite") {
            try FileManager.default.copyItem(at: seed, to: url)
        }
    }

    static func describe(_ error: Error) -> String {
        if let err = error as? CommuteError {
            switch err {
            case .Network(let msg):
                return "網絡錯誤：\(msg)"
            case .NoUpcomingBus(let msg):
                return "暫無班次：\(msg)"
            case .Data(let msg):
                return "資料錯誤：\(msg)"
            case .Store(let msg):
                return "資料庫錯誤：\(msg)"
            case .Profile(let msg):
                return "設定檔錯誤：\(msg)"
            case .InvalidArgument(let msg):
                return "參數錯誤：\(msg)"
            }
        }
        return error.localizedDescription
    }
}

enum TimeFormat {
    static func date(from iso: String) -> Date? {
        let parser = ISO8601DateFormatter()
        parser.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return parser.date(from: iso) ?? ISO8601DateFormatter().date(from: iso)
    }

    static func hhmm(_ iso: String) -> String {
        guard let date = date(from: iso) else { return iso }
        return hhmm(from: date)
    }

    static func hhmm(from date: Date) -> String {
        let formatter = DateFormatter()
        formatter.timeZone = TimeZone(identifier: "Asia/Hong_Kong")
        formatter.dateFormat = "HH:mm"
        return formatter.string(from: date)
    }
}
