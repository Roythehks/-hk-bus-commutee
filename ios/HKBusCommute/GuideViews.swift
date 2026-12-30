import SwiftUI
import CoreLocation
import MapKit

final class HeadingProvider: NSObject, ObservableObject, CLLocationManagerDelegate {
    @Published var heading: Double?
    private let manager = CLLocationManager()

    override init() {
        super.init()
        manager.delegate = self
        manager.headingFilter = 2
    }

    func start() {
        manager.requestWhenInUseAuthorization()
        if CLLocationManager.headingAvailable() {
            manager.startUpdatingHeading()
        }
    }

    func stop() {
        manager.stopUpdatingHeading()
    }

    func locationManager(_ manager: CLLocationManager, didUpdateHeading newHeading: CLHeading) {
        let value = newHeading.trueHeading >= 0 ? newHeading.trueHeading : newHeading.magneticHeading
        heading = value
    }
}

struct CompassGuideView: View {
    let guide: AlightAndWalkGuide
    @StateObject private var headingProvider = HeadingProvider()

    var body: some View {
        VStack(spacing: 12) {
            Text("轉乘羅盤")
                .font(.headline)
            ZStack {
                Circle()
                    .stroke(Color.secondary.opacity(0.25), lineWidth: 10)
                    .frame(width: 160, height: 160)
                Image(systemName: "location.north.fill")
                    .font(.system(size: 54))
                    .foregroundStyle(Color(red: 0.12, green: 0.42, blue: 0.38))
                    .rotationEffect(.degrees(arrowRotation))
            }
            if let bay = guide.targetBayCode {
                Text("目標月台 \(bay)")
                    .font(.title3.bold())
            }
            Text("剩餘約 \(guide.distanceMeters) 米 · 方位 \(Int(guide.targetBearingDeg))°")
                .foregroundStyle(.secondary)
            if headingProvider.heading == nil {
                Text("此裝置暫未提供羅盤讀數，先按絕對方位前進。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let note = guide.landmarkNote {
                Text(note)
                    .font(.footnote)
                    .multilineTextAlignment(.center)
            }
        }
        .frame(maxWidth: .infinity)
        .padding()
        .background(Color(.tertiarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 14))
        .onAppear { headingProvider.start() }
        .onDisappear { headingProvider.stop() }
    }

    private var arrowRotation: Double {
        let current = headingProvider.heading ?? 0
        return guide.targetBearingDeg - current
    }
}

struct WalkMapView: View {
    let guide: AlightAndWalkGuide
    @State private var route: MKRoute?
    @State private var errorText: String?

    var body: some View {
        ZStack {
            Map(initialPosition: .region(region)) {
                Marker(guide.alightStopName, coordinate: alightCoord)
                Marker(guide.targetLabel, coordinate: targetCoord)
                if let route {
                    MapPolyline(route.polyline)
                        .stroke(WarmTheme.accentWarm, lineWidth: 4)
                }
            }
            if let errorText {
                Text(errorText)
                    .font(.warmRounded(.caption))
                    .foregroundStyle(WarmTheme.textPrimary)
                    .padding(8)
                    .background(WarmTheme.bgCard, in: Capsule())
                    .padding()
                    .frame(maxHeight: .infinity, alignment: .bottom)
            }
        }
        .task { await loadRoute() }
    }

    private var alightCoord: CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: guide.alightLat, longitude: guide.alightLon)
    }

    private var targetCoord: CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: guide.targetLat, longitude: guide.targetLon)
    }

    private var region: MKCoordinateRegion {
        let center = CLLocationCoordinate2D(
            latitude: (guide.alightLat + guide.targetLat) / 2,
            longitude: (guide.alightLon + guide.targetLon) / 2
        )
        return MKCoordinateRegion(center: center, span: MKCoordinateSpan(latitudeDelta: 0.01, longitudeDelta: 0.01))
    }

    private func loadRoute() async {
        let request = MKDirections.Request()
        request.source = MKMapItem(placemark: MKPlacemark(coordinate: alightCoord))
        request.destination = MKMapItem(placemark: MKPlacemark(coordinate: targetCoord))
        request.transportType = .walking
        do {
            let response = try await MKDirections(request: request).calculate()
            route = response.routes.first
        } catch {
            errorText = "步行路線暫不可用，先按直線方向前進。"
        }
    }
}
