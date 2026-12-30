import SwiftUI

struct ProfileSwitcherSheet: View {
    @EnvironmentObject private var store: EngineStore
    @Environment(\.dismiss) private var dismiss

    @State private var editing: CommuteProfile?
    @State private var creating = false
    @State private var pickingRoutes: CommuteProfile?
    @State private var errorText: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if let errorText {
                        Text(errorText)
                            .font(.warmRounded(.footnote))
                            .foregroundStyle(WarmTheme.statusLate)
                    }
                    ForEach(store.profiles, id: \.id) { profile in
                        VStack(alignment: .leading, spacing: 10) {
                            Button {
                                Task {
                                    await store.switchProfile(profile.id)
                                    dismiss()
                                }
                            } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    let title = ProfileNaming.displayName(for: profile)
                                    let route = "\(ProfileNaming.placeLabel(profile.origin)) to \(ProfileNaming.placeLabel(profile.destination))"
                                    Text(title)
                                        .font(.warmRounded(.headline, weight: .semibold))
                                        .foregroundStyle(WarmTheme.textPrimary)
                                    Text(title == route ? (profile.deadlineHhmm ?? "自由出發") : "\(route) · \(profile.deadlineHhmm ?? "自由出發")")
                                        .font(.warmRounded(.footnote))
                                        .foregroundStyle(WarmTheme.textSecondary)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .buttonStyle(.plain)

                            HStack {
                                Button("編輯路線") { pickingRoutes = profile }
                                Button("一鍵反轉回程") {
                                    Task {
                                        do {
                                            try await store.reverseProfile(id: profile.id)
                                            dismiss()
                                        } catch {
                                            errorText = EngineStore.describe(error)
                                        }
                                    }
                                }
                                Spacer()
                                if profile.id != "default" {
                                    Button("刪除") {
                                        Task {
                                            do {
                                                try await store.deleteProfile(profile.id)
                                            } catch {
                                                errorText = EngineStore.describe(error)
                                            }
                                        }
                                    }
                                    .foregroundStyle(WarmTheme.statusLate)
                                }
                            }
                            .font(.warmRounded(.caption, weight: .semibold))
                            .foregroundStyle(WarmTheme.accentWarm)
                        }
                        .warmCard(active: profile.id == store.profileId)
                    }

                    Button("+ 新增通勤地點 / 路線") {
                        creating = true
                    }
                    .font(.warmRounded(.headline, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 14)
                    .background(WarmTheme.accentWarm, in: Capsule())
                }
                .padding(20)
            }
            .warmScreenBackground()
            .navigationTitle("通勤檔")
            .navigationBarTitleDisplayMode(.inline)
            .warmSheetChrome()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("關閉") { dismiss() }
                }
            }
            .sheet(isPresented: $creating) {
                ProfileEditorView { profile in
                    pickingRoutes = profile
                }
                .environmentObject(store)
                .warmSheetChrome()
            }
            .sheet(item: $pickingRoutes) { profile in
                CandidateRoutePickerView(profile: profile) {
                    dismiss()
                }
                .environmentObject(store)
                .warmSheetChrome()
            }
        }
    }
}

extension CommuteProfile: Identifiable {}

struct ProfileEditorView: View {
    @EnvironmentObject private var store: EngineStore
    @Environment(\.dismiss) private var dismiss
    var onReady: (CommuteProfile) -> Void

    @State private var name = ""
    @State private var nameEdited = false
    @State private var origin: PlaceAnchor?
    @State private var destination: PlaceAnchor?
    @State private var pickingOrigin = false
    @State private var pickingDest = false

    private var autoName: String {
        guard let origin, let destination else { return "" }
        return ProfileNaming.routeName(origin: origin, destination: destination)
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 14) {
                TextField(autoName.isEmpty ? "起點 to 終點，可改自訂名稱" : autoName, text: $name)
                    .font(.warmRounded(.body))
                    .padding(12)
                    .background(WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .onChange(of: name) { _, newValue in
                        let trimmed = newValue.trimmingCharacters(in: .whitespacesAndNewlines)
                        nameEdited = !trimmed.isEmpty && trimmed != autoName
                    }
                placeButton(title: "起點", place: origin) { pickingOrigin = true }
                placeButton(title: "終點", place: destination) { pickingDest = true }
                Button("下一步，揀路線") {
                    guard let origin, let destination else { return }
                    let profile = CommuteProfile(
                        id: "profile-\(UUID().uuidString)",
                        name: ProfileNaming.resolvedName(nameEdited ? name : "", origin: origin, destination: destination),
                        origin: origin,
                        destination: destination,
                        deadlineHhmm: nil,
                        safetyBufferMins: 5,
                        pinnedPlans: [],
                        allowAutoDiscover: true
                    )
                    Task {
                        try? await store.saveProfile(profile)
                        onReady(profile)
                        dismiss()
                    }
                }
                .font(.warmRounded(.headline, weight: .semibold))
                .foregroundStyle(.white)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 14)
                .background(WarmTheme.accentWarm, in: Capsule())
                .disabled(origin == nil || destination == nil)
                Spacer()
            }
            .padding(20)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .warmScreenBackground()
            .navigationTitle("新增通勤")
            .navigationBarTitleDisplayMode(.inline)
            .warmSheetChrome()
            .sheet(isPresented: $pickingOrigin) {
                LocationPickerSheet(title: "揀起點", initial: origin) { origin = $0 }
                    .warmSheetChrome()
            }
            .sheet(isPresented: $pickingDest) {
                LocationPickerSheet(title: "揀終點", initial: destination) { destination = $0 }
                    .warmSheetChrome()
            }
            .onChange(of: origin?.label) { _, _ in
                refreshAutoName()
            }
            .onChange(of: destination?.label) { _, _ in
                refreshAutoName()
            }
        }
    }

    private func refreshAutoName() {
        guard !nameEdited else { return }
        name = autoName
    }

    private func placeButton(title: String, place: PlaceAnchor?, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(.warmRounded(.caption, weight: .semibold))
                    .foregroundStyle(WarmTheme.textSecondary)
                Text(place?.label ?? "搜尋、拖地圖或貼上連結")
                    .font(.warmRounded(.headline, weight: .semibold))
                    .foregroundStyle(WarmTheme.textPrimary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .warmCard()
        }
        .buttonStyle(SoftPressButtonStyle())
    }
}
