import SwiftUI

private struct PetSquish: Equatable {
    var x: CGFloat = 1
    var y: CGFloat = 1
}

struct LazyCatView: View {
    let mood: CatMoodState
    var compact: Bool = false
    var guidingKind: NavigationStepKind? = nil
    var bounceTrigger: Int = 0
    var onPet: (() -> Void)? = nil

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var breathing = false
    @State private var bounce = false
    @State private var petCount = 0

    var body: some View {
        ZStack(alignment: .bottom) {
            Ellipse()
                .fill(WarmTheme.rug)
                .frame(width: compact ? 78 : 132, height: compact ? 14 : 20)
                .blur(radius: compact ? 1.2 : 1.8)
                .opacity(0.92)
                .offset(y: compact ? 1 : 2)

            catImage
                .padding(.bottom, compact ? 4 : 6)

            if showsZzz {
                zzzCluster
                    .offset(x: compact ? 30 : 68, y: compact ? -50 : -118)
            }
        }
        .frame(height: compact ? 92 : 200)
        .contentShape(Rectangle())
        .onTapGesture { pet() }
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel("摸摸懶貓")
        .animation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion), value: mood)
        .onAppear { startIdleMotion() }
        .onChange(of: mood) { _, newValue in
            if newValue == .wakingUp {
                playWakeBounce()
            }
        }
        .onChange(of: bounceTrigger) { _, _ in
            playWakeBounce()
        }
    }

    private var catImage: some View {
        let reduce = reduceMotion
        return Image(assetName)
            .resizable()
            .scaledToFit()
            .frame(width: compact ? 78 : 176, height: compact ? 78 : 176)
            .scaleEffect(
                x: 1,
                y: reduce ? 1 : (breathing ? 1.03 : 0.98),
                anchor: .bottom
            )
            .offset(y: bounce && !reduce ? -8 : 0)
            .keyframeAnimator(initialValue: PetSquish(), trigger: petCount) { content, value in
                content.scaleEffect(x: reduce ? 1 : value.x, y: reduce ? 1 : value.y, anchor: .bottom)
            } keyframes: { _ in
                KeyframeTrack(\.x) {
                    SpringKeyframe(1.08, duration: 0.12)
                    SpringKeyframe(0.98, duration: 0.16)
                    SpringKeyframe(1.0, duration: 0.2)
                }
                KeyframeTrack(\.y) {
                    SpringKeyframe(0.90, duration: 0.12)
                    SpringKeyframe(1.04, duration: 0.16)
                    SpringKeyframe(1.0, duration: 0.2)
                }
            }
            .id(assetName)
            .transition(reduceMotion ? .opacity : .scale.combined(with: .opacity))
    }

    @ViewBuilder
    private var zzzCluster: some View {
        if reduceMotion {
            Text("z Z z")
                .font(.warmRounded(size: compact ? 13 : 18, weight: .semibold))
                .foregroundStyle(WarmTheme.textSecondary.opacity(0.7))
        } else {
            TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: false)) { context in
                let t = context.date.timeIntervalSinceReferenceDate
                HStack(alignment: .bottom, spacing: compact ? 3 : 5) {
                    ForEach(0..<3, id: \.self) { index in
                        let phase = staggeredPhase(t, index: index)
                        Text(index == 1 ? "Z" : "z")
                            .font(.warmRounded(size: compact ? 13 + CGFloat(index) : 17 + CGFloat(index) * 2, weight: .bold))
                            .foregroundStyle(WarmTheme.accentWarm.opacity(0.82))
                            .offset(y: -phase * (compact ? 10 : 16))
                            .rotationEffect(.degrees((phase - 0.5) * 16))
                            .opacity(0.42 + (1 - phase) * 0.58)
                    }
                }
            }
        }
    }

    private var showsZzz: Bool {
        mood == .sleeping || mood == .arrived
    }

    private var assetName: String {
        if mood == .guiding {
            switch guidingKind {
            case .transferWalk, .finalWalk:
                return "cat_walk"
            default:
                return "cat_sit"
            }
        }
        return mood.assetName
    }

    private func staggeredPhase(_ time: TimeInterval, index: Int) -> Double {
        let cycle = 2.4
        let shifted = time / cycle + Double(index) * 0.28
        return shifted.truncatingRemainder(dividingBy: 1)
    }

    private func startIdleMotion() {
        guard !reduceMotion else { return }
        withAnimation(WarmMotion.breath) {
            breathing = true
        }
    }

    private func playWakeBounce() {
        guard !reduceMotion else { return }
        bounce = false
        withAnimation(WarmMotion.softBounce) {
            bounce = true
        }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(280))
            withAnimation(WarmMotion.softBounce) {
                bounce = false
            }
        }
    }

    private func pet() {
        petCount += 1
        WarmHaptics.petCat()
        onPet?()
    }
}

struct CatSpeechBubble: View {
    let text: String
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            Text(text)
                .font(.warmRounded(.subheadline))
                .foregroundStyle(WarmTheme.textPrimary)
                .multilineTextAlignment(.center)
                .lineSpacing(4)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .background(WarmTheme.bgCard, in: Capsule())
                .overlay(Capsule().stroke(WarmTheme.cardStroke, lineWidth: 1))
                .shadow(color: Color(hex: 0xC9B8A2, alpha: 0.16), radius: 8, y: 3)

            BubbleTail()
                .fill(WarmTheme.bgCard)
                .overlay(
                    BubbleTail()
                        .stroke(WarmTheme.cardStroke, lineWidth: 1)
                )
                .frame(width: 16, height: 10)
                .offset(y: -1)
        }
        .id(text)
        .transition(
            reduceMotion
                ? .opacity
                : .scale(scale: 0.92).combined(with: .opacity)
        )
        .animation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion), value: text)
    }
}

private struct BubbleTail: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: CGPoint(x: rect.minX, y: rect.minY))
        path.addQuadCurve(
            to: CGPoint(x: rect.maxX, y: rect.minY),
            control: CGPoint(x: rect.midX, y: rect.maxY + 3)
        )
        path.closeSubpath()
        return path
    }
}
