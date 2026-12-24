/* libmpv checked from where it is unpacked: loaded by path, its client API version printed, a file played through
 * its null outputs to its end.   mpv-check <libmpv.so.2> <media file> */
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
typedef void *(*create_t)(void);
typedef int (*init_t)(void *);
typedef int (*set_t)(void *, const char *, const char *);
typedef int (*cmd_t)(void *, const char **);
typedef unsigned long (*ver_t)(void);
typedef struct { int event_id; int error; unsigned long long reply_userdata; void *data; } event;
typedef event *(*wait_t)(void *, double);
int main(int argc, char **argv) {
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { printf("dlopen: %s\n", dlerror()); return 1; }
    printf("libmpv client API %lx\n", ((ver_t)dlsym(h, "mpv_client_api_version"))());
    void *m = ((create_t)dlsym(h, "mpv_create"))();
    set_t set = (set_t)dlsym(h, "mpv_set_option_string");
    set(m, "vo", "null"); set(m, "ao", "null"); set(m, "terminal", "yes"); set(m, "msg-level", "all=warn");
    if (((init_t)dlsym(h, "mpv_initialize"))(m) < 0) return 2;
    const char *cmd[] = {"loadfile", argv[2], NULL};
    ((cmd_t)dlsym(h, "mpv_command"))(m, cmd);
    wait_t wait = (wait_t)dlsym(h, "mpv_wait_event");
    for (;;) { event *e = wait(m, 10); if (e->event_id == 7) { int *f = (int *)e->data; printf("end-file reason %d error %d\n", f[0], f[1]); return f[0] == 4 ? 3 : 0; } if (e->event_id == 0) return 4; }
}
