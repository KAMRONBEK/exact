# LLP 1284: An OpenHarmony host

**Type:** RFC
**Status:** Provisional. The library links and its boundary is tested. No app runs on HarmonyOS NEXT
**Systems:** `host/ohos/`, `host/linux/`
**Related:** LLP 1231 (D2, D3: the host and the painter that this one shares), LLP 1197 (the Windows host, which shares them too), LLP 1208 (`ibex`), LLP 1186 (lines of text), LLP 1177.010 (W1 to W6)
**Governs:** `host/ohos/`, `loop/tables/units/ohos-link.toml`, `loop/tables/units/ohos-boundary.toml`

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1284/boundary` | A shell uses an app through the C boundary alone: picture, fonts, touch, typing, script, timer, alert, sheet, back, background and resize (D2). | `cargo test -p exact-ohos --test boundary seeded_an_app_is_used_through_the_boundary` | holds |
| `1284/reason` | A session that cannot go on says why and ignores later calls (D2). | `cargo test -p exact-ohos --test boundary seeded_a_session_says_why_it_stopped` | holds |
| `1284/link` | The library links for `aarch64-unknown-linux-ohos` with the pinned SDK and needs only the system's `libc.so` (D3). | `sh host/ohos/check.sh` | holds |

## Summary

HarmonyOS NEXT runs no Android apps. Its apps are `.hap` packages with an ArkTS or native part, and its open-source base is OpenHarmony. This document settles which part of such an app is Exact's Rust code and which part a shell would write for the system. It covers a first step: one library, `libexact_ohos.so`, with a C boundary that a shell can call.

**Compiling for OpenHarmony does not show that an app runs on HarmonyOS NEXT.** There is no `exact build harmonyos`, no ArkTS shell and no package. [The gate](#the-gate-for-a-real-host) says what a real host needs first.

## D1. Rust draws the page, and the shell talks to the system

| Rust (`libexact_ohos.so`) | The shell |
|---|---|
| Layout and text, with fonts that the shell lends | The `XComponent` surface and its display frames |
| The picture, as pixels for that surface | The system's fonts |
| Controls, scrolling, focus and navigation | The keyboard and its input methods |
| `app.ts` on `ibex`, on its own thread | Alerts, and the system's behavior around sheets |
| Timers and the app's state | The lifecycle, the back gesture and permissions |

Controls are painted and not made from ArkUI components. The painter and the host are those of `host/linux`, which the Windows window also uses, so a fix to either reaches all three. An [`XComponent`](https://github.com/openharmony/docs/blob/master/en/application-dev/ui/napi-xcomponent-guidelines.md) gives native code a surface, which is all that a painted page needs.

The library uses no Huawei service and no interface outside OpenHarmony. An app that wants push messages or payments from such a service gets them from its own shell.

## D2. The boundary

[`ExactOhos.h`](../host/ohos/include/ExactOhos.h) is the interface. All of it belongs to a session, and the library has no state of its own.

- **One thread.** The shell calls a session on one thread, at display frames. Only `wake` comes from another one, when a script has answered.
- **A picture is a copy.** `exact_ohos_frame` writes red, green, blue and alpha bytes into a buffer of the shell and says whether anything changed. The engine applies a change only after the picture before it was taken, so the library calls `wake` when one waited.
- **Fonts come by character.** Rust asks for a font that has a character, in a family, a weight and a slant. The shell knows the system's fonts and its order of fallbacks, so Chinese text gets the font that the person chose. Font bytes are lent, not copied.
- **The keyboard is the shell's.** It is told which field has the focus, its text and its place, and it sends back the whole text. Marked text, as while a person writes pinyin, is sent as such.
- **Alerts are the shell's, and sheets are drawn.** An alert is a title, a message and buttons, so the system can show it. A sheet can hold any control, so Rust draws it and the shell only learns that it is open.
- **Errors stop a session.** The reason is a text. A panic ends the process, as in every release build here.

In Rust, OpenHarmony is `target_os = "linux"` with `target_env = "ohos"`. Code that means a Linux desktop must exclude it: `host/linux` links Wayland only without it. Where the engine asks for Linux to choose a look, such as the indent of a list, this host gets the look of the painted Linux window.

### What it does not do yet

- It has no network, no pictures, no canvas, no animation, and no date, time zone or language from the system.
- Text has no ellipsis, no balanced lines, no background behind a part of a line, no inline picture, no color emoji, and no glyphs that depend on the language, such as the Chinese and Japanese forms of one character.
- A field shows its text without a caret or a selection.
- A screen reader finds nothing. The scene has the names and roles for one.
- The processor paints every picture whole. No device has been measured.

## D3. The SDK is pinned, and only the check uses it

Linking needs the C library and the linker of the OpenHarmony SDK. The check uses the native part of the official OpenHarmony 6.1 release, package version 6.1.0.31 (API 23), named by its address and SHA-256 in [`check.sh`](../host/ohos/check.sh). It needs no account. `check.sh --fetch` downloads it once (2.5 GB). The hourly unit never downloads, and is skipped with the reason when the SDK or the Rust target is absent. No build of an app reads it.

OpenHarmony's own files in the SDK are under the Apache License 2.0, its compiler is LLVM under the same license with the LLVM exception, and its C library is musl under the MIT license. The SDK's `NOTICE.txt` and `llvm/NOTICE` list the rest. The repository holds none of it. A linked library contains startup and compiler support code from the SDK, so a package that ships one must carry those notices.

The release library for aarch64 has 18.7 MB, most of it the engine and `ibex`, and exports `ibex`'s symbols too. A real host sets a ceiling for it (P9).

## What was run

The Oniro emulator, an open-source OpenHarmony 7.0 image for x86-64, started on an x86-64 Linux machine without an account and without hardware virtualization. In its shell, as root and outside the sandbox of an app, [`hello.c`](../host/ohos/hello/hello.c) opened `apps/hello` with the same sources linked for `x86_64-unknown-linux-ohos`, and a second page with a field, a button and aligned text. Both pictures were the same bytes as on the build machine. The boundary test passed there too, with every seeded shell refused: a script answered from its own thread, text was typed, an alert was answered, and the app went to the background and returned.

This shows that the code runs on OpenHarmony's C library and kernel. It shows nothing about a surface, an input method, the app sandbox, aarch64 or HarmonyOS NEXT.

## The gate for a real host

A target for `exact build` waits for all of these:

1. **A device or an emulator that runs the app**, which the people who maintain the host can use again for each release.
2. **A signing path.** HarmonyOS NEXT installs only signed packages, and a profile comes from an account with AppGallery Connect. Someone must hold one for tests.
3. **One small app used end to end** in a `.hap`: type Chinese with the system's input method, answer an alert, open and close a sheet, go to the background and return, and turn the device.

Until then this host stays provisional, and a change to shared code may break it without holding that change back.
