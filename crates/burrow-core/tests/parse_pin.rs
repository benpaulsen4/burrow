//! `parse` pinned: the whole `Model` for each fixture is the one it was
//! (ED-02). A change here means the render model changed; when that is
//! meant, check the new model and paste the printed fingerprint.

use burrow_core::fixture::{
    EOF_CALLOUT_NOTE, EOF_QUOTE_NOTE, SPACING_NOTE, code_note, long_note, r1_note, sized_note,
};
use burrow_core::markdown::parse;

/// Every node kind the parser handles, and the cases its kinds split on.
const EDGES: &str = "---
title: Edges
---
Setext one
===

Setext
two
---

- item
  -
- item text
  -
  1.

# Closing hashes ##
> ## Quoted heading #
> > nested
- > in an item

> [!warning] Careful
> body #tag

**strong** *emph* ~~strike~~ ~one~ ==high
light== `code` ``two ` ticks``
<span>#nottag</span> <https://auto.example> https://bare.example
[link](https://example.com) [[Note]] [[Note|Alias]] [[Note#Heading]] [[Note#^block]]
![[photo.png|300x200]]
![[photo.png|caption 300]] and text
![[Other note]]
![alt|120](https://example.com/a.png)
![local](img/a.png) inline

| a `#c` | [[W]] ![[x.png\\|40]] |
|---|---|
| **b** #t | [l](u) ![i](p.png) |

> | q | r |
> |---|---|
> | 1 | 2 |

1. one
2) two
- [ ] open
- [x] done
* star
+ plus

    indented code

***

<div>
#html
</div>

- ```js
  x
  ```

```rust
fn main() {}
```

```
```

```py
unclosed
";

/// FNV-1a over the model's `Debug` text: stable across runs and toolchains.
fn fingerprint(text: &str) -> u64 {
    format!("{:?}", parse(text))
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
}

#[test]
fn parse_output_is_pinned() {
    let cases: [(&str, String, u64); 9] = [
        ("r1", r1_note(), 0x388d_616a_e1de_b842),
        ("spacing", SPACING_NOTE.into(), 0xd349_1790_9b73_9829),
        ("eof-quote", EOF_QUOTE_NOTE.into(), 0x591f_7e7b_6fc5_9d6b),
        (
            "eof-callout",
            EOF_CALLOUT_NOTE.into(),
            0xd6dd_117d_89b1_2625,
        ),
        ("long-5000", long_note(5000), 0x4887_a69f_2065_a9ff),
        ("code-60x138", code_note(60, 138), 0x79f6_8564_538c_0425),
        ("big-1mb", sized_note(1 << 20), 0x93b4_e741_929f_e7c5),
        (
            "home-server",
            include_str!("../../../docs/spike/home-server.md").into(),
            0xbe3f_a0c1_ce14_f17d,
        ),
        ("edges", EDGES.into(), 0xce05_4bd3_ae94_cd4c),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(name, text, want)| {
            let got = fingerprint(text);
            (got != *want).then(|| format!("{name}: {got:#018x}, pinned {want:#018x}"))
        })
        .collect();
    assert!(wrong.is_empty(), "models changed:\n{}", wrong.join("\n"));
}
