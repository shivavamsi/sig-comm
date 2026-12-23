/* Test only: every disk sync fails while the file named by SIG_COMM_FAIL_SYNC_MARKER exists. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <unistd.h>

static int syncing_fails(void) {
    const char *marker = getenv("SIG_COMM_FAIL_SYNC_MARKER");
    return marker != NULL && access(marker, F_OK) == 0;
}

#ifdef __APPLE__
static int replacement_fsync(int descriptor) {
    if (syncing_fails()) {
        errno = EIO;
        return -1;
    }
    return fsync(descriptor);
}

static int replacement_fcntl(int descriptor, int command, ...) {
    va_list arguments;
    va_start(arguments, command);
    void *argument = va_arg(arguments, void *);
    va_end(arguments);
    if (command == F_FULLFSYNC && syncing_fails()) {
        errno = EIO;
        return -1;
    }
    return fcntl(descriptor, command, argument);
}

__attribute__((used, section("__DATA,__interpose"))) static const struct {
    const void *replacement;
    const void *original;
} interposed[] = {
    {(const void *)replacement_fsync, (const void *)fsync},
    {(const void *)replacement_fcntl, (const void *)fcntl},
};
#else
#include <dlfcn.h>

static int sync_or_fail(const char *name, int descriptor) {
    if (syncing_fails()) {
        errno = EIO;
        return -1;
    }
    int (*original)(int) = (int (*)(int))dlsym(RTLD_NEXT, name);
    return original(descriptor);
}

int fsync(int descriptor) { return sync_or_fail("fsync", descriptor); }

int fdatasync(int descriptor) { return sync_or_fail("fdatasync", descriptor); }
#endif
