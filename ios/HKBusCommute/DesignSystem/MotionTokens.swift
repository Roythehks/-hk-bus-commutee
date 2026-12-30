import SwiftUI
import UIKit

enum WarmMotion {
    /// Slow idle breathing cycle for the sleeping cat and standby chrome.
    static let breathDuration: TimeInterval = 3.2
    static let breath: Animation = .easeInOut(duration: breathDuration / 2).repeatForever(autoreverses: true)

    /// Card entrance, speech-bubble pop, and cat wake bounce.
    static let softBounce: Animation = .spring(response: 0.45, dampingFraction: 0.68)

    /// Press-down squish and release rebound for cards and buttons.
    static let pressSquish: Animation = .spring(response: 0.25, dampingFraction: 0.62)

    /// Countdown digits and progress-bar ticks.
    static let snappyTick: Animation = .snappy(duration: 0.32)

    /// Gentle opacity fallback when Reduce Motion is on.
    static let reduceFade: Animation = .easeInOut(duration: 0.22)

    static let staggerStep: TimeInterval = 0.06

    static func resolved(_ animation: Animation, reduceMotion: Bool) -> Animation {
        reduceMotion ? reduceFade : animation
    }

    static func stagger(_ index: Int, reduceMotion: Bool) -> Animation {
        resolved(softBounce, reduceMotion: reduceMotion).delay(reduceMotion ? 0 : staggerStep * Double(index))
    }
}

enum WarmHaptics {
    @MainActor
    static func cardTap() {
        UIImpactFeedbackGenerator(style: .soft).impactOccurred()
    }

    @MainActor
    static func petCat() {
        UIImpactFeedbackGenerator(style: .soft).impactOccurred(intensity: 0.7)
    }

    @MainActor
    static func wakeCat() {
        let first = UIImpactFeedbackGenerator(style: .soft)
        first.prepare()
        first.impactOccurred()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(180))
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        }
    }

    @MainActor
    static func stepChange() {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    @MainActor
    static func arrived() {
        UINotificationFeedbackGenerator().notificationOccurred(.success)
    }
}

struct SoftPressButtonStyle: ButtonStyle {
    var pressedScale: CGFloat = 0.97
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(reduceMotion ? 1 : (configuration.isPressed ? pressedScale : 1))
            .shadow(
                color: Color(hex: 0xC9B8A2, alpha: configuration.isPressed ? 0.08 : 0.18),
                radius: configuration.isPressed ? 4 : 10,
                y: configuration.isPressed ? 1 : 4
            )
            .animation(WarmMotion.resolved(WarmMotion.pressSquish, reduceMotion: reduceMotion), value: configuration.isPressed)
    }
}

extension Animation {
    static func warm(_ animation: Animation, reduceMotion: Bool) -> Animation {
        WarmMotion.resolved(animation, reduceMotion: reduceMotion)
    }
}
