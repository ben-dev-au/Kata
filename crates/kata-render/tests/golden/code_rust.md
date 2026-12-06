```rust
/// Counts the jars on a shelf.
fn count(shelf: &[Jar]) -> usize {
    shelf.iter().filter(|j| j.full).count() // full ones only
}
```
