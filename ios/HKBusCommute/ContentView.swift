import SwiftUI

struct ContentView: View {
    @EnvironmentObject private var store: EngineStore
    @State private var tab: AppTab = .home

    var body: some View {
        Group {
            switch tab {
            case .home:
                HomeView()
            case .discover:
                DiscoverView()
            case .settings:
                SettingsView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .safeAreaInset(edge: .bottom) {
            WarmTabBar(tab: $tab)
                .padding(.top, 6)
                .background(WarmTheme.bgCanvas.opacity(0.96))
        }
        .warmScreenBackground()
        .tint(WarmTheme.accentWarm)
    }
}

enum AppTab: String, CaseIterable {
    case home
    case discover
    case settings

    var title: String {
        switch self {
        case .home: return "出門"
        case .discover: return "搵路"
        case .settings: return "設定"
        }
    }

    var icon: String {
        switch self {
        case .home: return "pawprint.fill"
        case .discover: return "magnifyingglass"
        case .settings: return "gearshape"
        }
    }
}

struct WarmTabBar: View {
    @Binding var tab: AppTab
    @Namespace private var tabSpace
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var bounceValue = 0

    var body: some View {
        HStack(spacing: 8) {
            ForEach(AppTab.allCases, id: \.self) { item in
                Button {
                    guard tab != item else { return }
                    WarmHaptics.stepChange()
                    bounceValue += 1
                    withAnimation(WarmMotion.resolved(WarmMotion.softBounce, reduceMotion: reduceMotion)) {
                        tab = item
                    }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: item.icon)
                            .symbolEffect(.bounce, value: tab == item ? bounceValue : 0)
                            .symbolEffectsRemoved(reduceMotion)
                        Text(item.title)
                    }
                    .font(.warmRounded(.subheadline, weight: .semibold))
                    .foregroundStyle(tab == item ? Color.white : WarmTheme.textSecondary)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background {
                        if tab == item {
                            Capsule()
                                .fill(WarmTheme.accentWarm)
                                .matchedGeometryEffect(id: "tab-pill", in: tabSpace)
                        }
                    }
                }
                .buttonStyle(.plain)
            }
        }
        .padding(8)
        .background(WarmTheme.bgCard, in: Capsule())
        .overlay(Capsule().stroke(WarmTheme.cardStroke, lineWidth: 1))
        .shadow(color: Color(hex: 0xC9B8A2, alpha: 0.2), radius: 12, y: 4)
        .padding(.bottom, 10)
    }
}
