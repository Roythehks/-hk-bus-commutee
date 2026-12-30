import Foundation

enum NavigationStepKind: String, Equatable {
    case wait
    case ride
    case transferWalk
    case finalWalk
}

struct NavigationStep: Identifiable, Equatable {
    let id: String
    let kind: NavigationStepKind
    let title: String
    let timerTitle: String
    let targetDate: Date?
    let arrivalDate: Date?
    let walkMins: Int?
    let waitMins: Int?
    let rideMins: Int?
    let routeLabel: String
    let boardStopName: String
    let boardBayCode: String?
    let confidence: WaitConfidence?
    let served: Bool
    let headline: String
    let detailLines: [String]
    let landmarkNote: String?
    let prevStopName: String?
    let alightStopName: String
    let alightBayCode: String?
    let guide: AlightAndWalkGuide?
    let primaryAction: String
}

enum NavigationStepBuilder {
    static func buildSteps(from evaluation: PlanEvaluation) -> [NavigationStep] {
        var steps: [NavigationStep] = []
        let legs = evaluation.legs
        guard !legs.isEmpty else { return [] }

        for (index, leg) in legs.enumerated() {
            let isLast = index == legs.count - 1
            let boardTime = TimeFormat.date(from: leg.boardingTimeIso)
            let rideEnd = boardTime?.addingTimeInterval(TimeInterval(leg.rideMinsTypical) * 60)
            let pool = shortRoutePool(leg.poolRoutes.isEmpty ? [leg.chosenRoute] : leg.poolRoutes)

            steps.append(
                NavigationStep(
                    id: "\(evaluation.planId)-wait-\(index)",
                    kind: .wait,
                    title: leg.served ? (index == 0 ? "行去車站等車" : "轉車後等車") : "暫無班次",
                    timerTitle: leg.served ? "距離 \(leg.chosenRoute) 到站" : "暫無班次",
                    targetDate: leg.served ? boardTime : nil,
                    arrivalDate: nil,
                    walkMins: nil,
                    waitMins: leg.served ? Int(leg.waitMinsTypical) : nil,
                    rideMins: nil,
                    routeLabel: pool,
                    boardStopName: leg.boardStopName,
                    boardBayCode: leg.boardBayCode,
                    confidence: leg.served ? leg.confidence : nil,
                    served: leg.served,
                    headline: leg.served ? "準備搭 \(leg.chosenRoute)" : "而家未有班次",
                    detailLines: leg.served ? waitDetails(leg) : ["\(leg.boardStopName) 暫時未有可上班次"],
                    landmarkNote: nil,
                    prevStopName: nil,
                    alightStopName: leg.alightGuide.alightStopName,
                    alightBayCode: leg.alightGuide.alightBayCode,
                    guide: nil,
                    primaryAction: leg.served ? "我上咗車啦 ➔" : "返去再瞓"
                )
            )

            steps.append(
                NavigationStep(
                    id: "\(evaluation.planId)-ride-\(index)",
                    kind: .ride,
                    title: "乘車中",
                    timerTitle: "距離落車仲有約",
                    targetDate: rideEnd,
                    arrivalDate: nil,
                    walkMins: nil,
                    waitMins: nil,
                    rideMins: Int(leg.rideMinsTypical),
                    routeLabel: pool,
                    boardStopName: leg.boardStopName,
                    boardBayCode: leg.boardBayCode,
                    confidence: leg.confidence,
                    served: true,
                    headline: bellHeadline(leg),
                    detailLines: rideDetails(leg),
                    landmarkNote: leg.alightGuide.landmarkNote,
                    prevStopName: leg.alightGuide.prevStopName,
                    alightStopName: leg.alightGuide.alightStopName,
                    alightBayCode: leg.alightGuide.alightBayCode,
                    guide: leg.alightGuide,
                    primaryAction: "落咗車，睇點行 ➔"
                )
            )

            if !isLast {
                let next = legs[index + 1]
                let nextPool = shortRoutePool(next.poolRoutes.isEmpty ? [next.chosenRoute] : next.poolRoutes)
                steps.append(
                    NavigationStep(
                        id: "\(evaluation.planId)-transfer-\(index)",
                        kind: .transferWalk,
                        title: "轉車步行",
                        timerTitle: "下一班 \(nextPool) 仲有",
                        targetDate: TimeFormat.date(from: next.boardingTimeIso),
                        arrivalDate: nil,
                        walkMins: Int(leg.alightGuide.estimatedWalkMins),
                        waitMins: Int(next.waitMinsTypical),
                        rideMins: nil,
                        routeLabel: nextPool,
                        boardStopName: next.boardStopName,
                        boardBayCode: next.boardBayCode,
                        confidence: next.confidence,
                        served: next.served,
                        headline: leg.alightGuide.headline,
                        detailLines: leg.alightGuide.stepInstructions,
                        landmarkNote: leg.alightGuide.landmarkNote,
                        prevStopName: leg.alightGuide.prevStopName,
                        alightStopName: leg.alightGuide.alightStopName,
                        alightBayCode: leg.alightGuide.alightBayCode,
                        guide: leg.alightGuide,
                        primaryAction: "到咗月台等車 ➔"
                    )
                )
            } else {
                steps.append(
                    NavigationStep(
                        id: "\(evaluation.planId)-final",
                        kind: .finalWalk,
                        title: "步行往目的地",
                        timerTitle: "預計抵達時間",
                        targetDate: TimeFormat.date(from: evaluation.etaTypicalIso),
                        arrivalDate: TimeFormat.date(from: evaluation.etaTypicalIso),
                        walkMins: Int(leg.alightGuide.estimatedWalkMins),
                        waitMins: nil,
                        rideMins: nil,
                        routeLabel: pool,
                        boardStopName: leg.boardStopName,
                        boardBayCode: leg.boardBayCode,
                        confidence: nil,
                        served: true,
                        headline: leg.alightGuide.headline,
                        detailLines: leg.alightGuide.stepInstructions,
                        landmarkNote: leg.alightGuide.landmarkNote,
                        prevStopName: leg.alightGuide.prevStopName,
                        alightStopName: leg.alightGuide.alightStopName,
                        alightBayCode: leg.alightGuide.alightBayCode,
                        guide: leg.alightGuide,
                        primaryAction: "到達！俾貓貓繼續瞓"
                    )
                )
            }
        }
        return steps
    }

    static func remainingSeconds(for step: NavigationStep, at now: Date) -> TimeInterval {
        guard let targetDate = step.targetDate else { return 0 }
        return max(0, targetDate.timeIntervalSince(now))
    }

    static func remainingMinutes(for step: NavigationStep, at now: Date) -> Int {
        let seconds = Int(remainingSeconds(for: step, at: now).rounded(.down))
        if seconds <= 0 { return 0 }
        return max(1, seconds / 60)
    }

    static func countdownWindow(for step: NavigationStep) -> TimeInterval {
        switch step.kind {
        case .ride:
            return TimeInterval(max(step.rideMins ?? 45, 1) * 60)
        case .finalWalk:
            return TimeInterval(max(step.walkMins ?? 20, 1) * 60)
        case .wait, .transferWalk:
            return 20 * 60
        }
    }

    static func shortRoutePool(_ routes: [String]) -> String {
        if routes.count <= 3 {
            return routes.joined(separator: " / ")
        }
        return routes.prefix(3).joined(separator: " / ") + " 等\(routes.count)條"
    }

    private static func waitDetails(_ leg: EvaluatedLeg) -> [String] {
        ["上車站 \(leg.boardStopName)"]
    }

    private static func rideDetails(_ leg: EvaluatedLeg) -> [String] {
        var alight = "目標落車：\(leg.alightGuide.alightStopName)"
        if let bay = leg.alightGuide.alightBayCode, !bay.isEmpty {
            alight += "（\(bay)）"
        }
        return [alight]
    }

    private static func bellHeadline(_ leg: EvaluatedLeg) -> String {
        if let prev = leg.alightGuide.prevStopName, !prev.isEmpty {
            return "上一站按鐘"
        }
        return "就快到站，準備按鐘"
    }
}
