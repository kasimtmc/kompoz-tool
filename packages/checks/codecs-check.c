/* libavcodec checked to neither decode nor encode the codecs named: loaded by path, each codec's id found by its
 * name (its descriptor), avcodec_find_decoder(id) and avcodec_find_encoder(id) null, and no decoder or encoder of
 * that id among all it has (the codec's own and the hardware ones: hevc, hevc_v4l2m2m, hevc_vaapi, …). Its version
 * and configure line printed.
 *   codecs-check <libavcodec.so.N> <codec>…    exit 0: none of them decoded or encoded */
#include <dlfcn.h>
#include <stdio.h>
/* (the leading fields of FFmpeg's public AVCodec and AVCodecDescriptor, stable across its versions) */
typedef struct { const char *name; const char *long_name; int type; int id; } codec;
typedef struct { int id; int type; const char *name; } descriptor;
typedef const codec *(*iterate_t)(void **);
typedef int (*is_t)(const codec *);
typedef const descriptor *(*by_name_t)(const char *);
typedef const codec *(*find_t)(int);
typedef const char *(*text_t)(void);
typedef unsigned (*version_t)(void);
int main(int argc, char **argv) {
    if (argc < 3) { printf("usage: codecs-check <libavcodec.so.N> <codec>...\n"); return 2; }
    void *h = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!h) { printf("dlopen: %s\n", dlerror()); return 2; }
    iterate_t iterate = (iterate_t)dlsym(h, "av_codec_iterate");
    is_t is_decoder = (is_t)dlsym(h, "av_codec_is_decoder");
    is_t is_encoder = (is_t)dlsym(h, "av_codec_is_encoder");
    by_name_t by_name = (by_name_t)dlsym(h, "avcodec_descriptor_get_by_name");
    find_t find_decoder = (find_t)dlsym(h, "avcodec_find_decoder");
    find_t find_encoder = (find_t)dlsym(h, "avcodec_find_encoder");
    text_t configuration = (text_t)dlsym(h, "avcodec_configuration");
    version_t version = (version_t)dlsym(h, "avcodec_version");
    if (!iterate || !is_decoder || !is_encoder || !by_name || !find_decoder || !find_encoder || !configuration ||
        !version) {
        printf("%s: not libavcodec (its functions aren't there)\n", argv[1]);
        return 2;
    }
    unsigned v = version();
    printf("libavcodec %u.%u.%u, configured: %s\n", v >> 16, (v >> 8) & 0xff, v & 0xff, configuration());
    int found = 0;
    for (int i = 2; i < argc; i++) {
        const descriptor *d = by_name(argv[i]);
        if (!d) { printf("libavcodec knows no codec %s\n", argv[i]); return 2; }
        int this = 0;
        const codec *c = find_decoder(d->id);
        if (c) { printf("avcodec_find_decoder(%s): %s\n", argv[i], c->name); this = 1; }
        c = find_encoder(d->id);
        if (c) { printf("avcodec_find_encoder(%s): %s\n", argv[i], c->name); this = 1; }
        void *at = NULL;
        while ((c = iterate(&at))) {
            if (c->id != d->id) continue;
            if (is_decoder(c)) { printf("a decoder of %s: %s\n", argv[i], c->name); this = 1; }
            if (is_encoder(c)) { printf("an encoder of %s: %s\n", argv[i], c->name); this = 1; }
        }
        if (!this) printf("no decoder or encoder of %s (codec id %d)\n", argv[i], d->id);
        found |= this;
    }
    return found;
}
