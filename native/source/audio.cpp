// Slime Feet Switch shell: MP3 streaming audio through libnx audren.
#include "shell.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <malloc.h>
#include <string>
#include <switch.h>

#define DR_MP3_IMPLEMENTATION
#include "dr_mp3.h"

namespace {

constexpr int kNumVoices = 2; // 0 = music, 1 = sfx
constexpr int kBufsPerVoice = 3;
constexpr int kFramesPerBuf = 16384; // ~0.37s at 44.1 kHz
constexpr int kSampleRate = 44100;
constexpr int kChannels = 2;
constexpr size_t kPoolFrames = (size_t)kNumVoices * kBufsPerVoice * kFramesPerBuf;

struct Voice {
    drmp3 mp3;
    bool mp3_open = false;
    bool looping = false;
    bool active = false;
    float volume = 1.0f;
    const char* current_path = nullptr;
    AudioDriverWaveBuf bufs[kBufsPerVoice];
    s16* data[kBufsPerVoice];
};

static AudioDriver g_drv;
static bool g_drv_ok = false;
static bool g_audren_ok = false;
static s16* g_pool = nullptr;
static size_t g_pool_size = 0;
static Voice g_voices[kNumVoices];

static const AudioRendererConfig kConfig = {
    .output_rate = AudioRendererOutputRate_48kHz,
    .num_voices = kNumVoices,
    .num_effects = 0,
    .num_sinks = 1,
    .num_mix_objs = 1,
    .num_mix_buffers = 2,
};

static void voice_reset_wavebufs(int id) {
    Voice& v = g_voices[id];
    for (int i = 0; i < kBufsPerVoice; i++) {
        memset(&v.bufs[i], 0, sizeof(AudioDriverWaveBuf));
    }
}

static bool voice_decode_next(int id, int bi) {
    Voice& v = g_voices[id];
    if (!v.mp3_open) return false;

    s16* dst = v.data[bi];
    drmp3_uint64 frames = drmp3_read_pcm_frames_s16(&v.mp3, kFramesPerBuf, dst);
    if (frames == 0) {
        if (!v.looping) return false;
        if (!drmp3_seek_to_pcm_frame(&v.mp3, 0)) return false;
        frames = drmp3_read_pcm_frames_s16(&v.mp3, kFramesPerBuf, dst);
        if (frames == 0) return false;
    }
    armDCacheFlush(dst, frames * kChannels * sizeof(s16));

    AudioDriverWaveBuf& wb = v.bufs[bi];
    memset(&wb, 0, sizeof(wb));
    wb.data_pcm16 = dst;
    wb.size = frames * kChannels * sizeof(s16);
    wb.start_sample_offset = 0;
    wb.end_sample_offset = (s32)frames;
    wb.is_looping = false;
    audrvVoiceAddWaveBuf(&g_drv, id, &wb);
    return true;
}

static void voice_close(int id) {
    Voice& v = g_voices[id];
    if (g_drv_ok) {
        audrvVoiceStop(&g_drv, id);
    }
    if (v.mp3_open) {
        drmp3_uninit(&v.mp3);
        v.mp3_open = false;
    }
    v.active = false;
    v.current_path = nullptr;
    voice_reset_wavebufs(id);
}

static bool voice_start(int id, const char* path, bool looping, float volume) {
    voice_close(id);
    Voice& v = g_voices[id];
    v.looping = looping;
    v.volume = volume;

    std::string full = path;
    if (full.rfind("romfs:/", 0) != 0) full = "romfs:/" + full;

    if (!drmp3_init_file(&v.mp3, full.c_str(), nullptr)) {
        printf("audio: cannot open %s\n", full.c_str());
        return false;
    }
    v.mp3_open = true;
    v.active = true;

    if (!g_drv_ok) {
        return false; // still track state even when audio init failed
    }

    audrvVoiceInit(&g_drv, id, kChannels, PcmFormat_Int16, kSampleRate);
    audrvVoiceSetDestinationMix(&g_drv, id, AUDREN_FINAL_MIX_ID);
    audrvVoiceSetVolume(&g_drv, id, v.volume);
    for (int c = 0; c < kChannels; c++) {
        audrvVoiceSetMixFactor(&g_drv, id, 1.0f, 0, c);
    }

    int queued = 0;
    for (int i = 0; i < kBufsPerVoice; i++) {
        if (voice_decode_next(id, i)) queued++;
        else break;
    }
    if (queued == 0) {
        v.active = false;
        return false;
    }
    audrvVoiceStart(&g_drv, id);
    audrvUpdate(&g_drv);
    return true;
}

} // namespace

extern "C" {

void audio_init(void) {
    Result rc = audrenInitialize(&kConfig);
    g_audren_ok = R_SUCCEEDED(rc);
    if (!g_audren_ok) {
        printf("audio: audrenInitialize failed: %08x\n", rc);
        return;
    }
    rc = audrvCreate(&g_drv, &kConfig, 2);
    if (R_FAILED(rc)) {
        printf("audio: audrvCreate failed: %08x\n", rc);
        audrenExit();
        g_audren_ok = false;
        return;
    }

    g_pool_size = ((kPoolFrames * kChannels * sizeof(s16)) + 0xFFF) & ~0xFFFULL;
    g_pool = (s16*)memalign(0x1000, g_pool_size);
    if (!g_pool) {
        printf("audio: out of memory for pool\n");
        audrvClose(&g_drv);
        audrenExit();
        g_audren_ok = false;
        return;
    }
    memset(g_pool, 0, g_pool_size);
    armDCacheFlush(g_pool, g_pool_size);

    int mpid = audrvMemPoolAdd(&g_drv, g_pool, g_pool_size);
    audrvMemPoolAttach(&g_drv, mpid);

    static const u8 sink_channels[] = { 0, 1 };
    audrvDeviceSinkAdd(&g_drv, AUDREN_DEFAULT_DEVICE_NAME, 2, sink_channels);

    audrvUpdate(&g_drv);
    audrenStartAudioRenderer();

    for (int id = 0; id < kNumVoices; id++) {
        for (int i = 0; i < kBufsPerVoice; i++) {
            g_voices[id].data[i] = g_pool + ((size_t)(id * kBufsPerVoice + i) * kFramesPerBuf * kChannels);
        }
        voice_reset_wavebufs(id);
    }
    g_drv_ok = true;
}

void audio_shutdown(void) {
    if (g_drv_ok) {
        for (int id = 0; id < kNumVoices; id++) voice_close(id);
        audrvClose(&g_drv);
        g_drv_ok = false;
    }
    if (g_audren_ok) {
        audrenExit();
        g_audren_ok = false;
    }
    if (g_pool) {
        free(g_pool);
        g_pool = nullptr;
    }
}

void plat_audio_stop_all(void) {
    voice_close(0);
    voice_close(1);
}

void plat_audio_music(const uint8_t* path_ptr, size_t len, int looping) {
    std::string path((const char*)path_ptr, len);
    voice_start(0, path.c_str(), looping != 0, g_voices[0].volume);
}

void plat_audio_sfx(const uint8_t* path_ptr, size_t len, float volume) {
    std::string path((const char*)path_ptr, len);
    voice_start(1, path.c_str(), false, volume);
}

void plat_audio_set_music_volume(float v) {
    g_voices[0].volume = v;
    if (g_drv_ok) audrvVoiceSetVolume(&g_drv, 0, v);
}

void plat_audio_set_sfx_volume(float v) {
    g_voices[1].volume = v;
    if (g_drv_ok) audrvVoiceSetVolume(&g_drv, 1, v);
}

int audio_is_ok(void) { return g_drv_ok ? 1 : 0; }

void audio_update(void) {
    if (!g_drv_ok) return;
    for (int id = 0; id < kNumVoices; id++) {
        Voice& v = g_voices[id];
        if (!v.active || !v.mp3_open) continue;
        bool any = false;
        for (int i = 0; i < kBufsPerVoice; i++) {
            if (v.bufs[i].state == AudioDriverWaveBufState_Done) {
                if (voice_decode_next(id, i)) any = true;
            } else {
                any = true;
            }
        }
        if (!any) {
            voice_close(id);
        }
    }
    audrvUpdate(&g_drv);
}

} // extern "C"
