import SwiftUI

struct BusCountdownRingView: View {
    let title: String
    let remainingSeconds: TimeInterval
    let arrivalDate: Date?
    let walkMins: Int?
    let kind: NavigationStepKind
    let subtitle: String
    var totalSeconds: TimeInterval = 20 * 60

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private let ringSize: CGFloat = 176
    private let lineWidth: CGFloat = 13

    var body: some View {
        let remaining = max(0, remainingSeconds)
        let seconds = Int(remaining.rounded(.down))
        VStack(spacing: 10) {
            HStack(spacing: 6) {
                timerGlyph(remaining: remaining)
                Text(title)
                    .font(.warmRounded(.subheadline, weight: .medium))
                    .foregroundStyle(WarmTheme.textSecondary)
            }

            ZStack {
                tickMarks
                Circle()
                    .stroke(WarmTheme.cardStroke, lineWidth: lineWidth)
                Circle()
                    .trim(from: 0, to: progress(remaining: remaining))
                    .stroke(
                        AngularGradient(
                            colors: gradientColors(remaining: remaining),
                            center: .center
                        ),
                        style: StrokeStyle(lineWidth: lineWidth, lineCap: .round)
                    )
                    .rotationEffect(.degrees(-90))
                    .animation(WarmMotion.resolved(WarmMotion.snappyTick, reduceMotion: reduceMotion), value: seconds)

                capDot(remaining: remaining)

                VStack(spacing: 4) {
                    Text(displayText(remaining: remaining))
                        .font(.system(size: countdownFontSize(remaining: remaining), weight: .bold, design: .rounded))
                        .monospacedDigit()
                        .contentTransition(.numericText(countsDown: true))
                        .minimumScaleFactor(0.7)
                        .lineLimit(2)
                        .multilineTextAlignment(.center)
                        .foregroundStyle(WarmTheme.textPrimary)
                        .animation(WarmMotion.resolved(WarmMotion.snappyTick, reduceMotion: reduceMotion), value: seconds)
                    if kind == .wait, remaining <= 60, remaining > 0 {
                        Text("就到站啦！")
                            .font(.warmRounded(.caption, weight: .semibold))
                            .foregroundStyle(WarmTheme.statusLate)
                    }
                }
            }
            .frame(width: ringSize, height: ringSize)
            .animation(WarmMotion.resolved(WarmMotion.snappyTick, reduceMotion: reduceMotion), value: tone(remaining: remaining))

            Text(subtitle)
                .font(.warmRounded(.footnote))
                .foregroundStyle(WarmTheme.textSecondary)
                .monospacedDigit()
        }
    }

    @ViewBuilder
    private func timerGlyph(remaining: TimeInterval) -> some View {
        let icon = Image(systemName: glyphName)
            .font(.system(size: 13, weight: .semibold, design: .rounded))
            .foregroundStyle(toneColor(remaining: remaining))
        if reduceMotion {
            icon
        } else if #available(iOS 18.0, *) {
            icon.symbolEffect(.wiggle, isActive: kind == .wait && remaining <= 60 && remaining > 0)
        } else {
            icon.symbolEffect(.pulse, isActive: kind == .wait && remaining <= 60 && remaining > 0)
        }
    }

    private var glyphName: String {
        switch kind {
        case .wait: return "bus.fill"
        case .ride: return "bell.fill"
        case .transferWalk, .finalWalk: return "figure.walk"
        }
    }

    private var tickMarks: some View {
        ZStack {
            ForEach(0..<24, id: \.self) { index in
                Capsule()
                    .fill(WarmTheme.cardStroke.opacity(0.85))
                    .frame(width: 2, height: index.isMultiple(of: 6) ? 8 : 5)
                    .offset(y: -(ringSize / 2) + 18)
                    .rotationEffect(.degrees(Double(index) / 24 * 360))
            }
        }
    }

    private func capDot(remaining: TimeInterval) -> some View {
        let progressValue = progress(remaining: remaining)
        return Circle()
            .fill(toneColor(remaining: remaining))
            .frame(width: 12, height: 12)
            .shadow(color: toneColor(remaining: remaining).opacity(0.55), radius: 5)
            .offset(y: -ringSize / 2)
            .rotationEffect(.degrees(progressValue * 360))
            .opacity(progressValue > 0.01 ? 1 : 0)
            .animation(WarmMotion.resolved(WarmMotion.snappyTick, reduceMotion: reduceMotion), value: Int(remaining.rounded(.down)))
    }

    private func countdownFontSize(remaining: TimeInterval) -> CGFloat {
        if kind == .finalWalk { return 28 }
        if remaining >= 3600 { return 26 }
        return 38
    }

    private func displayText(remaining: TimeInterval) -> String {
        if kind == .finalWalk {
            if let arrivalDate {
                return TimeFormat.hhmm(from: arrivalDate)
            }
            if let walkMins {
                return "步行 \(walkMins) 分"
            }
        }
        let total = Int(remaining.rounded(.down))
        if total >= 3600 {
            let hours = total / 3600
            let mins = (total % 3600) / 60
            return "\(hours)小時\(String(format: "%02d", mins))分"
        }
        let mins = total / 60
        let secs = total % 60
        return String(format: "%02d:%02d", mins, secs)
    }

    private func progress(remaining: TimeInterval) -> CGFloat {
        let window = max(totalSeconds, 1)
        return CGFloat(min(1, remaining / window))
    }

    private func tone(remaining: TimeInterval) -> Int {
        guard kind == .wait else { return 0 }
        if remaining <= 60 { return 2 }
        if remaining <= 180 { return 1 }
        return 0
    }

    private func toneColor(remaining: TimeInterval) -> Color {
        switch tone(remaining: remaining) {
        case 2: return WarmTheme.statusLate
        case 1: return WarmTheme.statusTight
        default: return WarmTheme.accentWarm
        }
    }

    private func gradientColors(remaining: TimeInterval) -> [Color] {
        switch tone(remaining: remaining) {
        case 2:
            return [WarmTheme.statusTight, WarmTheme.statusLate, WarmTheme.statusLate]
        case 1:
            return [Color(hex: 0xF0C36A), WarmTheme.statusTight, WarmTheme.accentWarm]
        default:
            return [Color(hex: 0xF0C36A), WarmTheme.accentWarm, Color(hex: 0xC56E38)]
        }
    }
}

struct ArrivalSparkleCanvas: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        if reduceMotion {
            EmptyView()
        } else {
            TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: false)) { context in
                Canvas { canvas, size in
                    let t = context.date.timeIntervalSinceReferenceDate
                    for index in 0..<14 {
                        let seed = Double(index) * 1.7
                        let cycle = (t * 0.35 + seed).truncatingRemainder(dividingBy: 1)
                        let x = size.width * (0.18 + 0.64 * fract(sin(seed * 12.9898) * 43758.5453))
                        let y = size.height * (0.72 - cycle * 0.62)
                        let alpha = 1 - cycle
                        let isPaw = index.isMultiple(of: 3)
                        if isPaw {
                            drawPaw(in: &canvas, at: CGPoint(x: x, y: y), alpha: alpha)
                        } else {
                            drawStar(in: &canvas, at: CGPoint(x: x, y: y), alpha: alpha, scale: 0.7 + CGFloat(index % 3) * 0.15)
                        }
                    }
                }
            }
            .allowsHitTesting(false)
        }
    }

    private func fract(_ value: Double) -> Double {
        value - floor(value)
    }

    private func drawStar(in canvas: inout GraphicsContext, at point: CGPoint, alpha: Double, scale: CGFloat) {
        var path = Path()
        let r: CGFloat = 5 * scale
        for i in 0..<5 {
            let angle = Double(i) * 4 * .pi / 5 - .pi / 2
            let p = CGPoint(x: point.x + CGFloat(cos(angle)) * r, y: point.y + CGFloat(sin(angle)) * r)
            if i == 0 { path.move(to: p) } else { path.addLine(to: p) }
        }
        path.closeSubpath()
        canvas.fill(path, with: .color(WarmTheme.statusTight.opacity(0.35 + alpha * 0.55)))
    }

    private func drawPaw(in canvas: inout GraphicsContext, at point: CGPoint, alpha: Double) {
        let color = WarmTheme.accentWarm.opacity(0.28 + alpha * 0.5)
        canvas.fill(Path(ellipseIn: CGRect(x: point.x - 4, y: point.y - 2, width: 8, height: 6)), with: .color(color))
        canvas.fill(Path(ellipseIn: CGRect(x: point.x - 6, y: point.y - 7, width: 3.4, height: 3.4)), with: .color(color))
        canvas.fill(Path(ellipseIn: CGRect(x: point.x - 1.7, y: point.y - 8.4, width: 3.4, height: 3.4)), with: .color(color))
        canvas.fill(Path(ellipseIn: CGRect(x: point.x + 2.6, y: point.y - 7, width: 3.4, height: 3.4)), with: .color(color))
    }
}
