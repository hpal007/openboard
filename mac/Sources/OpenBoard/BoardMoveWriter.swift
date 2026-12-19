import OpenBoardCore

enum BoardSwimlaneChange: Equatable, @unchecked Sendable {
    case module(String?)
    case priority(Priority)
    case label(from: String?, to: String?)
}

nonisolated struct BoardMoveResult: Sendable {
    let task: TaskItem
    /// Active destination order read after the commit (archived rows can occupy stored ranks).
    /// A failed follow-up read must not turn a successful commit into a rejected move.
    let destination: [TaskItem]?
    var swimlaneChange: BoardSwimlaneChange? = nil
    var blockedIDs: Set<String>? = nil
}

/// Board drops cross this boundary before entering synchronous Rust/SQLite code.
/// The actor serializes writes; a task cancellation never pretends a committed write was undone.
actor BoardMoveWriter {
    private let operation: @Sendable (String, String, Int, BoardSwimlaneChange?) -> Result<BoardMoveResult, Error>

    init(store: ProjectStore) {
        operation = { taskID, laneID, index, swimlaneChange in
            Result {
                let swimlaneMove = swimlaneChange.map { change -> SwimlaneMove in
                    switch change {
                    case .module(let moduleID): .module(moduleId: moduleID)
                    case .priority(let priority): .priority(priority: priority)
                    case .label(let fromID, let toID): .label(fromLabelId: fromID, toLabelId: toID)
                    }
                }
                let task = try store.moveTaskToSwimlane(
                    id: taskID, laneId: laneID, index: UInt32(max(index, 0)), swimlane: swimlaneMove
                )
                let destination = try? store.tasks(projectId: task.projectId).filter { $0.laneId == laneID }
                let blockedIDs = (try? store.blockedTaskIds(projectId: task.projectId)).map(Set.init)
                return BoardMoveResult(task: task, destination: destination, swimlaneChange: swimlaneChange, blockedIDs: blockedIDs)
            }
        }
    }

    init(operation: @escaping @Sendable (String, String, Int) -> Result<BoardMoveResult, Error>) {
        self.operation = { taskID, laneID, index, _ in
            operation(taskID, laneID, index)
        }
    }

    func move(_ taskID: String, to laneID: String, at index: Int, swimlaneChange: BoardSwimlaneChange? = nil) -> Result<BoardMoveResult, Error> {
        operation(taskID, laneID, index, swimlaneChange)
    }
}
