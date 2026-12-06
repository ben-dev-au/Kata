Open a file and read it all:

```rust
let mut text = String::new();
{{c1::File::open(path)?}}.read_to_string(&mut {{c2::text}})?;
```
