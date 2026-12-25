# LLP 1153: A website in Exact: nothing native until asked, and what the web still lacks

**Type:** RFC
**Status:** D6 implemented for Contract style rows.

`exact new` for a website writes only what a website needs, with no native host until one is asked for. The document also lists what the web host and Contract's vocabulary lack for sites.

## D6. Custom properties in style rows

Resolve `var(--name)` and `var(--name, fallback)` in the compiler for all hosts.
Follow [CSS inheritance](https://www.w3.org/TR/css-variables-1/) on the expanded
tree, starting at the reader. A slot fill inherits from the element enclosing the
slot. A component that reads a property needs its caller's ancestors even
when copied into a shared wrapper. So does each component that a prop
carries the reference to.

A component argument or prop default resolves at the row that uses the prop.
A state, derive, function, `let`, `for` or `match` has no such placement.
Refuse a reference that a style row receives from one, or through a function
call, if an element declares its name. Leave text that no row uses as written.

Evaluate each expression in its declaring scope. A declaration can name
another property in a string literal. Refuse cycles, and references inside
the computed value of a property that a row reads. Share the computation when
a style row or the web page first needs the value. A child's state starts
after the root's derives, so compute a value that reads one at each reader.
An unread native declaration adds zero plan bytes.

Skip a declaration whose value is `none` or `""`, then try the next ancestor, the design
token, the fallback and finally an unset row. A declaration on another branch
supplies no value. Name its location when the reader has neither token nor
fallback. Refuse a name absent from the entire app even with a fallback.
Preserve the token-only plan and the web publication of declarations (LLP
1172.011 E6). Compare engine rectangles and colours with CSS in Chromium
before and after removing the inner declaration.
