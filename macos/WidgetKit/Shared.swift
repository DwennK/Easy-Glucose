import Foundation

enum WidgetStore {
    static let kind = "ch.peaks.easy-glucose.reading"

    static var file: URL? {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "EasyGlucoseGroup") as? String,
              let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
        else { return nil }
        return container.appendingPathComponent("reading.json")
    }
}

struct Snapshot: Decodable {
    let measured: Int64
    let expires: Int64
    let value: String
    let unit: String
    let trend: String
    let stale: String
    let demo: String?

    var measurement: Date { Date(timeIntervalSince1970: TimeInterval(measured)) }
    var expiry: Date { Date(timeIntervalSince1970: TimeInterval(expires)) }

    func fresh(at now: Date) -> Bool {
        measurement <= now.addingTimeInterval(60) && now < expiry
    }
}
