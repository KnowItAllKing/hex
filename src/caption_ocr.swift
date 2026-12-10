import AppKit
import CoreGraphics
import Foundation
import ScreenCaptureKit
import Vision

// Reads the text in another app's caption window (Labs › Zoom speaker names).
// The window is found on screen by its title, captured alone through
// ScreenCaptureKit, and read with Vision. Nothing is saved: the
// image and the text live for one call.

private struct Line: Codable {
    let text: String
    let x: Double
    let y: Double
}

private enum Status: Int32 {
    case ok = 0
    case noPermission = 1
    case noApp = 2
    case noWindow = 3
    case failed = 4
}

private final class Box<T>: @unchecked Sendable {
    var value: T?
}

private let cacheLock = NSLock()
private var cachedWindow: SCWindow?

private func waiting<T>(_ seconds: Double, _ work: @escaping @Sendable () async throws -> T) -> T? {
    let box = Box<T>()
    let done = DispatchSemaphore(value: 0)
    Task {
        box.value = try? await work()
        done.signal()
    }
    guard done.wait(timeout: .now() + seconds) == .success else { return nil }
    return box.value
}

private func scWindow(pid: pid_t, label: String) -> SCWindow? {
    cacheLock.lock()
    let cached = cachedWindow
    cacheLock.unlock()
    if let cached, cached.owningApplication?.processID == pid { return cached }
    let content = waiting(1.0) {
        try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
    }
    let needle = label.lowercased()
    let found = content?.windows.first {
        $0.owningApplication?.processID == pid && ($0.title ?? "").lowercased().contains(needle)
    }
    cacheLock.lock()
    cachedWindow = found
    cacheLock.unlock()
    return found
}

private func forget() {
    cacheLock.lock()
    cachedWindow = nil
    cacheLock.unlock()
}

private func recognize(_ image: CGImage) -> [Line] {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    guard (try? VNImageRequestHandler(cgImage: image).perform([request])) != nil else { return [] }
    let lines = (request.results ?? []).compactMap { observation -> Line? in
        guard let text = observation.topCandidates(1).first?.string else { return nil }
        let box = observation.boundingBox
        return Line(text: text, x: Double(box.minX), y: Double(1 - box.maxY))
    }
    return lines.sorted { a, b in
        let sameRow = abs(a.y - b.y) <= 0.01
        return sameRow ? a.x < b.x : a.y < b.y
    }
}

/// The lines of text in the on-screen window of the app with `bundle_id`
/// whose title holds `label`, top to bottom, as JSON written to
/// `out` (free it with `hex_caption_ocr_free`). Never prompts for screen
/// recording.
@_cdecl("hex_caption_ocr_lines")
public func hexCaptionOcrLines(
    _ bundleId: UnsafePointer<CChar>, _ label: UnsafePointer<CChar>,
    _ out: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> Int32 {
    out.pointee = nil
    guard CGPreflightScreenCaptureAccess() else { return Status.noPermission.rawValue }
    let bundle = String(cString: bundleId)
    guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundle).first
    else { return Status.noApp.rawValue }
    let pid = app.processIdentifier
    guard let window = scWindow(pid: pid, label: String(cString: label)) else {
        return Status.noWindow.rawValue
    }

    let configuration = SCStreamConfiguration()
    let scale = NSScreen.screens.map(\.backingScaleFactor).max() ?? 2
    configuration.width = Int(window.frame.width * scale)
    configuration.height = Int(window.frame.height * scale)
    configuration.showsCursor = false
    let filter = SCContentFilter(desktopIndependentWindow: window)
    guard
        let image = waiting(1.0, {
            try await SCScreenshotManager.captureImage(
                contentFilter: filter, configuration: configuration)
        })
    else {
        forget()
        return Status.failed.rawValue
    }
    guard let data = try? JSONEncoder().encode(recognize(image)) else {
        return Status.failed.rawValue
    }
    out.pointee = strdup(String(decoding: data, as: UTF8.self))
    return Status.ok.rawValue
}

@_cdecl("hex_caption_ocr_free")
public func hexCaptionOcrFree(_ string: UnsafeMutablePointer<CChar>?) {
    free(string)
}
