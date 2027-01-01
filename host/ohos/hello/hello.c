/* Draws the first picture of an app into a PPM file, as a shell would draw it on a surface.
 *   hello <plan> <font> <picture.ppm> [width height scale] */
#include "ExactOhos.h"

#include <stdio.h>
#include <stdlib.h>

typedef struct {
  uint8_t *bytes;
  size_t length;
} File;

static File read_file(const char *path) {
  File file = {NULL, 0};
  FILE *in = fopen(path, "rb");
  if (!in) {
    perror(path);
    exit(1);
  }
  fseek(in, 0, SEEK_END);
  file.length = (size_t)ftell(in);
  rewind(in);
  file.bytes = malloc(file.length + 1);
  if (!file.bytes || fread(file.bytes, 1, file.length, in) != file.length) {
    fprintf(stderr, "cannot read %s\n", path);
    exit(1);
  }
  fclose(in);
  return file;
}

static void wake(void *context) { (void)context; }

static bool font(void *context, uint32_t character, uint16_t family, uint16_t weight, bool italic,
                 ExactOhosFont *out) {
  const File *file = context;
  (void)character, (void)family, (void)weight, (void)italic;
  *out = (ExactOhosFont){file->bytes, file->length, 0};
  return true;
}

static void text_input(void *context, const ExactOhosField *field) { (void)context, (void)field; }

static bool dialog(void *context, const ExactOhosDialog *dialog) {
  (void)context, (void)dialog;
  return false;
}

int main(int count, char **words) {
  if (count != 4 && count != 7) {
    fprintf(stderr, "usage: %s <plan> <font> <picture.ppm> [width height scale]\n", words[0]);
    return 2;
  }
  File plan = read_file(words[1]), sans = read_file(words[2]);
  uint32_t width = count == 7 ? (uint32_t)atoi(words[4]) : 720;
  uint32_t height = count == 7 ? (uint32_t)atoi(words[5]) : 1280;
  float scale = count == 7 ? (float)atof(words[6]) : 2;
  size_t stride = (size_t)width * 4, length = stride * height;
  uint8_t *pixels = malloc(length);

  ExactOhosShell shell = {&sans, wake, font, text_input, dialog};
  ExactOhosSession *session =
      exact_ohos_open(plan.bytes, plan.length, NULL, 0, &shell, width, height, scale);
  int drew = exact_ohos_frame(session, pixels, length, stride);
  if (drew != 1) {
    const char *why = exact_ohos_error(session);
    fprintf(stderr, "no picture: %s\n", why ? why : "the app draws nothing");
    return 1;
  }
  FILE *out = fopen(words[3], "wb");
  if (!out) {
    perror(words[3]);
    return 1;
  }
  fprintf(out, "P6\n%u %u\n255\n", width, height);
  for (size_t at = 0; at < length; at += 4) fwrite(pixels + at, 1, 3, out);
  fclose(out);
  printf("drew %u by %u pixels into %s\n", width, height, words[3]);
  exact_ohos_close(session);
  free(pixels);
  return 0;
}
