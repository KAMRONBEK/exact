# LLP 1019: Fonts: declared, not loaded

**Type:** RFC
**Status:** Stub; public text pending

A font is a declaration in the Contract, compiled to plan tables and registered by the host before first layout, never loaded while the app runs. A bundled family gets an id from the compiler, and installed or generic families are named as lists.

A `font-family` choice compiles to stack ids when every result is a literal family list. Follow the result arms of conditionals, option and enum matches, and calls through component props. Check every selected family's faces. Arguments, conditions, match subjects and text keep their ordinary values. If any result is open, report a bundled family at the literal that names it. Runtime lookup can resolve only installed and generic families.

Validate each declaration and link its faces, also when no style of the view selects the family. A drawing surface, a module's element or a site's own style sheet can name it, and the compiler sees none of these.

Declare each face as a TrueType or OpenType file under `assets/`. Native hosts that bundle fonts keep the source bytes. The plan carries the text sizes that a file has drawings for, its `opsz` range in whole CSS pixels, so Android picks the drawing without opening the file. The web build encodes each face as [WOFF2](https://www.w3.org/TR/WOFF2/) to reduce download size. It transforms `glyf` and `loca` together when present and declares `format("woff2")`. The build record tracks the source file. The published URL and artifact revision identify the encoded bytes (LLP 1240.006 D1). A release encodes each face once, to the smallest size. A check and a development build encode it faster, since nobody downloads their files.

The web build splits a TrueType face by script. Each piece is a WOFF2 file and an `@font-face` rule with a [`unicode-range`](https://www.w3.org/TR/css-fonts-4/#unicode-range-desc), so a browser downloads a script only when a page draws it. The first piece has the letters of every Latin alphabet and common signs. Greek, Cyrillic and all other characters have a piece each. A script with fewer than 24 characters travels in the first piece, so a small font stays one file. Combining marks are in every piece, because a browser draws a letter and its mark from one file.

A piece keeps the kerning, substitutions and variation axes of its own characters. A browser does not kern two characters from different files. A word is in one script and so in one file, but a Greek or Cyrillic letter is not kerned with the comma after it. Splitting the Latin alphabets further would save an English page another 40% and leave gaps in words such as "Těžký" and "Từ".

A face with a table that the build does not split, such as color layers, stays whole. Native hosts bundle the whole face, since a person can type any script in an app.

The rest of its public text has not been written. Cite it by number, and do not rely on content it does not yet have.
