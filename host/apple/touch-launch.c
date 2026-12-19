// The driver can exit between drives. Keep a child of xcodebuild asleep until
// the simulator loses its XCTest process or xcodebuild itself exits.
#include <err.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <sys/event.h>
#include <unistd.h>

static void watch(pid_t build) {
    pid_t runner;
    if (scanf("%d", &runner) != 1 || runner <= 1) return;
    fclose(stdin);
    int queue = kqueue();
    struct kevent exits[2], event;
    EV_SET(&exits[0], build, EVFILT_PROC, EV_ADD, NOTE_EXIT, 0, NULL);
    EV_SET(&exits[1], runner, EVFILT_PROC, EV_ADD, NOTE_EXIT, 0, NULL);
    while (kevent(queue, exits, 2, &event, 1, NULL) < 0) {
        if (errno == EINTR) continue;
        warn("watch touch runner");
        return;
    }
    if (event.flags & EV_ERROR) {
        errno = (int)event.data;
        warn("watch process %lu", (unsigned long)event.ident);
    }
}

int main(int argc, char **argv) {
    if (argc < 2) errx(1, "expected xcodebuild arguments");
    pid_t build = getpid();
    pid_t child = fork();
    if (child < 0) err(1, "fork touch runner watcher");
    if (child == 0) {
        watch(build);
        // Only the original parent can still have this PID. Cancel before
        // XCTest retries and boots the simulator, even if registration failed.
        if (getppid() == build) kill(build, SIGTERM);
        return 0;
    }
    if (!freopen("/dev/null", "r", stdin)) err(1, "redirect xcodebuild input");
    argv[0] = "xcodebuild";
    execvp(argv[0], argv);
    err(1, "start xcodebuild");
}
