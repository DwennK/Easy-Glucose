import SwiftUI
import WidgetKit

struct Entry: TimelineEntry {
    let date: Date
    let reading: Snapshot?

    static func schedule(_ reading: Snapshot?, now: Date) -> [Entry] {
        var entries = [Entry(date: now, reading: reading)]
        if let reading, reading.fresh(at: now) {
            // Expire even when the host is asleep or no new sample arrives.
            entries.append(Entry(date: reading.expiry, reading: reading))
        }
        return entries
    }
}

private struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> Entry {
        Entry(date: Date(), reading: nil)
    }

    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(Entry(date: Date(), reading: context.isPreview ? nil : load()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        let now = Date()
        let entries = Entry.schedule(load(), now: now)
        completion(Timeline(entries: entries, policy: .after(now.addingTimeInterval(900))))
    }

    private func load() -> Snapshot? {
        guard let file = WidgetStore.file, let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(Snapshot.self, from: data)
    }
}

private struct ReadingView: View {
    let entry: Entry
    @Environment(\.colorScheme) private var scheme: ColorScheme

    private var accent: Color {
        scheme == .dark ? Color(red: 0.36, green: 0.87, blue: 0.71)
                        : Color(red: 0, green: 0.41, blue: 0.33)
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 5) {
            Label("Easy Glucose", systemImage: "drop.fill")
                .font(.caption.bold()).foregroundStyle(accent)
            Spacer(minLength: 2)
            if let r = entry.reading {
                if let demo = r.demo {
                    Text(verbatim: demo).font(.caption.bold()).foregroundStyle(.primary)
                }
                if r.fresh(at: entry.date) {
                    Text(verbatim: "\(r.value) \(r.trend)")
                        .font(.system(size: 36, weight: .bold, design: .rounded))
                        .monospacedDigit()
                    Text(verbatim: r.unit).font(.caption).foregroundStyle(.primary.opacity(0.8))
                } else {
                    Label(r.stale, systemImage: "clock.badge.exclamationmark")
                        .font(.headline).lineLimit(2)
                }
                Spacer(minLength: 2)
                HStack(spacing: 4) {
                    Text(r.measurement, style: .time)
                    Text("·")
                    Text(r.measurement, style: .relative)
                }
                .font(.caption2.monospacedDigit()).foregroundStyle(.primary.opacity(0.8))
            } else {
                Image(systemName: "waveform.path.ecg").font(.title)
                Text("Open Easy Glucose and enable sharing in Display settings.")
                    .font(.caption).lineLimit(4)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .lineLimit(1).minimumScaleFactor(0.65)
        .privacySensitive()
    }

    @ViewBuilder var body: some View {
        if #available(macOS 14, *) {
            content.containerBackground(for: .widget) { Color.teal.opacity(0.07) }
        } else {
            content.padding()
        }
    }
}

#if !WIDGET_TEST
@main
struct ReadingWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetStore.kind, provider: Provider()) { entry in
            ReadingView(entry: entry)
        }
        .configurationDisplayName("Easy Glucose")
        .description("Last shared reading. Updates may be delayed by macOS.")
        .supportedFamilies([.systemSmall])
    }
}
#endif
