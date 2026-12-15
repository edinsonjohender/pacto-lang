let task = shorten(ant.task, seconds);
Ant { age: ant.age + 1, carrying: ant.carrying && task.kind == 2, task }
