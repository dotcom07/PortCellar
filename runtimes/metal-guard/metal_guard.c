// PortCellar Metal guard: leaves empty (nil) entries out of the resource and heap lists that a
// game's Direct3D-on-Metal layer hands to Apple's GPU driver. On a concurrent compute encoder the
// driver reads every listed resource without a nil check, so one empty entry ends the game
// (reproduced on an M4 Pro with macOS 26.6, natively and under Rosetta 2).
//
// It is loaded with DYLD_INSERT_LIBRARIES and does nothing until dlopen loads an AGXMetal driver
// bundle. Then it wraps the driver classes' useResource(s)/useHeap(s) methods before dlopen returns.
// The Objective-C runtime is reached through dlsym, so processes that never use Metal (wineserver,
// services) load nothing more. PORTCELLAR_METAL_GUARD=0 turns it off.
#include <dlfcn.h>
#include <mach-o/dyld.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct objc_object *id;
typedef struct objc_selector *SEL;
typedef struct objc_class *Class;
typedef struct objc_method *Method;
typedef void *IMP;
typedef unsigned long NSUInteger;

static struct {
    const char **(*class_names)(const char *, unsigned *);
    Class (*get_class)(const char *);
    Method *(*methods)(Class, unsigned *);
    SEL (*method_name)(Method);
    IMP (*method_imp)(Method);
    IMP (*set_imp)(Method, IMP);
    IMP (*imp_block)(void *);
    SEL (*sel)(const char *);
} rt;

// Lists carry `extra` NSUInteger arguments after (list, count); single entries after the object.
static const struct { const char *name; int list, extra; } wrapped[] = {
    {"useResources:count:usage:", 1, 1}, {"useResources:count:usage:stages:", 1, 2},
    {"useHeaps:count:", 1, 0},           {"useHeaps:count:stages:", 1, 1},
    {"useResource:usage:", 0, 1},        {"useResource:usage:stages:", 0, 2},
    {"useHeap:", 0, 0},                  {"useHeap:stages:", 0, 1},
};

static atomic_ulong dropped;

static void note(NSUInteger n)
{
    unsigned long before = atomic_fetch_add(&dropped, n), total = before + n, mark;

    for (mark = 1; mark <= total; mark *= 10)
        if (before < mark) {
            fprintf(stderr, "portcellar: Metal guard left out %lu empty resource entries\n", total);
            break;
        }
}

// The list itself when it has no nil entry, else a copy without them in `stack` or `*heap`.
static id const *without_nil(id const *list, NSUInteger *count, id *stack, id **heap)
{
    NSUInteger i, kept = 0;
    id *copy;

    *heap = NULL;
    if (!list) return list;
    for (i = 0; i < *count && list[i]; i++);
    if (i == *count) return list;
    copy = *count <= 64 ? stack : (*heap = malloc(*count * sizeof(id)));
    if (!copy) return list;
    for (i = 0; i < *count; i++)
        if (list[i]) copy[kept++] = list[i];
    note(*count - kept);
    *count = kept;
    return copy;
}

#define LIST_BLOCK(...) ^(id self, id const *list, NSUInteger count __VA_OPT__(,) __VA_ARGS__)
#define FILTERED(call) do { \
        id stack[64], *heap; \
        list = without_nil(list, &count, stack, &heap); \
        if (count) call; \
        free(heap); \
    } while (0)

static IMP wrap(IMP old, SEL sel, int list, int extra)
{
    void *block = NULL;

    if (list && extra == 0) {
        void (*f)(id, SEL, id const *, NSUInteger) = old;
        block = LIST_BLOCK() { FILTERED(f(self, sel, list, count)); };
    } else if (list && extra == 1) {
        void (*f)(id, SEL, id const *, NSUInteger, NSUInteger) = old;
        block = LIST_BLOCK(NSUInteger a) { FILTERED(f(self, sel, list, count, a)); };
    } else if (list && extra == 2) {
        void (*f)(id, SEL, id const *, NSUInteger, NSUInteger, NSUInteger) = old;
        block = LIST_BLOCK(NSUInteger a, NSUInteger b) { FILTERED(f(self, sel, list, count, a, b)); };
    } else if (extra == 0) {
        void (*f)(id, SEL, id) = old;
        block = ^(id self, id one) { if (one) f(self, sel, one); else note(1); };
    } else if (extra == 1) {
        void (*f)(id, SEL, id, NSUInteger) = old;
        block = ^(id self, id one, NSUInteger a) { if (one) f(self, sel, one, a); else note(1); };
    } else {
        void (*f)(id, SEL, id, NSUInteger, NSUInteger) = old;
        block = ^(id self, id one, NSUInteger a, NSUInteger b) { if (one) f(self, sel, one, a, b); else note(1); };
    }
    return rt.imp_block(block);
}

static int load_runtime(void)
{
#define FIND(field, name) if (!(rt.field = dlsym(RTLD_DEFAULT, name))) return 0
    FIND(class_names, "objc_copyClassNamesForImage");
    FIND(get_class, "objc_getClass");
    FIND(methods, "class_copyMethodList");
    FIND(method_name, "method_getName");
    FIND(method_imp, "method_getImplementation");
    FIND(set_imp, "method_setImplementation");
    FIND(imp_block, "imp_implementationWithBlock");
    FIND(sel, "sel_registerName");
#undef FIND
    return 1;
}

static void patch_image(const char *image)
{
    SEL sels[sizeof(wrapped) / sizeof(wrapped[0])];
    unsigned classes, i, j, k, count;
    const char **names = rt.class_names(image, &classes);

    for (k = 0; k < sizeof(wrapped) / sizeof(wrapped[0]); k++)
        sels[k] = rt.sel(wrapped[k].name);
    for (i = 0; names && i < classes; i++) {
        Class cls = rt.get_class(names[i]);
        Method *methods = cls ? rt.methods(cls, &count) : NULL;

        // Only methods a class defines itself, so an inherited one is wrapped once.
        for (j = 0; methods && j < count; j++)
            for (k = 0; k < sizeof(wrapped) / sizeof(wrapped[0]); k++)
                if (rt.method_name(methods[j]) == sels[k]) {
                    IMP imp = wrap(rt.method_imp(methods[j]), sels[k], wrapped[k].list, wrapped[k].extra);
                    if (imp) rt.set_imp(methods[j], imp);
                }
        free(methods);
    }
    free(names);
}

static void patch_drivers(void)
{
    static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
    static char *done[8];
    static int ready = -1;
    uint32_t i, n;

    pthread_mutex_lock(&lock);
    if (ready < 0) {
        const char *setting = getenv("PORTCELLAR_METAL_GUARD");
        ready = !(setting && !strcmp(setting, "0")) && load_runtime();
    }
    for (i = 0, n = ready ? _dyld_image_count() : 0; i < n; i++) {
        const char *image = _dyld_get_image_name(i);
        int d;

        if (!image || !strstr(image, "/AGXMetal")) continue;
        for (d = 0; d < 8 && done[d] && strcmp(done[d], image); d++);
        if (d == 8 || done[d]) continue;
        done[d] = strdup(image);
        patch_image(image);
    }
    pthread_mutex_unlock(&lock);
}

// dyld resolves @loader_path and @rpath against the caller, so pass the real caller on.
static void *guard_dlopen(const char *path, int mode)
{
    static void *(*dlopen_from)(const char *, int, void *);
    static int looked;
    void *handle;

    if (!looked) {
        dlopen_from = dlsym(RTLD_DEFAULT, "dlopen_from");
        looked = 1;
    }
    handle = dlopen_from ? dlopen_from(path, mode, __builtin_return_address(0)) : dlopen(path, mode);
    if (handle && path && strstr(path, "AGXMetal")) patch_drivers();
    return handle;
}

__attribute__((used, section("__DATA,__interpose")))
static const struct { const void *replacement, *original; } interpose_dlopen = {
    (const void *)guard_dlopen, (const void *)dlopen,
};
