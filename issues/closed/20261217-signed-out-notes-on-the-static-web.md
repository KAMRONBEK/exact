# Signed-out Notes cannot run on the static web

**Status** Closed · 2027-01-01

**Systems** Web, Notes

**Related** LLP 1172.026.006, [web publication census](../../web/src/census_tests.rs)

**Resolution** The [local Notes fixture](../../apps/notes/fixtures/local/app.contract) runs unchanged.
The [browser test](../../web/tests/local-collection.test.mjs) checks the publication and its IndexedDB rows in Chromium, Firefox and WebKit.

In a clean copy of `apps/notes/fixtures/local`, run both commands with a fresh output path.

```sh
exact check web app.contract --json
exact --static-web build . --out ../site
```

- [x] Both commands succeed. Serve the published site in a fresh browser profile.
- [x] Add two notes with distinct titles. Verify that the newer note appears first and record both IDs.
- [x] Edit and save the older note. Verify that it moves to the top by `updatedAt desc`, retains its ID and leaves exactly two notes.
- [x] Reload on the same origin. Verify both IDs, the edited title and the order.
- [x] Serve a second publication with a changed plan digest on the same origin. Reopen it in the same profile without clearing storage and verify the same two notes and order.
