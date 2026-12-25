// frames.swift

// The parity check's frame recorder (docs/gpui-parity.md): records windows at up to 120 fps with ScreenCaptureKit,
// in the background, so a transition can be compared frame by frame. Frames arrive at half the window's size in points
// and stay in memory until the recording ends, so writing them never drops one.
//
//   frames SECONDS OUTDIR WINDOW_ID...
//   frames SECONDS OUTDIR --after-input WINDOW_ID...
//   frames SECONDS OUTDIR --until-told WINDOW_ID...
//
// With --after-input, print START and the latest first frame's display time (ms), then count SECONDS from
// a newline on stdin. A frame can arrive before its scheduled display time. With --until-told, print START as usual and
// count SECONDS from the newline, for input that takes as long as the Mac is busy.
//
// A WINDOW_ID written `app:PID:NAME:X,Y,WIDTH,HEIGHT` records that part of the screen (points from the main display's
// top left) with only the app's windows in it, the ones it opens while recording too, as a popover, into
// OUTDIR/NAME. A fifth number is the frame's pixels a point: 0.5 without it, more for a small region.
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
let afterInput = arguments[3] == "--after-input"
let untilTold = arguments[3] == "--until-told"
let windowIDs = arguments[3...].compactMap { CGWindowID($0) }
/// The app regions to record: the app's process, the folder's name and the region.
let regions: [(pid_t, String, CGRect, Double)] = arguments[3...].compactMap { argument in
    let parts = argument.split(separator: ":").map(String.init)
    guard parts.count == 4, parts[0] == "app", let pid = pid_t(parts[1]) else { return nil }
    let numbers = parts[3].split(separator: ",").compactMap { Double($0) }
    guard numbers.count == 4 || numbers.count == 5 else { return nil }
    let region = CGRect(x: numbers[0], y: numbers[1], width: numbers[2], height: numbers[3])
    return (pid, parts[2], region, numbers.count == 5 ? numbers[4] : 0.5)
}

var timebase = mach_timebase_info_data_t()
mach_timebase_info(&timebase)
func milliseconds(_ ticks: UInt64) -> Double { Double(ticks) * Double(timebase.numer) / Double(timebase.denom) / 1e6 }

// MARK: - Sink

final class Sink: NSObject, SCStreamOutput, @unchecked Sendable {
    let directory: String
    let context = CIContext()
    let firstFrame = DispatchSemaphore(value: 0)
    private(set) var firstDisplayTime = 0.0
    var frames = [(Double, CGImage)]()

    var count: Int { frames.count }

    init(directory: String) {
        self.directory = directory
        try? FileManager.default.createDirectory(atPath: directory, withIntermediateDirectories: true)
    }

    func stream(_: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen,
              let attachments = CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false)
              as? [[SCStreamFrameInfo: Any]], let info = attachments.first,
              (info[.status] as? Int) == SCFrameStatus.complete.rawValue,
              let ticks = info[.displayTime] as? UInt64, ticks > 0,
              let pixels = CMSampleBufferGetImageBuffer(buffer) else { return }
        let time = milliseconds(ticks)
        let image = CIImage(cvPixelBuffer: pixels)
        guard let picture = context.createCGImage(image, from: image.extent) else { return }
        frames.append((time, picture))
        if frames.count == 1 {
            firstDisplayTime = time
            firstFrame.signal()
        }
    }

    func write() {
        for (time, picture) in frames {
            let path = String(format: "%@/%012.2f.png", directory, time)
            try? NSBitmapImageRep(cgImage: picture)
                .representation(using: .png, properties: [:])?
                .write(to: URL(fileURLWithPath: path))
        }
    }
}

func waitForInput(_ sinks: [Sink]) async {
    await withCheckedContinuation { ready in
        DispatchQueue.global().async {
            for sink in sinks where sink.firstFrame.wait(timeout: .now() + 5) == .timedOut {
                print("no first frame in \(sink.directory)")
                exit(1)
            }
            guard let first = sinks.map(\.firstDisplayTime).max() else { exit(1) }
            print("START", first)
            fflush(stdout)
            guard readLine() != nil else { exit(1) }
            ready.resume()
        }
    }
}

/// The system's capture service can leave a stream's start or stop unanswered: the recorder then ends by itself, so
/// that its caller can start another.
let patience = afterInput || untilTold ? seconds + 60 : seconds + 20
DispatchQueue.global().asyncAfter(deadline: .now() + patience) {
    print("error the system's capture service does not answer")
    exit(1)
}

let done = DispatchSemaphore(value: 0)
Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        var streams = [(SCStream, Sink)]()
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
                filter: SCContentFilter(desktopIndependentWindow: window), configuration: configuration, delegate: nil,
            )
            try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames.\(id)"))
            try await stream.startCapture()
            streams.append((stream, sink))
        }
        for (pid, name, region, scale) in regions {
            guard let app = content.applications.first(where: { $0.processID == pid }),
                  let display = content.displays.first(where: { $0.frame.contains(region.origin) })
                  ?? content.displays.first
            else {
                print("no app \(pid)")
                exit(1)
            }
            let configuration = SCStreamConfiguration()
            configuration.sourceRect = region.offsetBy(dx: -display.frame.minX, dy: -display.frame.minY)
            configuration.width = Int(region.width * scale)
            configuration.height = Int(region.height * scale)
            configuration.minimumFrameInterval = CMTime(value: 1, timescale: 120)
            configuration.showsCursor = false
            configuration.queueDepth = 16
            let sink = Sink(directory: "\(outDirectory)/\(name)")
            let filter = SCContentFilter(display: display, including: [app], exceptingWindows: [])
            let stream = SCStream(filter: filter, configuration: configuration, delegate: nil)
            try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames.\(name)"))
            try await stream.startCapture()
            streams.append((stream, sink))
        }
        if afterInput {
            await waitForInput(streams.map(\.1))
        } else {
            print("START")
            fflush(stdout)
            if untilTold {
                await withCheckedContinuation { told in
                    DispatchQueue.global().async {
                        _ = readLine()
                        told.resume()
                    }
                }
            }
        }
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
