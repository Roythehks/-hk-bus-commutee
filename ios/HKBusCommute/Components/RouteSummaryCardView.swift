import SwiftUI

struct RouteSummaryCardView: View {
    let plan: PlanEvaluation
    var recommended: Bool = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 8) {
                Text(recommended ? "★ 推薦" : (plan.isDirect ? "直達" : "1 轉"))
                    .font(.warmRounded(.caption, weight: .semibold))
                    .foregroundStyle(recommended ? WarmTheme.accentWarm : WarmTheme.textSecondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(WarmTheme.bgCardActive, in: Capsule())
                Spacer()
                VStack(alignment: .trailing, spacing: 2) {
                    Text("預計抵達")
                        .font(.warmRounded(.caption2, weight: .medium))
                        .foregroundStyle(WarmTheme.textSecondary)
                    Text(noService ? "--:--" : TimeFormat.hhmm(plan.etaTypicalIso))
                        .font(.warmRounded(.title3, weight: .bold))
                        .monospacedDigit()
                        .foregroundStyle(WarmTheme.textPrimary)
                }
            }

            Text(routeTitle)
                .font(.warmRounded(.title3, weight: .bold))
                .foregroundStyle(WarmTheme.textPrimary)

            statusCapsule
        }
        .warmCard(active: recommended)
    }

    private var statusCapsule: some View {
        HStack(spacing: 6) {
            Image(systemName: statusIcon)
                .font(.system(size: 12, weight: .semibold, design: .rounded))
            Text(statusLine)
                .font(.warmRounded(.subheadline, weight: .medium))
                .monospacedDigit()
        }
        .foregroundStyle(statusForeground)
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(statusBackground, in: Capsule())
    }

    private var routeTitle: String {
        plan.legs.map { leg in
            let pool = leg.poolRoutes.isEmpty ? [leg.chosenRoute] : leg.poolRoutes
            return shortRoutePool(pool)
        }
        .joined(separator: " ➔ ")
    }

    private func shortRoutePool(_ routes: [String]) -> String {
        if routes.count <= 3 {
            return routes.joined(separator: " / ")
        }
        return routes.prefix(3).joined(separator: " / ") + " 等\(routes.count)條"
    }

    private var noService: Bool {
        plan.legs.first.map { !$0.served } ?? true
    }

    private var statusLine: String {
        if noService {
            return "暫無班次"
        }
        if isFreeDeparture {
            return "自由出發模式"
        }
        if let board = plannedBoardTime {
            return "預計 \(TimeFormat.hhmm(from: board)) 上車"
        }
        let wait = plan.legs.first.map { Int($0.waitMinsTypical) } ?? 0
        if let margin = plan.marginMinsTypical {
            if margin >= 0 {
                let transfer = plan.transferWaitMinsTypical.map { " · 轉車約等 \($0) 分鐘" } ?? " · \(wait) 分鐘後有車"
                return "早 \(margin) 分鐘\(transfer)"
            }
            return "慢 \(abs(margin)) 分鐘 · \(wait) 分鐘後有車"
        }
        return "\(plan.status.warmLabel) · \(wait) 分鐘後有車"
    }

    private var isFreeDeparture: Bool {
        if noService { return false }
        if plannedBoardTime != nil { return false }
        if let margin = plan.marginMinsTypical, margin < -90 {
            return true
        }
        return false
    }

    private var plannedBoardTime: Date? {
        guard let iso = plan.legs.first?.boardingTimeIso,
              let board = TimeFormat.date(from: iso),
              board.timeIntervalSinceNow > 90 * 60
        else { return nil }
        return board
    }

    private var statusIcon: String {
        if noService { return "moon.zzz.fill" }
        if isFreeDeparture { return "leaf.fill" }
        switch plan.status {
        case .safe: return "checkmark.circle.fill"
        case .tight: return "hare.fill"
        case .late: return "clock.fill"
        }
    }

    private var statusForeground: Color {
        if isFreeDeparture { return WarmTheme.accentWarm }
        return plan.status.warmColor
    }

    private var statusBackground: Color {
        if isFreeDeparture { return WarmTheme.bgCardActive }
        return plan.status.warmColor.opacity(0.14)
    }
}
