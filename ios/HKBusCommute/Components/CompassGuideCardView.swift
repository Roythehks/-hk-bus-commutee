import SwiftUI
import CoreLocation

struct CompassGuideCardView: View {
    let guide: AlightAndWalkGuide
    @StateObject private var headingProvider = HeadingProvider()

    var body: some View {
        VStack(spacing: 14) {
            if guide.distanceMeters > 0 {
                ZStack {
                    Circle()
                        .stroke(WarmTheme.cardStroke, lineWidth: 10)
                        .frame(width: 148, height: 148)
                    Image(systemName: "location.north.fill")
                        .font(.system(size: 48, weight: .semibold, design: .rounded))
                        .foregroundStyle(WarmTheme.accentWarm)
                        .rotationEffect(.degrees(arrowRotation))
                }
            }
            if let bay = guide.targetBayCode, !bay.isEmpty {
                Text("目標月台 \(bay)")
                    .font(.warmRounded(.headline, weight: .semibold))
                    .foregroundStyle(WarmTheme.accentWarm)
            }
            if guide.distanceMeters > 0 {
                Text("剩餘約 \(guide.distanceMeters) 米 · 方位 \(Int(guide.targetBearingDeg))°")
                    .font(.warmRounded(.subheadline))
                    .foregroundStyle(WarmTheme.textSecondary)
                    .monospacedDigit()
                if headingProvider.heading == nil {
                    Text("此裝置暫未提供羅盤讀數，先按絕對方位前進。")
                        .font(.warmRounded(.caption))
                        .foregroundStyle(WarmTheme.textSecondary)
                }
            }
            if let note = guide.landmarkNote, !note.isEmpty {
                Text(note)
                    .font(.warmRounded(.footnote))
                    .foregroundStyle(WarmTheme.textSecondary)
                    .multilineTextAlignment(.center)
                    .lineSpacing(4)
            }
        }
        .frame(maxWidth: .infinity)
        .onAppear { headingProvider.start() }
        .onDisappear { headingProvider.stop() }
    }

    private var arrowRotation: Double {
        let current = headingProvider.heading ?? 0
        return guide.targetBearingDeg - current
    }
}
