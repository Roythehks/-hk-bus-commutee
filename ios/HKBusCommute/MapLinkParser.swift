import Foundation

struct ParsedMapPlace: Equatable {
    var latitude: Double
    var longitude: Double
    var name: String?
}

enum MapLinkParser {
    static func parse(_ raw: String) -> ParsedMapPlace? {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if let plain = parsePlainCoordinates(text) {
            return plain
        }
        guard let url = URL(string: text) ?? URL(string: text.addingPercentEncoding(withAllowedCharacters: .urlFragmentAllowed) ?? text) else {
            return parseEmbedded(text)
        }
        return parse(url: url)
    }

    static func parse(url: URL) -> ParsedMapPlace? {
        let absolute = url.absoluteString.removingPercentEncoding ?? url.absoluteString
        if let place = parseEmbedded(absolute) {
            var named = place
            if named.name == nil {
                named.name = placeName(in: absolute)
            }
            return named
        }
        return nil
    }

    static func isShortLink(_ raw: String) -> Bool {
        let text = raw.lowercased()
        return text.contains("maps.app.goo.gl") || text.contains("goo.gl/maps")
    }

    static func expandShortLink(_ raw: String) async throws -> URL {
        guard let url = URL(string: raw.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            throw URLError(.badURL)
        }
        var request = URLRequest(url: url)
        request.httpMethod = "HEAD"
        request.timeoutInterval = 12
        let (_, response) = try await URLSession.shared.data(for: request)
        if let finalURL = response.url, finalURL != url {
            return finalURL
        }
        var get = URLRequest(url: url)
        get.httpMethod = "GET"
        get.timeoutInterval = 12
        let (_, getResponse) = try await URLSession.shared.data(for: get)
        return getResponse.url ?? url
    }

    private static func parsePlainCoordinates(_ text: String) -> ParsedMapPlace? {
        let pattern = #"^\s*(-?\d{1,2}\.\d+)\s*,\s*(-?\d{1,3}\.\d+)\s*$"#
        guard let match = firstMatch(pattern, in: text), match.count == 3,
              let lat = Double(match[1]), let lon = Double(match[2]),
              abs(lat) <= 90, abs(lon) <= 180 else {
            return nil
        }
        return ParsedMapPlace(latitude: lat, longitude: lon, name: nil)
    }

    private static func parseEmbedded(_ text: String) -> ParsedMapPlace? {
        let patterns = [
            #"@(-?\d+\.\d+),(-?\d+\.\d+)"#,
            #"!3d(-?\d+\.\d+)!4d(-?\d+\.\d+)"#,
            #"[?&]q=(-?\d+\.\d+),(-?\d+\.\d+)"#,
            #"[?&]ll=(-?\d+\.\d+),(-?\d+\.\d+)"#,
            #"[?&]sll=(-?\d+\.\d+),(-?\d+\.\d+)"#,
        ]
        for pattern in patterns {
            if let match = firstMatch(pattern, in: text), match.count == 3,
               let lat = Double(match[1]), let lon = Double(match[2]) {
                return ParsedMapPlace(latitude: lat, longitude: lon, name: placeName(in: text))
            }
        }
        return nil
    }

    private static func placeName(in text: String) -> String? {
        guard let match = firstMatch(#"/place/([^/@]+)"#, in: text), match.count == 2 else {
            return nil
        }
        let decoded = match[1].replacingOccurrences(of: "+", with: " ")
        return decoded.removingPercentEncoding ?? decoded
    }

    private static func firstMatch(_ pattern: String, in text: String) -> [String]? {
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return nil }
        let range = NSRange(text.startIndex..<text.endIndex, in: text)
        guard let match = regex.firstMatch(in: text, range: range) else { return nil }
        return (0..<match.numberOfRanges).compactMap { index in
            guard let range = Range(match.range(at: index), in: text) else { return nil }
            return String(text[range])
        }
    }
}
