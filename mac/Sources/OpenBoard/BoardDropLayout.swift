import Foundation

/// Measured cards only: lazy offscreen cards must never acquire invented heights.
/// The order is updated when lane data changes, independently of pointer movement.
struct BoardDropLayout {
    private(set) var ids: [String] = []
    private var indices: [String: Int] = [:]

    mutating func update(_ ids: [String]) {
        guard ids != self.ids else { return }
        self.ids = ids
        indices = Dictionary(uniqueKeysWithValues: ids.enumerated().map { ($0.element, $0.offset) })
    }

    func slot(at y: CGFloat, excluding draggedID: String?, frames: [String: CGRect], viewport: CGRect) -> Int? {
        let draggedIndex = draggedID.flatMap { indices[$0] }
        let count = ids.count - (draggedIndex == nil ? 0 : 1)
        if count == 0 { return 0 }
        // Only realised cards intersecting the lane viewport participate. Their original indices
        // retain the correct insertion rank even after hundreds of unmeasured cards above them.
        let visible = frames.compactMap { id, frame -> (Int, CGRect)? in
            guard id != draggedID, let index = indices[id], frame.height > 0,
                  frame.intersects(viewport) else { return nil }
            let slot = index - ((draggedIndex.map { $0 < index } ?? false) ? 1 : 0)
            return (slot, frame)
        }.sorted { $0.0 < $1.0 }
        for (index, frame) in visible where y < frame.midY { return index }
        return visible.last.map { min($0.0 + 1, count) }
    }
}
