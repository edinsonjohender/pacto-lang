if task.left > seconds {
    Task { left: task.left - seconds, ..task }
} else {
    Task { kind: 0, left: 0 }
}
