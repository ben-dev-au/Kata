# Rust

What does `?` do after a `Result` in a function that returns `Result`?
?
If it's `Err`, the function returns early with that error (converted with `From`); if it's `Ok`, it gives the value inside.

The borrowing rule::Any number of shared references (`&T`) or exactly one mutable reference (`&mut T`), never both at once.

What does this print?
```rust
let v = vec![1, 2, 3];
let total: i32 = v.iter().sum();
println!("{total}");
```
?
`6`

A `String` owns its text on the heap; a ==`&str`== borrows text it doesn't own.

The trait `{}` formatting uses::`Display` (`{:?}` uses `Debug`).

The two variants of `Option<T>`::`Some(T)` and `None`.

What must every field be for a struct to derive `Copy`?
?
`Copy` too (and the struct must also implement `Clone`).

Write a closure that adds one to its argument.
?
```rust
let add_one = |x: i32| x + 1;
```
