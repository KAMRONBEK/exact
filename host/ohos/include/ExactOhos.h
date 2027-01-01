/* One app on a surface of OpenHarmony (LLP 1284). Exact lays out the app, draws it and runs its
 * scripts. The shell gives it fonts, a buffer, input and the lifecycle, and shows the keyboard and
 * the alerts.
 *
 * Call every function of a session on one thread. Strings are UTF-8. Lengths are in bytes, and
 * lengths and places on the page are in layout units unless they say pixels. A callback must not
 * call into its session, and what it is given is gone when it returns. No session, shell or callback
 * may be NULL, except that exact_ohos_close ignores a NULL session. */
#ifndef EXACT_OHOS_H
#define EXACT_OHOS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ExactOhosSession ExactOhosSession;

typedef struct {
  const char *bytes;
  size_t length;
} ExactOhosText;

typedef struct {
  float x, y, width, height;
} ExactOhosRect;

typedef struct {
  const uint8_t *bytes;
  size_t length;
  /* The font's place in a collection, or 0. */
  uint32_t index;
} ExactOhosFont;

/* The field that has the keyboard. */
typedef struct {
  uint32_t node;
  ExactOhosText text;
  ExactOhosRect rect;
  bool secure;
  bool multiline;
} ExactOhosField;

typedef struct {
  uint32_t node;
  ExactOhosText label;
} ExactOhosButton;

/* The topmost dialog. An alert has buttons and no other control. Anything else is a sheet. */
typedef struct {
  uint32_t node;
  bool alert;
  ExactOhosText title;
  ExactOhosText message;
  const ExactOhosButton *buttons;
  size_t button_count;
} ExactOhosDialog;

typedef struct {
  void *context;
  /* Something is ready for the next exact_ohos_frame. Any thread can call it, and none does once
   * exact_ohos_close has returned. */
  void (*wake)(void *context);
  /* Lends a font that has the character, until exact_ohos_close. False means that there is none.
   * The family is 0 for the system's font, 1 for sans-serif, 2 for serif and 3 for monospace. */
  bool (*font)(void *context, uint32_t character, uint16_t family, uint16_t weight, bool italic,
               ExactOhosFont *font);
  /* Show the keyboard for this field, follow its new text or place, or put it away for NULL. */
  void (*text_input)(void *context, const ExactOhosField *field);
  /* A dialog opened, or for NULL the last one closed. True means that the shell shows it, and Exact
   * does not draw it. */
  bool (*dialog)(void *context, const ExactOhosDialog *dialog);
} ExactOhosShell;

/* Opens a plan, and the bytecode of its app.ts or nothing. The size is in pixels, and scale is how
 * many of them make a layout unit. A session that did not open has an error. Close it too. */
ExactOhosSession *exact_ohos_open(const uint8_t *plan, size_t plan_length, const uint8_t *script,
                                  size_t script_length, const ExactOhosShell *shell,
                                  uint32_t width, uint32_t height, float scale);
void exact_ohos_close(ExactOhosSession *session);

/* Why the session stopped, or NULL. It stays valid until the next call. A stopped session ignores
 * every other call but exact_ohos_close. */
const char *exact_ohos_error(const ExactOhosSession *session);

/* Runs the app and draws it if it has changed. Call it at the next display frame after every other
 * call, after wake and when exact_ohos_next_frame says. A pixel is a red, a green, a blue and an
 * alpha byte, and rows are stride bytes apart. The answer is 1 for a new picture, 0 if the last one
 * still holds, and -1 for an error. */
int32_t exact_ohos_frame(ExactOhosSession *session, uint8_t *pixels, size_t length, size_t stride);
/* Milliseconds until a timer needs the next exact_ohos_frame, or -1 for none. */
double exact_ohos_next_frame(ExactOhosSession *session);

void exact_ohos_resize(ExactOhosSession *session, uint32_t width, uint32_t height, float scale);
/* A session in the background draws nothing, runs no timer and ignores touches. */
void exact_ohos_foreground(ExactOhosSession *session, bool foreground);

typedef enum {
  EXACT_OHOS_TOUCH_DOWN = 0,
  EXACT_OHOS_TOUCH_MOVE = 1,
  EXACT_OHOS_TOUCH_UP = 2,
  EXACT_OHOS_TOUCH_CANCEL = 3
} ExactOhosTouch;

/* A finger at a pixel of the last picture. */
void exact_ohos_touch(ExactOhosSession *session, int32_t phase, int32_t finger, float x, float y);
/* One step back. False means that the app has none left. */
bool exact_ohos_back(ExactOhosSession *session);
/* All the text of a field. Marked text is not chosen yet, as while a person writes pinyin. */
void exact_ohos_text(ExactOhosSession *session, uint32_t node, const char *text, size_t length,
                     bool marked);
/* If submit is true, a person pressed the action key of the keyboard, and the field keeps the focus.
 * If it is false, the keyboard has gone, and the field loses the focus. */
void exact_ohos_text_end(ExactOhosSession *session, uint32_t node, bool submit);
/* Presses a button of an alert that the shell shows. */
void exact_ohos_press(ExactOhosSession *session, uint32_t node);

#ifdef __cplusplus
}
#endif
#endif
