import SwiftUI

@main
struct HKBusCommuteApp: App {
    @StateObject private var store = EngineStore()

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(store)
                .preferredColorScheme(.light)
                .task {
                    await store.bootstrap()
                }
        }
    }
}
