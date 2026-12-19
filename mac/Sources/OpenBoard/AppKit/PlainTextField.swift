import AppKit
import SwiftUI

/// A borderless AppKit text field for fields that come and go often (the ⌘K search, the task panel's
/// title). SwiftUI's `TextField` registers notification observers each time it joins a window and
/// never removes them, so a field shown thousands of times slowly fills memory; this one doesn't.
/// Return submits, Up and Down move, Escape cancels, and leaving the field ends editing.
struct PlainTextField: NSViewRepresentable {
    let placeholder: String
    @Binding var text: String
    var font: NSFont = .systemFont(ofSize: NSFont.systemFontSize)
    /// Wraps long text onto more lines instead of scrolling it sideways.
    var wraps = false
    /// Takes the keyboard as soon as it is in the window.
    var focusesOnAppear = false
    /// Optional compact presentation while unfocused; editing always uses the full bound text.
    var displayText: String?
    var isEditable = true
    var alignment: NSTextAlignment = .natural
    var onActivate: () -> Void = {}
    var onSubmit: () -> Void = {}
    var onMove: ((Int) -> Void)?
    var onCancel: (() -> Void)?
    var onEndEditing: () -> Void = {}

    func makeNSView(context: Context) -> Field {
        let field = Field()
        field.isEditable = isEditable
        field.isSelectable = isEditable
        field.isBordered = false
        field.isBezeled = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.delegate = context.coordinator
        field.usesSingleLineMode = !wraps
        field.cell?.wraps = wraps
        field.cell?.isScrollable = !wraps
        field.lineBreakMode = wraps ? .byWordWrapping : .byTruncatingTail
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.focusesOnAppear = focusesOnAppear
        return field
    }

    func updateNSView(_ field: Field, context: Context) {
        context.coordinator.parent = self
        // Leave the field alone while an input method is composing (Chinese, Japanese…): setting its
        // text or font throws the uncommitted characters away.
        if field.isComposing { return }
        let startsEditing = !field.isEditable && isEditable
        field.isEditable = isEditable
        field.isSelectable = isEditable
        field.alignment = alignment
        field.onActivate = onActivate
        if startsEditing {
            DispatchQueue.main.async { [weak field] in
                guard let field else { return }
                field.window?.makeFirstResponder(field)
            }
        }
        field.font = font
        field.placeholderString = placeholder
        field.appearance = NSAppearance(named: context.environment.colorScheme == .dark ? .darkAqua : .aqua)
        field.fullText = text
        field.restingText = displayText ?? text
        let shown = field.currentEditor() == nil ? field.restingText : text
        if field.stringValue != shown {
            field.stringValue = shown
            field.invalidateIntrinsicContentSize()
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView field: Field, context: Context) -> CGSize? {
        let width = proposal.width ?? field.intrinsicContentSize.width
        guard wraps, let cell = field.cell else {
            return CGSize(width: width, height: field.intrinsicContentSize.height)
        }
        let height = cell.cellSize(forBounds: NSRect(x: 0, y: 0, width: width, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: ceil(height))
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    final class Field: NSTextField {
        var focusesOnAppear = false
        var onActivate: () -> Void = {}
        override var acceptsFirstResponder: Bool { isEditable }
        override func mouseDown(with event: NSEvent) {
            if isEditable { super.mouseDown(with: event) } else { onActivate() }
        }
        var fullText = ""
        var restingText = ""

        override func becomeFirstResponder() -> Bool {
            stringValue = fullText
            let accepted = super.becomeFirstResponder()
            if !accepted { stringValue = restingText }
            return accepted
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard focusesOnAppear, window != nil else { return }
            DispatchQueue.main.async { [weak self] in
                guard let self, let window = self.window else { return }
                window.makeFirstResponder(self)
            }
        }
    }

    final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: PlainTextField

        init(_ parent: PlainTextField) { self.parent = parent }

        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSTextField, !field.isComposing else { return }
            (field as? Field)?.fullText = field.stringValue
            parent.text = field.stringValue
            if parent.wraps { field.invalidateIntrinsicContentSize() }
        }

        func controlTextDidEndEditing(_ notification: Notification) {
            parent.onEndEditing()
            if let field = notification.object as? Field {
                field.stringValue = parent.displayText ?? parent.text
            }
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            switch selector {
            case #selector(NSResponder.insertNewline(_:)):
                parent.onSubmit()
                return true
            case #selector(NSResponder.moveUp(_:)):
                guard let onMove = parent.onMove else { return false }
                onMove(-1)
                return true
            case #selector(NSResponder.moveDown(_:)):
                guard let onMove = parent.onMove else { return false }
                onMove(1)
                return true
            case #selector(NSResponder.cancelOperation(_:)):
                guard let onCancel = parent.onCancel else { return false }
                onCancel()
                return true
            default:
                return false
            }
        }
    }
}

extension NSControl {
    /// An input method holds uncommitted text in the field editor; it ends with a text change.
    var isComposing: Bool { (currentEditor() as? NSTextView)?.hasMarkedText() == true }
}
