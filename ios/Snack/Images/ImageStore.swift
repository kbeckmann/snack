import ImageIO
import UIKit

/// Loads images from the engine's cache folder, scaled down to the size they
/// are shown at. A photo takes 50 MB in full and one or two in the transcript.
@MainActor final class ImageStore {
    static let shared = ImageStore()

    private let cache = NSCache<NSString, UIImage>()
    private var waiting: [String: [(UIImage?) -> Void]] = [:]
    /// Two at a time: decoding needs memory too.
    private let decoders: OperationQueue

    private init() {
        cache.totalCostLimit = 48 * 1024 * 1024
        decoders = OperationQueue()
        decoders.maxConcurrentOperationCount = 2
        decoders.qualityOfService = .userInitiated
    }

    func clear() { cache.removeAllObjects() }

    private static func key(_ path: String, _ pixels: Int) -> String { "\(pixels) \(path)" }

    /// The image if it is loaded already.
    func loaded(_ path: String, pixels: Int) -> UIImage? { cache.object(forKey: Self.key(path, pixels) as NSString) }

    /// Calls `done` on the main thread, with nil if there is no such image.
    func load(_ path: String, pixels: Int, done: @escaping (UIImage?) -> Void) {
        let key = Self.key(path, pixels)
        if let image = cache.object(forKey: key as NSString) { return done(image) }
        waiting[key, default: []].append(done)
        guard waiting[key]?.count == 1 else { return }
        decoders.addOperation {
            let image = Self.decode(path, pixels: pixels)
            DispatchQueue.main.async {
                if let image, let bitmap = image.cgImage { self.cache.setObject(image, forKey: key as NSString, cost: bitmap.bytesPerRow * bitmap.height) }
                for done in self.waiting.removeValue(forKey: key) ?? [] { done(image) }
            }
        }
    }

    /// Reads an image so that its longer side has at most `pixels`, upright.
    nonisolated static func decode(_ path: String, pixels: Int) -> UIImage? {
        autoreleasepool {
            guard let source = CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceShouldCacheImmediately: true, kCGImageSourceThumbnailMaxPixelSize: max(1, pixels),
            ]
            return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map { UIImage(cgImage: $0) }
        }
    }

    /// Whether the image moves, and is small enough to play from its file.
    nonisolated static func animates(_ path: String) -> Bool {
        guard let source = CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, [kCGImageSourceShouldCache: false] as CFDictionary),
              CGImageSourceGetCount(source) > 1,
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int else { return false }
        return width * height <= 4_000_000
    }
}

/// Shows an image from a file, moving if it can. Frames are decoded one after
/// the other while it plays, never all at once.
final class FileImageView: UIImageView {
    /// Ends the playback that holds it; there is no other way to stop one.
    private final class Player { var stopped = false }

    private(set) var path: String?
    private var pixels = 0
    private var player: Player?
    private var moves = false
    /// Off while the view is not on screen.
    var plays = false { didSet { if plays != oldValue { updatePlayback() } } }

    func show(_ path: String, pixels: Int, failed: @escaping () -> Void) {
        if path == self.path {
            // Only a larger size is worth loading again, over the old one.
            guard pixels > self.pixels else { return }
        } else { clear() }
        (self.path, self.pixels) = (path, pixels)
        ImageStore.shared.load(path, pixels: pixels) { [weak self] image in
            guard let self, self.path == path else { return }
            guard let image else { return failed() }
            if self.player == nil { self.image = image }
        }
        DispatchQueue.global(qos: .utility).async { [weak self] in
            guard ImageStore.animates(path) else { return }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.path == path else { return }
                self.moves = true
                self.updatePlayback()
            }
        }
    }

    func clear() {
        stop()
        (path, pixels, moves, image) = (nil, 0, false, nil)
    }

    private func stop() {
        player?.stopped = true
        player = nil
    }

    private func updatePlayback() {
        guard plays, moves, !UIAccessibility.isReduceMotionEnabled, let path else { return stop() }
        guard player == nil else { return }
        let player = Player()
        self.player = player
        // Calls back on the main thread, once for each frame.
        CGAnimateImageAtURLWithBlock(URL(filePath: path) as CFURL, nil) { [weak self] _, frame, stop in
            guard !player.stopped, let self else { stop.pointee = true; return }
            self.image = UIImage(cgImage: frame)
        }
    }
}
