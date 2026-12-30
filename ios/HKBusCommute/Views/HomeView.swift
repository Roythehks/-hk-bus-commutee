import SwiftUI

struct HomeView: View {
    @EnvironmentObject private var store: EngineStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var catMood: CatMoodState = .sleeping
    @State private var speechTick = 0
    @State private var petTick = 0
    @State private var petSpeech: String?
    @State private var waking = false
    @State private var activePlan: PlanEvaluation?
    @State private var peekingPlanId: String?
    @State private var showProfiles = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: WarmTheme.sectionSpacing) {
                    header
                    speechAndCat
                    routeSection
                }
                .padding(.horizontal, 20)
                .padding(.top, 8)
                .padding(.bottom, 36)
            }
            .contentMargins(.bottom, 28, for: .scrollContent)
            .overlay(alignment: .bottom) { bottomFade }
            .warmScreenBackground()
            .refreshable {
                catMood = .peeking
                await store.refreshIgnoringError()
                if activePlan == nil { catMood = .sleeping }
            }
            .sheet(isPresented: $showProfiles) {
                ProfileSwitcherSheet()
                    .environmentObject(store)
                    .warmSheetChrome()
            }
            .fullScreenCover(item: $activePlan, onDismiss: {
                catMood = .sleeping
                waking = false
                petSpeech = nil
            }) { plan in
                ActiveNavigationView(plan: plan, source: .profile)
                    .environmentObject(store)
            }
        }
        .onReceive(Timer.publish(every: 4.5, on: .main, in: .common).autoconnect()) { _ in
            speechTick += 1
            if petSpeech != nil, speechTick.isMultiple(of: 2) {
                withAnimation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion)) {
                    petSpeech = nil
                }
            }
        }
    }

    private var header: some View {
        HStack {
            Button {
                showProfiles = true
            } label: {
                HStack(spacing: 6) {
                    Text(profileTitle(store.profileId))
                    Image(systemName: "chevron.down")
                        .font(.caption.weight(.semibold))
                }
                .font(.warmRounded(.subheadline, weight: .semibold))
                .foregroundStyle(WarmTheme.textPrimary)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(WarmTheme.bgCard, in: Capsule())
                .overlay(Capsule().stroke(WarmTheme.cardStroke, lineWidth: 1))
            }
            .buttonStyle(SoftPressButtonStyle())

            Spacer()

            Button {
                catMood = .peeking
                Task {
                    await store.refreshIgnoringError()
                    if activePlan == nil { catMood = .sleeping }
                }
            } label: {
                Image(systemName: "arrow.clockwise")
                    .font(.headline)
                    .foregroundStyle(WarmTheme.accentWarm)
                    .padding(10)
                    .background(WarmTheme.bgCard, in: Circle())
                    .overlay(Circle().stroke(WarmTheme.cardStroke, lineWidth: 1))
            }
            .buttonStyle(SoftPressButtonStyle())
            .disabled(store.isBusy || waking)
        }
    }

    private var speechAndCat: some View {
        VStack(spacing: 8) {
            CatSpeechBubble(text: petSpeech ?? currentSpeech)
            LazyCatView(mood: catMood, onPet: petTheCat)
            if store.isBusy && store.plans.isEmpty {
                Text(store.statusText)
                    .font(.warmRounded(.footnote))
                    .foregroundStyle(WarmTheme.textSecondary)
            }
            if let error = store.errorText {
                Text(error)
                    .font(.warmRounded(.footnote))
                    .foregroundStyle(WarmTheme.statusLate)
                    .multilineTextAlignment(.center)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 8)
    }

    private var routeSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("今日揀邊條？（點一下叫醒佢出發）")
                .font(.warmRounded(.headline, weight: .semibold))
                .foregroundStyle(WarmTheme.textPrimary)

            if store.profiles.isEmpty {
                Button {
                    showProfiles = true
                } label: {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("先新增通勤地點")
                            .font(.warmRounded(.headline, weight: .semibold))
                            .foregroundStyle(WarmTheme.textPrimary)
                        Text("設定起點與終點後，就可以揀路線出門。")
                            .font(.warmRounded(.footnote))
                            .foregroundStyle(WarmTheme.textSecondary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .warmCard()
                }
                .buttonStyle(SoftPressButtonStyle())
            }

            ForEach(Array(store.plans.enumerated()), id: \.element.planId) { index, plan in
                Button {
                    wakeAndOpen(plan)
                } label: {
                    RouteSummaryCardView(plan: plan, recommended: index == 0)
                }
                .buttonStyle(SoftPressButtonStyle())
                .disabled(waking)
                .simultaneousGesture(
                    LongPressGesture(minimumDuration: 0.35).onChanged { _ in
                        catMood = .peeking
                        peekingPlanId = plan.planId
                    }
                    .onEnded { _ in
                        if activePlan == nil && !waking {
                            catMood = .sleeping
                        }
                        peekingPlanId = nil
                    }
                )
            }
        }
    }

    private var currentSpeech: String {
        if store.plans.first?.legs.first?.served == false {
            return "而家未有班次，聽朝先再出門。"
        }
        return CatSpeechBank.line(
            for: catMood,
            status: store.plans.first?.status,
            step: nil,
            tick: speechTick
        )
    }

    private var bottomFade: some View {
        LinearGradient(
            colors: [WarmTheme.bgCanvas.opacity(0), WarmTheme.bgCanvas],
            startPoint: .top,
            endPoint: .bottom
        )
        .frame(height: 52)
        .allowsHitTesting(false)
    }

    private func profileTitle(_ id: String) -> String {
        if let profile = store.profiles.first(where: { $0.id == id }) {
            let deadline = profile.deadlineHhmm.map { " · \($0)" } ?? ""
            return "\(ProfileNaming.displayName(for: profile))\(deadline)"
        }
        return "尚未設定通勤"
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

extension PlanEvaluation: Identifiable {
    public var id: String { planId }
}
