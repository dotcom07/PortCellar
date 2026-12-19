#include <gst/gst.h>
#include <gst/app/gstappsink.h>
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static int check_abi(const char *file, const char *symbol) {
    void *lib = dlopen(file, RTLD_NOW | RTLD_LOCAL);
    if (!lib || !dlsym(lib, symbol)) {
        fprintf(stderr, "%s\n", dlerror());
        return 1;
    }
    return 0;
}

static int mp4_video_frames = 0;
static int mp4_audio_buffers = 0;

static GstFlowReturn on_mp4_video(GstAppSink *sink, gpointer user_data) {
    (void)user_data;
    GstSample *sample = gst_app_sink_pull_sample(sink);
    if (sample) {
        mp4_video_frames++;
        gst_sample_unref(sample);
    }
    return GST_FLOW_OK;
}

static GstFlowReturn on_mp4_audio(GstAppSink *sink, gpointer user_data) {
    (void)user_data;
    GstSample *sample = gst_app_sink_pull_sample(sink);
    if (sample) {
        mp4_audio_buffers++;
        gst_sample_unref(sample);
    }
    return GST_FLOW_OK;
}

static void on_mp4_pad_added(GstElement *db, GstPad *pad, gpointer data) {
    (void)db;
    GstElement *pipe = GST_ELEMENT(data);
    GstCaps *caps = gst_pad_get_current_caps(pad);
    if (!caps) caps = gst_pad_query_caps(pad, NULL);
    const gchar *name = gst_structure_get_name(gst_caps_get_structure(caps, 0));
    GstElement *sink = NULL;
    if (g_str_has_prefix(name, "video/")) {
        sink = gst_element_factory_make("appsink", "mp4_vsink");
        g_object_set(sink, "emit-signals", TRUE, "sync", FALSE, NULL);
        g_signal_connect(sink, "new-sample", G_CALLBACK(on_mp4_video), NULL);
    } else if (g_str_has_prefix(name, "audio/")) {
        sink = gst_element_factory_make("appsink", "mp4_asink");
        g_object_set(sink, "emit-signals", TRUE, "sync", FALSE, NULL);
        g_signal_connect(sink, "new-sample", G_CALLBACK(on_mp4_audio), NULL);
    }
    if (sink) {
        gst_bin_add(GST_BIN(pipe), sink);
        gst_element_sync_state_with_parent(sink);
        GstPad *sp = gst_element_get_static_pad(sink, "sink");
        gst_pad_link(pad, sp);
        gst_object_unref(sp);
    }
    gst_caps_unref(caps);
}

static int test_h264_aac_mp4_roundtrip(void) {
    GError *error = NULL;
    GstElement *enc = gst_parse_launch(
        "mp4mux name=mux ! filesink location=test.mp4 "
        "videotestsrc num-buffers=12 ! video/x-raw,width=160,height=120,framerate=12/1 "
        "! videoconvertscale ! vtenc_h264 ! h264parse ! mux. "
        "audiotestsrc num-buffers=20 ! audio/x-raw,rate=44100,channels=2 "
        "! audioconvert ! avenc_aac ! aacparse ! mux.", &error);
    if (error || !enc || gst_element_set_state(enc, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) {
        fprintf(stderr, "MP4 encode setup failed: %s\n", error ? error->message : "state");
        return 1;
    }
    GstBus *bus = gst_element_get_bus(enc);
    GstMessage *msg = gst_bus_timed_pop_filtered(bus, 15 * GST_SECOND, GST_MESSAGE_EOS | GST_MESSAGE_ERROR);
    if (!msg || GST_MESSAGE_TYPE(msg) != GST_MESSAGE_EOS) {
        fprintf(stderr, "MP4 encode failed\n");
        return 1;
    }
    gst_message_unref(msg);
    gst_object_unref(bus);
    gst_element_set_state(enc, GST_STATE_NULL);
    gst_object_unref(enc);

    GstElement *dec = gst_pipeline_new("mp4dec");
    GstElement *src = gst_element_factory_make("filesrc", "src");
    GstElement *db = gst_element_factory_make("decodebin", "db");
    g_object_set(src, "location", "test.mp4", NULL);
    gst_bin_add_many(GST_BIN(dec), src, db, NULL);
    gst_element_link(src, db);
    g_signal_connect(db, "pad-added", G_CALLBACK(on_mp4_pad_added), dec);
    if (gst_element_set_state(dec, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) return 1;
    bus = gst_element_get_bus(dec);
    msg = gst_bus_timed_pop_filtered(bus, 15 * GST_SECOND, GST_MESSAGE_EOS | GST_MESSAGE_ERROR);
    if (!msg || GST_MESSAGE_TYPE(msg) != GST_MESSAGE_EOS) {
        fprintf(stderr, "MP4 decode failed\n");
        return 1;
    }
    gst_message_unref(msg);
    gst_object_unref(bus);
    gst_element_set_state(dec, GST_STATE_NULL);
    gst_object_unref(dec);
    if (mp4_video_frames < 12 || mp4_audio_buffers < 1) {
        fprintf(stderr, "MP4 decode incomplete: video=%d audio=%d\n", mp4_video_frames, mp4_audio_buffers);
        return 1;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (check_abi("libSDL2-2.0.0.dylib", "SDL_Init") ||
        check_abi("libgnutls.30.dylib", "gnutls_global_init") ||
        check_abi("libfreetype.6.dylib", "FT_Init_FreeType") ||
        check_abi("libMoltenVK.dylib", "vkGetInstanceProcAddr")) return 1;
    void *sdl = dlopen("libSDL2-2.0.0.dylib", RTLD_NOW | RTLD_LOCAL);
    int (*init)(unsigned) = dlsym(sdl, "SDL_Init");
    void (*quit)(void) = dlsym(sdl, "SDL_Quit");
    unsigned (*active)(unsigned) = dlsym(sdl, "SDL_WasInit");
    if (!init || !active || !quit || init(1) || active(1) != 1) return 1;
    quit();
    puts("SDL2 timer initialized");
    gst_init(&argc, &argv);
    for (int i = 1; i < argc; ++i) {
        GstPlugin *plugin = gst_plugin_load_file(argv[i], NULL);
        if (!plugin || strcmp(gst_plugin_get_license(plugin), "LGPL")) {
            fprintf(stderr, "Unexpected plugin or license: %s\n", argv[i]);
            return 1;
        }
    }
    GError *error = NULL;
    GstElement *pipeline = gst_parse_launch(
        "videotestsrc num-buffers=12 ! video/x-raw,width=160,height=120,framerate=12/1 "
        "! theoraenc ! oggmux ! filesink location=test.ogv", &error);
    if (error || gst_element_set_state(pipeline, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) return 1;
    GstBus *bus = gst_element_get_bus(pipeline);
    GstMessage *msg = gst_bus_timed_pop_filtered(bus, 10 * GST_SECOND, GST_MESSAGE_EOS | GST_MESSAGE_ERROR);
    if (!msg || GST_MESSAGE_TYPE(msg) != GST_MESSAGE_EOS) return 1;
    gst_message_unref(msg);
    gst_object_unref(bus);
    gst_element_set_state(pipeline, GST_STATE_NULL);
    gst_object_unref(pipeline);
    pipeline = gst_parse_launch(
        "filesrc location=test.ogv ! oggdemux ! theoradec ! videoconvertscale "
        "! video/x-raw,format=RGBA ! appsink name=out sync=true", &error);
    if (error) { fprintf(stderr, "%s\n", error->message); return 1; }
    GstAppSink *sink = GST_APP_SINK(gst_bin_get_by_name(GST_BIN(pipeline), "out"));
    if (gst_element_set_state(pipeline, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) return 1;
    for (int i = 0; i < 12; i++) {
        GstSample *sample = gst_app_sink_try_pull_sample(sink, 5 * GST_SECOND);
        if (!sample || gst_buffer_get_size(gst_sample_get_buffer(sample)) != 160 * 120 * 4) {
            fprintf(stderr, "Decode failed at frame %d\n", i);
            return 1;
        }
        gst_sample_unref(sample);
    }
    gst_element_set_state(pipeline, GST_STATE_NULL);
    gst_object_unref(sink);
    gst_object_unref(pipeline);
    if (test_h264_aac_mp4_roundtrip() != 0) return 1;
    printf("Decoded 12 Theora frames + %d H.264 MP4 frames (%d AAC audio buffers), checked %d LGPL plugins\n",
           mp4_video_frames, mp4_audio_buffers, argc - 1);
    return 0;
}
