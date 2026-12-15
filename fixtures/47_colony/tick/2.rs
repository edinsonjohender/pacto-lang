let mut after = ant;
after.age = ant.age + 1;
if ant.task.left > seconds {
    after.task.left = ant.task.left - seconds;
} else {
    after.task = Task { kind: 0, left: 0 };
    after.carrying = false;
}
after
