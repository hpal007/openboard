import OpenBoardCore

nonisolated struct BoardMoveResult: Sendable {
    let task: TaskItem
    /// Active destination order read after the commit (archived rows can occupy stored ranks).
    /// A failed follow-up read must not turn a successful commit into a rejected move.
    let destination: [TaskItem]?
}

/// Board drops cross this boundary before entering synchronous Rust/SQLite code.
/// The actor serializes writes; a task cancellation never pretends a committed write was undone.
actor BoardMoveWriter {
    private let operation: @Sendable (String, String, Int) -> Result<BoardMoveResult, Error>

    init(store: ProjectStore) {
        operation = { taskID, laneID, index in
            Result {
                let task = try store.moveTask(id: taskID, laneId: laneID, index: UInt32(max(index, 0)))
                let destination = try? store.tasks(projectId: task.projectId).filter { $0.laneId == laneID }
                return BoardMoveResult(task: task, destination: destination)
            }
        }
    }

    init(operation: @escaping @Sendable (String, String, Int) -> Result<BoardMoveResult, Error>) {
        self.operation = operation
    }

    func move(_ taskID: String, to laneID: String, at index: Int) -> Result<BoardMoveResult, Error> {
        operation(taskID, laneID, index)
    }
}
