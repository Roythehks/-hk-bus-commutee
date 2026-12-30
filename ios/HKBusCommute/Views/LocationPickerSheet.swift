import CoreLocation
import MapKit
import SwiftUI
import UIKit

struct LocationPickerSheet: View {
    let title: String
    var initial: PlaceAnchor?
    var onPick: (PlaceAnchor) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var nickname = ""
    @State private var linkText = ""
    @State private var coordinate = CLLocationCoordinate2D(latitude: 22.281900, longitude: 114.158900)
    @State private var camera: MapCameraPosition = .region(
        MKCoordinateRegion(
            center: CLLocationCoordinate2D(latitude: 22.281900, longitude: 114.158900),
            span: MKCoordinateSpan(latitudeDelta: 0.02, longitudeDelta: 0.02)
        )
    )
    @State private var completions: [MKLocalSearchCompletion] = []
    @State private var status = "拖動地圖，讓小貓腳印對準門口"
    @State private var resolving = false
    @State private var nicknameEdited = false
    @State private var autoNickname = ""
    @StateObject private var completer = PlaceCompleter()

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                TextField("搜尋屋邨、商場、街道", text: $query)
                    .font(.warmRounded(.body))
                    .padding(12)
                    .background(WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .onChange(of: query) { _, value in
                        completer.update(value)
                    }

                if !completer.results.isEmpty && !query.isEmpty {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(Array(completer.results.prefix(6).enumerated()), id: \.offset) { _, item in
                                Button {
                                    resolve(item)
                                } label: {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(item.title)
                                            .font(.warmRounded(.subheadline, weight: .semibold))
                                        Text(item.subtitle)
                                            .font(.warmRounded(.caption))
                                            .foregroundStyle(WarmTheme.textSecondary)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                    .frame(maxHeight: 140)
                }

                ZStack {
                    Map(position: $camera)
                        .onMapCameraChange(frequency: .onEnd) { context in
                            coordinate = context.region.center
                            reverseGeocode(context.region.center)
                        }
                    Image(systemName: "pawprint.fill")
                        .font(.title)
                        .foregroundStyle(WarmTheme.accentWarm)
                        .shadow(color: .black.opacity(0.15), radius: 4, y: 2)
                        .offset(y: -12)
                }
                .frame(height: 240)
                .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))

                Text(status)
                    .font(.warmRounded(.footnote))
                    .foregroundStyle(WarmTheme.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)

                TextField("自訂暱稱，例如屋企、公司", text: $nickname)
                    .font(.warmRounded(.body))
                    .padding(12)
                    .background(WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .onChange(of: nickname) { _, newValue in
                        if newValue != autoNickname {
                            nicknameEdited = true
                        }
                    }

                HStack {
                    TextField("貼上地圖連結或 22.281, 114.158", text: $linkText)
                        .font(.warmRounded(.footnote))
                    Button("貼上") {
                        if let clip = UIPasteboard.general.string {
                            linkText = clip
                        }
                        Task { await applyLink() }
                    }
                    .font(.warmRounded(.subheadline, weight: .semibold))
                    .foregroundStyle(WarmTheme.accentWarm)
                }
                .padding(12)
                .background(WarmTheme.bgCard, in: RoundedRectangle(cornerRadius: 16, style: .continuous))

                Button(resolving ? "解析中…" : "用這個地點") {
                    let label = nickname.trimmingCharacters(in: .whitespacesAndNewlines)
                    onPick(
                        PlaceAnchor(
                            id: initial?.id ?? UUID().uuidString,
                            label: label.isEmpty ? "自選地點" : label,
                            lat: coordinate.latitude,
                            lon: coordinate.longitude
                        )
                    )
                    dismiss()
                }
                .font(.warmRounded(.headline, weight: .semibold))
                .foregroundStyle(.white)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 14)
                .background(WarmTheme.accentWarm, in: Capsule())
                .disabled(resolving)
            }
            .padding(20)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .warmScreenBackground()
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .warmSheetChrome()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("取消") { dismiss() }
                }
            }
            .onAppear {
                if let initial {
                    setNickname(initial.label)
                    nicknameEdited = true
                    coordinate = CLLocationCoordinate2D(latitude: initial.lat, longitude: initial.lon)
                    camera = .region(
                        MKCoordinateRegion(center: coordinate, span: MKCoordinateSpan(latitudeDelta: 0.02, longitudeDelta: 0.02))
                    )
                }
            }
        }
    }

    private func resolve(_ item: MKLocalSearchCompletion) {
        let request = MKLocalSearch.Request(completion: item)
        MKLocalSearch(request: request).start { response, _ in
            guard let place = response?.mapItems.first?.placemark else { return }
            move(to: place.coordinate, name: item.title)
            query = ""
        }
    }

    private func applyLink() async {
        resolving = true
        defer { resolving = false }
        var raw = linkText
        if MapLinkParser.isShortLink(raw) {
            do {
                let expanded = try await MapLinkParser.expandShortLink(raw)
                raw = expanded.absoluteString
            } catch {
                status = "短連結未能展開，請改貼完整網址"
                return
            }
        }
        guard let parsed = MapLinkParser.parse(raw) else {
            status = "未能從連結讀出座標"
            return
        }
        move(
            to: CLLocationCoordinate2D(latitude: parsed.latitude, longitude: parsed.longitude),
            name: parsed.name
        )
    }

    private func move(to next: CLLocationCoordinate2D, name: String?) {
        coordinate = next
        camera = .region(MKCoordinateRegion(center: next, span: MKCoordinateSpan(latitudeDelta: 0.015, longitudeDelta: 0.015)))
        if let name, !nicknameEdited {
            setNickname(name)
        }
        status = String(format: "已定位 %.5f, %.5f", next.latitude, next.longitude)
    }

    private func setNickname(_ value: String) {
        autoNickname = value
        nickname = value
    }

    private func reverseGeocode(_ center: CLLocationCoordinate2D) {
        CLGeocoder().reverseGeocodeLocation(CLLocation(latitude: center.latitude, longitude: center.longitude)) { marks, _ in
            guard let mark = marks?.first else { return }
            let name = mark.name ?? mark.thoroughfare ?? mark.locality
            if let name, !nicknameEdited {
                setNickname(name)
            }
            status = name ?? "已更新地圖位置"
        }
    }
}

final class PlaceCompleter: NSObject, ObservableObject, MKLocalSearchCompleterDelegate {
    @Published var results: [MKLocalSearchCompletion] = []
    private let completer = MKLocalSearchCompleter()

    override init() {
        super.init()
        completer.delegate = self
        completer.resultTypes = [.address, .pointOfInterest]
        completer.region = MKCoordinateRegion(
            center: CLLocationCoordinate2D(latitude: 22.35, longitude: 114.15),
            span: MKCoordinateSpan(latitudeDelta: 0.45, longitudeDelta: 0.45)
        )
    }

    func update(_ query: String) {
        completer.queryFragment = query
    }

    func completerDidUpdateResults(_ completer: MKLocalSearchCompleter) {
        results = completer.results
    }
}
