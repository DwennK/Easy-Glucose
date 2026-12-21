import Foundation
import WidgetKit

// Called on the AppKit thread only for a changed reading or display preference.
// A zero-length payload revokes the shared reading, including on source changes.
@_cdecl("eg_widget_publish")
public func publish(_ bytes: UnsafeRawPointer?, _ count: Int) -> Bool {
    guard let url = WidgetStore.file else { return false }
    do {
        if let bytes, count > 0 {
            let data = Data(bytes: bytes, count: count)
            try data.write(to: url, options: .atomic)
        } else {
            try FileManager.default.removeItem(at: url)
        }
    } catch CocoaError.fileNoSuchFile where count == 0 {
        return true
    } catch {
        return false
    }
    WidgetCenter.shared.reloadTimelines(ofKind: WidgetStore.kind)
    return true
}

@_cdecl("eg_widget_available")
public func available() -> Bool {
    Bundle.main.object(forInfoDictionaryKey: "EasyGlucoseGroup") != nil
}
