import Foundation

enum CatMoodState: String, Equatable {
    case sleeping
    case peeking
    case wakingUp
    case guiding
    case arrived

    var assetName: String {
        switch self {
        case .sleeping, .arrived:
            return "cat_sleep"
        case .peeking:
            return "cat_peek"
        case .wakingUp:
            return "cat_wake"
        case .guiding:
            return "cat_sit"
        }
    }
}

enum CatSpeechBank {
    static let petLines = [
        "嗯…再摸兩下都得。",
        "呼嚕呼嚕，今日都靠你。",
        "唔好停，我仲未瞓夠。",
        "手感幾好，繼續啦。"
    ]

    static func petLine(tick: Int) -> String {
        petLines[abs(tick) % petLines.count]
    }

    static func line(
        for mood: CatMoodState,
        status: ArrivalStatus?,
        step: NavigationStep?,
        tick: Int,
        remainingMins: Int? = nil
    ) -> String {
        let pool: [String]
        switch mood {
        case .sleeping:
            switch status {
            case .safe:
                pool = [
                    "穩陣，仲有時間，俾我賴多 5 分鐘床先…",
                    "未使急，被竇仲暖，再瞓一陣先出門。"
                ]
            case .tight:
                pool = [
                    "唔好再碌手機啦，準備執嘢出門…",
                    "時間開始緊，我都要擘大眼喇。"
                ]
            case .late:
                pool = [
                    "橫掂都過咗鐘，慢慢行算啦～",
                    "而家係自由出發模式，唔使自己嚇自己。"
                ]
            case .none:
                pool = ["等陣先，我幫你睇下今日點出門。"]
            }
        case .peeking:
            pool = ["睇緊架車去到邊…", "等我瞇埋眼再確認一次班次。"]
        case .wakingUp:
            pool = ["好啦好啦！起身出發！", "收到，我而家陪你出門。"]
        case .guiding:
            if let step {
                pool = guidingLines(for: step, remainingMins: remainingMins)
            } else {
                pool = ["跟住我，一步一步嚟就得。"]
            }
        case .arrived:
            pool = ["終於返到公司，今日任務完成（一半）！", "你可以抖下，我繼續瞓。"]
        }
        return pool[abs(tick) % pool.count]
    }

    private static func guidingLines(for step: NavigationStep, remainingMins: Int?) -> [String] {
        switch step.kind {
        case .wait:
            if !step.served {
                return ["而家未有班次，聽朝先再出門。", "尾班已過，返去瞓都得。"]
            }
            let mins = remainingMins ?? step.waitMins ?? 0
            if mins > 90, let board = step.targetDate {
                let time = TimeFormat.hhmm(from: board)
                return ["預計 \(time) 上車，到時再出門。", "而家未使出門，出發前再睇實時班次。"]
            }
            if mins <= 1 {
                return ["就到站啦！", "車就到，行快兩步～"]
            }
            return [
                "仲有 \(mins) 分鐘車到，行快兩步～",
                "去到月台先，唔使跑到喘氣。"
            ]
        case .ride:
            if let prev = step.prevStopName, !prev.isEmpty {
                return ["記住下個站按鐘！", "見到【\(prev)】就準備起身。"]
            }
            return ["坐定定，下一站準備按鐘。", "唔好坐過站呀。"]
        case .transferWalk:
            return ["轉車唔使慌，跟住箭咀行。", "到咗月台再等下一班就得。"]
        case .finalWalk:
            return ["最後一段路，慢慢行都得。", "就快到喇，我陪你行完。"]
        }
    }
}
