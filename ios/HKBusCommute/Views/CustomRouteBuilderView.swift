import SwiftUI

struct CustomRouteBuilderView: View {
    @EnvironmentObject private var store: EngineStore
    @Environment(\.dismiss) private var dismiss

    let profile: CommuteProfile
    var onSaved: () -> Void

    @State private var step = 1
    @State private var query = ""
    @State private var routes: [RouteSummary] = []
    @State private var chosen: RouteSummary?
    @State private var stops: [StopWithDistance] = []
    @State private var boardSeq: UInt32?
    @State private var alightSeq: UInt32?
    @State private var legs: [Leg] = []
    @State private var planName = ""
    @State private var walkNote = ""
    @State private var errorText: String?
    @State private var poolMode = false
    @State private var focusLat: Double?
    @State private var focusLon: Double?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(stepTitle)
                        .font(.warmRounded(.title3, weight: .bold))
                    if let errorText {
                        Text(errorText)
                            .font(.warmRounded(.footnote))
                            .foregroundStyle(WarmTheme.statusLate)
                    }
                    switch step {
                    case 1: routeStep
                    case 2: stopStep
                    default: nameStep
                    }
                }
                .padding(20)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .warmScreenBackground()
            .navigationTitle("手動加路線")
            .navigationBarTitleDisplayMode(.inline)
            .warmSheetChrome()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("關閉") { dismiss() }
                }
            }
        }
    }

    private var stepTitle: String {
        switch step {
        case 1: return poolMode ? "揀併線巴士" : (legs.isEmpty ? "揀巴士路線" : "揀第 2 程轉車")
        case 2: return "揀上車站同落車站"
        default: return "命名並加入通勤檔"
        }
    }

    private var routeStep: some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField("輸入路線號，例如 1A", text: $query)
                .font(.warmRounded(.title3, weight: .semibold))
                .padding(14)
                .background(WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                .onChange(of: query) { _, value in
                    search(value)
                }
            VStack(spacing: 8) {
                    ForEach(Array(routes.enumerated()), id: \.offset) { _, route in
                        Button {
                            openStops(route)
                        } label: {
                            HStack {
                                Text(route.route)
                                    .font(.warmRounded(.title3, weight: .bold))
                                Spacer()
                                Text("往 \(route.destTc)")
                                    .font(.warmRounded(.subheadline))
                                    .foregroundStyle(WarmTheme.textSecondary)
                            }
                            .warmCard()
                        }
                        .buttonStyle(SoftPressButtonStyle())
                    }
            }
        }
    }

    private var stopStep: some View {
        let nearestBoard = nearestSeq(toOrigin: legs.isEmpty)
        let nearestAlight = nearestSeq(toOrigin: false)
        return ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(stops, id: \.seq) { stop in
                        let enabled = boardSeq == nil || stop.seq > (boardSeq ?? 0) || stop.seq == boardSeq
                        Button {
                            pick(stop)
                        } label: {
                            HStack(alignment: .top) {
                                Text("\(stop.seq)")
                                    .font(.warmRounded(.caption, weight: .bold))
                                    .frame(width: 28)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(stop.nameTc)
                                        .font(.warmRounded(.subheadline, weight: .semibold))
                                    if stop.seq == nearestBoard {
                                        Text("離\(legs.isEmpty ? "起點" : "轉車站")最近（約 \(stop.distanceMeters ?? 0)m）")
                                            .font(.warmRounded(.caption))
                                            .foregroundStyle(WarmTheme.accentWarm)
                                    } else if boardSeq != nil && stop.seq == nearestAlight {
                                        Text("離終點最近")
                                            .font(.warmRounded(.caption))
                                            .foregroundStyle(WarmTheme.statusSafe)
                                    }
                                    if stop.nameTc.contains("轉車站") {
                                        Text("大型轉車站")
                                            .font(.warmRounded(.caption))
                                            .foregroundStyle(WarmTheme.statusTight)
                                    }
                                }
                                Spacer()
                                if stop.seq == boardSeq || stop.seq == alightSeq {
                                    Image(systemName: "checkmark.circle.fill")
                                        .foregroundStyle(WarmTheme.accentWarm)
                                }
                            }
                            .opacity(enabled ? 1 : 0.35)
                            .warmCard(active: stop.seq == boardSeq || stop.seq == alightSeq)
                        }
                        .buttonStyle(.plain)
                        .disabled(!enabled && stop.seq != boardSeq)
                        .id(stop.seq)
                    }
                }
            }
            .frame(minHeight: 460)
            .onAppear {
                if let nearestBoard {
                    proxy.scrollTo(nearestBoard, anchor: .center)
                }
            }
        }
    }

    private var nameStep: some View {
        VStack(alignment: .leading, spacing: 12) {
            TextField("路線名稱", text: $planName)
                .font(.warmRounded(.body))
                .padding(12)
                .background(WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            TextField("步行備忘，可留空", text: $walkNote)
                .font(.warmRounded(.body))
                .padding(12)
                .background(WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: 16, style: .continuous))

            Button("+ 加併線巴士") {
                poolMode = true
                resetLegPick()
                step = 1
            }
            .font(.warmRounded(.subheadline, weight: .semibold))
            .foregroundStyle(WarmTheme.accentWarm)

            if legs.count < 2 {
                Button("+ 加第 2 程轉車") {
                    poolMode = false
                    resetLegPick()
                    step = 1
                }
                .font(.warmRounded(.subheadline, weight: .semibold))
                .foregroundStyle(WarmTheme.accentWarm)
            }

            Button("加入此通勤檔") {
                Task { await save() }
            }
            .font(.warmRounded(.headline, weight: .semibold))
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 14)
            .background(WarmTheme.accentWarm, in: Capsule())
        }
    }

    private func search(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            routes = []
            return
        }
        do {
            routes = try store.searchRoutes(trimmed)
        } catch {
            errorText = EngineStore.describe(error)
        }
    }

    private func openStops(_ route: RouteSummary) {
        chosen = route
        let ref = boardFocus()
        do {
            stops = try store.routeStops(route, nearLat: ref.lat, nearLon: ref.lon)
            boardSeq = nil
            alightSeq = nil
            step = 2
        } catch {
            errorText = EngineStore.describe(error)
        }
    }

    private func boardFocus() -> (lat: Double, lon: Double) {
        if let focusLat, let focusLon {
            return (focusLat, focusLon)
        }
        return (profile.origin.lat, profile.origin.lon)
    }

    private func nearestSeq(toOrigin: Bool) -> UInt32? {
        let target: (Double, Double)
        if toOrigin {
            target = boardFocus()
        } else {
            target = (profile.destination.lat, profile.destination.lon)
        }
        return stops.min { lhs, rhs in
            distance(lhs, target) < distance(rhs, target)
        }?.seq
    }

    private func distance(_ stop: StopWithDistance, _ target: (Double, Double)) -> Double {
        let dLat = stop.lat - target.0
        let dLon = stop.lon - target.1
        return dLat * dLat + dLon * dLon
    }

    private func pick(_ stop: StopWithDistance) {
        if boardSeq == nil || stop.seq == boardSeq {
            boardSeq = stop.seq
            alightSeq = nil
            return
        }
        guard let boardSeq, stop.seq > boardSeq else { return }
        alightSeq = stop.seq
        commitLeg()
    }

    private func commitLeg() {
        guard let chosen, let boardSeq, let alightSeq,
              let board = stops.first(where: { $0.seq == boardSeq }),
              let alight = stops.first(where: { $0.seq == alightSeq }) else { return }
        let ride = UInt16(max(8, Int(alightSeq - boardSeq) * 2))
        let option = BusOption(
            operator: chosen.operator,
            route: chosen.route,
            direction: chosen.direction,
            serviceType: chosen.serviceType,
            boardStopId: board.stopId,
            alightStopId: alight.stopId,
            rideMinsTypical: ride,
            rideMinsP85: ride + 8,
            fallbackHeadwayMins: 12
        )
        if poolMode, var last = legs.last {
            if !last.options.contains(where: { $0.route == option.route && $0.direction == option.direction }) {
                last.options.append(option)
            }
            legs[legs.count - 1] = last
        } else {
            legs.append(Leg(walkBeforeMins: legs.isEmpty ? 6 : 4, options: [option], transferOverrideKey: nil))
            focusLat = alight.lat
            focusLon = alight.lon
        }
        planName = legs.map { leg in
            leg.options.map(\.route).joined(separator: " / ")
        }.joined(separator: " ➔ ")
        poolMode = false
        step = 3
    }

    private func resetLegPick() {
        chosen = nil
        stops = []
        boardSeq = nil
        alightSeq = nil
        query = ""
        routes = []
    }

    private func save() async {
        guard !legs.isEmpty else { return }
        var next = profile
        let plan = CommutePlan(
            id: "custom-\(UUID().uuidString)",
            name: planName.isEmpty ? "自訂路線" : planName,
            legs: legs,
            walkAfterMins: 8,
            finalWalkNote: walkNote.isEmpty ? nil : walkNote
        )
        next.pinnedPlans.append(plan)
        do {
            try await store.saveProfile(next)
            onSaved()
            dismiss()
        } catch {
            errorText = EngineStore.describe(error)
        }
    }
}
