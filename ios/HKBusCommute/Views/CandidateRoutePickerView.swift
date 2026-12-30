import SwiftUI

struct CandidateRoutePickerView: View {
    @EnvironmentObject private var store: EngineStore
    @Environment(\.dismiss) private var dismiss

    let profile: CommuteProfile
    var onSaved: () -> Void

    @State private var candidates: [DiscoveredPlanCandidate] = []
    @State private var selected: Set<String> = []
    @State private var loading = true
    @State private var errorText: String?
    @State private var showBuilder = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text("為「\(ProfileNaming.displayName(for: profile))」揀選要顯示的路線")
                        .font(.warmRounded(.title3, weight: .bold))
                    Text("長途已優先搵經轉車站的優惠路線")
                        .font(.warmRounded(.footnote))
                        .foregroundStyle(WarmTheme.textSecondary)

                    if loading {
                        VStack(spacing: 10) {
                            LazyCatView(mood: .peeking, compact: true)
                            Text("懶貓伸懶腰幫你搵路中…")
                                .font(.warmRounded(.subheadline, weight: .semibold))
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 24)
                    }

                    if let errorText {
                        Text(errorText)
                            .font(.warmRounded(.footnote))
                            .foregroundStyle(WarmTheme.statusLate)
                    }

                    ForEach(candidates, id: \.plan.id) { item in
                        Button {
                            toggle(item.plan.id)
                        } label: {
                            candidateCard(item)
                        }
                        .buttonStyle(SoftPressButtonStyle())
                    }

                    Button("+ 唔啱心水？自己手動加一條路線") {
                        showBuilder = true
                    }
                    .font(.warmRounded(.subheadline, weight: .semibold))
                    .foregroundStyle(WarmTheme.accentWarm)
                    .padding(.top, 4)

                    Button("儲存已選路線（\(selected.count) 條）到主畫面") {
                        Task { await save() }
                    }
                    .font(.warmRounded(.headline, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 14)
                    .background(WarmTheme.accentWarm, in: Capsule())
                    .disabled(selected.isEmpty)
                }
                .padding(20)
            }
            .warmScreenBackground()
            .navigationTitle("揀路線")
            .navigationBarTitleDisplayMode(.inline)
            .warmSheetChrome()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("關閉") { dismiss() }
                }
            }
            .sheet(isPresented: $showBuilder) {
                CustomRouteBuilderView(profile: profile) {
                    showBuilder = false
                    onSaved()
                    dismiss()
                }
                .environmentObject(store)
                .warmSheetChrome()
            }
            .task { await load() }
        }
    }

    private func candidateCard(_ item: DiscoveredPlanCandidate) -> some View {
        let on = selected.contains(item.plan.id)
        return HStack(alignment: .top, spacing: 12) {
            Image(systemName: on ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(on ? WarmTheme.accentWarm : WarmTheme.textSecondary)
                .font(.title3)
            VStack(alignment: .leading, spacing: 6) {
                Text("\(item.badgeText) · 約 \(item.estimatedTotalMins) 分鐘")
                    .font(.warmRounded(.subheadline, weight: .semibold))
                    .foregroundStyle(badgeColor(item.category))
                Text(shortSummary(item.summaryLine))
                    .font(.warmRounded(.title3, weight: .bold))
                    .foregroundStyle(WarmTheme.textPrimary)
                Text(detailLine(item))
                    .font(.warmRounded(.footnote))
                    .foregroundStyle(WarmTheme.textSecondary)
            }
            Spacer(minLength: 0)
        }
        .warmCard(active: on)
    }

    private func shortSummary(_ line: String) -> String {
        line.components(separatedBy: " ➔ ").map { leg in
            let routes = leg.components(separatedBy: " / ")
            if routes.count <= 3 { return leg }
            return routes.prefix(3).joined(separator: " / ") + " 等\(routes.count)條"
        }
        .joined(separator: " ➔ ")
    }

    private func detailLine(_ item: DiscoveredPlanCandidate) -> String {
        var parts = ["步行共 \(item.totalWalkMeters)m"]
        if let live = item.liveEtaPreview {
            parts.append(live)
        }
        if case .majorBbiHub = item.category {
            parts.append("轉車站同側換乘")
        } else if case .streetTransfer = item.category {
            parts.append("街道轉乘")
        }
        return parts.joined(separator: " · ")
    }

    private func badgeColor(_ category: TransferCategory) -> Color {
        switch category {
        case .direct, .majorBbiHub:
            return WarmTheme.statusSafe
        case .streetTransfer:
            return WarmTheme.statusTight
        }
    }

    private func toggle(_ id: String) {
        if selected.contains(id) {
            selected.remove(id)
        } else {
            selected.insert(id)
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            candidates = try await store.discoverCandidates(origin: profile.origin, dest: profile.destination)
            selected = Set(candidates.filter(\.isRecommendedDefault).map(\.plan.id))
            if candidates.isEmpty {
                errorText = "附近暫時找不到純巴士方案，可以改用地圖選點或手動加路線。"
            }
        } catch {
            errorText = EngineStore.describe(error)
        }
    }

    private func save() async {
        var next = profile
        let custom = profile.pinnedPlans.filter { $0.id.hasPrefix("custom-") }
        next.pinnedPlans = custom + candidates.filter { selected.contains($0.plan.id) }.map(\.plan)
        do {
            try await store.saveProfile(next)
            onSaved()
            dismiss()
        } catch {
            errorText = EngineStore.describe(error)
        }
    }
}
