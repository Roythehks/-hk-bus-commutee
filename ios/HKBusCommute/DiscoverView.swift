import SwiftUI

struct DiscoverView: View {
    @EnvironmentObject private var store: EngineStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var arriveAt = DiscoverView.defaultArriveAt()
    @State private var catMood: CatMoodState = .sleeping
    @State private var waking = false
    @State private var activePlan: PlanEvaluation?
    @State private var petTick = 0
    @State private var petSpeech: String?

    var body: some View {
        NavigationStack {
            VStack(spacing: 16) {
                VStack(alignment: .leading, spacing: 12) {
                    VStack(spacing: 8) {
                        CatSpeechBubble(text: petSpeech ?? discoverSpeech)
                        LazyCatView(mood: catMood, compact: true, onPet: petTheCat)
                        Text("揀一個到達時間，搵出大約那時抵達的純巴士方案。")
                            .font(.warmRounded(.footnote))
                            .foregroundStyle(WarmTheme.textSecondary)
                            .lineSpacing(4)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    HStack {
                        Text("到達時間")
                            .font(.warmRounded(.subheadline, weight: .medium))
                        DatePicker(
                            "到達時間",
                            selection: $arriveAt,
                            displayedComponents: .hourAndMinute
                        )
                        .labelsHidden()
                        .datePickerStyle(.compact)
                        .environment(\.locale, Locale(identifier: "zh_HK"))
                        .environment(\.timeZone, TimeZone(identifier: "Asia/Hong_Kong") ?? .current)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(WarmTheme.bgCard, in: Capsule())
                        .overlay(Capsule().stroke(WarmTheme.cardStroke, lineWidth: 1))
                        Spacer()
                        Button("開始搵路") {
                            catMood = .peeking
                            Task {
                                await store.discover(deadline: deadline)
                                catMood = .sleeping
                            }
                        }
                        .font(.warmRounded(.subheadline, weight: .semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                        .background(WarmTheme.accentWarm, in: Capsule())
                        .buttonStyle(SoftPressButtonStyle())
                        .disabled(store.isBusy)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 12)

                ScrollView {
                    LazyVStack(spacing: 14) {
                        ForEach(Array(store.discoverPlans.enumerated()), id: \.element.planId) { index, plan in
                            Button {
                                wakeAndOpen(plan)
                            } label: {
                                RouteSummaryCardView(plan: plan, recommended: index == 0)
                            }
                            .buttonStyle(SoftPressButtonStyle())
                            .disabled(waking)
                        }
                    }
                    .padding(.horizontal, 20)
                    .padding(.bottom, 96)
                }
                .contentMargins(.bottom, 56, for: .scrollContent)
                .overlay(alignment: .bottom) {
                    LinearGradient(
                        colors: [WarmTheme.bgCanvas.opacity(0), WarmTheme.bgCanvas],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                    .frame(height: 64)
                    .allowsHitTesting(false)
                }
            }
            .warmScreenBackground()
            .navigationTitle("任意搵路")
            .navigationBarTitleDisplayMode(.inline)
            .warmNavigationChrome()
            .fullScreenCover(item: $activePlan, onDismiss: {
                catMood = .sleeping
                waking = false
            }) { plan in
                ActiveNavigationView(plan: plan, source: .discover(deadline: deadline))
                    .environmentObject(store)
            }
        }
    }

    private var deadline: String {
        TimeFormat.hhmm(from: arriveAt)
    }

    private static func defaultArriveAt() -> Date {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Asia/Hong_Kong") ?? .current
        var parts = calendar.dateComponents([.year, .month, .day], from: Date())
        parts.hour = 18
        parts.minute = 0
        return calendar.date(from: parts) ?? Date()
    }

    private var discoverSpeech: String {
        CatSpeechBank.line(for: catMood, status: store.discoverPlans.first?.status, step: nil, tick: petTick)
    }

    private func petTheCat() {
        petTick += 1
        withAnimation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion)) {
            petSpeech = CatSpeechBank.petLine(tick: petTick)
        }
    }

    private func wakeAndOpen(_ plan: PlanEvaluation) {
        guard !waking else { return }
        waking = true
        catMood = .wakingUp
        WarmHaptics.cardTap()
        WarmHaptics.wakeCat()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(600))
            activePlan = plan
        }
    }
}

struct SettingsView: View {
    @EnvironmentObject private var store: EngineStore

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("通勤檔")
                            .font(.warmRounded(.headline, weight: .semibold))
                        Picker("目前設定檔", selection: Binding(
                            get: { store.profileId },
                            set: { newValue in
                                Task { await store.switchProfile(newValue) }
                            }
                        )) {
                            ForEach(store.profiles, id: \.id) { profile in
                                Text(ProfileNaming.displayName(for: profile)).tag(profile.id)
                            }
                        }
                        .pickerStyle(.menu)
                        Button("生成回程設定檔 homebound") {
                            Task { await store.makeHomeboundProfile() }
                        }
                        .font(.warmRounded(.subheadline, weight: .semibold))
                        .foregroundStyle(WarmTheme.accentWarm)
                        .buttonStyle(SoftPressButtonStyle())
                    }
                    .warmCard()

                    VStack(alignment: .leading, spacing: 8) {
                        Text("狀態")
                            .font(.warmRounded(.headline, weight: .semibold))
                        Text(store.statusText)
                            .font(.warmRounded(.subheadline))
                            .foregroundStyle(WarmTheme.textSecondary)
                        if let updated = store.lastUpdated {
                            Text("上次更新 \(TimeFormat.hhmm(from: updated))")
                                .font(.warmRounded(.footnote))
                                .foregroundStyle(WarmTheme.textSecondary)
                                .monospacedDigit()
                        }
                        if let error = store.errorText {
                            Text(error)
                                .font(.warmRounded(.footnote))
                                .foregroundStyle(WarmTheme.statusLate)
                        }
                    }
                    .warmCard()
                }
                .padding(20)
                .padding(.bottom, 36)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .contentMargins(.bottom, 28, for: .scrollContent)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .warmScreenBackground()
            .navigationTitle("設定")
            .navigationBarTitleDisplayMode(.inline)
            .warmNavigationChrome()
        }
        .warmScreenBackground()
    }
}
