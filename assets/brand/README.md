# Exact brand assets

The designs are in the Figma file Exact: the frame ["Exact branding"](https://www.figma.com/design/P0bENr1Brpx4hivBqpbkMF/Exact?node-id=22-1146) has the mark, the avatar and the wordmark, and the frame ["Logo logic"](https://www.figma.com/design/P0bENr1Brpx4hivBqpbkMF/Exact?node-id=203-629) has the mark for each size: Small, Large and Favicon only.

[`exact-mark.svg`](./exact-mark.svg) is the canonical mark for Exact, Large in "Logo logic": a rectangle split into a large panel on the left and a column on the right that is divided again into smaller panels. Its 420:246 view box, line positions and 3-unit lines are Figma's. The lines are thinner than a pixel below about 140 px wide, so a smaller place draws `exact-mark-small.svg`. The stroke is a portable mid-neutral that remains legible on light and dark surfaces, with square ends and corners. Consumers may tint the monochrome mark for their context, as the docs site does. Preserve its view box, geometry, line weight and accessible title when deriving other formats.

[`exact-mark-small.svg`](./exact-mark-small.svg) is the small mark: the outline with its three main interior dividers (omitting the two sub-pixel inner cuts) on a 53:31 view box with 2-unit lines. Its lines are 1 px at 26.5 × 15.5 px.

[`exact-avatar.svg`](./exact-avatar.svg) is the Figma avatar, unchanged: a square mark split into halves and quarters, with "Ex", on a dark square.

[`exact-wordmark.svg`](./exact-wordmark.svg) is the Figma wordmark, unchanged: "Exact" on a dark 807:400 panel.

Readers:

- The install page (`scripts/install-page.mjs`) inlines `exact-mark-small.svg` in its footer, at 26.5 × 15.5 px.
- The docs site draws both marks with their lines drawn as fills, so that the icons can be tinted. Beside the site's name, `docs/site/assets/icons/exact-mark-small.svg` is `exact-mark-small.svg` at 26.5 × 15.5 px. On the home page, `docs/site/assets/icons/exact-mark.svg` is `exact-mark.svg` at half scale.
- The docs site's favicons are in `docs/site/assets/favicons`. `favicon.svg` is Favicon only in "Logo logic": the avatar's square mark without "Ex", in white at half the width of a black tile. The PNGs and `apple-touch-icon.png` are that file at 16, 32, 48 and 180 px, and `favicon.ico` holds the 16 and 32 px PNGs.
- The docs site's share image, `docs/site/assets/exact-og-image.png`, is the mark in white, centered on a black 2400 × 1278 px canvas. Every page names it as `og:image` and `twitter:image` through its `head`.
- `docs/site/fixtures/components.md` shows `exact-mark.svg` as its sample image.
