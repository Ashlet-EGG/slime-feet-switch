// Shared declarations between the C++ platform shell and the Rust game core.
#pragma once

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct PlatInput {
    uint64_t pressed;
    uint64_t held;
    uint8_t touch_active;
    uint8_t touch_down;
    uint8_t _pad[2];
    float touch_x;
    float touch_y;
} PlatInput;

// Rust game core entry points (game/src/lib.rs)
int game_init(void);
void game_update(const PlatInput* raw);
void game_render(void);
int game_exit_requested(void);
int game_debug_curtain_stage(void);

// Shell lifecycle
void audio_init(void);
void audio_shutdown(void);
void audio_update(void);
void gfx_init(void);
void gfx_shutdown(void);
int gfx_is_ok(void);
int audio_is_ok(void);
void gfx_frame_begin(void);
void gfx_frame_end(void);
void gfx_render_list(void);
void shell_request_exit(void);
int shell_exit_requested(void);

#ifdef __cplusplus
}
#endif
