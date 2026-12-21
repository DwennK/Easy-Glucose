import Foundation

@main
struct Tests {
    static func main() throws {
        let data = Data(#"{"measured":1000,"expires":1600,"value":"< 40","trend":"→","unit":"mg/dL","stale":"Stale","demo":"Demo"}"#.utf8)
        let sample = try JSONDecoder().decode(Snapshot.self, from: data)
        func at(_ seconds: Int) -> Date { Date(timeIntervalSince1970: Double(seconds)) }
        precondition(!sample.fresh(at: at(939)))
        precondition(sample.fresh(at: at(940)))
        precondition(Entry.schedule(nil, now: at(1000)).count == 1)
        let entries = Entry.schedule(sample, now: at(1599))
        precondition(entries.count == 2 && entries[1].date == at(1600))
        precondition(!sample.fresh(at: entries[1].date))
        precondition(Entry.schedule(sample, now: at(1600)).count == 1)
        print("Widget timeline checks passed")
    }
}
