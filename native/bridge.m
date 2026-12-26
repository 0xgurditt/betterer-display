// BettererDisplay native bridge. See bridge.h for the contract.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <IOKit/IOKitLib.h>
#import <QuartzCore/QuartzCore.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <ServiceManagement/ServiceManagement.h>
#import <dlfcn.h>
#import <notify.h>

#include "bridge.h"

#define IOKIT_PATH "/System/Library/Frameworks/IOKit.framework/IOKit"
#define DISPLAYSERVICES_PATH "/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices"
#define SKYLIGHT_PATH "/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight"
#define MONITORPANEL_PATH "/System/Library/PrivateFrameworks/MonitorPanel.framework/MonitorPanel"

static void *bd_sym(const char *path, const char *name) {
    void *handle = dlopen(path, RTLD_LAZY);
    return handle ? dlsym(handle, name) : NULL;
}

static void bd_on_main(void (^block)(void)) {
    if (NSThread.isMainThread) {
        block();
    } else {
        dispatch_sync(dispatch_get_main_queue(), block);
    }
}

// MARK: - DDC transport ------------------------------------------------------

typedef CFTypeRef (*AVCreateFn)(CFAllocatorRef, io_service_t);
typedef IOReturn (*AVI2CFn)(CFTypeRef, uint32_t, uint32_t, void *, uint32_t);
typedef IOReturn (*AVEDIDFn)(CFTypeRef, CFDataRef *);

static AVCreateFn pAVCreate;
static AVI2CFn pAVRead;
static AVI2CFn pAVWrite;
static AVEDIDFn pAVEDID;
static NSMutableDictionary<NSNumber *, id> *gAVServices;
static NSObject *gAVLock;

static void bd_load_av(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        pAVCreate = (AVCreateFn)bd_sym(IOKIT_PATH, "IOAVServiceCreateWithService");
        pAVRead = (AVI2CFn)bd_sym(IOKIT_PATH, "IOAVServiceReadI2C");
        pAVWrite = (AVI2CFn)bd_sym(IOKIT_PATH, "IOAVServiceWriteI2C");
        pAVEDID = (AVEDIDFn)bd_sym(IOKIT_PATH, "IOAVServiceCopyEDID");
        gAVLock = [NSObject new];
        gAVServices = [NSMutableDictionary new];
    });
}

static id bd_av_service(uint64_t handle) {
    bd_load_av();
    @synchronized(gAVLock) {
        return gAVServices[@(handle)];
    }
}

int bd_av_services_refresh(BDAVServiceInfo *out, int max) {
    bd_load_av();
    if (!pAVCreate) return 0;

    NSMutableDictionary<NSNumber *, id> *fresh = [NSMutableDictionary new];
    int count = 0;
    io_registry_entry_t root = IORegistryGetRootEntry(kIOMainPortDefault);
    io_iterator_t iterator = 0;
    if (IORegistryEntryCreateIterator(root, kIOServicePlane, kIORegistryIterateRecursively, &iterator) !=
        KERN_SUCCESS) {
        IOObjectRelease(root);
        return 0;
    }

    // Framebuffers appear in the registry before the AV service proxy that
    // drives the same port, so remember the last framebuffer's attributes.
    NSDictionary *lastAttributes = nil;
    io_registry_entry_t entry;
    while ((entry = IOIteratorNext(iterator))) {
        if (IOObjectConformsTo(entry, "IOMobileFramebufferShim")) {
            CFTypeRef attrs =
                IORegistryEntryCreateCFProperty(entry, CFSTR("DisplayAttributes"), kCFAllocatorDefault, 0);
            lastAttributes = attrs ? CFBridgingRelease(attrs) : nil;
        } else if (IOObjectConformsTo(entry, "DCPAVServiceProxy")) {
            CFTypeRef loc = IORegistryEntryCreateCFProperty(entry, CFSTR("Location"), kCFAllocatorDefault, 0);
            NSString *location = loc ? CFBridgingRelease(loc) : nil;
            if ([location isKindOfClass:NSString.class] && [location isEqualToString:@"External"] && count < max) {
                CFTypeRef service = pAVCreate(kCFAllocatorDefault, entry);
                if (service) {
                    uint64_t entryID = 0;
                    IORegistryEntryGetRegistryEntryID(entry, &entryID);
                    fresh[@(entryID)] = CFBridgingRelease(service);

                    BDAVServiceInfo *info = &out[count++];
                    memset(info, 0, sizeof(*info));
                    info->handle = entryID;
                    NSDictionary *product = [lastAttributes isKindOfClass:NSDictionary.class]
                                                ? lastAttributes[@"ProductAttributes"]
                                                : nil;
                    if ([product isKindOfClass:NSDictionary.class]) {
                        info->vendor = [product[@"LegacyManufacturerID"] unsignedIntValue];
                        info->product = [product[@"ProductID"] unsignedIntValue];
                        info->serial = [product[@"SerialNumber"] unsignedIntValue];
                        NSString *name = product[@"ProductName"];
                        if ([name isKindOfClass:NSString.class]) strlcpy(info->name, name.UTF8String, sizeof(info->name));
                        NSString *serial = product[@"AlphanumericSerialNumber"];
                        if ([serial isKindOfClass:NSString.class])
                            strlcpy(info->alnum_serial, serial.UTF8String, sizeof(info->alnum_serial));
                    }
                }
            }
            lastAttributes = nil;
        }
        IOObjectRelease(entry);
    }
    IOObjectRelease(iterator);
    IOObjectRelease(root);

    @synchronized(gAVLock) {
        gAVServices = fresh;
    }
    return count;
}

bool bd_av_write_i2c(uint64_t handle, uint32_t chip, uint32_t offset, const uint8_t *buf, uint32_t len) {
    id service = bd_av_service(handle);
    if (!service || !pAVWrite) return false;
    return pAVWrite((__bridge CFTypeRef)service, chip, offset, (void *)buf, len) == kIOReturnSuccess;
}

bool bd_av_read_i2c(uint64_t handle, uint32_t chip, uint32_t offset, uint8_t *buf, uint32_t len) {
    id service = bd_av_service(handle);
    if (!service || !pAVRead) return false;
    return pAVRead((__bridge CFTypeRef)service, chip, offset, buf, len) == kIOReturnSuccess;
}

int bd_av_copy_edid(uint64_t handle, uint8_t *buf, int max) {
    id service = bd_av_service(handle);
    if (!service || !pAVEDID) return 0;
    CFDataRef data = NULL;
    if (pAVEDID((__bridge CFTypeRef)service, &data) != kIOReturnSuccess || !data) return 0;
    int length = (int)MIN((CFIndex)max, CFDataGetLength(data));
    CFDataGetBytes(data, CFRangeMake(0, length), buf);
    CFRelease(data);
    return length;
}

// MARK: - DisplayServices -----------------------------------------------------

typedef bool (*DSCanFn)(CGDirectDisplayID);
typedef int (*DSGetFn)(CGDirectDisplayID, float *);
typedef int (*DSSetFn)(CGDirectDisplayID, float);

bool bd_ds_can_change(uint32_t display) {
    static DSCanFn fn;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ fn = (DSCanFn)bd_sym(DISPLAYSERVICES_PATH, "DisplayServicesCanChangeBrightness"); });
    return fn ? fn(display) : false;
}

bool bd_ds_get(uint32_t display, float *value) {
    static DSGetFn fn;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ fn = (DSGetFn)bd_sym(DISPLAYSERVICES_PATH, "DisplayServicesGetBrightness"); });
    return fn ? fn(display, value) == 0 : false;
}

bool bd_ds_set(uint32_t display, float value) {
    static DSSetFn fn;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ fn = (DSSetFn)bd_sym(DISPLAYSERVICES_PATH, "DisplayServicesSetBrightness"); });
    return fn ? fn(display, value) == 0 : false;
}

// MARK: - Gamma dimming --------------------------------------------------------

static NSMutableDictionary<NSNumber *, NSData *> *gOriginalGamma;

bool bd_gamma_set_factor(uint32_t display, float factor) {
    __block bool ok = false;
    bd_on_main(^{
        if (!gOriginalGamma) gOriginalGamma = [NSMutableDictionary new];
        NSNumber *key = @(display);
        if (factor >= 0.999f) {
            NSData *original = gOriginalGamma[key];
            if (original) {
                const CGGammaValue *v = original.bytes;
                uint32_t n = (uint32_t)(original.length / sizeof(CGGammaValue) / 3);
                if (CGSetDisplayTransferByTable(display, n, v, v + n, v + 2 * n) != kCGErrorSuccess) return;
                [gOriginalGamma removeObjectForKey:key];
            }
            ok = true;
            return;
        }
        if (!gOriginalGamma[key]) {
            CGGammaValue r[256], g[256], b[256];
            uint32_t n = 0;
            if (CGGetDisplayTransferByTable(display, 256, r, g, b, &n) != kCGErrorSuccess || n == 0) return;
            NSMutableData *data = [NSMutableData dataWithLength:sizeof(CGGammaValue) * n * 3];
            CGGammaValue *p = data.mutableBytes;
            memcpy(p, r, sizeof(CGGammaValue) * n);
            memcpy(p + n, g, sizeof(CGGammaValue) * n);
            memcpy(p + 2 * n, b, sizeof(CGGammaValue) * n);
            gOriginalGamma[key] = data;
        }
        NSData *original = gOriginalGamma[key];
        const CGGammaValue *v = original.bytes;
        uint32_t n = (uint32_t)(original.length / sizeof(CGGammaValue) / 3);
        CGGammaValue r[256], g[256], b[256];
        float f = MAX(0.0f, MIN(1.0f, factor));
        for (uint32_t i = 0; i < n; i++) {
            r[i] = v[i] * f;
            g[i] = v[n + i] * f;
            b[i] = v[2 * n + i] * f;
        }
        ok = CGSetDisplayTransferByTable(display, n, r, g, b) == kCGErrorSuccess;
    });
    return ok;
}

// MARK: - SkyLight / MonitorPanel ----------------------------------------------

typedef CGError (*ConfigureEnabledFn)(CGDisplayConfigRef, CGDirectDisplayID, bool);

bool bd_set_display_enabled(uint32_t display, bool enabled) {
    static ConfigureEnabledFn fn;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        fn = (ConfigureEnabledFn)bd_sym(SKYLIGHT_PATH, "SLSConfigureDisplayEnabled");
        if (!fn) fn = (ConfigureEnabledFn)bd_sym(SKYLIGHT_PATH, "CGSConfigureDisplayEnabled");
    });
    if (!fn) return false;
    CGDisplayConfigRef config = NULL;
    if (CGBeginDisplayConfiguration(&config) != kCGErrorSuccess) return false;
    if (fn(config, display, enabled) != kCGErrorSuccess) {
        CGCancelDisplayConfiguration(config);
        return false;
    }
    return CGCompleteDisplayConfiguration(config, kCGConfigureForSession) == kCGErrorSuccess;
}

@protocol BDMPDisplayMgr <NSObject>
- (id)displayWithID:(int)displayID;
@end

@protocol BDMPDisplay <NSObject>
- (BOOL)canChangeOrientation;
- (int)orientation;
- (void)setOrientation:(int)orientation;
- (BOOL)hasHDRModes;
- (BOOL)preferHDRModes;
- (void)setPreferHDRModes:(BOOL)prefer;
- (NSString *)displayName;
@end

static id gMPManager;

static id<BDMPDisplay> bd_mp_display(uint32_t display) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{ dlopen(MONITORPANEL_PATH, RTLD_LAZY); });
    Class managerClass = NSClassFromString(@"MPDisplayMgr");
    if (!managerClass) return nil;
    // A fresh manager picks up configuration changes.
    gMPManager = [[managerClass alloc] init];
    id candidate = [(id<BDMPDisplayMgr>)gMPManager displayWithID:(int)display];
    return candidate;
}

bool bd_can_rotate(uint32_t display) {
    __block bool r = false;
    bd_on_main(^{
        id<BDMPDisplay> d = bd_mp_display(display);
        r = d && [d respondsToSelector:@selector(canChangeOrientation)] && [d canChangeOrientation];
    });
    return r;
}

int bd_get_rotation(uint32_t display) {
    __block int r = 0;
    bd_on_main(^{
        id<BDMPDisplay> d = bd_mp_display(display);
        if (d && [d respondsToSelector:@selector(orientation)]) r = [d orientation];
    });
    return r;
}

bool bd_set_rotation(uint32_t display, int degrees) {
    __block bool r = false;
    bd_on_main(^{
        id<BDMPDisplay> d = bd_mp_display(display);
        if (d && [d respondsToSelector:@selector(setOrientation:)]) {
            [d setOrientation:degrees];
            r = true;
        }
    });
    return r;
}

bool bd_has_hdr(uint32_t display) {
    __block bool r = false;
    bd_on_main(^{
        id<BDMPDisplay> d = bd_mp_display(display);
        r = d && [d respondsToSelector:@selector(hasHDRModes)] && [d hasHDRModes];
    });
    return r;
}

bool bd_get_hdr(uint32_t display) {
    __block bool r = false;
    bd_on_main(^{
        id<BDMPDisplay> d = bd_mp_display(display);
        r = d && [d respondsToSelector:@selector(preferHDRModes)] && [d preferHDRModes];
    });
    return r;
}

bool bd_set_hdr(uint32_t display, bool enabled) {
    __block bool r = false;
    bd_on_main(^{
        id<BDMPDisplay> d = bd_mp_display(display);
        if (d && [d respondsToSelector:@selector(setPreferHDRModes:)]) {
            [d setPreferHDRModes:enabled];
            r = true;
        }
    });
    return r;
}

bool bd_display_name(uint32_t display, char *buf, int max) {
    __block NSString *name = nil;
    bd_on_main(^{
        for (NSScreen *screen in NSScreen.screens) {
            if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == display) {
                name = screen.localizedName;
            }
        }
        if (name.length == 0) {
            id<BDMPDisplay> d = bd_mp_display(display);
            if (d && [d respondsToSelector:@selector(displayName)]) name = [d displayName];
        }
    });
    if (name.length == 0) return false;
    strlcpy(buf, name.UTF8String, (size_t)max);
    return true;
}

uint32_t bd_display_under_cursor(void) {
    CGEventRef event = CGEventCreate(NULL);
    CGPoint point = CGEventGetLocation(event);
    CFRelease(event);
    uint32_t display = 0, count = 0;
    CGGetDisplaysWithPoint(point, 1, &display, &count);
    return count ? display : CGMainDisplayID();
}

// MARK: - Virtual displays -----------------------------------------------------

@protocol BDVDDescriptor <NSObject>
@property(retain, nonatomic) dispatch_queue_t queue;
@property(retain, nonatomic) NSString *name;
@property(nonatomic) unsigned int maxPixelsHigh;
@property(nonatomic) unsigned int maxPixelsWide;
@property(nonatomic) CGSize sizeInMillimeters;
@property(nonatomic) unsigned int serialNum;
@property(nonatomic) unsigned int productID;
@property(nonatomic) unsigned int vendorID;
@property(copy, nonatomic) void (^terminationHandler)(id, id);
@end

@protocol BDVDMode <NSObject>
- (instancetype)initWithWidth:(unsigned int)width height:(unsigned int)height refreshRate:(double)refreshRate;
@end

@protocol BDVDSettings <NSObject>
@property(retain, nonatomic) NSArray *modes;
@property(nonatomic) unsigned int hiDPI;
@end

@protocol BDVDDisplay <NSObject>
- (instancetype)initWithDescriptor:(id)descriptor;
- (BOOL)applySettings:(id)settings;
@property(readonly, nonatomic) CGDirectDisplayID displayID;
@end

static NSMutableDictionary<NSNumber *, id> *gVirtualDisplays;
static uint64_t gNextVirtualHandle = 1;

uint64_t bd_vd_create(const char *name, uint32_t max_w, uint32_t max_h, double mm_w, double mm_h,
                      uint32_t vendor, uint32_t product, uint32_t serial) {
    __block uint64_t handle = 0;
    bd_on_main(^{
        Class descriptorClass = NSClassFromString(@"CGVirtualDisplayDescriptor");
        Class displayClass = NSClassFromString(@"CGVirtualDisplay");
        if (!descriptorClass || !displayClass) return;
        id<BDVDDescriptor> descriptor = [[descriptorClass alloc] init];
        descriptor.queue = dispatch_get_main_queue();
        descriptor.name = [NSString stringWithUTF8String:name];
        descriptor.maxPixelsWide = max_w;
        descriptor.maxPixelsHigh = max_h;
        descriptor.sizeInMillimeters = CGSizeMake(mm_w, mm_h);
        descriptor.vendorID = vendor;
        descriptor.productID = product;
        descriptor.serialNum = serial;
        descriptor.terminationHandler = ^(id a, id b) {
        };
        id display = [(id<BDVDDisplay>)[displayClass alloc] initWithDescriptor:descriptor];
        if (!display) return;
        if (!gVirtualDisplays) gVirtualDisplays = [NSMutableDictionary new];
        handle = gNextVirtualHandle++;
        gVirtualDisplays[@(handle)] = display;
    });
    return handle;
}

uint32_t bd_vd_display_id(uint64_t handle) {
    __block uint32_t r = 0;
    bd_on_main(^{
        id<BDVDDisplay> display = gVirtualDisplays[@(handle)];
        r = display ? display.displayID : 0;
    });
    return r;
}

bool bd_vd_apply(uint64_t handle, const BDSize *modes, int count, double refresh, bool hidpi) {
    __block bool r = false;
    bd_on_main(^{
        id<BDVDDisplay> display = gVirtualDisplays[@(handle)];
        Class settingsClass = NSClassFromString(@"CGVirtualDisplaySettings");
        Class modeClass = NSClassFromString(@"CGVirtualDisplayMode");
        if (!display || !settingsClass || !modeClass) return;
        id<BDVDSettings> settings = [[settingsClass alloc] init];
        settings.hiDPI = hidpi ? 1 : 0;
        NSMutableArray *list = [NSMutableArray arrayWithCapacity:(NSUInteger)count];
        for (int i = 0; i < count; i++) {
            id mode = [(id<BDVDMode>)[modeClass alloc] initWithWidth:modes[i].width
                                                              height:modes[i].height
                                                         refreshRate:refresh];
            if (mode) [list addObject:mode];
        }
        settings.modes = list;
        r = [display applySettings:settings];
    });
    return r;
}

void bd_vd_destroy(uint64_t handle) {
    bd_on_main(^{
        [gVirtualDisplays removeObjectForKey:@(handle)];
    });
}

// MARK: - Status item ----------------------------------------------------------

@interface BDStatusTarget : NSObject
@property(nonatomic) bd_status_cb callback;
@end

@implementation BDStatusTarget
- (void)clicked:(NSStatusBarButton *)button {
    NSWindow *window = button.window;
    NSRect rect = [window convertRectToScreen:[button convertRect:button.bounds toView:nil]];
    NSScreen *screen = window.screen ?: NSScreen.mainScreen;
    uint32_t display = [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
    NSRect frame = screen.frame;
    double x = rect.origin.x - frame.origin.x;
    double y = NSMaxY(frame) - NSMaxY(rect);
    if (self.callback) self.callback(display, x, y, rect.size.width, rect.size.height);
}
@end

static NSStatusItem *gStatusItem;
static BDStatusTarget *gStatusTarget;

void bd_status_item_install(bd_status_cb cb) {
    bd_on_main(^{
        gStatusTarget = [BDStatusTarget new];
        gStatusTarget.callback = cb;
        gStatusItem = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
        NSImage *image = [NSImage imageWithSystemSymbolName:@"sun.horizon" accessibilityDescription:@"BettererDisplay"];
        image.template = YES;
        gStatusItem.button.image = image;
        gStatusItem.button.toolTip = @"BettererDisplay";
        gStatusItem.button.target = gStatusTarget;
        gStatusItem.button.action = @selector(clicked:);
        [gStatusItem.button sendActionOn:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown];
    });
}

// MARK: - Media keys -------------------------------------------------------------

#define BD_NX_SYSDEFINED 14

static CFMachPortRef gTap;
static CFRunLoopSourceRef gTapSource;
static bd_key_cb gKeyCallback;
static bool gSwallowedDown[16];

static CGEventRef bd_tap_callback(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *info) {
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (gTap) CGEventTapEnable(gTap, true);
        return event;
    }
    if ((int)type != BD_NX_SYSDEFINED) return event;
    NSEvent *ns = [NSEvent eventWithCGEvent:event];
    if (!ns || ns.subtype != 8) return event;

    NSInteger data1 = ns.data1;
    int key = (int)((data1 & 0xFFFF0000) >> 16);
    int flags = (int)(data1 & 0xFFFF);
    bool down = ((flags & 0xFF00) >> 8) == 0xA;
    bool repeat = (flags & 0x1) != 0;
    if (key != 0 && key != 1 && key != 2 && key != 3 && key != 7) return event;

    if (!down) return gSwallowedDown[key] ? NULL : event;

    CGPoint location = CGEventGetLocation(event);
    uint32_t display = 0, count = 0;
    CGGetDisplaysWithPoint(location, 1, &display, &count);
    if (!count) display = CGMainDisplayID();

    bool swallow = gKeyCallback && gKeyCallback(key, repeat, (uint64_t)ns.modifierFlags, display);
    gSwallowedDown[key] = swallow;
    return swallow ? NULL : event;
}

// This notification is only a hint. Always re-read the actual permission.
bool bd_privacy_changed(void) {
    static int token = NOTIFY_TOKEN_INVALID;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        notify_register_check("com.apple.tcc.access.changed", &token);
    });
    int changed = 0;
    return token != NOTIFY_TOKEN_INVALID && notify_check(token, &changed) == NOTIFY_STATUS_OK && changed;
}

bool bd_accessibility_trusted(bool prompt) {
    @autoreleasepool {
        NSMutableDictionary *options = [@{(__bridge id)kAXTrustedCheckOptionPrompt : @(prompt)} mutableCopy];
        // Release builds use an older SDK. Resolve the macOS 27.3 constants
        // at runtime so per-app grants don't count as global media-key access.
        static CFStringRef targetKey, allApps;
        static dispatch_once_t once;
        dispatch_once(&once, ^{
            CFStringRef const *key = dlsym(RTLD_DEFAULT, "kAXTrustedCheckOptionTargetBundleIdentifier");
            CFStringRef const *all = dlsym(RTLD_DEFAULT, "kAXTrustedCheckTargetAllApplications");
            if (key && all) {
                targetKey = *key;
                allApps = *all;
            }
        });
        if (targetKey && allApps) {
            options[(__bridge id)targetKey] = (__bridge id)allApps;
        }
        return AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)options);
    }
}

bool bd_media_keys_start(bd_key_cb cb) {
    __block bool ok = false;
    bd_on_main(^{
        gKeyCallback = cb;
        if (gTap) {
            ok = true;
            return;
        }
        gTap = CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
                                CGEventMaskBit(BD_NX_SYSDEFINED), bd_tap_callback, NULL);
        if (!gTap) return;
        gTapSource = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, gTap, 0);
        CFRunLoopAddSource(CFRunLoopGetMain(), gTapSource, kCFRunLoopCommonModes);
        CGEventTapEnable(gTap, true);
        ok = true;
    });
    return ok;
}

void bd_media_keys_stop(void) {
    bd_on_main(^{
        if (gTap) {
            CGEventTapEnable(gTap, false);
            CFRunLoopRemoveSource(CFRunLoopGetMain(), gTapSource, kCFRunLoopCommonModes);
            CFRelease(gTapSource);
            CFRelease(gTap);
            gTap = NULL;
            gTapSource = NULL;
        }
    });
}

// MARK: - Global hotkeys ---------------------------------------------------------

static bd_hotkey_cb gHotkeyCallback;
static EventHandlerRef gHotkeyHandler;
static NSMutableArray<NSValue *> *gHotkeyRefs;

static OSStatus bd_hotkey_handler(EventHandlerCallRef next, EventRef event, void *userData) {
    EventHotKeyID hotkey;
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof(hotkey), NULL, &hotkey) ==
            noErr &&
        gHotkeyCallback) {
        gHotkeyCallback((int)hotkey.id);
    }
    return noErr;
}

bool bd_hotkey_register(int id, uint32_t key_code, uint32_t carbon_modifiers, bd_hotkey_cb cb) {
    __block bool ok = false;
    bd_on_main(^{
        gHotkeyCallback = cb;
        if (!gHotkeyRefs) gHotkeyRefs = [NSMutableArray new];
        if (!gHotkeyHandler) {
            EventTypeSpec spec = {kEventClassKeyboard, kEventHotKeyPressed};
            InstallApplicationEventHandler(&bd_hotkey_handler, 1, &spec, NULL, &gHotkeyHandler);
        }
        EventHotKeyRef ref = NULL;
        EventHotKeyID hotkey = {'BDHK', (UInt32)id};
        if (RegisterEventHotKey(key_code, carbon_modifiers, hotkey, GetApplicationEventTarget(), 0, &ref) == noErr) {
            [gHotkeyRefs addObject:[NSValue valueWithPointer:ref]];
            ok = true;
        }
    });
    return ok;
}

void bd_hotkeys_clear(void) {
    bd_on_main(^{
        for (NSValue *value in gHotkeyRefs) UnregisterEventHotKey(value.pointerValue);
        [gHotkeyRefs removeAllObjects];
    });
}

// MARK: - OSD --------------------------------------------------------------------

@interface BDBarView : NSView
@property(nonatomic) float value;
@end

@implementation BDBarView
- (void)drawRect:(NSRect)dirtyRect {
    NSRect bounds = self.bounds;
    CGFloat radius = bounds.size.height / 2;
    [[NSColor.labelColor colorWithAlphaComponent:0.18] setFill];
    [[NSBezierPath bezierPathWithRoundedRect:bounds xRadius:radius yRadius:radius] fill];
    NSRect fill = bounds;
    fill.size.width = MAX(bounds.size.height, bounds.size.width * MAX(0, MIN(1, self.value)));
    if (self.value <= 0.001) return;
    [NSColor.labelColor setFill];
    [[NSBezierPath bezierPathWithRoundedRect:fill xRadius:radius yRadius:radius] fill];
}
@end

static NSPanel *gOSD;
static NSImageView *gOSDIcon;
static BDBarView *gOSDBar;
static NSTextField *gOSDLabel;
static NSInteger gOSDToken;

void bd_osd_show(uint32_t display, int kind, float value) {
    dispatch_async(dispatch_get_main_queue(), ^{
        NSScreen *target = NSScreen.mainScreen;
        for (NSScreen *screen in NSScreen.screens) {
            if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == display) target = screen;
        }
        const CGFloat width = 300, height = 56;
        if (!gOSD) {
            gOSD = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, width, height)
                                              styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
            gOSD.level = NSScreenSaverWindowLevel;
            gOSD.opaque = NO;
            gOSD.backgroundColor = NSColor.clearColor;
            gOSD.ignoresMouseEvents = YES;
            gOSD.hasShadow = YES;
            gOSD.releasedWhenClosed = NO;
            gOSD.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                      NSWindowCollectionBehaviorStationary |
                                      NSWindowCollectionBehaviorFullScreenAuxiliary |
                                      NSWindowCollectionBehaviorIgnoresCycle;
            NSVisualEffectView *effect = [[NSVisualEffectView alloc] initWithFrame:NSMakeRect(0, 0, width, height)];
            effect.material = NSVisualEffectMaterialHUDWindow;
            effect.blendingMode = NSVisualEffectBlendingModeBehindWindow;
            effect.state = NSVisualEffectStateActive;
            effect.wantsLayer = YES;
            effect.layer.cornerRadius = height / 2;
            effect.layer.masksToBounds = YES;
            gOSDIcon = [[NSImageView alloc] initWithFrame:NSMakeRect(18, 16, 24, 24)];
            gOSDIcon.contentTintColor = NSColor.labelColor;
            gOSDIcon.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:18
                                                                                           weight:NSFontWeightSemibold];
            gOSDBar = [[BDBarView alloc] initWithFrame:NSMakeRect(54, 24, 186, 8)];
            gOSDLabel = [NSTextField labelWithString:@""];
            gOSDLabel.frame = NSMakeRect(246, 18, 40, 20);
            gOSDLabel.alignment = NSTextAlignmentRight;
            gOSDLabel.font = [NSFont monospacedDigitSystemFontOfSize:13 weight:NSFontWeightMedium];
            gOSDLabel.textColor = NSColor.secondaryLabelColor;
            [effect addSubview:gOSDIcon];
            [effect addSubview:gOSDBar];
            [effect addSubview:gOSDLabel];
            gOSD.contentView = effect;
        }
        NSString *symbol = @"sun.max.fill";
        if (kind == 1) symbol = value <= 0.001 ? @"speaker.fill" : @"speaker.wave.2.fill";
        if (kind == 2) symbol = @"speaker.slash.fill";
        if (kind == 3) symbol = @"circle.lefthalf.filled";
        gOSDIcon.image = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil];
        gOSDBar.value = kind == 2 ? 0 : value;
        [gOSDBar setNeedsDisplay:YES];
        gOSDLabel.stringValue = kind == 2 ? @"" : [NSString stringWithFormat:@"%d", (int)lroundf(value * 100)];

        NSRect visible = target.visibleFrame;
        [gOSD setFrameOrigin:NSMakePoint(NSMidX(visible) - width / 2, visible.origin.y + 96)];
        gOSD.alphaValue = 1;
        [gOSD orderFrontRegardless];

        NSInteger token = ++gOSDToken;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(1.3 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            if (token != gOSDToken) return;
            [NSAnimationContext
                runAnimationGroup:^(NSAnimationContext *context) {
                    context.duration = 0.35;
                    gOSD.animator.alphaValue = 0;
                }
                completionHandler:^{
                    if (token == gOSDToken) [gOSD orderOut:nil];
                }];
        });
    });
}

// MARK: - Login item ---------------------------------------------------------------

bool bd_login_item_enabled(void) {
    return SMAppService.mainAppService.status == SMAppServiceStatusEnabled;
}

bool bd_login_item_set(bool enabled) {
    NSError *error = nil;
    BOOL ok = enabled ? [SMAppService.mainAppService registerAndReturnError:&error]
                      : [SMAppService.mainAppService unregisterAndReturnError:&error];
    if (!ok) NSLog(@"BettererDisplay: login item change failed: %@", error);
    return ok;
}

// MARK: - Picture in Picture ---------------------------------------------------------

@interface BDPiP : NSObject <SCStreamOutput, SCStreamDelegate, NSWindowDelegate>
@property(strong) NSWindow *window;
@property(strong) SCStream *stream;
@property(strong) CALayer *videoLayer;
@property(strong) dispatch_queue_t queue;
@end

static NSMutableArray<BDPiP *> *gPiPs;

@implementation BDPiP
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeScreen) return;
    CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, false);
    if (attachments && CFArrayGetCount(attachments) > 0) {
        NSDictionary *info = (__bridge NSDictionary *)CFArrayGetValueAtIndex(attachments, 0);
        NSNumber *status = info[SCStreamFrameInfoStatus];
        if (status && status.integerValue != SCFrameStatusComplete) return;
    }
    CVImageBufferRef pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer);
    if (!pixelBuffer) return;
    IOSurfaceRef surface = CVPixelBufferGetIOSurface(pixelBuffer);
    if (!surface) return;
    id surfaceObject = (__bridge id)surface;
    CALayer *layer = self.videoLayer;
    dispatch_async(dispatch_get_main_queue(), ^{
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        layer.contents = surfaceObject;
        [CATransaction commit];
    });
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    dispatch_async(dispatch_get_main_queue(), ^{
        [self.window close];
    });
}

- (void)windowWillClose:(NSNotification *)notification {
    [self.stream stopCaptureWithCompletionHandler:nil];
    self.stream = nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        [gPiPs removeObject:self];
    });
}
@end

static void bd_pip_permission_alert(void) {
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Screen Recording permission needed";
    alert.informativeText = @"Picture in Picture streams a display into a window, which macOS treats as screen "
                            @"recording. Allow BettererDisplay in System Settings → Privacy & Security → Screen & "
                            @"System Audio Recording, then try again.";
    [alert addButtonWithTitle:@"Open System Settings"];
    [alert addButtonWithTitle:@"Cancel"];
    [NSApp activateIgnoringOtherApps:YES];
    if ([alert runModal] == NSAlertFirstButtonReturn) {
        [NSWorkspace.sharedWorkspace
            openURL:[NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"]];
    }
}

void bd_pip_open(uint32_t display) {
    [SCShareableContent getShareableContentWithCompletionHandler:^(SCShareableContent *content, NSError *error) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!content) {
                bd_pip_permission_alert();
                return;
            }
            SCDisplay *target = nil;
            for (SCDisplay *d in content.displays) {
                if (d.displayID == display) target = d;
            }
            if (!target) return;
            SCRunningApplication *me = nil;
            for (SCRunningApplication *app in content.applications) {
                if (app.processID == getpid()) me = app;
            }
            SCContentFilter *filter =
                me ? [[SCContentFilter alloc] initWithDisplay:target excludingApplications:@[ me ] exceptingWindows:@[]]
                   : [[SCContentFilter alloc] initWithDisplay:target excludingWindows:@[]];

            size_t pixelWidth = (size_t)target.width * 2, pixelHeight = (size_t)target.height * 2;
            CGDisplayModeRef mode = CGDisplayCopyDisplayMode(display);
            if (mode) {
                pixelWidth = CGDisplayModeGetPixelWidth(mode);
                pixelHeight = CGDisplayModeGetPixelHeight(mode);
                CGDisplayModeRelease(mode);
            }
            while (pixelWidth > 3840) {
                pixelWidth /= 2;
                pixelHeight /= 2;
            }

            SCStreamConfiguration *config = [SCStreamConfiguration new];
            config.width = pixelWidth;
            config.height = pixelHeight;
            config.minimumFrameInterval = CMTimeMake(1, 60);
            config.pixelFormat = kCVPixelFormatType_32BGRA;
            config.showsCursor = YES;
            config.queueDepth = 5;

            BDPiP *pip = [BDPiP new];
            CGFloat aspect = (CGFloat)target.height / MAX(1, (CGFloat)target.width);
            pip.window = [[NSWindow alloc]
                initWithContentRect:NSMakeRect(0, 0, 560, 560 * aspect)
                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable |
                                    NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskFullSizeContentView
                            backing:NSBackingStoreBuffered
                              defer:NO];
            char name[128] = "Display";
            bd_display_name(display, name, sizeof(name));
            pip.window.title = [NSString stringWithFormat:@"%s — Picture in Picture", name];
            pip.window.titlebarAppearsTransparent = YES;
            pip.window.level = NSFloatingWindowLevel;
            pip.window.contentAspectRatio = NSMakeSize(target.width, target.height);
            pip.window.releasedWhenClosed = NO;
            pip.window.delegate = pip;
            pip.window.collectionBehavior =
                NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;

            NSView *view = pip.window.contentView;
            view.wantsLayer = YES;
            view.layer.backgroundColor = NSColor.blackColor.CGColor;
            pip.videoLayer = [CALayer layer];
            pip.videoLayer.frame = view.bounds;
            pip.videoLayer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
            pip.videoLayer.contentsGravity = kCAGravityResizeAspect;
            [view.layer addSublayer:pip.videoLayer];

            pip.queue = dispatch_queue_create("bettererdisplay.pip", DISPATCH_QUEUE_SERIAL);
            pip.stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:pip];
            NSError *addError = nil;
            if (![pip.stream addStreamOutput:pip
                                        type:SCStreamOutputTypeScreen
                          sampleHandlerQueue:pip.queue
                                       error:&addError]) {
                NSLog(@"BettererDisplay: PiP output failed: %@", addError);
                return;
            }
            [pip.stream startCaptureWithCompletionHandler:^(NSError *startError) {
                if (startError) {
                    NSLog(@"BettererDisplay: PiP capture failed: %@", startError);
                    dispatch_async(dispatch_get_main_queue(), ^{
                        [pip.window close];
                        bd_pip_permission_alert();
                    });
                }
            }];
            if (!gPiPs) gPiPs = [NSMutableArray new];
            [gPiPs addObject:pip];
            [pip.window center];
            [pip.window makeKeyAndOrderFront:nil];
            [NSApp activateIgnoringOtherApps:YES];
        });
    }];
}

// MARK: - Window chrome ----------------------------------------------------------

void bd_window_apply_glass(void *ns_view, double corner_radius) {
    bd_on_main(^{
        NSView *view = (__bridge NSView *)ns_view;
        NSWindow *window = view.window;
        if (!window) return;
        NSView *content = window.contentView;
        for (NSView *subview in [content.subviews copy]) {
            if ([subview.identifier isEqualToString:@"bd.glass"]) [subview removeFromSuperview];
        }

        NSView *glass = nil;
        Class glassClass = NSClassFromString(@"NSGlassEffectView");
        if (glassClass) {
            glass = [[glassClass alloc] initWithFrame:content.bounds];
            if ([glass respondsToSelector:@selector(setCornerRadius:)]) {
                [glass setValue:@(corner_radius) forKey:@"cornerRadius"];
            }
        } else {
            NSVisualEffectView *effect = [[NSVisualEffectView alloc] initWithFrame:content.bounds];
            effect.material = NSVisualEffectMaterialPopover;
            effect.blendingMode = NSVisualEffectBlendingModeBehindWindow;
            effect.state = NSVisualEffectStateActive;
            effect.wantsLayer = YES;
            effect.layer.cornerRadius = corner_radius;
            effect.layer.masksToBounds = YES;
            glass = effect;
        }
        glass.identifier = @"bd.glass";
        glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [content addSubview:glass positioned:NSWindowBelow relativeTo:nil];

        if (corner_radius > 0) {
            for (NSView *v in @[ content, view ]) {
                v.wantsLayer = YES;
                v.layer.cornerRadius = corner_radius;
                v.layer.cornerCurve = kCACornerCurveContinuous;
                v.layer.masksToBounds = YES;
            }
            window.hasShadow = YES;
            [window invalidateShadow];
        }
    });
}

static id gOutsideClickMonitor;

void bd_outside_click_monitor_start(bd_click_cb cb) {
    bd_on_main(^{
        if (gOutsideClickMonitor) [NSEvent removeMonitor:gOutsideClickMonitor];
        gOutsideClickMonitor = [NSEvent
            addGlobalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown |
                                                  NSEventMaskOtherMouseDown
                                          handler:^(NSEvent *event) {
                                            cb();
                                          }];
    });
}

void bd_outside_click_monitor_stop(void) {
    bd_on_main(^{
        if (gOutsideClickMonitor) {
            [NSEvent removeMonitor:gOutsideClickMonitor];
            gOutsideClickMonitor = nil;
        }
    });
}

// MARK: - Color profiles ----------------------------------------------------------

static bool bd_collect_profile(CFDictionaryRef info, void *ctx) {
    NSDictionary *profile = (__bridge NSDictionary *)info;
    if (![profile[(__bridge NSString *)kColorSyncProfileClass] isEqual:@"mntr"]) return true;
    NSURL *url = profile[(__bridge NSString *)kColorSyncProfileURL];
    NSString *name = profile[(__bridge NSString *)kColorSyncProfileDescription];
    if (!url.path || name.length == 0) return true;
    [(__bridge NSMutableArray *)ctx addObject:@[ name, url.path ]];
    return true;
}

int bd_color_profiles(BDColorProfile *out, int max) {
    NSMutableArray<NSArray<NSString *> *> *found = [NSMutableArray array];
    ColorSyncIterateInstalledProfiles(bd_collect_profile, NULL, (__bridge void *)found, NULL);
    [found sortUsingComparator:^NSComparisonResult(NSArray *a, NSArray *b) {
        return [a[0] localizedStandardCompare:b[0]];
    }];
    NSMutableSet<NSString *> *seen = [NSMutableSet set];
    int count = 0;
    for (NSArray<NSString *> *entry in found) {
        if (count >= max) break;
        if ([seen containsObject:entry[1]]) continue;
        [seen addObject:entry[1]];
        strlcpy(out[count].name, entry[0].UTF8String, sizeof(out[count].name));
        strlcpy(out[count].path, entry[1].UTF8String, sizeof(out[count].path));
        count++;
    }
    return count;
}

bool bd_display_profile(uint32_t display, char *path, int max) {
    CFUUIDRef uuid = CGDisplayCreateUUIDFromDisplayID(display);
    if (!uuid) return false;
    NSDictionary *info = CFBridgingRelease(ColorSyncDeviceCopyDeviceInfo(kColorSyncDisplayDeviceClass, uuid));
    CFRelease(uuid);
    NSString *key = (__bridge NSString *)kColorSyncDeviceDefaultProfileID;
    NSDictionary *factory = info[(__bridge NSString *)kColorSyncFactoryProfiles];
    id profileID = factory[key] ?: key;
    NSURL *url = nil;
    NSDictionary *custom = info[(__bridge NSString *)kColorSyncCustomProfiles];
    id customURL = custom[profileID];
    if ([customURL isKindOfClass:NSURL.class]) url = customURL;
    if (!url) {
        NSDictionary *entry = factory[profileID];
        if ([entry isKindOfClass:NSDictionary.class]) url = entry[(__bridge NSString *)kColorSyncDeviceProfileURL];
    }
    if (![url isKindOfClass:NSURL.class] || !url.path) return false;
    strlcpy(path, url.path.UTF8String, max);
    return true;
}

bool bd_profile_name(const char *path, char *buf, int max) {
    NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    ColorSyncProfileRef profile = ColorSyncProfileCreateWithURL((__bridge CFURLRef)url, NULL);
    if (!profile) return false;
    NSString *name = CFBridgingRelease(ColorSyncProfileCopyDescriptionString(profile));
    CFRelease(profile);
    if (name.length == 0) return false;
    strlcpy(buf, name.UTF8String, max);
    return true;
}

bool bd_set_display_profile(uint32_t display, const char *path) {
    CFUUIDRef uuid = CGDisplayCreateUUIDFromDisplayID(display);
    if (!uuid) return false;
    NSDictionary *info = CFBridgingRelease(ColorSyncDeviceCopyDeviceInfo(kColorSyncDisplayDeviceClass, uuid));
    NSString *key = (__bridge NSString *)kColorSyncDeviceDefaultProfileID;
    id profileID = info[(__bridge NSString *)kColorSyncFactoryProfiles][key] ?: key;
    NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    NSDictionary *profiles = @{
        profileID : url,
        (__bridge NSString *)kColorSyncProfileUserScope : (__bridge NSString *)kCFPreferencesCurrentUser,
    };
    bool ok = ColorSyncDeviceSetCustomProfiles(kColorSyncDisplayDeviceClass, uuid, (__bridge CFDictionaryRef)profiles);
    CFRelease(uuid);
    return ok;
}
