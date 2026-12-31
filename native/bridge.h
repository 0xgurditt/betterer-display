// BettererDisplay native bridge.
//
// Everything that needs Objective-C or a private macOS API lives behind this
// plain C interface so the Rust side only deals with integers, floats and
// byte buffers.
#pragma once
#include <stdbool.h>
#include <stdint.h>

// ---------------------------------------------------------------------------
// DDC/CI transport (Apple Silicon IOAVService)
// ---------------------------------------------------------------------------

typedef struct {
    uint64_t handle;   // IORegistry entry id of the DCPAVServiceProxy
    uint32_t vendor;   // LegacyManufacturerID (matches CGDisplayVendorNumber)
    uint32_t product;  // ProductID (matches CGDisplayModelNumber)
    uint32_t serial;   // SerialNumber (matches CGDisplaySerialNumber)
    char name[64];
    char alnum_serial[32];
} BDAVServiceInfo;

/// Rescans the registry for external AV services. Returns the count written.
int bd_av_services_refresh(BDAVServiceInfo *out, int max);
bool bd_av_write_i2c(uint64_t handle, uint32_t chip, uint32_t offset, const uint8_t *buf, uint32_t len);
bool bd_av_read_i2c(uint64_t handle, uint32_t chip, uint32_t offset, uint8_t *buf, uint32_t len);
/// Copies the display EDID; returns the number of bytes written (0 on failure).
int bd_av_copy_edid(uint64_t handle, uint8_t *buf, int max);

// ---------------------------------------------------------------------------
// Native brightness (DisplayServices: built-in and Apple displays)
// ---------------------------------------------------------------------------

bool bd_ds_can_change(uint32_t display);
bool bd_ds_get(uint32_t display, float *value);
bool bd_ds_set(uint32_t display, float value);

// ---------------------------------------------------------------------------
// Software dimming (gamma tables)
// ---------------------------------------------------------------------------

/// factor 1.0 restores the original ColorSync tables.
bool bd_gamma_set_factor(uint32_t display, float factor);

// ---------------------------------------------------------------------------
// Display configuration (SkyLight / MonitorPanel private APIs)
// ---------------------------------------------------------------------------

bool bd_set_display_enabled(uint32_t display, bool enabled);
bool bd_can_rotate(uint32_t display);
int bd_get_rotation(uint32_t display);
bool bd_set_rotation(uint32_t display, int degrees);
bool bd_has_hdr(uint32_t display);
bool bd_get_hdr(uint32_t display);
bool bd_set_hdr(uint32_t display, bool enabled);
/// Writes a UTF-8 display name; returns false when unknown.
bool bd_display_name(uint32_t display, char *buf, int max);

// ---------------------------------------------------------------------------
// Color profiles (ColorSync)
// ---------------------------------------------------------------------------

typedef struct {
    char name[128];
    char path[1024];
} BDColorProfile;

/// Installed display-class ICC profiles, sorted by name. Returns the count written.
int bd_color_profiles(BDColorProfile *out, int max);
/// Writes the file path of the display's current profile; false when unknown.
bool bd_display_profile(uint32_t display, char *path, int max);
/// Writes the profile's description (its display name); false when unreadable.
bool bd_profile_name(const char *path, char *buf, int max);
/// Makes the profile at `path` the display's profile for the current user.
bool bd_set_display_profile(uint32_t display, const char *path);

// ---------------------------------------------------------------------------
// Virtual displays (CGVirtualDisplay)
// ---------------------------------------------------------------------------

typedef struct {
    uint32_t width;
    uint32_t height;
} BDSize;

/// Returns an opaque handle (0 on failure). The display lives until destroyed.
uint64_t bd_vd_create(const char *name, uint32_t max_w, uint32_t max_h, double mm_w, double mm_h,
                      uint32_t vendor, uint32_t product, uint32_t serial);
uint32_t bd_vd_display_id(uint64_t handle);
bool bd_vd_apply(uint64_t handle, const BDSize *modes, int count, double refresh, bool hidpi);
void bd_vd_destroy(uint64_t handle);

// ---------------------------------------------------------------------------
// App shell: status item, media keys, hotkeys, OSD, login item, PiP
// ---------------------------------------------------------------------------

/// Called on the main thread with the status button rect relative to the
/// top-left corner of the display it sits on.
typedef void (*bd_status_cb)(uint32_t display, double x, double y, double w, double h);
void bd_status_item_install(bd_status_cb cb);

/// Media key callback: return true to swallow the key event.
/// key: 0 vol up, 1 vol down, 2 brightness up, 3 brightness down, 7 mute.
typedef bool (*bd_key_cb)(int key, bool is_repeat, uint64_t modifier_flags, uint32_t display_under_cursor);
bool bd_media_keys_start(bd_key_cb cb);
void bd_media_keys_stop(void);
bool bd_privacy_changed(void);
bool bd_accessibility_trusted(bool prompt);

typedef void (*bd_hotkey_cb)(int id);
bool bd_hotkey_register(int id, uint32_t key_code, uint32_t carbon_modifiers, bd_hotkey_cb cb);
void bd_hotkeys_clear(void);

/// kind: 0 brightness, 1 volume, 2 muted, 3 contrast. value 0..1
void bd_osd_show(uint32_t display, int kind, float value);

bool bd_login_item_enabled(void);
bool bd_login_item_set(bool enabled);

/// Opens a floating window streaming the given display (needs Screen Recording).
void bd_pip_open(uint32_t display);

/// Display under the mouse cursor.
uint32_t bd_display_under_cursor(void);

// ---------------------------------------------------------------------------
// Window chrome
// ---------------------------------------------------------------------------

/// Puts a Liquid Glass background (NSGlassEffectView, falling back to
/// NSVisualEffectView) behind a GPUI window's content and rounds its corners.
/// `ns_view` is the GPUI NSView. corner_radius 0 keeps the window's own shape.
void bd_window_apply_glass(void *ns_view, double corner_radius);

/// Calls `cb` for every mouse click in other applications until stopped.
typedef void (*bd_click_cb)(void);
void bd_outside_click_monitor_start(bd_click_cb cb);
void bd_outside_click_monitor_stop(void);

// Release updates. Call from the app's main thread.
// Keep the status values in sync with src/updates.rs.
typedef enum {
    BDUpdateUnavailable,
    BDUpdateIdle,
    BDUpdateChecking,
    BDUpdateCurrent,
    BDUpdateAvailable,
    BDUpdateDownloading,
    BDUpdateInstalling,
    BDUpdateCheckFailed,
    BDUpdateInstallFailed,
} BDUpdateStatus;

typedef void (*bd_update_cb)(int status, const char *version);
const char *bd_installed_version(void);
void bd_update_start(bd_update_cb cb);
void bd_update_check(void);
void bd_update_install(void);
