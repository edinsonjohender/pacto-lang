if cents % 100 < 0 {
    cents / 100 - 1
} else {
    cents / 100
}
