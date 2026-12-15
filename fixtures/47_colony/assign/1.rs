if ant.task.kind != 0 {
    return Err(AssignError::Busy);
}
Ok(Ant { task: Task { kind, left: length }, carrying: false, ..ant })
