import AppKit
import SwiftUI

/// Notes and descriptions are Markdown, edited the way Obsidian's Live Preview does it: the line with
/// the caret shows its Markdown characters, every other line (and every line once the editor loses
/// focus) shows formatted, with the characters hidden.
///
/// Covered: `#` headings, `-`/`*`/`+` bullets, numbered lists, `- [ ]` and `- [x]` checklists, `>`
/// quotes, fenced code, `---` rules, and inline **bold**, *italic*, `code`, ~~strikethrough~~, and
/// [links](https://example.com). ⌘B and ⌘I wrap the selection in bold or italic markers.
struct MarkdownEditor: NSViewRepresentable {
    @Binding var text: String
    var placeholder = ""
    /// The editor's own bounds: it grows with its text between these and scrolls past the cap.
    /// (Sizing the view itself keeps it top aligned; a `.frame` around it would center it.)
    /// Without a `maxHeight` it is always as tall as its text.
    var minHeight: CGFloat = 0
    var maxHeight: CGFloat?
    /// Called when the editor gains (true) or loses (false) the keyboard.
    var onFocusChange: (Bool) -> Void = { _ in }
    /// Called when an image is pasted from the clipboard: receives a temporary PNG file URL and a
    /// suggested filename, and returns the stored attachment `storage_key` on success.
    var onPasteImage: ((URL, String) -> String?)? = nil

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        // TextKit 1, for the layout manager delegate that hides Markdown characters.
        let storage = NSTextStorage()
        let layout = MarkdownLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.addTextContainer(container)
        let view = MarkdownTextView(frame: .zero, textContainer: container)
        layout.delegate = context.coordinator
        view.delegate = context.coordinator
        view.coordinator = context.coordinator
        view.isRichText = false
        view.allowsUndo = true
        view.drawsBackground = false
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.textContainerInset = NSSize(width: 0, height: 2)
        view.textContainer?.lineFragmentPadding = 0
        view.isVerticallyResizable = true
        view.isHorizontallyResizable = false
        view.autoresizingMask = [.width]
        view.minSize = NSSize(width: 0, height: 0)
        view.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        view.placeholder = placeholder
        view.string = text
        view.typingAttributes = MarkdownStyler.baseAttributes

        let scroll = NSScrollView()
        scroll.documentView = view
        scroll.drawsBackground = false
        // The theme can differ from the system's scheme; the text view resolves its label colors
        // (text and placeholder) against this appearance.
        scroll.appearance = NSAppearance(named: context.environment.colorScheme == .dark ? .darkAqua : .aqua)
        // The editor scrolls once its text passes `maxHeight`; the overlay scroller takes no width.
        scroll.hasVerticalScroller = maxHeight != nil
        scroll.scrollerStyle = .overlay
        scroll.hasHorizontalScroller = false
        scroll.autohidesScrollers = true
        context.coordinator.view = view
        context.coordinator.restyle()
        return scroll
    }

    /// Up to its text's height, kept between `minHeight` and `maxHeight`; past the cap the text
    /// scrolls inside the editor instead of growing its box. A `frame(maxHeight:)` can't cap it:
    /// SwiftUI doesn't clip, so a taller editor draws over its neighbours.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView scroll: NSScrollView, context: Context) -> CGSize? {
        guard let view = scroll.documentView as? NSTextView, let layout = view.layoutManager, let container = view.textContainer,
              let width = proposal.width, width > 0
        else { return nil }
        container.size = NSSize(width: width - view.textContainerInset.width * 2, height: .greatestFiniteMagnitude)
        layout.ensureLayout(for: container)
        let content = layout.usedRect(for: container).height + view.textContainerInset.height * 2 + 6
        let height = min(max(ceil(content), minHeight), maxHeight ?? .greatestFiniteMagnitude)
        // Keep the document view as tall as its text so it scrolls inside the capped editor.
        let document = max(height, ceil(content))
        if view.frame.height != document {
            view.frame.size.height = document
        }
        return CGSize(width: width, height: height)
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.parent = self
        scroll.appearance = NSAppearance(named: context.environment.colorScheme == .dark ? .darkAqua : .aqua)
        scroll.hasVerticalScroller = maxHeight != nil
        guard let view = scroll.documentView as? MarkdownTextView else { return }
        view.placeholder = placeholder
        if !view.hasMarkedText(), view.string != text {
            let selection = view.selectedRanges
            // New text from outside (another work item, an agent): the old undo steps no longer fit it.
            view.undoManager?.removeAllActions(withTarget: view)
            if let storage = view.textStorage { view.undoManager?.removeAllActions(withTarget: storage) }
            view.string = text
            let length = (text as NSString).length
            view.selectedRanges = selection.map { NSValue(range: NSRange(location: min($0.rangeValue.location, length), length: 0)) }
            context.coordinator.restyle()
        }
    }

    final class Coordinator: NSObject, NSTextViewDelegate, NSLayoutManagerDelegate {
        var parent: MarkdownEditor
        weak var view: MarkdownTextView?
        /// The paragraphs shown as raw Markdown: those under the selection while the editor is focused.
        private var activeRange: NSRange?

        init(_ parent: MarkdownEditor) { self.parent = parent }

        func textDidChange(_ notification: Notification) {
            // An input method is still composing: wait for the committed text.
            guard let view, !view.hasMarkedText() else { return }
            parent.text = view.string
            restyle()
        }

        func textViewDidChangeSelection(_ notification: Notification) {
            guard let view else { return }
            if currentActiveRange(view) != activeRange { restyle() }
        }

        func focusChanged(_ isFocused: Bool) {
            restyle()
            parent.onFocusChange(isFocused)
        }

        private func currentActiveRange(_ view: MarkdownTextView) -> NSRange? {
            guard view.isFocused else { return nil }
            return (view.string as NSString).paragraphRange(for: view.selectedRange())
        }

        func restyle() {
            // Restyling replaces the attributes of the uncommitted text an input method is composing.
            guard let view, !view.hasMarkedText(), let storage = view.textStorage else { return }
            activeRange = currentActiveRange(view)
            MarkdownStyler.style(storage, active: activeRange)
            if let layout = view.layoutManager {
                let all = NSRange(location: 0, length: storage.length)
                layout.invalidateGlyphs(forCharacterRange: all, changeInLength: 0, actualCharacterRange: nil)
                layout.invalidateLayout(forCharacterRange: all, actualCharacterRange: nil)
            }
            view.typingAttributes = MarkdownStyler.baseAttributes
            view.needsDisplay = true
        }

        // Hides the Markdown characters marked by the styler, and draws a bullet or a box in place
        // of a list marker.
        func layoutManager(
            _ layoutManager: NSLayoutManager, shouldGenerateGlyphs glyphs: UnsafePointer<CGGlyph>,
            properties: UnsafePointer<NSLayoutManager.GlyphProperty>, characterIndexes: UnsafePointer<Int>,
            font: NSFont, forGlyphRange glyphRange: NSRange
        ) -> Int {
            guard let storage = layoutManager.textStorage else { return 0 }
            let count = glyphRange.length
            var newGlyphs = Array(UnsafeBufferPointer(start: glyphs, count: count))
            var newProperties = Array(UnsafeBufferPointer(start: properties, count: count))
            var changed = false
            for index in 0..<count {
                let character = characterIndexes[index]
                guard character < storage.length else { continue }
                if storage.attribute(.markdownHidden, at: character, effectiveRange: nil) != nil {
                    // A control character with no advance (below), not a `.null` glyph: TextKit
                    // measures a line that starts with a null glyph wrong, so a wrapped line's
                    // code box and strikethrough landed at the margin.
                    newProperties[index] = .controlCharacter
                    changed = true
                } else if let symbol = storage.attribute(.markdownSymbol, at: character, effectiveRange: nil) as? String {
                    let glyphFont = storage.attribute(.font, at: character, effectiveRange: nil) as? NSFont ?? font
                    var unichars = Array(symbol.utf16)
                    var glyph = CGGlyph()
                    if CTFontGetGlyphsForCharacters(glyphFont as CTFont, &unichars, &glyph, 1) {
                        newGlyphs[index] = glyph
                        changed = true
                    }
                }
            }
            guard changed else { return 0 }
            layoutManager.setGlyphs(newGlyphs, properties: newProperties, characterIndexes: characterIndexes, font: font, forGlyphRange: glyphRange)
            return count
        }

        // A hidden Markdown character takes no room.
        func layoutManager(
            _ layoutManager: NSLayoutManager, shouldUse action: NSLayoutManager.ControlCharacterAction,
            forControlCharacterAt charIndex: Int
        ) -> NSLayoutManager.ControlCharacterAction {
            guard let storage = layoutManager.textStorage, charIndex < storage.length,
                  storage.attribute(.markdownHidden, at: charIndex, effectiveRange: nil) != nil
            else { return action }
            return .zeroAdvancement
        }
    }
}

final class MarkdownTextView: NSTextView {
    weak var coordinator: MarkdownEditor.Coordinator?
    var placeholder = "" { didSet { needsDisplay = true } }
    private(set) var isFocused = false

    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        if accepted {
            isFocused = true
            coordinator?.focusChanged(true)
        }
        return accepted
    }

    override func resignFirstResponder() -> Bool {
        let accepted = super.resignFirstResponder()
        if accepted {
            isFocused = false
            coordinator?.focusChanged(false)
        }
        return accepted
    }

    private static let pasteTimestamp: DateFormatter = {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = .current
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        return formatter
    }()

    static func clipboardPNGData(from pasteboard: NSPasteboard) -> Data? {
        if pasteboard.string(forType: .string) != nil { return nil }
        if pasteboard.data(forType: .fileURL) != nil { return nil }
        if let png = pasteboard.data(forType: .png) { return png }
        if let tiff = pasteboard.data(forType: .tiff),
           let rep = NSBitmapImageRep(data: tiff)
        {
            return rep.representation(using: .png, properties: [:])
        }
        return nil
    }

    override func paste(_ sender: Any?) {
        if let onPasteImage = coordinator?.parent.onPasteImage,
           let png = Self.clipboardPNGData(from: .general)
        {
            let filename = "pasted-image-\(Self.pasteTimestamp.string(from: .now)).png"
            let tempURL = FileManager.default.temporaryDirectory
                .appendingPathComponent("openboard-paste-\(UUID().uuidString).png")
            defer { try? FileManager.default.removeItem(at: tempURL) }
            do {
                try png.write(to: tempURL, options: .atomic)
                if let storageKey = onPasteImage(tempURL, filename) {
                    insertText("![Pasted image](attachments/\(storageKey))", replacementRange: selectedRange())
                }
            } catch {
                NSSound.beep()
            }
            return
        }
        super.paste(sender)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard isFocused, event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command else {
            return super.performKeyEquivalent(with: event)
        }
        switch event.charactersIgnoringModifiers {
        case "b": wrapSelection(in: "**")
        case "i": wrapSelection(in: "_")
        default: return super.performKeyEquivalent(with: event)
        }
        return true
    }

    /// Wraps the selection in `marker`, or puts the caret between a new pair.
    private func wrapSelection(in marker: String) {
        let range = selectedRange()
        let selected = (string as NSString).substring(with: range)
        insertText(marker + selected + marker, replacementRange: range)
        let markerLength = (marker as NSString).length
        setSelectedRange(NSRange(location: range.location + markerLength, length: (selected as NSString).length))
    }

    /// The code blocks on screen: their panels and the code a copy button copies.
    private var codeBlocks: [(panel: NSRect, code: String)] = []
    private var copiedBlock: Int?

    private func copyButtonRect(for panel: NSRect) -> NSRect {
        NSRect(x: panel.maxX - 28, y: panel.minY + 6, width: 20, height: 20)
    }

    /// Each code block is one rounded panel across the editor's width, behind its text.
    override func drawBackground(in rect: NSRect) {
        super.drawBackground(in: rect)
        codeBlocks = []
        guard let layout = layoutManager, let container = textContainer, let storage = textStorage, storage.length > 0 else { return }
        let text = storage.string as NSString
        // A block's lines are separate runs (the newlines between them carry no attribute): join them.
        var ranges: [(block: Int, range: NSRange)] = []
        storage.enumerateAttribute(.markdownCodeBlock, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            guard let block = value as? Int else { return }
            if let last = ranges.last, last.block == block {
                ranges[ranges.count - 1].range = NSUnionRange(last.range, range)
            } else {
                ranges.append((block, range))
            }
        }
        for (_, range) in ranges {
            let glyphs = layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            var panel = layout.boundingRect(forGlyphRange: glyphs, in: container)
            panel.origin.x = 0
            panel.size.width = container.size.width
            panel = panel.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y).insetBy(dx: 0, dy: -3)
            // The space before the block's first line is a gap above the panel, not part of it.
            if let first = storage.attribute(.paragraphStyle, at: range.location, effectiveRange: nil) as? NSParagraphStyle {
                panel.origin.y += first.paragraphSpacingBefore
                panel.size.height -= first.paragraphSpacingBefore
            }
            NSColor.secondaryLabelColor.withAlphaComponent(0.1).setFill()
            NSBezierPath(roundedRect: panel, xRadius: 8, yRadius: 8).fill()
            // The code: the block's lines without its fence lines.
            var lines = text.substring(with: range).components(separatedBy: "\n")
            if lines.first?.trimmingCharacters(in: .whitespaces).hasPrefix("```") == true { lines.removeFirst() }
            while let last = lines.last, last.isEmpty || last.trimmingCharacters(in: .whitespaces).hasPrefix("```") { lines.removeLast() }
            codeBlocks.append((panel, lines.joined(separator: "\n")))
        }
        window?.invalidateCursorRects(for: self)
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if let index = codeBlocks.firstIndex(where: { copyButtonRect(for: $0.panel).insetBy(dx: -4, dy: -4).contains(point) }) {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(codeBlocks[index].code, forType: .string)
            copiedBlock = index
            needsDisplay = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { [weak self] in
                self?.copiedBlock = nil
                self?.needsDisplay = true
            }
            return
        }
        super.mouseDown(with: event)
    }

    override func resetCursorRects() {
        super.resetCursorRects()
        for block in codeBlocks { addCursorRect(copyButtonRect(for: block.panel), cursor: .pointingHand) }
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        // A copy button in each code block's top right corner; a check for a moment after a copy.
        for (index, block) in codeBlocks.enumerated() {
            let symbol = copiedBlock == index ? "checkmark" : "doc.on.doc"
            let configuration = NSImage.SymbolConfiguration(pointSize: 11, weight: .medium)
                .applying(.init(paletteColors: [copiedBlock == index ? .controlAccentColor : .secondaryLabelColor]))
            if let image = NSImage(systemSymbolName: symbol, accessibilityDescription: String(localized: "Copy code"))?.withSymbolConfiguration(configuration) {
                let button = copyButtonRect(for: block.panel)
                let size = image.size
                image.draw(in: NSRect(x: button.midX - size.width / 2, y: button.midY - size.height / 2, width: size.width, height: size.height))
            }
        }
        guard string.isEmpty, !placeholder.isEmpty else { return }
        let attributes: [NSAttributedString.Key: Any] = [
            .font: MarkdownStyler.bodyFont,
            .foregroundColor: NSColor.placeholderTextColor,
        ]
        let text = placeholder as NSString
        let isMirrored = userInterfaceLayoutDirection == .rightToLeft
        let x = isMirrored ? bounds.width - textContainerInset.width - text.size(withAttributes: attributes).width : textContainerInset.width
        text.draw(at: NSPoint(x: x, y: textContainerInset.height), withAttributes: attributes)
    }
}

extension NSAttributedString.Key {
    /// A Markdown character drawn with no width while its line isn't being edited.
    static let markdownHidden = NSAttributedString.Key("OAMarkdownHidden")
    /// A list marker drawn as this symbol (a bullet, a box) while its line isn't being edited.
    static let markdownSymbol = NSAttributedString.Key("OAMarkdownSymbol")
    /// The number of the code block a line belongs to, its fence lines included.
    static let markdownCodeBlock = NSAttributedString.Key("OAMarkdownCodeBlock")
    /// Inline code, drawn on a rounded box by `MarkdownLayoutManager`.
    nonisolated static let markdownInlineCode = NSAttributedString.Key("OAMarkdownInlineCode")
}

/// Draws inline code on a rounded box on each line it covers, as wide as its glyphs. The
/// `.backgroundColor` attribute filled code that wraps out to the right margin and back across a
/// list item's indent.
nonisolated final class MarkdownLayoutManager: NSLayoutManager {
    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        // The boxes go first, so the selection draws over them.
        if let storage = textStorage {
            let characters = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
            storage.enumerateAttribute(.markdownInlineCode, in: characters) { value, range, _ in
                guard value != nil else { return }
                let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
                enumerateLineFragments(forGlyphRange: glyphs) { _, _, container, lineGlyphs, _ in
                    let piece = self.trimmed(NSIntersectionRange(glyphs, lineGlyphs))
                    guard piece.length > 0 else { return }
                    let box = self.boundingRect(forGlyphRange: piece, in: container)
                        .offsetBy(dx: origin.x, dy: origin.y).insetBy(dx: -2, dy: 0)
                    MarkdownStyler.codeBackground.setFill()
                    NSBezierPath(roundedRect: box, xRadius: 4, yRadius: 4).fill()
                }
            }
        }
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
    }

    /// `range` without the hidden or blank glyphs at either end.
    private func trimmed(_ range: NSRange) -> NSRange {
        var start = range.location
        var end = NSMaxRange(range)
        while start < end, isBlank(start) { start += 1 }
        while end > start, isBlank(end - 1) { end -= 1 }
        return NSRange(location: start, length: end - start)
    }

    private func isBlank(_ glyph: Int) -> Bool {
        if !propertyForGlyph(at: glyph).isDisjoint(with: [.null, .controlCharacter]) { return true }
        guard let storage = textStorage else { return true }
        let character = characterIndexForGlyph(at: glyph)
        guard character < storage.length else { return true }
        let unit = (storage.string as NSString).character(at: character)
        return UnicodeScalar(unit).map { CharacterSet.whitespacesAndNewlines.contains($0) } ?? false
    }
}

/// Sets the attributes Live Preview needs: styles everywhere, and hidden characters and symbols on
/// lines outside `active`.
enum MarkdownStyler {
    static let bodyFont = NSFont.systemFont(ofSize: NSFont.systemFontSize + 1)
    static let codeFont = NSFont.monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
    static var baseAttributes: [NSAttributedString.Key: Any] {
        [.font: bodyFont, .foregroundColor: NSColor.labelColor]
    }

    private static func regex(_ pattern: String) -> NSRegularExpression {
        // The patterns are constants; a typo should fail loudly in development.
        try! NSRegularExpression(pattern: pattern)
    }

    private static let heading = regex(#"^(#{1,6})\s+"#)
    private static let check = regex(#"^(\s*)([-*+])\s+\[([ xX])\]\s+"#)
    private static let bullet = regex(#"^(\s*)([-*+])\s+"#)
    private static let numbered = regex(#"^(\s*)\d+[.)]\s+"#)
    private static let quote = regex(#"^>\s?"#)
    private static let rule = regex(#"^\s*(-{3,}|\*{3,}|_{3,})\s*$"#)
    private static let code = regex(#"`([^`\n]+)`"#)
    private static let fence = regex(#"^\s*(```)"#)
    private static let oneLineFence = regex(#"^\s*(```)(.+?)(```)\s*$"#)
    private static let bold = regex(#"(\*\*|__)(?=\S)(.+?)(?<=\S)\1"#)
    private static let italic = regex(#"(?<![*_\w])([*_])(?=[^\s*_])(.+?)(?<=[^\s*_])\1(?![*_\w])"#)
    private static let strike = regex(#"~~(?=\S)(.+?)(?<=\S)~~"#)
    private static let link = regex(#"\[([^\]\n]+)\]\(([^)\s]+)\)"#)

    static func style(_ storage: NSTextStorage, active: NSRange?) {
        let text = storage.string as NSString
        let all = NSRange(location: 0, length: text.length)
        storage.beginEditing()
        storage.setAttributes(baseAttributes, range: all)
        var inFence = false
        var language = ""
        var block = 0
        text.enumerateSubstrings(in: all, options: [.byParagraphs, .substringNotRequired]) { _, line, _, _ in
            let isActive = active.map { NSIntersectionRange($0, line).length > 0 || ($0.length == 0 && $0.location == line.location) } ?? false
            let raw = text.substring(with: line)
            let local = NSRange(location: 0, length: (raw as NSString).length)
            func absolute(_ range: NSRange) -> NSRange { NSRange(location: line.location + range.location, length: range.length) }
            // ```code``` on one line is inline code, not a fence.
            if !inFence, let match = oneLineFence.firstMatch(in: raw, range: local) {
                storage.addAttributes([.font: codeFont, .markdownInlineCode: true], range: absolute(match.range(at: 2)))
                for marker in [match.range(at: 1), match.range(at: 3)] {
                    storage.addAttributes([.font: codeFont, .foregroundColor: NSColor.secondaryLabelColor], range: absolute(marker))
                    if !isActive { storage.addAttribute(.markdownHidden, value: true, range: absolute(marker)) }
                }
                return
            }
            // A fence line opens or closes a code block, drawn as one panel (`MarkdownTextView`). Its
            // backticks hide while you're elsewhere; the language name stays as the panel's label.
            if let match = fence.firstMatch(in: raw, range: local) {
                if !inFence {
                    block += 1
                    language = (raw as NSString).substring(from: NSMaxRange(match.range(at: 1)))
                        .trimmingCharacters(in: .whitespaces).lowercased()
                }
                inFence.toggle()
                storage.addAttributes([
                    .font: codeFont, .foregroundColor: NSColor.secondaryLabelColor,
                    .paragraphStyle: codeParagraph, .markdownCodeBlock: block,
                ], range: line)
                if !isActive {
                    storage.addAttribute(.markdownHidden, value: true, range: absolute(match.range(at: 1)))
                    // Away from the caret a fence takes little room: a small language label on top, or
                    // just the panel's edge when there's nothing to show.
                    let label = (raw as NSString).substring(from: NSMaxRange(match.range(at: 1))).trimmingCharacters(in: .whitespaces)
                    storage.addAttributes(label.isEmpty ? fenceGap : fenceLabel, range: line)
                }
                return
            }
            if inFence {
                storage.addAttributes([.font: codeFont, .paragraphStyle: codeParagraph, .markdownCodeBlock: block], range: line)
                for (range, color) in SyntaxHighlighter.colors(for: raw, language: language) {
                    storage.addAttribute(.foregroundColor, value: color, range: absolute(range))
                }
                return
            }
            styleLine(storage, raw: raw, line: line, isActive: isActive)
        }
        storage.endEditing()
    }

    nonisolated static var codeBackground: NSColor { NSColor.secondaryLabelColor.withAlphaComponent(0.12) }

    /// Code reads from the left in every language.
    private static func codeDirection() -> NSMutableParagraphStyle {
        let style = NSMutableParagraphStyle()
        style.baseWritingDirection = .leftToRight
        style.alignment = .left
        return style
    }

    /// A fence line with a language, away from the caret: the language, small.
    private static let fenceLabel: [NSAttributedString.Key: Any] = {
        let style = codeDirection()
        style.firstLineHeadIndent = codePadding
        style.headIndent = codePadding
        style.maximumLineHeight = 16
        style.paragraphSpacingBefore = 8
        return [.font: NSFont.monospacedSystemFont(ofSize: 10, weight: .medium), .paragraphStyle: style]
    }()

    /// An empty fence line, away from the caret: a sliver, so the panel hugs its code.
    private static let fenceGap: [NSAttributedString.Key: Any] = {
        let style = codeDirection()
        style.maximumLineHeight = 6
        style.minimumLineHeight = 6
        return [.font: NSFont.systemFont(ofSize: 4), .paragraphStyle: style]
    }()

    /// Lines of a code block sit inset in their panel.
    static let codePadding: CGFloat = 12
    private static let codeParagraph: NSParagraphStyle = {
        let style = codeDirection()
        style.firstLineHeadIndent = codePadding
        style.headIndent = codePadding
        style.tailIndent = -codePadding
        style.lineSpacing = 2
        return style
    }()

    /// How far each level of a nested list sits in: two spaces (or half a tab) of Markdown indent.
    static let listLevelIndent: CGFloat = 18

    private static func textWidth(_ string: String) -> CGFloat {
        ceil(NSAttributedString(string: string, attributes: [.font: bodyFont]).size().width)
    }

    /// The width of a list symbol as the layout manager delegate draws it: the body font's glyph.
    private static func symbolWidth(_ symbol: String) -> CGFloat {
        var unichars = Array(symbol.utf16)
        var glyph = CGGlyph()
        guard CTFontGetGlyphsForCharacters(bodyFont as CTFont, &unichars, &glyph, 1) else { return textWidth("-") }
        var advance = CGSize.zero
        CTFontGetAdvancesForGlyphs(bodyFont as CTFont, .horizontal, &glyph, &advance, 1)
        return ceil(advance.width)
    }

    /// Lines a list item up: its marker one level in per two spaces of Markdown indent, and its
    /// wrapped lines under its text, not under the marker. `match` starts with the leading
    /// whitespace as group 1; `shownMarkerWidth` is the marker and its spaces as drawn away from the caret.
    private static func indentList(_ storage: NSTextStorage, raw: String, line: NSRange, match: NSTextCheckingResult, shownMarkerWidth: CGFloat, isActive: Bool) {
        let leading = (raw as NSString).substring(with: match.range(at: 1))
        let columns = leading.reduce(0) { $0 + ($1 == "\t" ? 4 : 1) }
        let indent = CGFloat(columns / 2) * listLevelIndent
        let style = NSMutableParagraphStyle()
        if isActive {
            // The raw Markdown shows, leading spaces included: the marker stays where it was.
            let leadingWidth = textWidth(leading)
            style.firstLineHeadIndent = max(0, indent - leadingWidth)
            style.headIndent = style.firstLineHeadIndent + textWidth((raw as NSString).substring(with: match.range))
        } else {
            if match.range(at: 1).length > 0 {
                storage.addAttribute(.markdownHidden, value: true, range: NSRange(location: line.location + match.range(at: 1).location, length: match.range(at: 1).length))
            }
            style.firstLineHeadIndent = indent
            style.headIndent = indent + shownMarkerWidth
        }
        storage.addAttribute(.paragraphStyle, value: style, range: line)
    }

    private static func styleLine(_ storage: NSTextStorage, raw: String, line: NSRange, isActive: Bool) {
        let local = NSRange(location: 0, length: (raw as NSString).length)
        func absolute(_ range: NSRange) -> NSRange { NSRange(location: line.location + range.location, length: range.length) }
        func hide(_ range: NSRange) {
            if !isActive, range.length > 0 { storage.addAttribute(.markdownHidden, value: true, range: absolute(range)) }
        }
        func dim(_ range: NSRange) {
            storage.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: absolute(range))
        }
        var contentStart = 0

        if let match = heading.firstMatch(in: raw, range: local) {
            let level = match.range(at: 1).length
            let size: CGFloat = [22, 18, 16, 15, 14, 14][level - 1]
            storage.addAttribute(.font, value: NSFont.systemFont(ofSize: size, weight: .semibold), range: line)
            dim(match.range)
            hide(match.range)
            contentStart = match.range.length
        } else if let match = check.firstMatch(in: raw, range: local) {
            let isDone = (raw as NSString).substring(with: match.range(at: 3)) != " "
            let box = NSRange(location: match.range(at: 2).location, length: match.range.length - match.range(at: 2).location + match.range.location)
            dim(box)
            let symbol = isDone ? "☑" : "□"
            if !isActive {
                // "- [ ] " becomes one box: the dash draws the symbol, the rest takes no room.
                storage.addAttribute(.markdownSymbol, value: symbol, range: absolute(NSRange(location: box.location, length: 1)))
                storage.addAttribute(.foregroundColor, value: isDone ? NSColor.controlAccentColor : NSColor.secondaryLabelColor, range: absolute(NSRange(location: box.location, length: 1)))
                hide(NSRange(location: box.location + 1, length: box.length - 2))
            }
            let shown = symbolWidth(symbol) + textWidth((raw as NSString).substring(with: NSRange(location: NSMaxRange(box) - 1, length: 1)))
            indentList(storage, raw: raw, line: line, match: match, shownMarkerWidth: shown, isActive: isActive)
            let rest = NSRange(location: match.range.length, length: local.length - match.range.length)
            if isDone, rest.length > 0 {
                storage.addAttributes([
                    .strikethroughStyle: NSUnderlineStyle.single.rawValue,
                    .foregroundColor: NSColor.secondaryLabelColor,
                ], range: absolute(rest))
            }
            contentStart = match.range.length
        } else if let match = bullet.firstMatch(in: raw, range: local) {
            let marker = match.range(at: 2)
            dim(marker)
            if !isActive {
                storage.addAttribute(.markdownSymbol, value: "•", range: absolute(marker))
                storage.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: absolute(marker))
            }
            let spaces = (raw as NSString).substring(with: NSRange(location: NSMaxRange(marker), length: NSMaxRange(match.range) - NSMaxRange(marker)))
            indentList(storage, raw: raw, line: line, match: match, shownMarkerWidth: symbolWidth("•") + textWidth(spaces), isActive: isActive)
            contentStart = match.range.length
        } else if let match = numbered.firstMatch(in: raw, range: local) {
            storage.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: absolute(match.range))
            let number = (raw as NSString).substring(with: NSRange(location: NSMaxRange(match.range(at: 1)), length: NSMaxRange(match.range) - NSMaxRange(match.range(at: 1))))
            indentList(storage, raw: raw, line: line, match: match, shownMarkerWidth: textWidth(number), isActive: isActive)
            contentStart = match.range.length
        } else if let match = quote.firstMatch(in: raw, range: local) {
            dim(match.range)
            hide(match.range)
            storage.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: absolute(NSRange(location: match.range.length, length: local.length - match.range.length)))
            let style = NSMutableParagraphStyle()
            style.firstLineHeadIndent = 10
            style.headIndent = 10
            storage.addAttribute(.paragraphStyle, value: style, range: line)
            contentStart = match.range.length
        } else if rule.firstMatch(in: raw, range: local) != nil {
            storage.addAttributes([.foregroundColor: NSColor.tertiaryLabelColor], range: line)
            if !isActive {
                storage.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: line)
                storage.addAttribute(.strikethroughColor, value: NSColor.separatorColor, range: line)
            }
            return
        }

        let content = NSRange(location: contentStart, length: local.length - contentStart)
        guard content.length > 0 else { return }

        // Inline code first; nothing else applies inside it.
        var codeRanges: [NSRange] = []
        for match in code.matches(in: raw, range: content) {
            codeRanges.append(match.range)
            storage.addAttributes([.font: codeFont, .markdownInlineCode: true], range: absolute(match.range(at: 1)))
            let open = NSRange(location: match.range.location, length: 1)
            let close = NSRange(location: NSMaxRange(match.range) - 1, length: 1)
            for marker in [open, close] {
                dim(marker)
                hide(marker)
            }
        }
        func outsideCode(_ range: NSRange) -> Bool {
            !codeRanges.contains { NSIntersectionRange($0, range).length > 0 }
        }
        func markers(_ match: NSTextCheckingResult, inner: Int) {
            let body = match.range(at: inner)
            let open = NSRange(location: match.range.location, length: body.location - match.range.location)
            let close = NSRange(location: NSMaxRange(body), length: NSMaxRange(match.range) - NSMaxRange(body))
            for marker in [open, close] {
                dim(marker)
                hide(marker)
            }
        }
        func addTrait(_ trait: NSFontTraitMask, to range: NSRange) {
            storage.enumerateAttribute(.font, in: absolute(range)) { value, subrange, _ in
                let font = value as? NSFont ?? bodyFont
                storage.addAttribute(.font, value: NSFontManager.shared.convert(font, toHaveTrait: trait), range: subrange)
            }
        }

        for match in bold.matches(in: raw, range: content) where outsideCode(match.range) {
            addTrait(.boldFontMask, to: match.range(at: 2))
            markers(match, inner: 2)
        }
        for match in italic.matches(in: raw, range: content) where outsideCode(match.range) {
            addTrait(.italicFontMask, to: match.range(at: 2))
            markers(match, inner: 2)
        }
        for match in strike.matches(in: raw, range: content) where outsideCode(match.range) {
            storage.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: absolute(match.range(at: 1)))
            markers(match, inner: 1)
        }
        for match in link.matches(in: raw, range: content) where outsideCode(match.range) {
            let label = match.range(at: 1)
            let target = (raw as NSString).substring(with: match.range(at: 2))
            if let url = WebLink.inNotes(target) {
                storage.addAttribute(.link, value: url, range: absolute(label))
            }
            storage.addAttribute(.foregroundColor, value: NSColor.linkColor, range: absolute(label))
            let open = NSRange(location: match.range.location, length: 1)
            let close = NSRange(location: NSMaxRange(label), length: NSMaxRange(match.range) - NSMaxRange(label))
            for marker in [open, close] {
                dim(marker)
                hide(marker)
            }
        }
    }
}

/// Colors code by language, a line at a time: keywords, strings, numbers, comments, and the keys and
/// tags of YAML, JSON, HTML, and CSS. Enough to read code in a note; not a parser.
enum SyntaxHighlighter {
    private struct Language {
        var keywords: Set<String> = []
        var caseInsensitive = false
        var lineComments: [String] = []
        var keys: NSRegularExpression?
        var tags = false
    }

    private static func regex(_ pattern: String) -> NSRegularExpression {
        try! NSRegularExpression(pattern: pattern)
    }

    private static let cLike = ["//"]
    private static let languages: [String: Language] = {
        func words(_ list: String) -> Set<String> { Set(list.split(separator: " ").map(String.init)) }
        let swift = Language(keywords: words("let var func if else guard return struct class enum protocol extension import for in while repeat switch case default break continue true false nil self Self init deinit throw throws rethrows try catch async await static private public internal fileprivate open some any where as is inout mutating final override lazy weak defer do"), lineComments: cLike)
        let script = Language(keywords: words("const let var function return if else for of in while do switch case default break continue new class extends import from export as async await try catch finally throw true false null undefined this typeof instanceof interface type enum implements readonly public private protected static yield delete void"), lineComments: cLike)
        let python = Language(keywords: words("def class return if elif else for while in import from as with try except finally raise True False None and or not is lambda yield pass break continue async await global nonlocal assert del self"), lineComments: ["#"])
        let go = Language(keywords: words("func package import var const type struct interface map chan go defer return if else for range switch case default break continue fallthrough select nil true false"), lineComments: cLike)
        let rust = Language(keywords: words("fn let mut pub struct enum impl trait use mod match if else for while loop return true false self Self as ref where async await crate super const static move dyn unsafe type in break continue"), lineComments: cLike)
        let jvm = Language(keywords: words("public private protected class interface extends implements static final abstract void int long double float boolean char byte short new return if else for while do switch case default break continue try catch finally throw throws import package true false null this super fun val var object when is in out data sealed override open companion suspend"), lineComments: cLike)
        let c = Language(keywords: words("int long short char float double void unsigned signed const static struct union enum typedef return if else for while do switch case default break continue sizeof include define class public private protected virtual template typename namespace using new delete true false nullptr auto"), lineComments: cLike)
        let ruby = Language(keywords: words("def end class module if elsif else unless do while until for in return require require_relative true false nil self yield begin rescue ensure then case when attr_accessor"), lineComments: ["#"])
        let shell = Language(keywords: words("if then else elif fi for do done while until case esac function return export local in echo cd exit source set unset readonly"), lineComments: ["#"])
        let sql = Language(keywords: words("select from where insert into update set delete create table alter drop join left right inner outer full on as and or not null is in order by group having limit offset values primary key foreign references distinct union all case when then else end count sum avg min max"), caseInsensitive: true, lineComments: ["--"])
        let yaml = Language(keywords: words("true false null yes no on off"), lineComments: ["#"], keys: regex(#"^\s*-?\s*([\w.-]+)\s*:"#))
        let json = Language(keywords: words("true false null"), keys: regex(#"("[^"\n]*")\s*:"#))
        let css = Language(lineComments: [], keys: regex(#"([\w-]+)\s*:"#))
        let html = Language(tags: true)
        return [
            "swift": swift, "js": script, "javascript": script, "ts": script, "typescript": script, "jsx": script, "tsx": script,
            "python": python, "py": python, "go": go, "golang": go, "rust": rust, "rs": rust,
            "java": jvm, "kotlin": jvm, "kt": jvm, "scala": jvm, "c": c, "cpp": c, "c++": c, "h": c, "objc": c, "cs": jvm, "csharp": jvm,
            "ruby": ruby, "rb": ruby, "sh": shell, "bash": shell, "zsh": shell, "shell": shell, "console": shell,
            "sql": sql, "yaml": yaml, "yml": yaml, "json": json, "css": css, "scss": css,
            "html": html, "xml": html, "svg": html, "vue": html,
        ]
    }()

    private static let string = regex(#""(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|`[^`\n]*`"#)
    private static let number = regex(#"\b\d+(?:\.\d+)?\b"#)
    private static let word = regex(#"\b[A-Za-z_][A-Za-z0-9_]*\b"#)
    private static let tag = regex(#"</?([\w:-]+)|/?>"#)
    private static let attribute = regex(#"\s([\w:-]+)="#)
    private static let htmlComment = regex(#"<!--.*?(-->|$)"#)

    static func colors(for line: String, language name: String) -> [(NSRange, NSColor)] {
        let language = languages[name] ?? Language(lineComments: ["//", "#"])
        let text = line as NSString
        let all = NSRange(location: 0, length: text.length)
        var colors: [(NSRange, NSColor)] = []

        for match in number.matches(in: line, range: all) { colors.append((match.range, .systemPurple)) }
        for match in word.matches(in: line, range: all) {
            let token = text.substring(with: match.range)
            if language.keywords.contains(language.caseInsensitive ? token.lowercased() : token) {
                colors.append((match.range, .systemPink))
            } else if token.first?.isUppercase == true, !language.caseInsensitive, !language.tags {
                colors.append((match.range, .systemTeal))
            }
        }
        if language.tags {
            for match in tag.matches(in: line, range: all) { colors.append((match.range, .systemBlue)) }
            for match in attribute.matches(in: line, range: all) { colors.append((match.range(at: 1), .systemOrange)) }
        }
        if let keys = language.keys {
            for match in keys.matches(in: line, range: all) { colors.append((match.range(at: 1), .systemTeal)) }
        }
        let strings = string.matches(in: line, range: all).map(\.range)
        for range in strings { colors.append((range, .systemRed)) }

        // Comments last: they win over anything inside them, but a marker inside a string isn't one.
        for marker in language.lineComments {
            var search = NSRange(location: 0, length: text.length)
            while case let found = text.range(of: marker, range: search), found.location != NSNotFound {
                if !strings.contains(where: { NSLocationInRange(found.location, $0) }) {
                    colors.append((NSRange(location: found.location, length: text.length - found.location), .secondaryLabelColor))
                    break
                }
                search = NSRange(location: NSMaxRange(found), length: text.length - NSMaxRange(found))
            }
        }
        if language.tags {
            for match in htmlComment.matches(in: line, range: all) { colors.append((match.range, .secondaryLabelColor)) }
        }
        return colors
    }
}
