import SwiftUI

enum NavigationPlanSource {
    case profile
    case discover(deadline: String?)
}

struct ActiveNavigationView: View {
    @EnvironmentObject private var store: EngineStore
    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    let source: NavigationPlanSource
    @State private var plan: PlanEvaluation
    @State private var steps: [NavigationStep]
    @State private var stepIndex = 0
    @State private var catMood: CatMoodState = .guiding
    @State private var speechTick = 0
    @State private var petTick = 0
    @State private var petSpeech: String?
    @State private var showMap = false
    @State private var recalculating = false
    @State private var revealed = false
    @State private var catBounce = 0
    @State private var celebrating = false

    init(plan: PlanEvaluation, source: NavigationPlanSource) {
        self.source = source
        _plan = State(initialValue: plan)
        _steps = State(initialValue: NavigationStepBuilder.buildSteps(from: plan))
    }

    var body: some View {
        VStack(spacing: 0) {
            topBar
                .opacity(revealed ? 1 : 0)
                .offset(y: reduceMotion || revealed ? 0 : -8)
                .animation(WarmMotion.stagger(0, reduceMotion: reduceMotion), value: revealed)

            progressBar
                .padding(.horizontal, 20)
                .padding(.top, 8)
                .opacity(revealed ? 1 : 0)
                .animation(WarmMotion.stagger(0, reduceMotion: reduceMotion), value: revealed)

            if let step = currentStep {
                TimelineView(.periodic(from: .now, by: 1.0)) { context in
                    stepPage(step, now: context.date)
                }
                .id(step.id)
                .transition(stepTransition)
                .padding(.horizontal, 20)
            }

            bottomBar
                .opacity(revealed ? 1 : 0)
                .offset(y: reduceMotion || revealed ? 0 : 16)
                .animation(WarmMotion.stagger(3, reduceMotion: reduceMotion), value: revealed)
        }
        .warmScreenBackground()
        .overlay {
            if celebrating {
                ArrivalSparkleCanvas()
                    .ignoresSafeArea()
            }
        }
        .task { await pollETA() }
        .onAppear { playReveal() }
        .onReceive(Timer.publish(every: 4.5, on: .main, in: .common).autoconnect()) { _ in
            speechTick += 1
            if petSpeech != nil, speechTick.isMultiple(of: 2) {
                petSpeech = nil
            }
        }
        .modifier(ZoomCoverModifier())
    }

    private var currentStep: NavigationStep? {
        guard steps.indices.contains(stepIndex) else { return nil }
        return steps[stepIndex]
    }

    private var stepTransition: AnyTransition {
        if reduceMotion { return .opacity }
        return .asymmetric(
            insertion: .move(edge: .trailing).combined(with: .opacity).combined(with: .scale(scale: 0.96)),
            removal: .move(edge: .leading).combined(with: .opacity).combined(with: .scale(scale: 0.96))
        )
    }

    private var topBar: some View {
        HStack {
            Button {
                dismiss()
            } label: {
                Text("✕ 返去再瞓")
                    .font(.warmRounded(.subheadline, weight: .semibold))
                    .foregroundStyle(WarmTheme.textPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(WarmTheme.bgCard, in: Capsule())
                    .overlay(Capsule().stroke(WarmTheme.cardStroke, lineWidth: 1))
            }
            .buttonStyle(SoftPressButtonStyle())
            Spacer()
            Text("第 \(min(stepIndex + 1, max(steps.count, 1))) 步 / 共 \(steps.count) 步")
                .font(.warmRounded(.subheadline, weight: .medium))
                .foregroundStyle(WarmTheme.textSecondary)
                .monospacedDigit()
                .contentTransition(.numericText())
                .animation(WarmMotion.resolved(WarmMotion.snappyTick, reduceMotion: reduceMotion), value: stepIndex)
        }
        .padding(.horizontal, 20)
        .padding(.top, 12)
    }

    private var progressBar: some View {
        HStack(spacing: 6) {
            ForEach(steps.indices, id: \.self) { index in
                Capsule()
                    .fill(index <= stepIndex ? WarmTheme.accentWarm : WarmTheme.cardStroke)
                    .frame(height: 6)
            }
        }
        .animation(WarmMotion.resolved(WarmMotion.snappyTick, reduceMotion: reduceMotion), value: stepIndex)
    }

    private func stepPage(_ step: NavigationStep, now: Date) -> some View {
        let remaining = NavigationStepBuilder.remainingSeconds(for: step, at: now)
        let remainingMins = NavigationStepBuilder.remainingMinutes(for: step, at: now)
        return ScrollView {
            VStack(spacing: 12) {
                CatSpeechBubble(
                    text: petSpeech ?? CatSpeechBank.line(
                        for: catMood,
                        status: plan.status,
                        step: step,
                        tick: speechTick,
                        remainingMins: remainingMins
                    )
                )
                .padding(.top, 8)
                .opacity(revealed ? 1 : 0)
                .animation(WarmMotion.stagger(1, reduceMotion: reduceMotion), value: revealed)

                ZStack {
                    LazyCatView(
                        mood: catMood,
                        compact: true,
                        guidingKind: step.kind,
                        bounceTrigger: catBounce,
                        onPet: petTheCat
                    )
                    if celebrating {
                        ArrivalSparkleCanvas()
                            .frame(height: 120)
                    }
                }
                .opacity(revealed ? 1 : 0)
                .scaleEffect(reduceMotion || revealed ? 1 : 0.96)
                .animation(WarmMotion.stagger(1, reduceMotion: reduceMotion), value: revealed)

                if step.kind == .wait && !step.served {
                    VStack(spacing: 8) {
                        Text("暫無班次")
                            .font(.warmRounded(.title, weight: .bold))
                            .foregroundStyle(WarmTheme.textPrimary)
                        Text(timerSubtitle(step))
                            .font(.warmRounded(.footnote))
                            .foregroundStyle(WarmTheme.textSecondary)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 28)
                    .opacity(revealed ? 1 : 0)
                    .animation(WarmMotion.stagger(1, reduceMotion: reduceMotion), value: revealed)
                } else if step.kind == .wait, isPlannedLater(step) {
                    VStack(spacing: 8) {
                        Text(step.targetDate.map(TimeFormat.hhmm(from:)) ?? "--:--")
                            .font(.warmRounded(.title, weight: .bold))
                            .monospacedDigit()
                            .foregroundStyle(WarmTheme.textPrimary)
                        Text("預計上車時間，出發前再核對實時班次")
                            .font(.warmRounded(.footnote))
                            .foregroundStyle(WarmTheme.textSecondary)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 28)
                    .opacity(revealed ? 1 : 0)
                    .animation(WarmMotion.stagger(1, reduceMotion: reduceMotion), value: revealed)
                } else {
                    BusCountdownRingView(
                        title: step.timerTitle,
                        remainingSeconds: remaining,
                        arrivalDate: step.arrivalDate,
                        walkMins: step.walkMins,
                        kind: step.kind,
                        subtitle: timerSubtitle(step),
                        totalSeconds: NavigationStepBuilder.countdownWindow(for: step)
                    )
                    .opacity(revealed ? 1 : 0)
                    .animation(WarmMotion.stagger(1, reduceMotion: reduceMotion), value: revealed)
                }

                focusCard(step)
                    .opacity(revealed ? 1 : 0)
                    .offset(y: reduceMotion || revealed ? 0 : 12)
                    .animation(WarmMotion.stagger(2, reduceMotion: reduceMotion), value: revealed)
            }
            .padding(.bottom, 28)
        }
    }

    private func focusCard(_ step: NavigationStep) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(step.title)
                .font(.warmRounded(.caption, weight: .semibold))
                .foregroundStyle(WarmTheme.accentWarm)
            Text(step.headline)
                .font(.warmRounded(.title2, weight: .bold))
                .foregroundStyle(WarmTheme.textPrimary)
                .lineSpacing(4)

            if step.kind == .wait {
                routeBadge(step)
            }

            if step.kind == .ride, let prev = step.prevStopName, !prev.isEmpty {
                HStack(spacing: 8) {
                    Text("見到")
                        .font(.warmRounded(.body, weight: .medium))
                    Text(prev)
                        .font(.warmRounded(.headline, weight: .bold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(WarmTheme.accentWarm, in: Capsule())
                    Text("即準備按鐘")
                        .font(.warmRounded(.body, weight: .medium))
                }
                .foregroundStyle(WarmTheme.textPrimary)
            }

            if step.kind == .transferWalk, let guide = step.guide {
                CompassGuideCardView(guide: guide)
            }

            ForEach(step.detailLines, id: \.self) { line in
                Text(line)
                    .font(.warmRounded(.body))
                    .foregroundStyle(WarmTheme.textSecondary)
                    .lineSpacing(4)
            }

            if step.kind == .finalWalk, let guide = step.guide {
                Button(showMap ? "收起步行地圖" : "展開步行地圖") {
                    withAnimation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion)) {
                        showMap.toggle()
                    }
                }
                .font(.warmRounded(.subheadline, weight: .semibold))
                .foregroundStyle(WarmTheme.accentWarm)

                if showMap {
                    WalkMapView(guide: guide)
                        .frame(height: 220)
                        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                }
            }

            if let note = step.landmarkNote,
               step.kind != .transferWalk,
               step.kind != .ride,
               !step.detailLines.contains(where: { $0.contains(note) }) {
                Text("貼士：\(note)")
                    .font(.warmRounded(.footnote))
                    .foregroundStyle(WarmTheme.textSecondary)
                    .lineSpacing(4)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .warmCard(active: true)
        .clipped()
    }

    private func routeBadge(_ step: NavigationStep) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(step.routeLabel)
                .font(.warmRounded(.headline, weight: .bold))
                .foregroundStyle(.white)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(WarmTheme.accentWarm, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                .fixedSize(horizontal: false, vertical: true)
                .lineLimit(2)
            if let bay = step.boardBayCode, !bay.isEmpty {
                Text("月台 \(bay)")
                    .font(.warmRounded(.subheadline, weight: .semibold))
                    .foregroundStyle(WarmTheme.textPrimary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(WarmTheme.bgCardActive, in: Capsule())
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var bottomBar: some View {
        VStack(spacing: 10) {
            Button(currentStep?.primaryAction ?? "下一步") {
                if currentStep?.served == false {
                    dismiss()
                } else {
                    advance()
                }
            }
            .buttonStyle(WarmCapsuleButtonStyle())

            if currentStep?.kind == .wait, currentStep?.served != false {
                Button("錯過咗呢班？重新計算下一班") {
                    Task { await recalculate() }
                }
                .font(.warmRounded(.footnote, weight: .medium))
                .foregroundStyle(WarmTheme.textSecondary)
                .disabled(recalculating)
            }
        }
        .padding(.horizontal, 20)
        .padding(.top, 8)
        .padding(.bottom, 18)
        .frame(maxWidth: .infinity)
        .background(WarmTheme.bgCanvas)
        .zIndex(1)
    }

    private func isPlannedLater(_ step: NavigationStep) -> Bool {
        guard step.served, let target = step.targetDate else { return false }
        return target.timeIntervalSinceNow > 90 * 60
    }

    private func timerSubtitle(_ step: NavigationStep) -> String {
        switch step.kind {
        case .wait:
            if !step.served {
                return "尾班已過或未有下一班"
            }
            let time = step.targetDate.map(TimeFormat.hhmm(from:)) ?? "--:--"
            let gps = step.confidence?.label ?? ""
            return "預計 \(time) 上車 · \(gps)"
        case .ride:
            return "落車 \(step.alightStopName)"
        case .transferWalk:
            return "步行約 \(step.walkMins ?? 0) 分鐘後轉車"
        case .finalWalk:
            return "剩餘步行約 \(step.walkMins ?? 0) 分鐘"
        }
    }

    private func playReveal() {
        revealed = false
        withAnimation(WarmMotion.stagger(0, reduceMotion: reduceMotion)) {
            revealed = true
        }
    }

    private func petTheCat() {
        petTick += 1
        withAnimation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion)) {
            petSpeech = CatSpeechBank.petLine(tick: petTick)
        }
    }

    private func advance() {
        WarmHaptics.stepChange()
        catBounce += 1
        if stepIndex >= steps.count - 1 {
            celebrating = true
            catMood = .arrived
            WarmHaptics.arrived()
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(reduceMotion ? 400 : 1100))
                dismiss()
            }
            return
        }
        withAnimation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion)) {
            stepIndex += 1
            showMap = false
            petSpeech = nil
        }
    }

    private func pollETA() async {
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(45))
            await refreshKeepingStep()
        }
    }

    private func recalculate() async {
        recalculating = true
        await refreshKeepingStep()
        recalculating = false
    }

    private func refreshKeepingStep() async {
        let latestPlans: [PlanEvaluation]
        switch source {
        case .profile:
            latestPlans = await store.refreshQuietly()
        case .discover(let deadline):
            latestPlans = await store.rediscoverQuietly(deadline: deadline)
        }
        guard let updated = latestPlans.first(where: { $0.planId == plan.planId }) ?? latestPlans.first else {
            return
        }
        let kept = stepIndex
        plan = updated
        steps = NavigationStepBuilder.buildSteps(from: updated)
        stepIndex = min(kept, max(steps.count - 1, 0))
    }
}

private struct ZoomCoverModifier: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content.presentationBackground(WarmTheme.bgCanvas)
        } else {
            content
        }
    }
}
