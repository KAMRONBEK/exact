# LLP 1174: An app without Rust of its own is checked and web-built without Rust

**Type:** RFC
**Status:** Stub; public text pending

An app with no Rust of its own is checked and built for the web with prebuilt tools, so its author needs no Rust toolchain. The executables find exact2's files at run time rather than by a path fixed at compile time. A program that reads the checkout it was built in names that checkout itself. The libraries `exact` links do not hold the path, so checkouts can share their builds. A prebuilt tool set matches a checkout by its input bytes.

Its public text has not been written. Cite it by number, and do not rely on content it does not yet have.
