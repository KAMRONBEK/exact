#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
// The uniform renderer in a view (LLP 1172.023.007). Call these on one thread.

// Has the GPU ready sooner for the first view. Call it as the app starts, before what takes long.
void exact_uniform_prepare(void);

// Opens a view that draws the page in the sublayers of a CALayer, which nothing else changes. Returns
// null, and says why in the log, where no GPU can draw it. Close it once.
void *exact_uniform_open(void *layer);
void exact_uniform_close(void *view);

// Gives a view to the engine's thread, which calls only exact_uniform_see with it, and in the end
// exact_uniform_release, also after exact_uniform_close.
void *exact_uniform_share(void *view);
void exact_uniform_release(void *view);

// Takes a revision before the host has it, with the arguments of exact_uniform_apply, and has the GPU
// draw what it changes. The host then calls exact_uniform_apply with it as it does without this.
void exact_uniform_see(void *view, const void *header, const void *revision,
                       const void *(*rows)(const void *, uint32_t, size_t *));

// Has other threads leave the view alone until exact_uniform_leave. The host does so around each refresh,
// and never twice at once. It has no turn to end if this returns false: another thread uses the view and
// this one does not wait, or the view has a revision that the host has not applied yet, which a refresh
// would show too early. A host that `hurries`, as for a picture of the page, waits, also gets such a
// revision, and draws all of the page itself.
bool exact_uniform_enter(void *view, bool waits, bool hurries);
void exact_uniform_leave(void *view);

// Applies a revision of the scene. `rows` returns the array of a number, as exact_revision_rows
// does, and `header` is what exact_revision_header returns. A revision that does not follow the
// scene that the view holds changes nothing and returns false. The view then takes a whole one.
bool exact_uniform_apply(void *view, const void *header, const void *revision,
                           const void *(*rows)(const void *, uint32_t, size_t *));

// Gives the app's vector drawings, as the build encodes them for this host.
void exact_uniform_drawings(void *view, const uint8_t *catalogue, size_t count);

// Says how to get a colour of the system's by its number in the scene, for a page that is dark or not, in
// a window that is idle or not. The view keeps what `colour` returns, as 0xRRGGBBAA, until the next
// call. Without one it has UIKit's.
void exact_uniform_colours(void *view, uint32_t (*colour)(uint32_t role, bool dark, bool idle));

// Says whether the window of a part is idle: another has the keyboard. It is not until this says so.
void exact_uniform_idle(void *view, uint32_t top, bool idle);

// Says whether the person asks for visible borders: the cards of grouped lists have an edge then.
void exact_uniform_bordered(void *view, bool bordered);

// Says how a raised contrast changes the light and the dark form of a colour, which `pair` gets and
// replaces. The view calls it with `context` while it draws. Null is for no raised contrast.
void exact_uniform_contrast(void *view, void *context, void (*pair)(void *, uint32_t *));
// On the host thread, resolve a name in UTF-8 to its light and dark pair, or mix a copy
// of a gradient after substituting its named stops. Borrows all pointers for this call.
struct ExactSceneLinearGradient;
void exact_uniform_platform_paint(void *view, void *context,
    bool (*pair)(void *, uint32_t, const uint8_t *, size_t, uint32_t *),
    void (*gradient)(void *, uint32_t, struct ExactSceneLinearGradient *));

// Says how to get a font of the platform that the engine shaped text in: `font` returns a CTFont, or
// null, for a face index and the bits of a size in the engine's lines of glyphs. The view calls it
// with `context` during exact_uniform_apply, and keeps what it draws of the font.
void exact_uniform_fonts(void *view, void *context,
                           const void *(*font)(void *, uint32_t, uint32_t));

// One of the renderer's own fonts, a CTFont that the caller releases, for a face index and the bits of
// a size in the engine's lines of glyphs. Null for a font of the platform.
const void *exact_uniform_own_font(uint32_t face, uint32_t size);

// The same for the font in place of the system's, or of its `fixed` one, in a weight of CSS.
const void *exact_uniform_system_font(uint32_t weight, bool italic, bool fixed, uint32_t size);

// Says how to get the CALayer of the view that shows a node, which `layer` returns, or null. The view
// calls it with `context` during exact_uniform_refresh, for a node that the platform shows itself and
// that the page paints something over.
void exact_uniform_views(void *view, void *context, void *(*layer)(void *, uint32_t));

// Gives the picture that the scene names by `source`, a CGImage, which the view retains. Threads of the
// view decode it for each size that it is shown in. Replaces the last one.
void exact_uniform_picture(void *view, const uint8_t *source, size_t count, void *image);

// Lets go of the pictures that the scene no longer names, but for the last few. Calls `gone` with the source
// of each.
void exact_uniform_forget(void *view, void *context, void (*gone)(void *context, const uint8_t *source, size_t count));

// Has the picture of the image `node`, which the view is given next, come in so many seconds over the
// one that stood in for it, or over the one before.
void exact_uniform_arrives(void *view, uint32_t node, float seconds);

// Shows a node and what is in it in the sublayers of another CALayer, and no longer in the page. For
// what the platform moves apart from the page: a page of a navigation, a sheet. `moves` says that it
// also turns or scales the layer. `whole` is the layer of the view that the node has. Null ends it, or with
// `moves` leaves the part out while it is far from the screen. A part that ended shows what it did until
// its layer leaves the one around it.
void exact_uniform_part(void *view, uint32_t top, void *layer, void *whole, bool moves);

// Returns the nodes that the platform moves, animates or continues into the safe area and those with a
// `backgroundMaterial`, until the next scene is applied, and gives how many they are. Each is to be a part
// in the layer of its own view. Otherwise one of the first is left out, and a material is a translucent colour.
const uint32_t *exact_uniform_apart(void *view, size_t *count);

// Returns the nodes that scroll, until the next call, and gives how many they are. The host says of each
// that has a view what moves it, with exact_uniform_carry, and where it is, with exact_uniform_scroll.
const uint32_t *exact_uniform_scrollers(void *view, size_t *count);

// Says where the top left corner of a part's node is in its layer, in points. Until then it is
// where the scene has it.
void exact_uniform_place(void *view, uint32_t top, float x, float y);

// Says how far a scroller has scrolled, in points. Returns whether the parts are to be shown again for
// it. Where the platform moves what is drawn, they are only when other tiles come near.
bool exact_uniform_scroll(void *view, uint32_t node, float x, float y);

// Draws what a scroller holds in the CALayer of the platform's scrolling view, below what is there,
// so that it moves with it. The view goes this many points farther to each side than the scene
// says. `whole` is the layer of the whole scrolling view. Null moves it in the layers of the page, as
// before the first call.
void exact_uniform_carry(void *view, uint32_t node, void *layer, void *whole, float left, float top,
                           float right, float bottom);

// Shows a part, or the page for 0, as it is now, in a view of this many pixels, `scale` of them to
// a point. `ground` is the opaque colour behind it, as 0xRRGGBBAA, or 0 where that is not one
// colour. `display` is the CGColorSpace of the window, which its display shows as it is, or null for
// sRGB. Returns when to call it again though nothing else changes: 0 for never, 1 for the next
// refresh, 2 for never, but exact_uniform_tidy a little later, and 3 for the next frame, because a
// drawing moves.
uint32_t exact_uniform_refresh(void *view, uint32_t part, uint32_t width, uint32_t height, float scale,
                             bool dark, uint32_t ground, const void *display);

// Draws a node and what is in it by themselves, over nothing, for a picture of them of this many pixels,
// `scale` of them to a point: a CGImage in sRGB that the caller releases. Unless `whole`, it is without
// the parts in the node that have a layer of their own. Null when the scene has no such node, or when
// the GPU cannot draw, as in the background.
const void *exact_uniform_still(void *view, uint32_t node, uint32_t width, uint32_t height, float scale,
                              bool dark, bool whole);

// Draws what the refreshes since the last call asked for. To be called once after those of all parts,
// as each call takes memory of the GPU's driver for a moment.
void exact_uniform_draw(void *view);

// Lets the system have the memory that nothing on the screen needs. Returns whether to call it again
// a little later.
bool exact_uniform_tidy(void *view);
// Says whether a node is under the pointer (`state` 0), has the keyboard's focus (1), is pressed (2) or
// is turned off by the host itself (3), and whether what that changes may move there or is there at
// once. Returns whether it changes what the parts show, which then ask for a refresh.
bool exact_uniform_state(void *view, uint32_t state, uint32_t node, bool on, bool moves);

// Lets the system have the memory of what shows too, while none of it is on a screen. Uses no GPU. The
// next exact_uniform_refresh draws again what the system took.
void exact_uniform_hide(void *view);
