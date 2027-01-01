#ifndef EXACT_WORLD_MODELS_H
#define EXACT_WORLD_MODELS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ExactWorldHandle ExactWorldHandle;
typedef struct ExactWorldModel ExactWorldModel;
typedef void (*ExactWorldModelAnswer)(uintptr_t context, bool shown,
                                      const uint8_t *error, size_t error_len);

/* On the canvas thread, copy the UTF-8 place and borrow the ready world's
   upload channel. Returns NULL if unavailable. Transfer the request to one
   worker. It holds no reference to the canvas itself. */
ExactWorldModel *exact_world_model_begin(ExactWorldHandle *canvas,
                                         const uint8_t *place, size_t place_len,
                                         size_t limit);

/* Append one chunk. On false stop the download. Finish reports the limit
   error even if the caller ignores false. */
bool exact_world_model_append(ExactWorldModel *request, const uint8_t *bytes,
                              size_t len);

/* Consume each request exactly once with cancel or finish. Cancel discards
   the stream before submission and calls no callback. */
void exact_world_model_cancel(ExactWorldModel *request);

/* Worker only. Load the stream (true) or unload the place (false). Wait for
   the frame or a refusal, then call answer once before returning. The UTF-8
   error is borrowed during answer and is NULL on success. */
void exact_world_model_finish(ExactWorldModel *request, bool load,
                              uintptr_t context, ExactWorldModelAnswer answer);

/* As above, reporting each animation in file order before answer. The UTF-8
   name is borrowed during clip. A clear or refusal calls only answer. */
typedef void (*ExactWorldModelClip)(uintptr_t context, const uint8_t *name,
                                    size_t name_len, double seconds);
void exact_world_model_finish_with_clips(ExactWorldModel *request, bool load,
                                         uintptr_t context, ExactWorldModelClip clip,
                                         ExactWorldModelAnswer answer);

#ifdef __cplusplus
}
#endif
#endif
