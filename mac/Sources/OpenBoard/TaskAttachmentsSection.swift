import AppKit
import ImageIO
import OpenBoardCore
import QuickLookThumbnailing
import SwiftUI
import UniformTypeIdentifiers

/// Local file attachments inside the task inspector: drag-and-drop, multi-select picker, cached
/// QuickLook/image thumbnails, Open, Show in Finder, Remove, and an honest missing-file state.
struct TaskAttachmentsSection: View {
    let model: AppModel
    let task: TaskItem
    @ViewState private var isDropTargeted = false

    private static let cornerRadius: CGFloat = 14

    var body: some View {
        let items = model.attachments(for: task.id)
        GlassGroup {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 6) {
                    Text("Attachments")
                        .font(.subheadline.weight(.semibold))
                    if !items.isEmpty {
                        Text("\(items.count)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                    Spacer()
                    Button {
                        model.chooseAttachments(for: task)
                    } label: {
                        Image(systemName: "plus")
                    }
                    .glassButton(circle: true)
                    .controlSize(.mini)
                    .help("Attach File… (⇧⌘A)")
                    .accessibilityLabel("Attach File")
                }

                if items.isEmpty {
                    dropPlaceholder
                } else {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(items, id: \.id) { attachment in
                            AttachmentRow(model: model, attachment: attachment)
                        }
                    }
                }
            }
            .padding(12)
        }
        .overlay {
            RoundedRectangle(cornerRadius: Self.cornerRadius, style: .continuous)
                .strokeBorder(Color.accentColor, lineWidth: 1.5)
                .opacity(isDropTargeted ? 0.8 : 0)
                .allowsHitTesting(false)
        }
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted, perform: handleDrop)
    }

    private var dropPlaceholder: some View {
        let borderStyle = StrokeStyle(lineWidth: 1, dash: [4, 3])
        return HStack(spacing: 6) {
            Image(systemName: "paperclip")
                .font(.caption)
            Text(isDropTargeted ? String(localized: "Drop to attach") : String(localized: "Drop files here or click + to attach"))
                .font(.caption)
        }
        .foregroundStyle(isDropTargeted ? Color.accentColor : Color.secondary)
        .frame(maxWidth: .infinity)
        .padding(.vertical, 10)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(isDropTargeted ? Color.accentColor.opacity(0.08) : Color.primary.opacity(0.03))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(
                    isDropTargeted ? Color.accentColor.opacity(0.7) : Color.secondary.opacity(0.3),
                    style: borderStyle
                )
        )
    }

    private func handleDrop(_ providers: [NSItemProvider]) -> Bool {
        let fileProviders = providers.filter { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }
        guard !fileProviders.isEmpty else { return false }
        let taskID = task.id
        Task {
            var urls: [URL] = []
            for provider in fileProviders {
                if let url = await Self.loadFileURL(from: provider) {
                    urls.append(url)
                }
            }
            guard !urls.isEmpty else { return }
            model.attachFiles(from: urls, to: taskID)
        }
        return true
    }

    private static func loadFileURL(from provider: NSItemProvider) async -> URL? {
        await withCheckedContinuation { continuation in
            provider.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, _ in
                guard let data,
                      let url = URL(dataRepresentation: data, relativeTo: nil),
                      url.isFileURL
                else {
                    continuation.resume(returning: nil)
                    return
                }
                continuation.resume(returning: url)
            }
        }
    }
}

private struct AttachmentRow: View {
    let model: AppModel
    let attachment: Attachment

    var body: some View {
        let location = model.attachmentLocation(id: attachment.id)
        let isAvailable: Bool = if case .available = location { true } else { false }
        let sizeText = ByteCountFormatter.string(fromByteCount: attachment.sizeBytes, countStyle: .file)
        let unavailableHelp: String = switch location {
        case .available: ""
        case .missing: String(localized: "The file is missing from the attachments folder.")
        case .unavailable(let message): message
        }

        HStack(spacing: 8) {
            Button {
                model.openAttachment(attachment)
            } label: {
                HStack(spacing: 8) {
                    AttachmentThumbnail(
                        storageKey: attachment.storageKey,
                        mimeType: attachment.mimeType,
                        location: location
                    )
                    VStack(alignment: .leading, spacing: 1) {
                        Text(attachment.filename)
                            .font(.callout)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .foregroundStyle(isAvailable ? .primary : .secondary)
                        subtitle(location: location, sizeText: sizeText)
                            .font(.caption)
                            .lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(!isAvailable)
            .help(isAvailable ? String(localized: "Open \(attachment.filename)") : unavailableHelp)

            HStack(spacing: 4) {
                Button {
                    model.openAttachment(attachment)
                } label: {
                    Image(systemName: "arrow.up.forward")
                        .font(.system(size: 10, weight: .semibold))
                }
                .glassButton(circle: true)
                .controlSize(.mini)
                .disabled(!isAvailable)
                .help(isAvailable ? String(localized: "Open \(attachment.filename)") : unavailableHelp)
                .accessibilityLabel("Open \(attachment.filename)")

                Button {
                    model.revealAttachment(attachment)
                } label: {
                    Image(systemName: "folder")
                        .font(.system(size: 10, weight: .semibold))
                }
                .glassButton(circle: true)
                .controlSize(.mini)
                .disabled(!isAvailable)
                .help(isAvailable ? "Show in Finder" : unavailableHelp)
                .accessibilityLabel("Show \(attachment.filename) in Finder")

                Button {
                    model.removeAttachment(attachment)
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 10, weight: .semibold))
                }
                .glassButton(circle: true)
                .controlSize(.mini)
                .help("Remove attachment")
                .accessibilityLabel("Remove \(attachment.filename)")
            }
        }
        .contextMenu {
            Button("Open") { model.openAttachment(attachment) }
                .disabled(!isAvailable)
            Button("Show in Finder") { model.revealAttachment(attachment) }
                .disabled(!isAvailable)
            if case .available(let url) = location {
                Button("Copy Path") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(url.path, forType: .string)
                }
            }
            Divider()
            Button("Remove Attachment", role: .destructive) {
                model.removeAttachment(attachment)
            }
        }
    }

    @ViewBuilder
    private func subtitle(location: AttachmentLocation, sizeText: String) -> some View {
        switch location {
        case .available:
            Text(sizeText)
                .foregroundStyle(.secondary)
        case .missing:
            Text("Missing file · \(sizeText)")
                .foregroundStyle(.orange)
        case .unavailable:
            Text("Unavailable · \(sizeText)")
                .foregroundStyle(.orange)
        }
    }
}

/// Cached thumbnail for a stored attachment, using QuickLookThumbnailing with a bounded ImageIO
/// fallback for images and an SF Symbol fallback for non-thumbnail or missing files.
private struct AttachmentThumbnail: View {
    let storageKey: String
    let mimeType: String
    let location: AttachmentLocation
    @ViewState private var loaded: NSImage?
    @Environment(\.displayScale) private var displayScale

    private static let side: CGFloat = 30
    private static let shape = RoundedRectangle(cornerRadius: 6, style: .continuous)

    var body: some View {
        let isAvailable: Bool = if case .available = location { true } else { false }
        let cached = isAvailable ? AttachmentThumbnailCache.image(for: storageKey) : nil
        let image = cached ?? (isAvailable ? loaded : nil)

        Group {
            if let image {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFill()
            } else {
                fallbackIcon
            }
        }
        .frame(width: Self.side, height: Self.side)
        .clipShape(Self.shape)
        .overlay(Self.shape.strokeBorder(Color.primary.opacity(0.08), lineWidth: 0.5))
        .task(id: taskID) {
            guard case .available(let url) = location else {
                loaded = nil
                return
            }
            if let existing = AttachmentThumbnailCache.image(for: storageKey) {
                loaded = existing
                return
            }
            let image = await AttachmentThumbnailCache.load(
                storageKey: storageKey,
                url: url,
                mimeType: mimeType,
                pointSize: Self.side,
                scale: max(displayScale, 1)
            )
            guard !Task.isCancelled else { return }
            loaded = image
        }
    }

    private var taskID: String {
        switch location {
        case .available(let url): "\(storageKey)|\(url.path)|\(Int(displayScale))"
        case .missing: "\(storageKey)|missing"
        case .unavailable: "\(storageKey)|unavailable"
        }
    }

    @ViewBuilder
    private var fallbackIcon: some View {
        switch location {
        case .available:
            ZStack {
                Color.secondary.opacity(0.12)
                Image(systemName: Self.symbol(for: mimeType))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.secondary)
            }
        case .missing, .unavailable:
            ZStack {
                Color.orange.opacity(0.12)
                Image(systemName: "exclamationmark.triangle")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.orange)
            }
        }
    }

    private static func symbol(for mimeType: String) -> String {
        if mimeType.hasPrefix("image/") { return "photo" }
        if mimeType.hasPrefix("audio/") { return "waveform" }
        if mimeType.hasPrefix("video/") { return "film" }
        if mimeType == "application/pdf" { return "doc.richtext" }
        if mimeType == "text/csv" || mimeType == "text/tab-separated-values" { return "tablecells" }
        if mimeType == "application/json" || mimeType == "application/xml" || mimeType == "text/html" {
            return "chevron.left.forwardslash.chevron.right"
        }
        if mimeType.hasPrefix("text/") { return "doc.text" }
        switch mimeType {
        case "application/zip", "application/gzip", "application/x-tar",
             "application/x-7z-compressed", "application/vnd.rar",
             "application/x-bzip2", "application/x-xz":
            return "archivebox"
        default:
            return "doc"
        }
    }
}

enum AttachmentThumbnailCache {
    private static let cache: NSCache<NSString, NSImage> = {
        let cache = NSCache<NSString, NSImage>()
        cache.countLimit = 128
        return cache
    }()

    static func image(for storageKey: String) -> NSImage? {
        cache.object(forKey: storageKey as NSString)
    }

    static func remove(_ storageKey: String) {
        cache.removeObject(forKey: storageKey as NSString)
    }

    static func load(
        storageKey: String,
        url: URL,
        mimeType: String,
        pointSize: CGFloat,
        scale: CGFloat
    ) async -> NSImage? {
        if let cached = image(for: storageKey) { return cached }
        let isImage = mimeType.hasPrefix("image/")
        let maxPixel = max(Int(ceil(pointSize * scale * 2)), 64)
        let image = await generateQuickLookThumbnail(url: url, pointSize: pointSize, scale: scale)
            ?? (isImage ? downsampleImage(url: url, maxPixelSize: maxPixel) : nil)
        if let image {
            cache.setObject(image, forKey: storageKey as NSString)
        }
        return image
    }

    private static func generateQuickLookThumbnail(url: URL, pointSize: CGFloat, scale: CGFloat) async -> NSImage? {
        let request = QLThumbnailGenerator.Request(
            fileAt: url,
            size: CGSize(width: pointSize, height: pointSize),
            scale: scale,
            representationTypes: .thumbnail
        )
        let thumbnail: CGImage? = await withCheckedContinuation { continuation in
            QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { representation, _ in
                continuation.resume(returning: representation?.cgImage)
            }
        }
        guard let thumbnail else { return nil }
        let size = CGSize(width: CGFloat(thumbnail.width) / scale, height: CGFloat(thumbnail.height) / scale)
        return NSImage(cgImage: thumbnail, size: size)
    }

    nonisolated private static func downsampleImage(url: URL, maxPixelSize: Int) -> NSImage? {
        let sourceOptions: [CFString: Any] = [kCGImageSourceShouldCache: false]
        guard let source = CGImageSourceCreateWithURL(url as CFURL, sourceOptions as CFDictionary) else {
            return nil
        }
        let thumbOptions: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions as CFDictionary) else {
            return nil
        }
        return NSImage(cgImage: cgImage, size: NSSize(width: cgImage.width, height: cgImage.height))
    }
}
