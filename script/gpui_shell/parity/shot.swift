// The parity check's still capture of part of the screen with only one app's windows in it (docs/gpui-parity.md):
// a hover's tooltip or a tray beside a copy's window, without whatever other apps show around it, which differs
// between the two captures.
//
//   shot OUT.png PID X Y WIDTH HEIGHT
//
// X, Y, WIDTH and HEIGHT are points from the main display's top left. Writes the region at the display's scale, the
// app's windows over a clear background.
import AppKit
import ScreenCaptureKit

let arguments = CommandLine.arguments
guard arguments.count == 7, let pid = pid_t(arguments[2]),
      let x = Double(arguments[3]), let y = Double(arguments[4]),
      let width = Double(arguments[5]), let height = Double(arguments[6])
else {
    FileHandle.standardError.write("usage: shot OUT.png PID X Y WIDTH HEIGHT\n".data(using: .utf8)!)
    exit(2)
}
let region = CGRect(x: x, y: y, width: width, height: height)

let done = DispatchSemaphore(value: 0)
Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let app = content.applications.first(where: { $0.processID == pid }),
              let display = content.displays.first(where: { $0.frame.contains(region.origin) }) ?? content.displays.first
        else {
            FileHandle.standardError.write("no app \(pid)\n".data(using: .utf8)!)
            exit(1)
        }
        let scale = NSScreen.screens.first { screen in
            (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
                == display.displayID
        }?.backingScaleFactor ?? 2
        let configuration = SCStreamConfiguration()
        configuration.sourceRect = region.offsetBy(dx: -display.frame.minX, dy: -display.frame.minY)
        configuration.width = Int(width * scale)
        configuration.height = Int(height * scale)
        configuration.showsCursor = false
        configuration.backgroundColor = .clear
        let filter = SCContentFilter(display: display, including: [app], exceptingWindows: [])
        let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: configuration)
        guard let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else { exit(1) }
        try data.write(to: URL(fileURLWithPath: arguments[1]))
    } catch {
        FileHandle.standardError.write("error \(error)\n".data(using: .utf8)!)
        exit(1)
    }
    done.signal()
}
done.wait()
