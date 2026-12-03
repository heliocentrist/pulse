#include <stddef.h>
#include <stdint.h>
typedef struct {
    uint8_t *pixels;
    uint32_t width, height;
    double x, y, scale, cursor_x, cursor_y;
    uint64_t at_ms;
    char error[512];
} PulseFrame;
char *pulse_targets(void);
void pulse_free(void *ptr);
int pulse_screen_permission(int request);
int pulse_validate(int mode, uint32_t ident, uint32_t pid);
int pulse_capture(int mode, uint32_t ident, uint32_t pid, size_t max, PulseFrame *out);
double pulse_display_scale(double x, double y);
void pulse_cursor(double *x, double *y);
void pulse_work_area(double *rect);
void pulse_dock_regions(const double *rects, size_t count);
void pulse_configure_windows(void);
void pulse_restore_target(uint32_t pid);
int pulse_reduce_motion(void);
int pulse_hotkeys(void (*callback)(int), uint32_t draw_key, uint32_t draw_mods);
int pulse_dock_menu(int automatic);
char *pulse_permissions(int request_microphone);
int pulse_request_microphone(void (*callback)(int));

size_t pulse_frame_size(void);
int pulse_fixture_pixels(PulseFrame *out);
