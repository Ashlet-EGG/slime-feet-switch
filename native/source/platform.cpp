// Slime Feet Switch shell: platform services (files, saves, time, input, log).
#include "shell.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <string>
#include <vector>
#include <unordered_map>
#include <sys/stat.h>

#include <switch.h>

static bool g_exit_requested = false;

void shell_request_exit(void) { g_exit_requested = true; }
int shell_exit_requested(void) { return g_exit_requested ? 1 : 0; }

extern "C" {

void plat_log(const uint8_t* ptr, size_t len) {
    if (!ptr || len == 0) return;
    fwrite(ptr, 1, len, stdout);
    fputc('\n', stdout);
    fflush(stdout);
    // Also append to a debug log on the SD card so failures are visible
    // even when stdout is not captured on the Switch.
    mkdir("sdmc:/switch", 0777);
    mkdir("sdmc:/switch/slimefeet", 0777);
    FILE* f = fopen("sdmc:/switch/slimefeet/debug.log", "a");
    if (f) {
        fwrite(ptr, 1, len, f);
        fputc('\n', f);
        fflush(f);
        fclose(f);
    }
}

static bool read_whole_file(const char* path, std::vector<uint8_t>& out) {
    FILE* f = fopen(path, "rb");
    if (!f) return false;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    if (sz < 0) { fclose(f); return false; }
    fseek(f, 0, SEEK_SET);
    out.resize((size_t)sz);
    size_t got = fread(out.data(), 1, out.size(), f);
    fclose(f);
    out.resize(got);
    return true;
}

uint8_t* plat_load_file(const uint8_t* path_ptr, size_t path_len, size_t* out_len) {
    if (out_len) *out_len = 0;
    if (!path_ptr || path_len == 0) return nullptr;
    std::string rel((const char*)path_ptr, path_len);

    std::vector<std::string> candidates;
    candidates.push_back("romfs:/" + rel);
    candidates.push_back("sdmc:/switch/slimefeet/" + rel);

    std::vector<uint8_t> data;
    for (auto& c : candidates) {
        if (read_whole_file(c.c_str(), data)) break;
    }
    if (data.empty()) return nullptr;
    // Never return a null pointer for an existing empty file.
    uint8_t* p = (uint8_t*)malloc(data.empty() ? 1 : data.size());
    if (!p) return nullptr;
    if (!data.empty()) memcpy(p, data.data(), data.size());
    if (out_len) *out_len = data.size();
    return p;
}

void plat_free(uint8_t* ptr) { free(ptr); }

uint64_t plat_now_ms(void) {
    return armTicksToNs(armGetSystemTick()) / 1000000ULL;
}

// ---------------------------------------------------------------------------
// Save data: simple key=value store, rewritten on change to SD card.
// ---------------------------------------------------------------------------
static const char* kSavePath = "sdmc:/switch/slimefeet/save.dat";
static bool g_save_loaded = false;
static std::unordered_map<std::string, std::string> g_save;

static std::string pct_encode(const std::string& s) {
    static const char* hex = "0123456789ABCDEF";
    std::string out;
    for (unsigned char c : s) {
        if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-' || c == '.') {
            out.push_back((char)c);
        } else {
            out.push_back('%');
            out.push_back(hex[c >> 4]);
            out.push_back(hex[c & 15]);
        }
    }
    return out;
}

static int hexval(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    return -1;
}

static std::string pct_decode(const std::string& s) {
    std::string out;
    for (size_t i = 0; i < s.size(); i++) {
        if (s[i] == '%' && i + 2 < s.size()) {
            int a = hexval(s[i + 1]), b = hexval(s[i + 2]);
            if (a >= 0 && b >= 0) {
                out.push_back((char)((a << 4) | b));
                i += 2;
                continue;
            }
        }
        out.push_back(s[i]);
    }
    return out;
}

static void save_load_once(void) {
    if (g_save_loaded) return;
    g_save_loaded = true;
    std::vector<uint8_t> data;
    if (!read_whole_file(kSavePath, data)) return;
    std::string text((const char*)data.data(), data.size());
    size_t pos = 0;
    while (pos < text.size()) {
        size_t nl = text.find('\n', pos);
        if (nl == std::string::npos) nl = text.size();
        std::string line = text.substr(pos, nl - pos);
        pos = nl + 1;
        size_t tab = line.find('\t');
        if (tab != std::string::npos) {
            g_save[pct_decode(line.substr(0, tab))] = pct_decode(line.substr(tab + 1));
        }
    }
}

static void save_flush(void) {
    // Make sure sdmc:/switch/slimefeet exists (sdmc:/switch normally does).
    mkdir("sdmc:/switch/slimefeet", 0777);
    FILE* f = fopen(kSavePath, "wb");
    if (!f) return;
    for (auto& kv : g_save) {
        std::string line = pct_encode(kv.first) + "\t" + pct_encode(kv.second) + "\n";
        fwrite(line.data(), 1, line.size(), f);
    }
    fclose(f);
}

uint8_t* plat_save_get(const uint8_t* key_ptr, size_t key_len, size_t* out_len) {
    if (out_len) *out_len = 0;
    save_load_once();
    std::string key((const char*)key_ptr, key_len);
    auto it = g_save.find(key);
    if (it == g_save.end()) return nullptr;
    const std::string& v = it->second;
    uint8_t* p = (uint8_t*)malloc(v.size() ? v.size() : 1);
    if (!p) return nullptr;
    if (!v.empty()) memcpy(p, v.data(), v.size());
    if (out_len) *out_len = v.size();
    return p;
}

void plat_save_set(const uint8_t* key_ptr, size_t key_len, const uint8_t* val_ptr, size_t val_len) {
    save_load_once();
    std::string key((const char*)key_ptr, key_len);
    std::string val((const char*)val_ptr, val_len);
    g_save[key] = val;
    save_flush();
}

void plat_exit(void) {
    shell_request_exit();
}

} // extern "C"

// ---------------------------------------------------------------------------
// main loop
// ---------------------------------------------------------------------------
static uint64_t map_buttons(u64 held) {
    uint64_t m = 0;
    if (held & HidNpadButton_A) m |= (1ULL << 0);
    if (held & HidNpadButton_B) m |= (1ULL << 1);
    if (held & HidNpadButton_X) m |= (1ULL << 2);
    if (held & HidNpadButton_Y) m |= (1ULL << 3);
    if (held & HidNpadButton_L) m |= (1ULL << 4);
    if (held & HidNpadButton_R) m |= (1ULL << 5);
    if (held & HidNpadButton_ZL) m |= (1ULL << 6);
    if (held & HidNpadButton_ZR) m |= (1ULL << 7);
    if (held & HidNpadButton_Up) m |= (1ULL << 8);
    if (held & HidNpadButton_Down) m |= (1ULL << 9);
    if (held & HidNpadButton_Left) m |= (1ULL << 10);
    if (held & HidNpadButton_Right) m |= (1ULL << 11);
    if (held & HidNpadButton_Minus) m |= (1ULL << 12);
    if (held & HidNpadButton_Plus) m |= (1ULL << 13);
    return m;
}

int main(int argc, char* argv[]) {
    (void)argc;
    (void)argv;

    mkdir("sdmc:/switch", 0777);
    mkdir("sdmc:/switch/slimefeet", 0777);
    remove("sdmc:/switch/slimefeet/debug.log");

    Result rc = romfsInit();
    if (R_FAILED(rc)) {
        const char* m = "romfsInit failed";
        plat_log((const uint8_t*)m, strlen(m));
    }

    padConfigureInput(1, HidNpadStyleSet_NpadStandard);
    PadState pad;
    padInitializeDefault(&pad);
    hidInitializeTouchScreen();

    gfx_init();
    if (!gfx_is_ok()) {
        const char* m = "gfx_init failed";
        plat_log((const uint8_t*)m, strlen(m));
    }
    audio_init();
    if (!audio_is_ok()) {
        const char* m = "audio_init failed";
        plat_log((const uint8_t*)m, strlen(m));
    }

    if (game_init() != 0) {
        const char* m = "game_init failed";
        plat_log((const uint8_t*)m, strlen(m));
    }

    bool prev_touch_held = false;

    while (appletMainLoop()) {
        padUpdate(&pad);
        u64 held = padGetButtons(&pad);
        u64 down = padGetButtonsDown(&pad);

        PlatInput in;
        memset(&in, 0, sizeof(in));
        in.held = map_buttons(held);
        in.pressed = map_buttons(down);

        HidTouchScreenState ts;
        memset(&ts, 0, sizeof(ts));
        hidGetTouchScreenStates(&ts, 1);
        bool touch_held = ts.count > 0;
        if (touch_held) {
            in.touch_active = 1;
            in.touch_down = prev_touch_held ? 0 : 1;
            in.touch_x = (float)ts.touches[0].x;
            in.touch_y = (float)ts.touches[0].y;
        }
        prev_touch_held = touch_held;

        game_update(&in);

        if (game_exit_requested() || shell_exit_requested()) {
            break;
        }

        gfx_frame_begin();
        game_render();
        gfx_frame_end();
        gfx_render_list();
        audio_update();
    }

    gfx_shutdown();
    audio_shutdown();
    romfsExit();
    return 0;
}
