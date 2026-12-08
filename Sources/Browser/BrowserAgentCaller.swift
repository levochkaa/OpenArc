// BrowserAgentCaller.swift

import AppKit
import Darwin

// MARK: - BrowserAgentCaller

/// The program on the other end of the agent socket, named for the person: the agent and the app it runs in, read
/// from the processes between the socket's client and launchd.
struct BrowserAgentCaller: Equatable {
    /// "Claude Code", when a known agent is among the processes.
    let agent: String?
    /// The app the agent runs in, such as Terminal or T3 Code.
    let appPath: String?
    /// The first program in the chain that is not `openarc` or a shell, for a caller with neither.
    var program: String?

    /// The app's own chat, driving the browser for the person who wrote to it.
    static var chat: BrowserAgentCaller {
        BrowserAgentCaller(agent: BrowserStrings.chatCallerName, appPath: Bundle.main.bundlePath)
    }

    /// What an approval is remembered by: the agent and its app's bundle id, else its program.
    var key: String {
        let place = appPath.flatMap { Bundle(path: $0)?.bundleIdentifier } ?? appPath ?? program ?? "?"
        return "\(agent ?? "-")@\(place)"
    }

    /// "Claude Code in Terminal", "Codex", or "A program" when nothing is known.
    var title: String {
        switch (agent, appName) {
        case (let agent?, let app?) where !app.localizedCaseInsensitiveContains(agent):
            BrowserStrings.agentCallerInApp(agent: agent, app: app)
        case (let agent?, _): agent
        case (nil, let app?): app
        case (nil, nil): program.map { ($0 as NSString).lastPathComponent } ?? BrowserStrings.agentCallerUnknown
        }
    }

    var appName: String? {
        appPath.map { FileManager.default.displayName(atPath: $0).replacingOccurrences(of: ".app", with: "") }
    }

    var icon: NSImage? {
        appPath.map { NSWorkspace.shared.icon(forFile: $0) }
    }

    /// The caller of the process `pid`, from its executable and its parents'.
    static func of(pid: pid_t) -> BrowserAgentCaller {
        var executables = [String]()
        var current = pid
        // A chain longer than this is a loop or not worth naming.
        for _ in 0..<24 where current > 1 {
            if let path = executablePath(current) {
                executables.append(path)
            }
            guard let parent = parentID(current), parent != current else { break }
            current = parent
        }
        let caller = coreAgentCaller(executables: executables)
        return BrowserAgentCaller(agent: caller.agent, appPath: caller.appPath, program: caller.program)
    }

    private static func executablePath(_ pid: pid_t) -> String? {
        var buffer = [CChar](repeating: 0, count: Int(MAXPATHLEN) * 4)
        guard proc_pidpath(pid, &buffer, UInt32(buffer.count)) > 0 else { return nil }
        let bytes = buffer.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }
        return String(decoding: bytes, as: UTF8.self)
    }

    private static func parentID(_ pid: pid_t) -> pid_t? {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
        guard sysctl(&name, 4, &info, &size, nil, 0) == 0, size > 0 else { return nil }
        return info.kp_eproc.e_ppid
    }
}
