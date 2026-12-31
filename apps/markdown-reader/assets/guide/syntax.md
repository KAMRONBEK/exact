# What a page can hold

Back to [the welcome page](README.md).

Words can be **bold**, *italic*, ~~crossed out~~ or `code`, and they can have a note.[^1]

## Lists

1. First
2. Second
   - A point inside
     - One further in
3. Third

- [x] Written
- [ ] Read

## Quotes

> Reading maketh a full man.
>
> > A quote in a quote.

> [!WARNING]
> An alert stands out.

## Code

```rust
/// Says hello.
fn greet(name: &str) -> String {
    let times = 2; // twice
    format!("Hello, {name}! ").repeat(times)
}
```

## Tables

| Item | Kind | Price |
| :-- | :-: | --: |
| Notebook | Paper | 4.50 |
| A pencil with a long description that wraps | Wood | 1.20 |

---

[^1]: A note stands at the end of the page.
