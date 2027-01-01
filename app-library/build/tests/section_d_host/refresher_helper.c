/* Small author C helper for section_d_host Laser S & Blood tests: spawns a real OS thread
 * to call `exact_refresher_refresh_many` and `exact_refresher_wake` off the turn thread. */
#include "exact_app.h"
#include <pthread.h>
#include <stdlib.h>

static void *bg_refresh_thread(void *raw) {
    exact_refresher *r = (exact_refresher *)raw;
    const char *names[2] = { "probeWs", "probePackage" };
    exact_refresher_refresh_many(r, names, 2u);
    exact_refresher_wake(r);
    exact_refresher_free(r);
    return NULL;
}

void sec_d_spawn_bg_refresh(uint64_t refresher_h) {
    exact_refresher *r = (exact_refresher *)(uintptr_t)refresher_h;
    if (!r) return;
    pthread_t th;
    if (pthread_create(&th, NULL, bg_refresh_thread, r) == 0) {
        pthread_detach(th);
    } else {
        exact_refresher_free(r);
    }
}
