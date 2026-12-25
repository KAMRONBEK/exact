# LLP 1088: String comparison, string functions and reserved words in Contract

**Type:** RFC
**Status:** Stub; public text pending

It makes strings compare in UTF-16 code-unit order, adds `slice`, `replaceAll`, `toLowerCase` and `toUpperCase` as JavaScript defines them, bounded by the maximum string length, and reserves words only where a name is bound.

`firstGraphemes(text, n)` returns the first `n` extended grapheme clusters of the text without normalizing it. It is a function, not a method, because JavaScript's strings have no such method; it takes its noun from the `grapheme` granularity of `Intl.Segmenter`. `slice`, `length` and `indexOf` keep their UTF-16 offsets. A count of 0 or less, or NaN, gives the empty string, a fraction truncates, and a literal fraction is refused when the app compiles. The compiler and the native hosts share the text engine's boundary state and Unicode 18 properties (LLP 1186). A native app links the function only when its plan calls it. The web uses [`Intl.Segmenter`](https://tc39.es/ecma402/#segmenter-objects). A browser with an older Unicode version can cut a newer character or emoji sequence at another place; the native answer is the reference.

Its public text has not been written. Cite it by number, and do not rely on content it does not yet have.
