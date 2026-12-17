// Slime Feet Switch shell: deko3d renderer implementing the r_* draw calls.
#include "shell.h"

extern "C" void plat_log(const uint8_t* ptr, size_t len);

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <malloc.h>
#include <stddef.h>
#include <string>
#include <vector>
#include <unordered_map>
#include <memory>

#include <switch.h>
#include <deko3d.h>

#define STB_IMAGE_IMPLEMENTATION
#include "stb_image.h"
#define STB_TRUETYPE_IMPLEMENTATION
#include "stb_truetype.h"

static void gfx_log(const char* msg) {
    if (msg) plat_log((const uint8_t*)msg, strlen(msg));
}

namespace {

constexpr int FB_WIDTH = 1280;
constexpr int FB_HEIGHT = 720;
constexpr int FB_NUM = 2;

// Memory sizes
constexpr uint32_t CODEMEM_SIZE = 64 * 1024;
constexpr uint32_t CMDMEM_SIZE = 1024 * 1024;
constexpr uint32_t IMAGE_POOL_SIZE = 96 * 1024 * 1024;
constexpr uint32_t DATA_POOL_SIZE = 256 * 1024;
constexpr uint32_t VERTEX_POOL_SIZE = 8 * 1024 * 1024;
constexpr uint32_t MAX_VERTICES = VERTEX_POOL_SIZE / 32;
constexpr int MAX_TEXTURES = 256;

struct Vertex {
    float x, y, u, v;
    float r, g, b, a;
};

struct DrawCmd {
    uint32_t first;
    uint32_t count;
    int tex;
    int sx, sy, sw, sh;
};

struct Texture {
    int w = 0, h = 0;
    uint64_t mem_off = 0;
    uint32_t pitch = 0;
    DkImage image{};
    DkImageDescriptor desc{};
    DkGpuAddr desc_addr = 0;
    bool desc_ready = false;
};

struct Glyph {
    int tex = 0;
    float u0, v0, u1, v1;
    int xoff, yoff;
    int w, h;
    float advance;
};

struct FontKey {
    int font;
    int px2; // px rounded to 0.5
    bool operator==(const FontKey& o) const { return font == o.font && px2 == o.px2; }
};
struct FontKeyHash {
    size_t operator()(const FontKey& k) const { return (size_t)k.font * 1315423911u + (size_t)k.px2; }
};

struct AtlasPage {
    int tex = 0;
    int size = 512;
    int pen_x = 1, pen_y = 1, row_h = 0;
    std::vector<uint8_t> pixels; // RGBA, shared while building
};

struct FontCache {
    stbtt_fontinfo info{};
    float scale = 0.0f;
    float ascent = 0.0f, descent = 0.0f, line_gap = 0.0f;
    std::unordered_map<int, Glyph> glyphs;
    std::vector<AtlasPage> pages;
};

struct Gfx {
    bool ok = false;
    DkDevice device = nullptr;
    DkQueue queue = nullptr;
    DkSwapchain swapchain = nullptr;
    DkMemBlock fb_mem = nullptr;
    DkImage framebuffers[FB_NUM]{};
    DkMemBlock code_mem = nullptr;
    uint32_t code_off = 0;
    DkShader vsh{}, fsh{};
    DkMemBlock cmd_mem = nullptr;
    DkCmdBuf cmd = nullptr;
    DkMemBlock image_mem = nullptr;
    uint64_t image_off = 0;
    DkMemBlock data_mem = nullptr;   // descriptors
    uint64_t data_off = 0;
    DkGpuAddr sampler_desc_addr = 0;
    DkSamplerDescriptor sampler_desc{};
    bool sampler_pushed = false;
    DkMemBlock vertex_mem = nullptr;
    std::vector<Vertex> verts;
    std::vector<DrawCmd> draws;

    std::vector<std::unique_ptr<Texture>> textures;
    std::unordered_map<std::string, int> tex_by_path;
    std::unordered_map<FontKey, FontCache, FontKeyHash> fonts;
    std::vector<uint8_t> font_main, font_consola;

    // clip stack
    int clip_x = 0, clip_y = 0, clip_w = FB_WIDTH, clip_h = FB_HEIGHT;
    struct ClipSave { int x, y, w, h; };
    std::vector<ClipSave> clip_stack;
};

static Gfx g;

static uint64_t align_up(uint64_t v, uint64_t a) { return (v + a - 1) & ~(a - 1); }

static std::string romfs_path(const std::string& p) {
    if (p.rfind("romfs:/", 0) == 0) return p;
    return "romfs:/" + p;
}

static bool read_file(const char* path, std::vector<uint8_t>& out) {
    FILE* f = fopen(path, "rb");
    if (!f) return false;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    if (sz < 0) { fclose(f); return false; }
    fseek(f, 0, SEEK_SET);
    out.resize((size_t)sz);
    size_t got = fread(out.data(), 1, out.size(), f);
    fclose(f);
    if (got != out.size()) return false;
    return true;
}

// ---------------------------------------------------------------------------
// Resource helpers
// ---------------------------------------------------------------------------
static bool load_shader(DkShader* out, const char* path) {
    std::vector<uint8_t> data;
    if (!read_file(path, data) || data.empty()) {
        char buf[160];
        snprintf(buf, sizeof(buf), "gfx: cannot load shader %s", path);
        gfx_log(buf);
        return false;
    }
    uint32_t off = (g.code_off + DK_SHADER_CODE_ALIGNMENT - 1) & ~(DK_SHADER_CODE_ALIGNMENT - 1);
    if (off + data.size() > CODEMEM_SIZE) {
        gfx_log("gfx: shader code memory full");
        return false;
    }
    memcpy((uint8_t*)dkMemBlockGetCpuAddr(g.code_mem) + off, data.data(), data.size());
    g.code_off = off + (uint32_t)data.size();
    DkShaderMaker sm;
    dkShaderMakerDefaults(&sm, g.code_mem, off);
    dkShaderInitialize(out, &sm);
    if (!dkShaderIsValid(out)) {
        char buf[160];
        snprintf(buf, sizeof(buf), "gfx: invalid shader %s", path);
        gfx_log(buf);
        return false;
    }
    return true;
}

static DkGpuAddr alloc_desc_slot(uint64_t size, uint64_t align) {
    uint64_t off = align_up(g.data_off, align);
    if (off + size > DATA_POOL_SIZE) return 0;
    g.data_off = off + size;
    return dkMemBlockGetGpuAddr(g.data_mem) + off;
}

static void* desc_cpu_ptr(DkGpuAddr addr) {
    uint64_t base = dkMemBlockGetGpuAddr(g.data_mem);
    uint8_t* cpu = (uint8_t*)dkMemBlockGetCpuAddr(g.data_mem);
    return cpu + (addr - base);
}

// Create a texture from RGBA8 pixels. Returns texture id, or -1.
static int create_texture_rgba(int w, int h, const uint8_t* rgba) {
    if ((int)g.textures.size() >= MAX_TEXTURES || w <= 0 || h <= 0) return -1;

    DkImageLayoutMaker lm;
    dkImageLayoutMakerDefaults(&lm, g.device);
    lm.flags = DkImageFlags_PitchLinear;
    lm.format = DkImageFormat_RGBA8_Unorm;
    lm.dimensions[0] = (uint32_t)w;
    lm.dimensions[1] = (uint32_t)h;
    lm.dimensions[2] = 1;
    lm.mipLevels = 1;
    uint32_t pitch = (uint32_t)align_up((uint64_t)w * 4, DK_IMAGE_LINEAR_STRIDE_ALIGNMENT);
    lm.pitchStride = pitch;

    DkImageLayout layout;
    dkImageLayoutInitialize(&layout, &lm);
    uint64_t size = dkImageLayoutGetSize(&layout);
    uint64_t align = dkImageLayoutGetAlignment(&layout);
    uint64_t off = align_up(g.image_off, align);
    if (off + size > IMAGE_POOL_SIZE) {
        char buf[96];
        snprintf(buf, sizeof(buf), "gfx: image pool full (%dx%d)", w, h);
        gfx_log(buf);
        return -1;
    }
    g.image_off = off + size;

    auto tex = std::make_unique<Texture>();
    tex->w = w;
    tex->h = h;
    tex->mem_off = off;
    tex->pitch = pitch;
    dkImageInitialize(&tex->image, &layout, g.image_mem, (uint32_t)off);

    uint8_t* base = (uint8_t*)dkMemBlockGetCpuAddr(g.image_mem);
    if (!base) {
        gfx_log("gfx: image memory has no CPU address");
        return -1;
    }
    if (rgba) {
        uint8_t* dst = base + off;
        for (int y = 0; y < h; y++) {
            memcpy(dst + (size_t)y * pitch, rgba + (size_t)y * w * 4, (size_t)w * 4);
        }
        armDCacheFlush(dst, (size_t)pitch * h);
    }

    DkImageView view;
    dkImageViewDefaults(&view, &tex->image);
    dkImageDescriptorInitialize(&tex->desc, &view, false, false);
    tex->desc_addr = alloc_desc_slot(sizeof(DkImageDescriptor), DK_IMAGE_DESCRIPTOR_ALIGNMENT);
    if (tex->desc_addr == 0) return -1;
    // Upload descriptor directly through CPU-visible memory; pushed to GPU next frame.
    memcpy(desc_cpu_ptr(tex->desc_addr), &tex->desc, sizeof(DkImageDescriptor));
    armDCacheFlush(desc_cpu_ptr(tex->desc_addr), sizeof(DkImageDescriptor));

    int id = (int)g.textures.size();
    g.textures.push_back(std::move(tex));
    return id;
}

static int load_texture(const std::string& path) {
    auto it = g.tex_by_path.find(path);
    if (it != g.tex_by_path.end()) return it->second;

    std::string full = romfs_path(path);
    int w = 0, h = 0, n = 0;
    stbi_uc* px = stbi_load(full.c_str(), &w, &h, &n, 4);
    if (!px) {
        char buf[200];
        snprintf(buf, sizeof(buf), "gfx: cannot load image %s", full.c_str());
        gfx_log(buf);
        g.tex_by_path[path] = -1;
        return -1;
    }
    int id = create_texture_rgba(w, h, px);
    stbi_image_free(px);
    g.tex_by_path[path] = id;
    return id;
}

static void ensure_fonts_loaded() {
    if (g.font_main.empty()) {
        if (!read_file("romfs:/fonts/x68000_sans.ttf", g.font_main)) {
            // Fall back to consola if the main font is missing.
            read_file("romfs:/fonts/consola.ttf", g.font_main);
            gfx_log("gfx: using fallback main font");
        }
    }
    if (g.font_consola.empty()) {
        read_file("romfs:/fonts/consola.ttf", g.font_consola);
    }
}

static FontCache* get_font(int font, float px, float* out_scale) {
    ensure_fonts_loaded();
    int px2 = (int)(px * 2.0f + 0.5f);
    if (px2 < 4) px2 = 4;
    FontKey key{font, px2};
    auto it = g.fonts.find(key);
    if (it == g.fonts.end()) {
        FontCache fc;
        const std::vector<uint8_t>& blob = (font == 1 && !g.font_consola.empty()) ? g.font_consola : g.font_main;
        if (blob.empty()) return nullptr;
        if (!stbtt_InitFont(&fc.info, blob.data(), stbtt_GetFontOffsetForIndex(blob.data(), 0))) {
            return nullptr;
        }
        float size = px2 / 2.0f;
        fc.scale = stbtt_ScaleForPixelHeight(&fc.info, size);
        int a = 0, d = 0, lg = 0;
        stbtt_GetFontVMetrics(&fc.info, &a, &d, &lg);
        fc.ascent = a * fc.scale;
        fc.descent = d * fc.scale;
        fc.line_gap = lg * fc.scale;
        it = g.fonts.emplace(key, std::move(fc)).first;
    }
    *out_scale = it->second.scale;
    return &it->second;
}

static void reupload_texture(Texture* t, const std::vector<uint8_t>& pixels) {
    if (!t) return;
    uint8_t* dst = (uint8_t*)dkMemBlockGetCpuAddr(g.image_mem) + t->mem_off;
    for (int y = 0; y < t->h; y++) {
        memcpy(dst + (size_t)y * t->pitch, pixels.data() + (size_t)y * t->w * 4, (size_t)t->w * 4);
    }
    armDCacheFlush(dst, (size_t)t->pitch * t->h);
}

static Glyph* get_glyph(FontCache* fc, int codepoint) {
    auto it = fc->glyphs.find(codepoint);
    if (it != fc->glyphs.end()) return &it->second;

    if (fc->pages.empty()) {
        AtlasPage p;
        p.size = 512;
        p.tex = create_texture_rgba(p.size, p.size, nullptr);
        if (p.tex < 0) return nullptr;
        p.pixels.assign((size_t)p.size * p.size * 4, 0);
        reupload_texture(g.textures[p.tex].get(), p.pixels);
        fc->pages.push_back(std::move(p));
    }

    int glyph_index = stbtt_FindGlyphIndex(&fc->info, codepoint);
    int adv = 0, lsb = 0;
    stbtt_GetGlyphHMetrics(&fc->info, glyph_index, &adv, &lsb);
    float advance = adv * fc->scale;

    int gw = 0, gh = 0, xoff = 0, yoff = 0;
    unsigned char* bmp = nullptr;
    if (glyph_index != 0) {
        bmp = stbtt_GetGlyphBitmap(&fc->info, fc->scale, fc->scale, glyph_index, &gw, &gh, &xoff, &yoff);
    }

    Glyph gl{};
    gl.advance = advance;
    gl.xoff = xoff;
    gl.yoff = yoff;
    gl.w = gw;
    gl.h = gh;
    gl.tex = -1;
    if (bmp && gw > 0 && gh > 0) {
        AtlasPage* page = &fc->pages.back();
        if (page->pen_x + gw + 1 > page->size) {
            page->pen_x = 1;
            page->pen_y += page->row_h + 1;
            page->row_h = 0;
        }
        if (page->pen_y + gh + 1 > page->size) {
            AtlasPage np;
            np.size = page->size;
            np.tex = create_texture_rgba(np.size, np.size, nullptr);
            if (np.tex < 0) { stbtt_FreeBitmap(bmp, nullptr); return nullptr; }
            np.pixels.assign((size_t)np.size * np.size * 4, 0);
            fc->pages.push_back(std::move(np));
            page = &fc->pages.back();
        }
        int gx = page->pen_x, gy = page->pen_y;
        for (int y = 0; y < gh; y++) {
            for (int x = 0; x < gw; x++) {
                uint8_t a = bmp[y * gw + x];
                uint8_t* d = &page->pixels[((size_t)(gy + y) * page->size + (gx + x)) * 4];
                d[0] = 255; d[1] = 255; d[2] = 255; d[3] = a;
            }
        }
        page->pen_x += gw + 1;
        if (gh > page->row_h) page->row_h = gh;

        // Re-upload the atlas page with the new glyph included.
        reupload_texture(g.textures[page->tex].get(), page->pixels);

        gl.tex = page->tex;
        gl.u0 = (float)gx / page->size;
        gl.v0 = (float)gy / page->size;
        gl.u1 = (float)(gx + gw) / page->size;
        gl.v1 = (float)(gy + gh) / page->size;
    }
    if (bmp) stbtt_FreeBitmap(bmp, nullptr);

    auto res = fc->glyphs.emplace(codepoint, gl);
    return &res.first->second;
}

} // namespace

extern "C" {

void gfx_init(void) {
    DkDeviceMaker dm;
    dkDeviceMakerDefaults(&dm);
    g.device = dkDeviceCreate(&dm);

    // Framebuffers
    DkImageLayoutMaker lm;
    dkImageLayoutMakerDefaults(&lm, g.device);
    lm.flags = DkImageFlags_UsageRender | DkImageFlags_UsagePresent | DkImageFlags_HwCompression;
    lm.format = DkImageFormat_RGBA8_Unorm;
    lm.dimensions[0] = FB_WIDTH;
    lm.dimensions[1] = FB_HEIGHT;
    lm.dimensions[2] = 1;
    DkImageLayout fb_layout;
    dkImageLayoutInitialize(&fb_layout, &lm);
    uint32_t fb_size = dkImageLayoutGetSize(&fb_layout);
    uint32_t fb_align = dkImageLayoutGetAlignment(&fb_layout);
    fb_size = (uint32_t)align_up(fb_size, fb_align);

    DkMemBlockMaker mm;
    dkMemBlockMakerDefaults(&mm, g.device, FB_NUM * fb_size);
    mm.flags = DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image;
    g.fb_mem = dkMemBlockCreate(&mm);
    DkImage const* fb_imgs[FB_NUM];
    for (int i = 0; i < FB_NUM; i++) {
        dkImageInitialize(&g.framebuffers[i], &fb_layout, g.fb_mem, (uint32_t)(i * fb_size));
        fb_imgs[i] = &g.framebuffers[i];
    }
    DkSwapchainMaker scm;
    dkSwapchainMakerDefaults(&scm, g.device, nwindowGetDefault(), fb_imgs, FB_NUM);
    g.swapchain = dkSwapchainCreate(&scm);

    // Code memory + shaders
    dkMemBlockMakerDefaults(&mm, g.device, CODEMEM_SIZE);
    mm.flags = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached | DkMemBlockFlags_Code;
    g.code_mem = dkMemBlockCreate(&mm);
    g.code_off = 0;
    load_shader(&g.vsh, "romfs:/shaders/main_vsh.dksh");
    load_shader(&g.fsh, "romfs:/shaders/main_fsh.dksh");
    if (!dkShaderIsValid(&g.vsh) || !dkShaderIsValid(&g.fsh))
        gfx_log("gfx: shaders missing or invalid");

    // Command buffer memory
    dkMemBlockMakerDefaults(&mm, g.device, CMDMEM_SIZE);
    mm.flags = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;
    g.cmd_mem = dkMemBlockCreate(&mm);
    DkCmdBufMaker cbm;
    dkCmdBufMakerDefaults(&cbm, g.device);
    g.cmd = dkCmdBufCreate(&cbm);
    dkCmdBufAddMemory(g.cmd, g.cmd_mem, 0, CMDMEM_SIZE);

    // Image memory (CPU access is needed to upload texture pixels)
    dkMemBlockMakerDefaults(&mm, g.device, IMAGE_POOL_SIZE);
    mm.flags = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image;
    g.image_mem = dkMemBlockCreate(&mm);
    g.image_off = 0;

    // Descriptor memory
    dkMemBlockMakerDefaults(&mm, g.device, DATA_POOL_SIZE);
    mm.flags = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;
    g.data_mem = dkMemBlockCreate(&mm);
    g.data_off = 0;

    // Vertex memory
    dkMemBlockMakerDefaults(&mm, g.device, VERTEX_POOL_SIZE);
    mm.flags = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;
    g.vertex_mem = dkMemBlockCreate(&mm);

    // Shared sampler descriptor (linear filter, clamp to edge)
    DkSampler sampler;
    dkSamplerDefaults(&sampler);
    sampler.minFilter = DkFilter_Linear;
    sampler.magFilter = DkFilter_Linear;
    sampler.wrapMode[0] = DkWrapMode_ClampToEdge;
    sampler.wrapMode[1] = DkWrapMode_ClampToEdge;
    sampler.wrapMode[2] = DkWrapMode_ClampToEdge;
    dkSamplerDescriptorInitialize(&g.sampler_desc, &sampler);
    g.sampler_desc_addr = alloc_desc_slot(sizeof(DkSamplerDescriptor), DK_SAMPLER_DESCRIPTOR_ALIGNMENT);
    if (g.sampler_desc_addr) {
        memcpy(desc_cpu_ptr(g.sampler_desc_addr), &g.sampler_desc, sizeof(DkSamplerDescriptor));
        armDCacheFlush(desc_cpu_ptr(g.sampler_desc_addr), sizeof(DkSamplerDescriptor));
    }

    DkQueueMaker qm;
    dkQueueMakerDefaults(&qm, g.device);
    qm.flags = DkQueueFlags_Graphics;
    g.queue = dkQueueCreate(&qm);

    // 1x1 white texture for solid rects (id 0)
    uint8_t white[4] = {255, 255, 255, 255};
    int wid = create_texture_rgba(1, 1, white);
    // Keep texture memory offsets parallel to texture ids.
    (void)wid;

    g.verts.reserve(MAX_VERTICES);
    g.draws.reserve(4096);
    g.ok = true;
}

extern "C" int gfx_is_ok(void) { return g.ok ? 1 : 0; }

void gfx_shutdown(void) {
    if (!g.device) return;
    if (g.queue) dkQueueWaitIdle(g.queue);
    // Resources are owned by the process and freed on exit; destroy the queue/device.
    if (g.queue) { dkQueueDestroy(g.queue); g.queue = nullptr; }
    if (g.cmd) { dkCmdBufDestroy(g.cmd); g.cmd = nullptr; }
    if (g.swapchain) { dkSwapchainDestroy(g.swapchain); g.swapchain = nullptr; }
    if (g.fb_mem) { dkMemBlockDestroy(g.fb_mem); g.fb_mem = nullptr; }
    if (g.device) { dkDeviceDestroy(g.device); g.device = nullptr; }
    g.ok = false;
}

void gfx_frame_begin(void) {
    g.verts.clear();
    g.draws.clear();
    g.clip_stack.clear();
    g.clip_x = 0;
    g.clip_y = 0;
    g.clip_w = FB_WIDTH;
    g.clip_h = FB_HEIGHT;
}

void gfx_frame_end(void) {
}

// --- Draw primitive recording -------------------------------------------------
static inline Vertex make_vertex(float x, float y, float u, float v, float r, float gg, float b, float a) {
    return Vertex{x, y, u, v, r, gg, b, a};
}

static void push_quad(float x, float y, float w, float h, float u0, float v0, float u1, float v1, uint32_t rgba, int tex) {
    if (!g.ok || tex < 0 || w == 0.0f || h == 0.0f) return;
    if ((uint32_t)g.verts.size() + 4 > MAX_VERTICES) return;
    if (g.clip_w <= 0 || g.clip_h <= 0) return;
    float r = ((rgba >> 24) & 0xFF) / 255.0f;
    float gg = ((rgba >> 16) & 0xFF) / 255.0f;
    float b = ((rgba >> 8) & 0xFF) / 255.0f;
    float a = (rgba & 0xFF) / 255.0f;

    uint32_t first = (uint32_t)g.verts.size();
    g.verts.push_back(make_vertex(x,     y,     u0, v0, r, gg, b, a));
    g.verts.push_back(make_vertex(x + w, y,     u1, v0, r, gg, b, a));
    g.verts.push_back(make_vertex(x,     y + h, u0, v1, r, gg, b, a));
    g.verts.push_back(make_vertex(x + w, y,     u1, v0, r, gg, b, a));
    g.verts.push_back(make_vertex(x + w, y + h, u1, v1, r, gg, b, a));
    g.verts.push_back(make_vertex(x,     y + h, u0, v1, r, gg, b, a));

    DrawCmd dc;
    dc.first = first;
    dc.count = 6;
    dc.tex = tex;
    dc.sx = g.clip_x;
    dc.sy = g.clip_y;
    dc.sw = g.clip_w;
    dc.sh = g.clip_h;
    g.draws.push_back(dc);
}

void r_rect(float x, float y, float w, float h, uint32_t rgba) {
    push_quad(x, y, w, h, 0.0f, 0.0f, 1.0f, 1.0f, rgba, 0);
}

void r_image(const uint8_t* path_ptr, size_t path_len, float x, float y, float w, float h,
             float u0, float v0, float u1, float v1, uint32_t rgba) {
    std::string path((const char*)path_ptr, path_len);
    int tex = load_texture(path);
    push_quad(x, y, w, h, u0, v0, u1, v1, rgba, tex);
}

void r_image_size(const uint8_t* path_ptr, size_t path_len, float* out_w, float* out_h) {
    std::string path((const char*)path_ptr, path_len);
    int tex = load_texture(path);
    if (tex >= 0 && tex < (int)g.textures.size()) {
        if (out_w) *out_w = (float)g.textures[tex]->w;
        if (out_h) *out_h = (float)g.textures[tex]->h;
    } else {
        if (out_w) *out_w = 0.0f;
        if (out_h) *out_h = 0.0f;
    }
}

static int utf8_next(const uint8_t* s, size_t len, size_t* pos) {
    if (*pos >= len) return -1;
    uint8_t c = s[*pos];
    if (c < 0x80) { (*pos)++; return c; }
    int n = 0;
    uint32_t cp = 0;
    if ((c & 0xE0) == 0xC0) { n = 2; cp = c & 0x1F; }
    else if ((c & 0xF0) == 0xE0) { n = 3; cp = c & 0x0F; }
    else if ((c & 0xF8) == 0xF0) { n = 4; cp = c & 0x07; }
    else { (*pos)++; return '?'; }
    if (*pos + n > len) { (*pos)++; return '?'; }
    for (int i = 1; i < n; i++) {
        uint8_t cc = s[*pos + i];
        if ((cc & 0xC0) != 0x80) { (*pos)++; return '?'; }
        cp = (cp << 6) | (cc & 0x3F);
    }
    *pos += n;
    return (int)cp;
}

static float text_width_impl(const uint8_t* text, size_t len, float px, uint32_t font, float spacing) {
    float scale = 0.0f;
    FontCache* fc = get_font((int)font, px, &scale);
    if (!fc || len == 0) return 0.0f;
    float w = 0.0f;
    size_t pos = 0;
    while (pos < len) {
        int cp = utf8_next(text, len, &pos);
        if (cp < 0) break;
        if (cp < 0x20 || cp == 0x7F) continue;
        int gi = stbtt_FindGlyphIndex(&fc->info, cp);
        int adv = 0, lsb = 0;
        stbtt_GetGlyphHMetrics(&fc->info, gi, &adv, &lsb);
        w += adv * scale + spacing;
    }
    return w;
}

float r_text_width(const uint8_t* text, size_t len, float px, uint32_t font, float spacing) {
    return text_width_impl(text, len, px, font, spacing);
}

void r_text(const uint8_t* text, size_t len, float x, float y, float px, uint32_t rgba,
            uint32_t font, uint32_t align, float spacing) {
    float scale = 0.0f;
    FontCache* fc = get_font((int)font, px, &scale);
    if (!fc || len == 0) return;

    float total_w = text_width_impl(text, len, px, font, spacing);
    float pen = x;
    if (align == 1) pen = x - total_w * 0.5f;
    else if (align == 2) pen = x - total_w;
    float baseline = y + fc->ascent;

    size_t pos = 0;
    while (pos < len) {
        int cp = utf8_next(text, len, &pos);
        if (cp < 0) break;
        if (cp < 0x20 || cp == 0x7F) continue;
        Glyph* gl = get_glyph(fc, cp);
        if (!gl) break;
        if (gl->tex >= 0 && gl->w > 0 && gl->h > 0) {
            push_quad(pen + gl->xoff, baseline + gl->yoff, (float)gl->w, (float)gl->h,
                      gl->u0, gl->v0, gl->u1, gl->v1, rgba, gl->tex);
        }
        pen += gl->advance + spacing;
    }
}

void r_push_clip(float x, float y, float w, float h) {
    g.clip_stack.push_back(Gfx::ClipSave{g.clip_x, g.clip_y, g.clip_w, g.clip_h});
    int x0 = (int)(x + 0.5f);
    int y0 = (int)(y + 0.5f);
    int x1 = (int)(x + w + 0.5f);
    int y1 = (int)(y + h + 0.5f);
    int nx0 = x0 > g.clip_x ? x0 : g.clip_x;
    int ny0 = y0 > g.clip_y ? y0 : g.clip_y;
    int nx1 = x1 < g.clip_x + g.clip_w ? x1 : g.clip_x + g.clip_w;
    int ny1 = y1 < g.clip_y + g.clip_h ? y1 : g.clip_y + g.clip_h;
    g.clip_x = nx0;
    g.clip_y = ny0;
    g.clip_w = nx1 - nx0 > 0 ? nx1 - nx0 : 0;
    g.clip_h = ny1 - ny0 > 0 ? ny1 - ny0 : 0;
}

void r_pop_clip(void) {
    if (g.clip_stack.empty()) return;
    Gfx::ClipSave s = g.clip_stack.back();
    g.clip_stack.pop_back();
    g.clip_x = s.x;
    g.clip_y = s.y;
    g.clip_w = s.w;
    g.clip_h = s.h;
}

void gfx_render_list(void) {
    if (!g.ok || !g.queue || !g.swapchain) return;

    int slot = dkQueueAcquireImage(g.queue, g.swapchain);
    if (slot < 0) {
        char buf[128];
        snprintf(buf, sizeof(buf), "acquire failed: %d", slot);
        plat_log((const uint8_t*)buf, strlen(buf));
        return;
    }

    dkCmdBufClear(g.cmd);

    DkImageView rt;
    dkImageViewDefaults(&rt, &g.framebuffers[slot]);
    dkCmdBufBindRenderTarget(g.cmd, &rt, nullptr);

    DkViewport vp = {0.0f, 0.0f, (float)FB_WIDTH, (float)FB_HEIGHT, 0.0f, 1.0f};
    DkScissor sc = {0, 0, FB_WIDTH, FB_HEIGHT};
    dkCmdBufSetViewports(g.cmd, 0, &vp, 1);
    dkCmdBufSetScissors(g.cmd, 0, &sc, 1);
    float clear_r = 0.0f, clear_g = 0.0f, clear_b = 0.0f;
    dkCmdBufClearColorFloat(g.cmd, 0, DkColorMask_RGBA, clear_r, clear_g, clear_b, 1.0f);

    DkRasterizerState raster;
    dkRasterizerStateDefaults(&raster);
    raster.cullMode = DkFace_None;
    DkColorState color;
    dkColorStateDefaults(&color);
    color.blendEnableMask = 0x1;
    DkColorWriteState cw;
    dkColorWriteStateDefaults(&cw);
    DkBlendState blend;
    dkBlendStateDefaults(&blend);
    dkBlendStateSetFactors(&blend, DkBlendFactor_SrcAlpha, DkBlendFactor_InvSrcAlpha,
                           DkBlendFactor_One, DkBlendFactor_InvSrcAlpha);

    dkCmdBufBindRasterizerState(g.cmd, &raster);
    dkCmdBufBindColorState(g.cmd, &color);
    dkCmdBufBindColorWriteState(g.cmd, &cw);
    dkCmdBufBindBlendState(g.cmd, 0, &blend);

    DkShader const* shaders[] = {&g.vsh, &g.fsh};
    dkCmdBufBindShaders(g.cmd, DkStageFlag_GraphicsMask, shaders, 2);

    DkVtxAttribState attribs[3] = {
        DkVtxAttribState{0, 0, offsetof(Vertex, x), DkVtxAttribSize_2x32, DkVtxAttribType_Float, 0},
        DkVtxAttribState{0, 0, offsetof(Vertex, u), DkVtxAttribSize_2x32, DkVtxAttribType_Float, 0},
        DkVtxAttribState{0, 0, offsetof(Vertex, r), DkVtxAttribSize_4x32, DkVtxAttribType_Float, 0},
    };
    DkVtxBufferState vbstate{sizeof(Vertex), 0};
    dkCmdBufBindVtxAttribState(g.cmd, attribs, 3);
    dkCmdBufBindVtxBufferState(g.cmd, &vbstate, 1);

    // Upload vertex data
    size_t nverts = g.verts.size();
    if (nverts > 0) {
        memcpy(dkMemBlockGetCpuAddr(g.vertex_mem), g.verts.data(), nverts * sizeof(Vertex));
        armDCacheFlush(dkMemBlockGetCpuAddr(g.vertex_mem), nverts * sizeof(Vertex));
        dkCmdBufBindVtxBuffer(g.cmd, 0, dkMemBlockGetGpuAddr(g.vertex_mem), (uint32_t)(nverts * sizeof(Vertex)));
    }

    // Push texture descriptors that were written after the previous frame.
    for (size_t i = 0; i < g.textures.size(); i++) {
        Texture* t = g.textures[i].get();
        if (t && t->desc_addr && !t->desc_ready) {
            dkCmdBufPushData(g.cmd, t->desc_addr, &t->desc, sizeof(DkImageDescriptor));
            t->desc_ready = true;
        }
    }
    if (!g.sampler_pushed && g.sampler_desc_addr) {
        dkCmdBufPushData(g.cmd, g.sampler_desc_addr, &g.sampler_desc, sizeof(DkSamplerDescriptor));
        g.sampler_pushed = true;
    }

    // Texture pixels and descriptors were written by the CPU this frame.
    // Invalidate the GPU-side caches so the draws see the new data.
    dkCmdBufBarrier(g.cmd, DkBarrier_Full, DkInvalidateFlags_Image | DkInvalidateFlags_Descriptors);

    int last_tex = -1;
    int last_sx = -1, last_sy = -1, last_sw = -1, last_sh = -1;
    for (const DrawCmd& dc : g.draws) {
        if (dc.sx != last_sx || dc.sy != last_sy || dc.sw != last_sw || dc.sh != last_sh) {
            DkScissor s;
            s.x = dc.sx < 0 ? 0 : dc.sx;
            s.y = dc.sy < 0 ? 0 : dc.sy;
            int x2 = dc.sx + dc.sw;
            int y2 = dc.sy + dc.sh;
            if (x2 > FB_WIDTH) x2 = FB_WIDTH;
            if (y2 > FB_HEIGHT) y2 = FB_HEIGHT;
            s.width = x2 - s.x > 0 ? x2 - s.x : 0;
            s.height = y2 - s.y > 0 ? y2 - s.y : 0;
            dkCmdBufSetScissors(g.cmd, 0, &s, 1);
            last_sx = dc.sx; last_sy = dc.sy; last_sw = dc.sw; last_sh = dc.sh;
        }
        if (dc.tex != last_tex && dc.tex >= 0 && dc.tex < (int)g.textures.size()) {
            Texture* t = g.textures[dc.tex].get();
            if (t && t->desc_addr) {
                dkCmdBufBindImageDescriptorSet(g.cmd, t->desc_addr, 1);
                dkCmdBufBindSamplerDescriptorSet(g.cmd, g.sampler_desc_addr, 1);
                DkResHandle handle = dkMakeTextureHandle(0, 0);
                dkCmdBufBindTextures(g.cmd, DkStage_Fragment, 0, &handle, 1);
            }
            last_tex = dc.tex;
        }
        dkCmdBufDraw(g.cmd, DkPrimitive_Triangles, dc.count, 1, dc.first, 0);
    }


    static bool s_logged = false;
    if (!s_logged) {
        char buf[256];
        snprintf(buf, sizeof(buf), "gfx_render_list: ok=%d draws=%zu verts=%zu curtain=%d slot=%d",
                 g.ok ? 1 : 0, g.draws.size(), g.verts.size(), game_debug_curtain_stage(), slot);
        plat_log((const uint8_t*)buf, strlen(buf));
        s_logged = true;
    }

    DkCmdList list = dkCmdBufFinishList(g.cmd);
    if (!list) {
        plat_log((const uint8_t*)"finishList returned null", 24);
    }
    dkQueueSubmitCommands(g.queue, list);
    if (dkQueueIsInErrorState(g.queue)) {
        gfx_log("queue in error state after submit");
    }
    dkQueuePresentImage(g.queue, g.swapchain, slot);
    dkQueueWaitIdle(g.queue);
    if (dkQueueIsInErrorState(g.queue)) {
        gfx_log("queue in error state after present");
    }
}

} // extern "C"
