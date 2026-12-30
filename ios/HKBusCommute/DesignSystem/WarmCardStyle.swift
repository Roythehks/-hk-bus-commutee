import SwiftUI

struct WarmCardModifier: ViewModifier {
    var active: Bool = false

    func body(content: Content) -> some View {
        content
            .padding(18)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(active ? WarmTheme.bgCardActive : WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: WarmTheme.cardRadius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: WarmTheme.cardRadius, style: .continuous)
                    .stroke(WarmTheme.cardStroke, lineWidth: 1)
            )
    }
}

struct WarmCapsuleButtonStyle: ButtonStyle {
    var filled: Bool = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.warmRounded(.headline, weight: .semibold))
            .foregroundStyle(filled ? Color.white : WarmTheme.accentWarm)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 16)
            .background(filled ? WarmTheme.accentWarm : WarmTheme.bgCardActive, in: Capsule())
            .scaleEffect(reduceMotion ? 1 : (configuration.isPressed ? 0.97 : 1))
            .shadow(
                color: WarmTheme.accentWarm.opacity(configuration.isPressed ? 0.12 : 0.28),
                radius: configuration.isPressed ? 4 : 10,
                y: configuration.isPressed ? 1 : 4
            )
            .animation(WarmMotion.resolved(WarmMotion.pressSquish, reduceMotion: reduceMotion), value: configuration.isPressed)
    }
}

extension View {
    func warmCard(active: Bool = false) -> some View {
        modifier(WarmCardModifier(active: active))
    }
}
