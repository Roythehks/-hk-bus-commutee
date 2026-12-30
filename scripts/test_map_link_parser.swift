import Foundation

@main
struct MapLinkParserTests {
    static func main() async {
        var failed = 0
        func expect(_ condition: Bool, _ message: String) {
            if condition {
                print("ok  \(message)")
            } else {
                failed += 1
                print("FAIL \(message)")
            }
        }

        let plain = MapLinkParser.parse("22.281, 114.158")
        expect(plain?.latitude == 22.281 && plain?.longitude == 114.158, "plain lat,lon")

        let google = MapLinkParser.parse("https://www.google.com/maps/place/Central/@22.2819,114.1589,17z")
        expect(google?.latitude == 22.2819 && google?.longitude == 114.1589, "google @lat,lon")
        expect(google?.name == "Central", "google place name")

        let bang = MapLinkParser.parse("https://www.google.com/maps/place/data=!3d22.281900!4d114.158900")
        expect(bang?.latitude == 22.281900 && bang?.longitude == 114.158900, "google !3d !4d")

        let apple = MapLinkParser.parse("https://maps.apple.com/?ll=22.2974,114.1722&q=Tsim%20Sha%20Tsui")
        expect(apple?.latitude == 22.2974 && apple?.longitude == 114.1722, "apple maps ll")

        expect(MapLinkParser.isShortLink("https://maps.app.goo.gl/abcd"), "short link detection")

        if failed > 0 {
            fputs("\(failed) parser checks failed\n", stderr)
            exit(1)
        }
        print("all parser checks passed")
    }
}
