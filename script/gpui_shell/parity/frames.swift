// The parity check's frame recorder (docs/gpui-parity.md): records windows at up to 120 fps with ScreenCaptureKit,
// in the background, so a transition can be compared frame by frame. Frames arrive at half the window's size in points
// and stay in memory until the recording ends, so writing them never drops one.
//
//   frames SECONDS OUTDIR WINDOW_ID...
//
// Writes OUTDIR/<window id>/<display time in ms>.png for each complete frame, in the clock of
// clock_gettime_ns(CLOCK_UPTIME_RAW). Prints "START" once every stream runs, so the caller sends its input then.
import AppKit
import CoreMedia
import ScreenCaptureKit

let arguments = CommandLine.arguments
guard arguments.count >= 4, let seconds = Double(arguments[1]) else {
    FileHandle.standardError.write("usage: frames SECONDS OUTDIR WINDOW_ID...\n".data(using: .utf8)!)
    exit(2)
}
let outDirectory = arguments[2]
let windowIDs = arguments[3...].compactMap { CGWindowID($0) }
var timebase = mach_timebase_info_data_t()
mach_timebase_info(&timebase)
func milliseconds(_ ticks: UInt64) -> Double { Double(ticks) * Double(timebase.numer) / Double(timebase.denom) / 1e6 }

final class Sink: NSObject, SCStreamOutput, @unchecked Sendable {
    let directory: String
    let context = CIContext()
    var frames: [(Double, CGImage)] = []
    var count: Int { frames.count }

    init(directory: String) {
        self.directory = directory
        try? FileManager.default.createDirectory(atPath: directory, withIntermediateDirectories: true)
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen,
              let attachments = CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false)
              as? [[SCStreamFrameInfo: Any]], let info = attachments.first,
              (info[.status] as? Int) == SCFrameStatus.complete.rawValue,
              let pixels = CMSampleBufferGetImageBuffer(buffer) else { return }
        let time = milliseconds((info[.displayTime] as? UInt64) ?? 0)
        let image = CIImage(cvPixelBuffer: pixels)
        guard let picture = context.createCGImage(image, from: image.extent) else { return }
        frames.append((time, picture))
    }

    func write() {
        for (time, picture) in frames {
            let path = String(format: "%@/%012.2f.png", directory, time)
            try? NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:])?
                .write(to: URL(fileURLWithPath: path))
        }
    }
}

let done = DispatchSemaphore(value: 0)
Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        var streams: [(SCStream, Sink)] = []
        for id in windowIDs {
            guard let window = content.windows.first(where: { $0.windowID == id }) else {
                print("no window \(id)")
                exit(1)
            }
            let configuration = SCStreamConfiguration()
            configuration.width = Int(window.frame.width / 2)
            configuration.height = Int(window.frame.height / 2)
            configuration.minimumFrameInterval = CMTime(value: 1, timescale: 120)
            configuration.showsCursor = false
            configuration.queueDepth = 16
            let sink = Sink(directory: "\(outDirectory)/\(id)")
            let stream = SCStream(
                filter: SCContentFilter(desktopIndependentWindow: window), configuration: configuration, delegate: nil)
            try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames.\(id)"))
            try await stream.startCapture()
            streams.append((stream, sink))
        }
        print("START")
        fflush(stdout)
        try await Task.sleep(for: .seconds(seconds))
        for (stream, _) in streams {
            try await stream.stopCapture()
        }
        for (_, sink) in streams {
            sink.write()
            print("frames \(sink.count)")
        }
    } catch {
        print("error \(error)")
        exit(1)
    }
    done.signal()
}
done.wait()
