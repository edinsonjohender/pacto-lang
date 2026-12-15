let mut after = ant;
after.age = ant.age + 1;
if ant.task.left > seconds {
    after.task.left = ant.task.left - seconds;
} else {
    after.task.left = 0;
}
after
