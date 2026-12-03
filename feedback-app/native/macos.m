// In-process OS bridge. Capture/encoding never run on the drawing/render path.
#include "macos.h"
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static char *json(id value) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:value options:0 error:NULL];
    return data ? strndup(data.bytes, data.length) : strdup("null");
}
void pulse_free(void *ptr) { free(ptr); }
int pulse_screen_permission(int request) {
    if (CGPreflightScreenCaptureAccess())
        return 1;
    return request ? CGRequestScreenCaptureAccess() : 0;
}
static NSArray *windows(void) {
    return CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
}
static NSDictionary *window_info(uint32_t ident, uint32_t pid) {
    for (NSDictionary *w in windows())
        if ([w[(id)kCGWindowNumber] unsignedIntValue] == ident &&
            [w[(id)kCGWindowOwnerPID] unsignedIntValue] == pid && pid != (uint32_t)getpid() &&
            [w[(id)kCGWindowLayer] intValue] == 0)
            return w;
    return nil;
}
int pulse_validate(int mode, uint32_t ident, uint32_t pid) {
    if (mode == 1)
        return window_info(ident, pid) != nil;
    uint32_t count = 0;
    CGDirectDisplayID displays[32];
    if (mode != 2 || CGGetActiveDisplayList(32, displays, &count) != kCGErrorSuccess)
        return 0;
    for (uint32_t i = 0; i < count; i++)
        if (displays[i] == ident)
            return 1;
    return 0;
}
char *pulse_targets(void) {
    @autoreleasepool {
        NSMutableArray *result = [NSMutableArray array];
        uint32_t count = 0;
        CGDirectDisplayID displays[32];
        if (CGGetActiveDisplayList(32, displays, &count) == kCGErrorSuccess)
            for (uint32_t i = 0; i < count; i++) {
                [result addObject:@{
                    @"mode" : @"full_screen",
                    @"title" : [NSString stringWithFormat:@"Screen %u · %zu × %zu", i + 1,
                                                          CGDisplayPixelsWide(displays[i]),
                                                          CGDisplayPixelsHigh(displays[i])],
                    @"display" : [NSString stringWithFormat:@"macos:%u", displays[i]],
                    @"native" : @{@"kind" : @"macos_display", @"display_id" : @(displays[i])}
                }];
            }
        for (NSDictionary *w in windows()) {
            uint32_t pid = [w[(id)kCGWindowOwnerPID] unsignedIntValue];
            NSString *title = w[(id)kCGWindowName];
            if (!title.length || pid == (uint32_t)getpid() || [w[(id)kCGWindowLayer] intValue] != 0)
                continue;
            [result addObject:@{
                @"mode" : @"selected_window",
                @"title" : title,
                @"pid" : @(pid),
                @"native" : @{@"kind" : @"macos_window", @"window_id" : w[(id)kCGWindowNumber]}
            }];
        }
        return json(result);
    }
}
static double display_scale_id(CGDirectDisplayID display) {
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(display);
    double scale = 1.0;
    if (mode) {
        size_t logical_w = CGDisplayModeGetWidth(mode);
        size_t pixel_w = CGDisplayModeGetPixelWidth(mode);
        if (logical_w > 0 && pixel_w > 0)
            scale = (double)pixel_w / (double)logical_w;
        CGDisplayModeRelease(mode);
    }
    return scale > 0 ? scale : 1.0;
}
static double scale_at(CGPoint point) {
    CGDirectDisplayID display;
    uint32_t count;
    if (CGGetDisplaysWithPoint(point, 1, &display, &count) == kCGErrorSuccess && count)
        return display_scale_id(display);
    return display_scale_id(CGMainDisplayID());
}
double pulse_display_scale(double x, double y) { return scale_at(CGPointMake(x, y)); }
void pulse_cursor(double *x, double *y) {
    CGEventRef e = CGEventCreate(NULL);
    CGPoint p = e ? CGEventGetLocation(e) : CGPointZero;
    if (e)
        CFRelease(e);
    *x = p.x;
    *y = p.y;
}
static uint8_t *rgba_pixels(CGImageRef image, size_t width, size_t height) {
    uint8_t *pixels = calloc(width * height, 4);
    CGColorSpaceRef colors = CGColorSpaceCreateDeviceRGB();
    CGContextRef context =
        pixels ? CGBitmapContextCreate(pixels, width, height, 8, width * 4, colors,
                                       kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big)
               : NULL;
    CGColorSpaceRelease(colors);
    if (!context) {
        free(pixels);
        return NULL;
    }
    CGContextDrawImage(context, CGRectMake(0, 0, width, height), image);
    CGContextRelease(context);
    return pixels;
}
size_t pulse_frame_size(void) { return sizeof(PulseFrame); }
int pulse_fixture_pixels(PulseFrame *out) {
    memset(out, 0, sizeof(*out));
    const uint8_t pattern[] = {255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255};
    CFDataRef data = CFDataCreate(NULL, pattern, sizeof(pattern));
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
    CGColorSpaceRef colors = CGColorSpaceCreateDeviceRGB();
    CGImageRef image = CGImageCreate(2, 2, 8, 32, 8, colors,
                                     kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big,
                                     provider, NULL, false, kCGRenderingIntentDefault);
    if (image) {
        out->pixels = rgba_pixels(image, 2, 2);
        CGImageRelease(image);
    }
    CGColorSpaceRelease(colors);
    CGDataProviderRelease(provider);
    CFRelease(data);
    out->width = 2;
    out->height = 2;
    out->scale = 1;
    return out->pixels != NULL;
}
int pulse_capture(int mode, uint32_t ident, uint32_t pid, size_t max, PulseFrame *out) {
    @autoreleasepool {
        memset(out, 0, sizeof(*out));
        if (!CGPreflightScreenCaptureAccess()) {
            snprintf(out->error, 512,
                     "Allow Pulse screen recording in System Settings, then retry Start review.");
            return 0;
        }
        if (!pulse_validate(mode, ident, pid)) {
            snprintf(out->error, 512,
                     "Selected source is closed, minimized or unavailable. Choose it again. No "
                     "desktop fallback was used.");
            return 0;
        }
        dispatch_semaphore_t listed = dispatch_semaphore_create(0);
        __block SCShareableContent *content = nil;
        __block NSError *listingError = nil;
        [SCShareableContent
            getShareableContentExcludingDesktopWindows:YES
                                   onScreenWindowsOnly:YES
                                     completionHandler:^(SCShareableContent *c, NSError *e) {
                                       content = c;
                                       listingError = e;
                                       dispatch_semaphore_signal(listed);
                                     }];
        if (dispatch_semaphore_wait(listed, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) !=
            0) {
            snprintf(out->error, 512, "Screen source lookup timed out.");
            return 0;
        }
        if (!content) {
            snprintf(out->error, 512, "Screen source lookup failed: %s",
                     listingError.localizedDescription.UTF8String ?: "timed out");
            return 0;
        }
        SCContentFilter *filter = nil;
        CGRect bounds = CGRectZero;
        CGRect sourceRect = CGRectZero;
        BOOL useSourceRect = NO;
        if (mode == 1) {
            for (SCWindow *w in content.windows)
                if (w.windowID == ident && (uint32_t)w.owningApplication.processID == pid) {
                    SCDisplay *bestDisplay = nil;
                    CGRect bestVisible = CGRectZero;
                    double bestArea = 0.0;
                    for (SCDisplay *d in content.displays) {
                        CGRect inter = CGRectIntersection(w.frame, d.frame);
                        if (!CGRectIsNull(inter) && !CGRectIsEmpty(inter)) {
                            double area = inter.size.width * inter.size.height;
                            if (area > bestArea) {
                                bestArea = area;
                                bestDisplay = d;
                                bestVisible = inter;
                            }
                        }
                    }
                    if (bestDisplay) {
                        // Display-including filter captures only this window (no desktop/dock/other apps)
                        // and avoids DesktopIndependentWindow's shadow padding offset on macOS 15+/26.
                        filter = [[SCContentFilter alloc] initWithDisplay:bestDisplay
                                                         includingWindows:@[ w ]];
                        filter.includeMenuBar = NO;
                        bounds = bestVisible;
                        sourceRect = CGRectMake(bestVisible.origin.x - bestDisplay.frame.origin.x,
                                                bestVisible.origin.y - bestDisplay.frame.origin.y,
                                                bestVisible.size.width, bestVisible.size.height);
                        useSourceRect = YES;
                    } else {
                        filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:w];
                        bounds = w.frame;
                    }
                    break;
                }
        } else if (mode == 2) {
            for (SCDisplay *d in content.displays)
                if (d.displayID == ident) {
                    NSMutableArray *excluded = [NSMutableArray array];
                    for (SCRunningApplication *app in content.applications)
                        if (app.processID == getpid())
                            [excluded addObject:app];
                    filter = [[SCContentFilter alloc] initWithDisplay:d
                                                excludingApplications:excluded
                                                     exceptingWindows:@[]];
                    bounds = d.frame;
                    break;
                }
        }
        if (!filter) {
            snprintf(out->error, 512,
                     "Selected source is no longer available. No desktop fallback was used.");
            return 0;
        }
        double scale = filter.pointPixelScale > 0
                           ? (double)filter.pointPixelScale
                           : scale_at(CGPointMake(CGRectGetMidX(bounds), CGRectGetMidY(bounds)));
        size_t width = (size_t)llround(bounds.size.width * scale),
               height = (size_t)llround(bounds.size.height * scale);
        if (!width || !height || width > 16384 || height > 16384 || width > max / 4 / height) {
            snprintf(out->error, 512, "Selected source exceeds capture memory budget.");
            return 0;
        }
        SCStreamConfiguration *config = [SCStreamConfiguration new];
        config.width = width;
        config.height = height;
        config.showsCursor = NO;
        config.ignoreShadowsSingleWindow = YES;
        config.ignoreShadowsDisplay = YES;
        config.scalesToFit = YES;
        config.captureResolution = SCCaptureResolutionBest;
        if (useSourceRect)
            config.sourceRect = sourceRect;
        config.pixelFormat = kCVPixelFormatType_32BGRA;
        dispatch_semaphore_t captured = dispatch_semaphore_create(0);
        // ARC owns late callback results, including after a timeout; no borrowed caller storage.
        __block id heldImage = nil;
        __block NSError *captureError = nil;
        __block uint64_t acquired = 0;
        [SCScreenshotManager captureImageWithFilter:filter
                                      configuration:config
                                  completionHandler:^(CGImageRef next, NSError *error) {
                                    if (next)
                                        heldImage = CFBridgingRelease(CGImageRetain(next));
                                    acquired = (uint64_t)(NSDate.date.timeIntervalSince1970 * 1000);
                                    captureError = error;
                                    dispatch_semaphore_signal(captured);
                                  }];
        if (dispatch_semaphore_wait(captured, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) !=
            0) {
            snprintf(out->error, 512, "Screen capture timed out. Try again.");
            return 0;
        }
        CGImageRef image = (__bridge CGImageRef)heldImage;
        if (!image) {
            snprintf(out->error, 512, "Capture failed: %s",
                     captureError.localizedDescription.UTF8String ?: "no pixels");
            return 0;
        }
        if (!pulse_validate(mode, ident, pid)) {
            snprintf(out->error, 512, "Selected source disappeared during capture.");
            return 0;
        }
        size_t actual_w = CGImageGetWidth(image);
        size_t actual_h = CGImageGetHeight(image);
        if (actual_w > 0 && actual_h > 0 && actual_w <= 16384 && actual_h <= 16384 &&
            actual_w <= max / 4 / actual_h) {
            width = actual_w;
            height = actual_h;
        }
        out->pixels = rgba_pixels(image, width, height);
        if (!out->pixels) {
            snprintf(out->error, 512, "Could not allocate screenshot.");
            return 0;
        }
        out->width = (uint32_t)width;
        out->height = (uint32_t)height;
        out->x = bounds.origin.x;
        out->y = bounds.origin.y;
        out->scale = scale;
        out->at_ms = acquired;
        pulse_cursor(&out->cursor_x, &out->cursor_y);
        return 1;
    }
}
void pulse_work_area(double *rect) {
    @autoreleasepool {
        NSScreen *s = NSScreen.screens.firstObject;
        NSRect f = s.visibleFrame;
        double top = NSMaxY(s.frame);
        rect[0] = NSMinX(f);
        rect[1] = top - NSMaxY(f);
        rect[2] = NSMaxX(f);
        rect[3] = top - NSMinY(f);
    }
}
int pulse_reduce_motion(void) {
    return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}
static uint32_t previousApp;
void pulse_restore_target(uint32_t pid) {
    if (!pid)
        pid = previousApp;
    if (pid)
        [[NSRunningApplication runningApplicationWithProcessIdentifier:pid] activateWithOptions:0];
}
static __weak NSWindow *dock;
static NSArray<NSValue *> *regions;
static NSTimer *hitTimer;
void pulse_dock_regions(const double *rects, size_t count) {
    if (!NSThread.isMainThread)
        return;
    if (!dock)
        for (NSWindow *w in NSApp.windows)
            if ([w.title isEqualToString:@"Pulse — agent notes"]) {
                dock = w;
                break;
            }
    NSMutableArray *next = [NSMutableArray array];
    for (size_t i = 0; i < count; i++)
        [next addObject:[NSValue valueWithRect:NSMakeRect(rects[i * 4], rects[i * 4 + 1],
                                                          rects[i * 4 + 2] - rects[i * 4],
                                                          rects[i * 4 + 3] - rects[i * 4 + 1])]];
    if (![next isEqualToArray:regions])
        regions = next;
    if (!hitTimer) {
        hitTimer = [NSTimer
            timerWithTimeInterval:1.0 / 120
                          repeats:YES
                            block:^(NSTimer *timer) {
                              (void)timer;
                              NSWindow *w = dock;
                              if (!w || !w.visible)
                                  return;
                              if (NSEvent.pressedMouseButtons && !w.ignoresMouseEvents)
                                  return;
                              NSPoint point = [w convertPointFromScreen:NSEvent.mouseLocation];
                              point.y = w.contentView.bounds.size.height - point.y;
                              BOOL inside = NO;
                              for (NSValue *rect in regions)
                                  if (NSPointInRect(point, rect.rectValue)) {
                                      inside = YES;
                                      break;
                                  }
                              w.ignoresMouseEvents = !inside;
                            }];
        [NSRunLoop.mainRunLoop addTimer:hitTimer forMode:NSRunLoopCommonModes];
    }
}
void pulse_configure_windows(void) {
    if (!NSThread.isMainThread)
        return;
    for (NSWindow *w in NSApp.windows)
        if ([w.title isEqualToString:@"Pulse — agent notes"] ||
            [w.title isEqualToString:@"Pulse — hold to draw"] ||
            [w.title isEqualToString:@"Pulse — screenshot viewer"]) {
            w.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                   NSWindowCollectionBehaviorFullScreenAuxiliary;
            w.hasShadow = NO;
        }
}
static void (*on_hotkey)(int);
static OSStatus hotkey_event(EventHandlerCallRef handler, EventRef event, void *data) {
    (void)handler;
    (void)data;
    EventHotKeyID ident = {0};
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof(ident),
                          NULL, &ident) != noErr)
        return eventNotHandledErr;
    if (on_hotkey) {
        BOOL down = GetEventKind(event) == kEventHotKeyPressed;
        if (ident.id == 2 && down) {
            pid_t pid = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
            if (pid != getpid())
                previousApp = (uint32_t)pid;
        }
        if (ident.id == 1 && down)
            on_hotkey(1);
        if (ident.id == 2)
            on_hotkey(down ? 2 : 3);
    }
    return noErr;
}
int pulse_hotkeys(void (*callback)(int), uint32_t draw_key, uint32_t draw_mods) {
    on_hotkey = callback;
    EventTypeSpec events[] = {{kEventClassKeyboard, kEventHotKeyPressed},
                              {kEventClassKeyboard, kEventHotKeyReleased}};
    if (InstallApplicationEventHandler(hotkey_event, 2, events, NULL, NULL) != noErr)
        return 0;
    EventHotKeyRef shot = NULL, draw = NULL;
    OSStatus a = RegisterEventHotKey(kVK_Space, controlKey | shiftKey, (EventHotKeyID){'Plse', 1},
                                     GetApplicationEventTarget(), 0, &shot);
    OSStatus b = RegisterEventHotKey(draw_key, draw_mods, (EventHotKeyID){'Plse', 2},
                                     GetApplicationEventTarget(), 0, &draw);
    return (a == noErr ? 1 : 0) | (b == noErr ? 2 : 0);
}
@interface PulseMenu : NSObject
@property NSInteger choice;
- (void)pick:(NSMenuItem *)item;
@end
@implementation PulseMenu
- (void)pick:(NSMenuItem *)item {
    self.choice = item.tag;
}
@end
int pulse_dock_menu(int automatic) {
    if (!NSThread.isMainThread)
        return 0;
    PulseMenu *target = [PulseMenu new];
    NSMenu *menu = [NSMenu new];
    NSArray *labels = @[
        @"Capture screenshot", @"Open session workspace", @"End review",
        @"Review target and AI connection…", @"Remember relevant views while speaking"
    ];
    int tags[] = {1, 2, 3, 13, 12};
    for (NSUInteger i = 0; i < labels.count; i++) {
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:labels[i]
                                                      action:@selector(pick:)
                                               keyEquivalent:@""];
        item.target = target;
        item.tag = tags[i];
        if (item.tag == 12)
            item.state = automatic ? NSControlStateValueOn : NSControlStateValueOff;
        [menu addItem:item];
    }
    [menu popUpMenuPositioningItem:nil atLocation:NSEvent.mouseLocation inView:nil];
    return (int)target.choice;
}
char *pulse_permissions(int request_microphone) {
    AVAuthorizationStatus state =
        [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    if (request_microphone && state == AVAuthorizationStatusNotDetermined)
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                 completionHandler:^(BOOL granted) {
                                   (void)granted;
                                 }];
    return json(@{
        @"screen" : @(CGPreflightScreenCaptureAccess()),
        @"microphone" : @(state),
        @"accessibility" : @"not implemented",
        @"hotkeys" : @"Carbon registration; no event monitoring requested"
    });
}
int pulse_request_microphone(void (*callback)(int)) {
    AVAuthorizationStatus state =
        [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    if (state == AVAuthorizationStatusNotDetermined)
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                 completionHandler:^(BOOL granted) {
                                   if (callback)
                                       callback(granted ? 1 : 0);
                                 }];
    return (int)state;
}
