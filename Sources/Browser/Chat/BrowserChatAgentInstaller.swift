// BrowserChatAgentInstaller.swift

import Combine
import CryptoKit
import Foundation

// MARK: - BrowserChatAgentRelease

/// The release of pi (github.com/earendil-works/pi) the chat runs. The app does not carry it: the person installs it
/// from the chat or Settings, and the download must match this checksum.
struct BrowserChatAgentRelease: Equatable {
    /// The build for the slice that runs: the app is universal, and an Intel Mac cannot run the arm64 build.
    static let current: BrowserChatAgentRelease = {
        let version = "1.12.0"
        #if arch(arm64)
        let (asset, sha256, size) = (
            "pi-darwin-arm64.tar.gz",
            "fbf4a8baf545d3f020c75f69bc4a4222ccad5c30a526c17d54716d7c7069f208",
            Int64(48_242_670),
        )
        #else
        let (asset, sha256, size) = (
            "pi-darwin-x64.tar.gz",
            "9f80ba641a765dbc97279397f41b635e0a2888094fca70031c132852756e6bcb",
            Int64(50_749_610),
        )
        #endif
        return BrowserChatAgentRelease(
            version: version,
            url: URL(string: "https://github.com/earendil-works/pi/releases/download/v\(version)/\(asset)")!,
            sha256: sha256,
            size: size,
        )
    }()

    let version: String
    let url: URL
    let sha256: String
    /// Bytes to download, for the button and the progress bar.
    let size: Int64
}

// MARK: - BrowserChatAgentInstaller

/// Downloads the chat's agent into `~/Library/Application Support/OpenArc/ChatAgent/pi-<version>` on the person's
/// request, checks it, and removes it again. Every copy of the app on the Mac shares it.
@MainActor final class BrowserChatAgentInstaller: ObservableObject {
    // MARK: Internal

    enum State: Equatable {
        case notInstalled
        /// The share of the download done, 0…1.
        case downloading(Double)
        case installing
        case installed
        case failed(String)
    }

    enum Failure: LocalizedError, Equatable {
        case checksum
        case download(Int)
        case unpack

        // MARK: Internal

        var errorDescription: String? {
            switch self {
            case .checksum: BrowserStrings.chatInstallChecksum
            case .download(let status): BrowserStrings.chatInstallDownloadFailed(status)
            case .unpack: BrowserStrings.chatInstallUnpackFailed
            }
        }
    }

    nonisolated static let defaultRoot: URL = FileManager.default
        .urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("OpenArc/ChatAgent", isDirectory: true)

    let root: URL
    let release: BrowserChatAgentRelease
    @Published private(set) var state: State

    // MARK: Private

    private var task: Task<Void, Never>?
    private var download: URLSessionDownloadTask?
    private var progressObservation: NSKeyValueObservation?

    /// The folder of the installed release: the program and the files it reads next to itself.
    var directory: URL {
        root.appendingPathComponent("pi-\(release.version)/pi", isDirectory: true)
    }

    var executable: URL {
        directory.appendingPathComponent("pi")
    }

    var isInstalled: Bool {
        state == .installed
    }

    init(root: URL = BrowserChatAgentInstaller.defaultRoot, release: BrowserChatAgentRelease = .current) {
        self.root = root
        self.release = release
        self.state = FileManager.default
            .isExecutableFile(
                atPath: root.appendingPathComponent("pi-\(release.version)/pi/pi")
                    .path,
            ) ? .installed : .notInstalled
    }

    /// The SHA-256 of a file, read in pieces.
    nonisolated static func sha256(of file: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: file)
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try handle.read(upToCount: 1 << 20), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    /// Checks the archive, unpacks it beside the final folder and moves it in place, so a half-unpacked release never
    /// looks installed; older releases go.
    private nonisolated static func unpack(
        _ archive: URL,
        release: BrowserChatAgentRelease,
        into root: URL,
    ) async throws {
        try await Task.detached {
            defer { try? FileManager.default.removeItem(at: archive) }
            guard try sha256(of: archive) == release.sha256 else { throw Failure.checksum }
            let fileManager = FileManager.default
            try fileManager.createDirectory(at: root, withIntermediateDirectories: true)
            let staging = root.appendingPathComponent(".unpack-\(UUID().uuidString)", isDirectory: true)
            try fileManager.createDirectory(at: staging, withIntermediateDirectories: true)
            defer { try? fileManager.removeItem(at: staging) }
            let tar = Process()
            tar.executableURL = URL(fileURLWithPath: "/usr/bin/tar")
            tar.arguments = ["-xzf", archive.path, "-C", staging.path]
            try tar.run()
            tar.waitUntilExit()
            guard tar.terminationStatus == 0,
                  fileManager.isExecutableFile(atPath: staging.appendingPathComponent("pi/pi").path)
            else { throw Failure.unpack }
            let final = root.appendingPathComponent("pi-\(release.version)", isDirectory: true)
            try? fileManager.removeItem(at: final)
            try fileManager.moveItem(at: staging, to: final)
            for name in (try? fileManager.contentsOfDirectory(atPath: root.path)) ?? []
                where name.hasPrefix("pi-") && name != final.lastPathComponent
            {
                try? fileManager.removeItem(at: root.appendingPathComponent(name))
            }
        }
        .value
    }

    func install() {
        switch state {
        case .downloading, .installed, .installing: return
        default: break
        }
        state = .downloading(0)
        task = Task { [weak self] in
            guard let self else { return }
            do {
                let archive = try await download()
                state = .installing
                try await Self.unpack(archive, release: release, into: root)
                state = .installed
            } catch is CancellationError {
                state = .notInstalled
            } catch {
                state = .failed(error.localizedDescription)
            }
        }
    }

    func cancel() {
        task?.cancel()
        download?.cancel()
    }

    /// Removes every installed release.
    func remove() {
        cancel()
        try? FileManager.default.removeItem(at: root)
        state = .notInstalled
    }

    private func download() async throws -> URL {
        let release = release
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let task = URLSession.shared.downloadTask(with: release.url) { file, response, error in
                    if let error {
                        continuation.resume(
                            throwing: (error as? URLError)?.code == .cancelled
                                ? CancellationError()
                                : error,
                        )
                        return
                    }
                    // A local file, as tests use, has no HTTP status.
                    let status = (response as? HTTPURLResponse)?.statusCode ?? 200
                    guard let file, (200..<300).contains(status) else {
                        continuation.resume(throwing: Failure.download(status))
                        return
                    }
                    // The file goes when this returns; keep it.
                    let kept = FileManager.default
                        .temporaryDirectory
                        .appendingPathComponent("openarc-chat-agent-\(UUID().uuidString).tar.gz")
                    do {
                        try FileManager.default.moveItem(at: file, to: kept)
                        continuation.resume(returning: kept)
                    } catch {
                        continuation.resume(throwing: error)
                    }
                }
                progressObservation = task.progress.observe(\.fractionCompleted) { [weak self] progress, _ in
                    let fraction = progress.fractionCompleted
                    Task { @MainActor in
                        if case .downloading = self?.state {
                            self?.state = .downloading(fraction)
                        }
                    }
                }
                download = task
                task.resume()
            }
        } onCancel: {
            Task { @MainActor [weak self] in self?.download?.cancel() }
        }
    }
}
