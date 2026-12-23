/* The wpewebkit package checked from where it is unpacked: its library loaded by path, a web view made on the
 * default WPE display (the headless platform where there is no other), a page loaded, its title read back, the
 * user agent printed. This needs the helper processes (the web and network processes) found beside the library
 * (wpewebkit-relocatable.py) and started.
 *
 *   cc -o wpe-check wpe-check.c $(pkg-config --cflags --libs gobject-2.0) -ldl
 * With `media` after it, the page's media is checked too: <video> can play MP4 (H.264, AAC) and WebM (VP9, Opus),
 * Media Source Extensions take H.264, Web Audio is there (WPE WebKit built with GStreamer, its plugins found).
 *
 *   wpe-check <package>/lib/libWPEWebKit-2.0.so.1 [media]
 */
#include <string.h>
#include <unistd.h>
#include <dlfcn.h>
#include <glib-object.h>
#include <stdio.h>

static GMainLoop *loop;
static int result = 2;
static void *webkit;
static int media;

static void *sym(const char *name) {
    void *s = dlsym(webkit, name);
    if (!s) {
        fprintf(stderr, "wpe-check: %s: %s\n", name, dlerror());
        _exit(1);
    }
    return s;
}

static void changed(GObject *view, int event, gpointer data) {
    if (event == 3 /* WEBKIT_LOAD_FINISHED */) {
        const char *(*title)(GObject *) = sym("webkit_web_view_get_title");
        printf("wpe-check: loaded, title \"%s\"\n", title(view));
        const char *t = title(view);
        result = g_str_has_prefix(t, "KompozR WPE check|") ? 0 : 3;
        if (result == 0 && media) {
            gchar **f = g_strsplit(t, "|", -1);
            if (g_strv_length(f) != 5 || !*f[1] || !*f[2] || strcmp(f[3], "true") || strcmp(f[4], "webaudio")) {
                printf("wpe-check: the page's media isn't all there\n");
                result = 6;
            }
            g_strfreev(f);
        }
        g_main_loop_quit(loop);
    }
}

static gboolean failed(GObject *view, int event, const char *uri, GError *error, gpointer data) {
    printf("wpe-check: load failed: %s\n", error ? error->message : "?");
    result = 4;
    g_main_loop_quit(loop);
    return TRUE;
}

static gboolean timeout(gpointer data) {
    printf("wpe-check: no load in 120 s\n");
    result = 5;
    g_main_loop_quit(loop);
    return FALSE;
}

int main(int argc, char **argv) {
    media = argc > 2 && strcmp(argv[2], "media") == 0;
    webkit = dlopen(argv[1], RTLD_NOW | RTLD_GLOBAL);
    if (!webkit) {
        fprintf(stderr, "wpe-check: %s\n", dlerror());
        return 1;
    }
    unsigned (*major)(void) = sym("webkit_get_major_version");
    unsigned (*minor)(void) = sym("webkit_get_minor_version");
    unsigned (*micro)(void) = sym("webkit_get_micro_version");
    printf("wpe-check: WPE WebKit %u.%u.%u\n", major(), minor(), micro());
    GType (*view_type)(void) = sym("webkit_web_view_get_type");
    GObject *view = g_object_new(view_type(), NULL);
    void *(*settings)(GObject *) = sym("webkit_web_view_get_settings");
    const char *(*agent)(void *) = sym("webkit_settings_get_user_agent");
    printf("wpe-check: user agent %s\n", agent(settings(view)));
    g_signal_connect(view, "load-changed", G_CALLBACK(changed), NULL);
    g_signal_connect(view, "load-failed", G_CALLBACK(failed), NULL);
    void (*load_html)(GObject *, const char *, const char *) = sym("webkit_web_view_load_html");
    load_html(view,
              "<html><head><script>var v = document.createElement('video');"
              "document.title = ['KompozR WPE check',"
              " v.canPlayType('video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\"'),"
              " v.canPlayType('video/webm; codecs=\"vp9, opus\"'),"
              " String(!!window.MediaSource && MediaSource.isTypeSupported('video/mp4; codecs=\"avc1.42E01E\"')),"
              " window.AudioContext ? 'webaudio' : 'noaudio'].join('|');</script></head><body>ok</body></html>",
              "about:blank");
    loop = g_main_loop_new(NULL, FALSE);
    g_timeout_add_seconds(120, timeout, NULL);
    g_main_loop_run(loop);
    return result;
}
