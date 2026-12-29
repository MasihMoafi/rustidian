/* Linux GUI fixture: hold real filesystem calls until the harness removes a gate. */
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/sendfile.h>
#include <time.h>
#include <unistd.h>

static void gate_path(const char *operation, const char *path) {
    const char *prefix = getenv("RUSTIDIAN_TEST_IO_GATE");
    if (!prefix) return;
    char blocked[PATH_MAX], entered[PATH_MAX];
    snprintf(blocked, sizeof blocked, "%s.%s", prefix, operation);
    if (access(blocked, F_OK)) return;
    if (!strstr(path, "/Test Vault/") && !strstr(path, "/Loading Desktop")
        && !strstr(path, "/Loose Desktop")) return;
    if (!strcmp(operation, "open") && !strstr(path, "/Held ")) return;
    if (!strcmp(operation, "copy") && !strstr(path, "/.rustidian-copy-")) return;
    snprintf(entered, sizeof entered, "%s.entered-%s", prefix, operation);
    int marker = open(entered, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (marker >= 0) {
        ssize_t written = write(marker, path, strlen(path));
        close(marker);
        if (written != (ssize_t)strlen(path)) return;
    }
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    while (!access(blocked, F_OK)) {
        clock_gettime(CLOCK_MONOTONIC, &now);
        if (now.tv_sec - start.tv_sec >= 60) break;
        usleep(10000);
    }
}

static void gate(const char *operation, int fd) {
    char link[64], path[PATH_MAX];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t count = readlink(link, path, sizeof path - 1);
    if (count < 0) return;
    path[count] = 0;
    gate_path(operation, path);
}

DIR *opendir(const char *name) {
    DIR *(*real)(const char *) = dlsym(RTLD_NEXT, "opendir");
    if (strstr(name, "/Loading Desktop")) gate_path("list", name);
    return real(name);
}

int fsync(int fd) {
    int (*real)(int) = dlsym(RTLD_NEXT, "fsync");
    gate("save", fd);
    return real(fd);
}
static int index_thread(void) {
    char name[16] = {0};
    if (prctl(PR_GET_NAME, name) != 0) return 0;
    return strncmp(name, "rustidian-index", 15) == 0;
}
char *realpath(const char *path, char *resolved) {
    char *(*real)(const char *, char *) = dlsym(RTLD_NEXT, "realpath");
    // Only the index worker waits on its own root resolve, so the UI thread's
    // folder validation still returns and the worker can be held mid-switch.
    if (index_thread()) gate_path("resolve", path);
    // Older glibc can resolve RTLD_NEXT to the legacy realpath that rejects
    // a NULL buffer. Rust canonicalize requests an allocated path.
    if (!resolved) return canonicalize_file_name(path);
    return real(path, resolved);
}
ssize_t read(int fd, void *buffer, size_t count) {
    ssize_t (*real)(int, void *, size_t) = dlsym(RTLD_NEXT, "read");
    gate("copy", fd);
    if (!index_thread()) gate("open", fd);
    if (index_thread()) gate("index", fd);
    return real(fd, buffer, count);
}
ssize_t copy_file_range(int in, off64_t *in_offset, int out, off64_t *out_offset, size_t count, unsigned int flags) {
    ssize_t (*real)(int, off64_t *, int, off64_t *, size_t, unsigned int) = dlsym(RTLD_NEXT, "copy_file_range");
    gate("copy", out);
    return real(in, in_offset, out, out_offset, count, flags);
}
ssize_t sendfile(int out, int in, off_t *offset, size_t count) {
    ssize_t (*real)(int, int, off_t *, size_t) = dlsym(RTLD_NEXT, "sendfile");
    gate("copy", out);
    return real(out, in, offset, count);
}
