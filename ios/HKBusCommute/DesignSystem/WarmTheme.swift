import SwiftUI

enum WarmTheme {
    static let bgCanvas = Color(hex: 0xFAF5EC)
    static let bgCard = Color(hex: 0xFFFDF9)
    static let bgCardActive = Color(hex: 0xF4EBDC)
    static let cardStroke = Color(hex: 0xECE3D5)
    static let textPrimary = Color(hex: 0x3D3229)
    static let textSecondary = Color(hex: 0x8C7D70)
    static let accentWarm = Color(hex: 0xD98850)
    static let statusSafe = Color(hex: 0x6E9C7B)
    static let statusTight = Color(hex: 0xE09F46)
    static let statusLate = Color(hex: 0xD4726A)
    static let rug = Color(hex: 0xEFE4D4)

    static let cardRadius: CGFloat = 24
    static let sectionSpacing: CGFloat = 20
}

extension Color {
    init(hex: UInt32, alpha: Double = 1) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255,
            opacity: alpha
        )
    }
}

extension Font {
    static func warmRounded(_ style: Font.TextStyle, weight: Font.Weight = .regular) -> Font {
        .system(style, design: .rounded).weight(weight)
    }

    static func warmRounded(size: CGFloat, weight: Font.Weight = .regular) -> Font {
        .system(size: size, weight: weight, design: .rounded)
    }
}

extension View {
    func warmScreenBackground() -> some View {
        self
            .background(WarmTheme.bgCanvas.ignoresSafeArea())
            .fontDesign(.rounded)
            .foregroundStyle(WarmTheme.textPrimary)
    }

    func warmNavigationChrome() -> some View {
        self
            .toolbarBackground(WarmTheme.bgCanvas, for: .navigationBar)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbarColorScheme(.light, for: .navigationBar)
    }

    func warmSheetChrome() -> some View {
        self
            .presentationBackground(WarmTheme.bgCanvas)
            .warmNavigationChrome()
    }
}

enum ProfileNaming {
    static func placeLabel(_ place: PlaceAnchor) -> String {
        let label = place.label.trimmingCharacters(in: .whitespacesAndNewlines)
        return label.isEmpty ? "地點" : label
    }

    static func routeName(origin: PlaceAnchor, destination: PlaceAnchor) -> String {
        "\(placeLabel(origin)) to \(placeLabel(destination))"
    }

    static func displayName(for profile: CommuteProfile) -> String {
        let custom = profile.name.trimmingCharacters(in: .whitespacesAndNewlines)
        if isAutomatic(custom, profile: profile) {
            return routeName(origin: profile.origin, destination: profile.destination)
        }
        return custom
    }

    static func resolvedName(_ raw: String, origin: PlaceAnchor, destination: PlaceAnchor) -> String {
        let custom = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if custom.isEmpty || custom == "新通勤" {
            return routeName(origin: origin, destination: destination)
        }
        return custom
    }

    static func isAutomatic(_ name: String, profile: CommuteProfile) -> Bool {
        if name.isEmpty || name == "新通勤" || name.hasPrefix("profile-") {
            return true
        }
        let auto = routeName(origin: profile.origin, destination: profile.destination)
        let arrow = "\(placeLabel(profile.origin)) ➔ \(placeLabel(profile.destination))"
        if name == auto || name == arrow {
            return true
        }
        if name.hasSuffix("（回程）") {
            let base = String(name.dropLast("（回程）".count))
            let reversed = routeName(origin: profile.destination, destination: profile.origin)
            let reversedArrow = "\(placeLabel(profile.destination)) ➔ \(placeLabel(profile.origin))"
            return base.isEmpty || base == "新通勤" || base == reversed || base == reversedArrow || base.hasPrefix("profile-")
        }
        return false
    }
}

extension ArrivalStatus {
    var warmColor: Color {
        switch self {
        case .safe: return WarmTheme.statusSafe
        case .tight: return WarmTheme.statusTight
        case .late: return WarmTheme.statusLate
        }
    }

    var warmLabel: String {
        switch self {
        case .safe: return "穩陣"
        case .tight: return "抆水"
        case .late: return "超時"
        }
    }
}

extension WaitConfidence {
    var label: String {
        switch self {
        case .liveGps: return "實時 GPS"
        case .scheduledOnly: return "原定班次"
        case .projected: return "班距推算"
        }
    }
}
