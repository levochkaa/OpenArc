// BrowserMobilePhotos.swift

import ImageIO
import Photos
import UniformTypeIdentifiers

/// Puts downloaded images and videos into the person's photo library. The app may only add to it, never read it.
enum BrowserMobilePhotos {
    // MARK: Internal

    enum Kind { case photo, video }

    enum Outcome {
        case saved
        /// The person has just said no to the system's question.
        case declined
        /// Adding is off in Settings, so the system does not ask.
        case denied
        /// Photos does not take the file, or has no room for it.
        case failed
    }

    typealias Add = @MainActor (_ file: URL, _ filename: String, _ kind: Kind) async -> Outcome

    // MARK: Private

    private static let videoTypes = [UTType.mpeg4Movie, .quickTimeMovie]
        + ["public.3gpp", "public.3gpp2"].compactMap { UTType($0) }
    private static let imageTypes = Set(CGImageSourceCopyTypeIdentifiers() as? [String] ?? [])

    /// Nil for a file Photos has no place for: a drawing such as SVG, a video such as WebM, any other type.
    static func kind(of filename: String) -> Kind? {
        guard let type = UTType(filenameExtension: (filename as NSString).pathExtension) else { return nil }
        if type.conforms(to: .image), imageTypes.contains(type.identifier) { return .photo }
        return videoTypes.contains { type.conforms(to: $0) } ? .video : nil
    }

    /// Asks for leave to add when nobody was asked yet. The library gets a copy; the file may go once this returns.
    static func add(_ file: URL, filename: String, kind: Kind) async -> Outcome {
        switch PHPhotoLibrary.authorizationStatus(for: .addOnly) {
        case .authorized,
             .limited:
            break
        case .notDetermined:
            let answer = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
            guard answer == .authorized || answer == .limited else { return .declined }
        default:
            return .denied
        }
        do {
            try await PHPhotoLibrary.shared().performChanges { @Sendable in
                let options = PHAssetResourceCreationOptions()
                options.originalFilename = filename
                PHAssetCreationRequest.forAsset()
                    .addResource(with: kind == .photo ? .photo : .video, fileURL: file, options: options)
            }
            return .saved
        } catch {
            return .failed
        }
    }
}
