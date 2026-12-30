#import "lw_macos_bridge.h"

#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <Carbon/Carbon.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreImage/CoreImage.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreText/CoreText.h>
#import <ImageIO/ImageIO.h>
#import <QuartzCore/QuartzCore.h>

#include <dlfcn.h>
#include <malloc/malloc.h>
#include <math.h>
#include <objc/message.h>
#include <stdatomic.h>
#include <string.h>

static LwActionCallback g_action_cb = NULL;
static void *g_action_ctx = NULL;
static BOOL g_engine_initialized = NO;
static atomic_bool g_focus_dirty = false;

static void lw_wake_pump(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        NSEvent *ev = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                         location:NSZeroPoint
                                    modifierFlags:0
                                        timestamp:0
                                     windowNumber:0
                                          context:nil
                                          subtype:0
                                            data1:0
                                            data2:0];
        if (ev) {
            [NSApp postEvent:ev atStart:NO];
        }
    });
}

static Class lw_ensure_webkit_class(const char *cls_name) {
    static BOOL loaded = NO;
    if (!loaded) {
        dlopen("/System/Library/Frameworks/WebKit.framework/WebKit", RTLD_LAZY | RTLD_GLOBAL);
        loaded = YES;
    }
    return objc_getClass(cls_name);
}

enum {
    LW_ACT_OPEN_STUDIO = 1,
    LW_ACT_TOGGLE_PAUSE = 2,
    LW_ACT_NEXT = 3,
    LW_ACT_PREV = 4,
    LW_ACT_TOGGLE_MUTE = 5,
    LW_ACT_TOGGLE_RADIAL = 6,
    LW_ACT_LOCK_STANDBY = 7,
    LW_ACT_RESTORE = 8,
    LW_ACT_QUIT = 9,
};

static void lw_emit_action(int32_t act, const char *arg) {
    if (g_action_cb) {
        g_action_cb(g_action_ctx, act, arg ? arg : "");
    }
}

static NSColor *lw_rgb(uint32_t hex, CGFloat alpha) {
    CGFloat r = ((hex >> 16) & 0xFF) / 255.0;
    CGFloat g = ((hex >> 8) & 0xFF) / 255.0;
    CGFloat b = (hex & 0xFF) / 255.0;
    return [NSColor colorWithSRGBRed:r green:g blue:b alpha:alpha];
}

static NSRect lw_cg_to_appkit_rect(CGRect cg_rect) {
    CGRect main_b = CGDisplayBounds(CGMainDisplayID());
    CGFloat primary_h = main_b.size.height;
    return NSMakeRect(
        cg_rect.origin.x,
        primary_h - (cg_rect.origin.y + cg_rect.size.height),
        cg_rect.size.width,
        cg_rect.size.height
    );
}

static CGRect lw_display_bounds_cg(uint32_t display_id) {
    CGDirectDisplayID ids[32];
    uint32_t count = 0;
    if (CGGetActiveDisplayList(32, ids, &count) == kCGErrorSuccess) {
        for (uint32_t i = 0; i < count; i++) {
            if (ids[i] == display_id) {
                return CGDisplayBounds(display_id);
            }
        }
    }
    return CGDisplayBounds(CGMainDisplayID());
}

// ============================================================================
// 1. Wallpaper Window per Display
// ============================================================================

@interface LwWallpaperSlot : NSObject
@property (nonatomic, assign) uint32_t displayId;
@property (nonatomic, strong) NSWindow *window;
@property (nonatomic, strong) NSView *hostView;
@property (nonatomic, strong) CALayer *mediaLayer;
@property (nonatomic, strong) AVPlayer *player;
@property (nonatomic, strong) id endObserver;
@property (nonatomic, strong) AVPlayerLayer *playerLayer;
@property (nonatomic, strong) NSView *webView;
@property (nonatomic, strong) NSTimer *gifTimer;
@property (nonatomic, strong) NSMutableArray *gifFrames;
@property (nonatomic, strong) NSMutableArray<NSNumber *> *gifDelays;
@property (nonatomic, assign) NSUInteger gifIndex;
@property (nonatomic, copy) NSString *currentKind;
@property (nonatomic, copy) NSString *currentPath;
@property (nonatomic, copy) NSString *currentFit;
@property (nonatomic, assign) uint16_t currentRotation;
@property (nonatomic, assign) float cropX, cropY, cropW, cropH;
@property (nonatomic, assign) BOOL paused;
@property (nonatomic, assign) BOOL muted;
@property (nonatomic, assign) int32_t volume;
@property (nonatomic, assign) float speed;
@property (nonatomic, assign) int32_t b, c, s, h, sh;
- (void)teardownMedia;
@end

@implementation LwWallpaperSlot

- (void)dealloc {
    [self teardownMedia];
}

- (void)teardownMedia {
    if (self.gifTimer) {
        [self.gifTimer invalidate];
        self.gifTimer = nil;
    }
    self.gifFrames = nil;
    self.gifDelays = nil;
    self.gifIndex = 0;

    if (self.endObserver) {
        [[NSNotificationCenter defaultCenter] removeObserver:self.endObserver];
        self.endObserver = nil;
    }
    if (self.player) {
        [self.player pause];
        [self.player replaceCurrentItemWithPlayerItem:nil];
        self.player = nil;
    }
    if (self.playerLayer) {
        [self.playerLayer removeFromSuperlayer];
        self.playerLayer = nil;
    }
    if (self.mediaLayer) {
        [self.mediaLayer removeFromSuperlayer];
        self.mediaLayer = nil;
    }
    if (self.webView) {
        SEL stopSel = NSSelectorFromString(@"stopLoading");
        if ([self.webView respondsToSelector:stopSel]) {
            ((void (*)(id, SEL))objc_msgSend)(self.webView, stopSel);
        }
        [self.webView removeFromSuperview];
        self.webView = nil;
    }
}

- (void)destroyWindow {
    if (self.window) {
        self.window.releasedWhenClosed = NO;
        [self.window orderOut:nil];
        [self.window close];
        self.window.contentView = nil;
        self.hostView = nil;
        self.window = nil;
    }
}

- (void)ensureWindow {
    CGRect cg_b = lw_display_bounds_cg(self.displayId);
    NSRect frame = lw_cg_to_appkit_rect(cg_b);
    if (!self.window) {
        self.window = [[NSWindow alloc] initWithContentRect:frame
                                                  styleMask:NSWindowStyleMaskBorderless
                                                    backing:NSBackingStoreBuffered
                                                      defer:NO];
        self.window.level = (NSWindowLevel)(CGWindowLevelForKey(kCGDesktopWindowLevelKey) + 1);
        self.window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                         NSWindowCollectionBehaviorStationary |
                                         NSWindowCollectionBehaviorIgnoresCycle;
        self.window.ignoresMouseEvents = YES;
        self.window.hasShadow = NO;
        self.window.opaque = YES;
        self.window.canHide = NO;
        self.window.backgroundColor = [NSColor blackColor];

        NSView *view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, frame.size.width, frame.size.height)];
        view.wantsLayer = YES;
        view.layerContentsRedrawPolicy = NSViewLayerContentsRedrawNever;
        view.layer.backgroundColor = [[NSColor blackColor] CGColor];
        view.layer.masksToBounds = YES;
        self.window.contentView = view;
        self.hostView = view;
    } else if (!NSEqualRects(self.window.frame, frame)) {
        [self.window setFrame:frame display:YES];
        self.hostView.frame = NSMakeRect(0, 0, frame.size.width, frame.size.height);
    }
    [self.window orderFrontRegardless];
}

- (void)applyLayerTransform:(CALayer *)layer naturalSize:(CGSize)nat {
    if (!layer || !self.hostView) return;
    CGRect bounds = self.hostView.bounds;
    CGFloat bw = bounds.size.width;
    CGFloat bh = bounds.size.height;

    [CATransaction begin];
    [CATransaction setDisableActions:YES];

    if ([self.currentFit isEqualToString:@"center"] && nat.width > 0 && nat.height > 0) {
        layer.bounds = CGRectMake(0, 0, nat.width, nat.height);
        layer.position = CGPointMake(bw * 0.5, bh * 0.5);
    } else {
        layer.bounds = CGRectMake(0, 0, bw, bh);
        layer.position = CGPointMake(bw * 0.5, bh * 0.5);
    }

    if (self.cropW > 0.001f && self.cropH > 0.001f &&
        (self.cropW < 0.999f || self.cropH < 0.999f || self.cropX > 0.001f || self.cropY > 0.001f)) {
        layer.contentsRect = CGRectMake(self.cropX, self.cropY, self.cropW, self.cropH);
    } else {
        layer.contentsRect = CGRectMake(0, 0, 1, 1);
    }

    if ([layer isKindOfClass:[AVPlayerLayer class]]) {
        AVPlayerLayer *pl = (AVPlayerLayer *)layer;
        if ([self.currentFit isEqualToString:@"fit"]) {
            pl.videoGravity = AVLayerVideoGravityResizeAspect;
        } else if ([self.currentFit isEqualToString:@"stretch"]) {
            pl.videoGravity = AVLayerVideoGravityResize;
        } else if ([self.currentFit isEqualToString:@"center"]) {
            pl.videoGravity = AVLayerVideoGravityResizeAspect;
        } else {
            pl.videoGravity = AVLayerVideoGravityResizeAspectFill;
        }
    } else {
        if ([self.currentFit isEqualToString:@"fit"]) {
            layer.contentsGravity = kCAGravityResizeAspect;
        } else if ([self.currentFit isEqualToString:@"stretch"]) {
            layer.contentsGravity = kCAGravityResize;
        } else if ([self.currentFit isEqualToString:@"center"]) {
            layer.contentsGravity = kCAGravityCenter;
        } else {
            layer.contentsGravity = kCAGravityResizeAspectFill;
        }
    }

    if (self.currentRotation != 0) {
        CGFloat rad = -(CGFloat)self.currentRotation * (M_PI / 180.0);
        CATransform3D rot = CATransform3DMakeRotation(rad, 0, 0, 1);
        if (self.currentRotation == 90 || self.currentRotation == 270) {
            CGFloat scale = fmax(bw / fmax(bh, 1.0), bh / fmax(bw, 1.0));
            if ([self.currentFit isEqualToString:@"fill"]) {
                rot = CATransform3DScale(rot, scale, scale, 1.0);
            }
        }
        layer.transform = rot;
    } else {
        layer.transform = CATransform3DIdentity;
    }

    [CATransaction commit];
}

- (NSArray<CIFilter *> *)buildCoreImageFilters {
    if (self.b == 0 && self.c == 0 && self.s == 0 && self.h == 0 && self.sh == 0) {
        return nil;
    }
    NSMutableArray<CIFilter *> *filters = [NSMutableArray array];
    if (self.b != 0 || self.c != 0 || self.s != 0) {
        CIFilter *cc = [CIFilter filterWithName:@"CIColorControls"];
        if (cc) {
            [cc setDefaults];
            [cc setValue:@((double)self.b / 100.0 * 0.5) forKey:kCIInputBrightnessKey];
            [cc setValue:@(1.0 + (double)self.c / 100.0 * 0.8) forKey:kCIInputContrastKey];
            [cc setValue:@(1.0 + (double)self.s / 100.0) forKey:kCIInputSaturationKey];
            [filters addObject:cc];
        }
    }
    if (self.h != 0) {
        CIFilter *ha = [CIFilter filterWithName:@"CIHueAdjust"];
        if (ha) {
            [ha setDefaults];
            [ha setValue:@((double)self.h / 100.0 * M_PI) forKey:kCIInputAngleKey];
            [filters addObject:ha];
        }
    }
    if (self.sh > 0) {
        CIFilter *shf = [CIFilter filterWithName:@"CISharpenLuminance"];
        if (shf) {
            [shf setDefaults];
            [shf setValue:@((double)self.sh / 100.0 * 1.6) forKey:kCIInputSharpnessKey];
            [filters addObject:shf];
        }
    }
    return filters.count > 0 ? filters : nil;
}

- (void)applyVisualGradingToVideoItem:(AVPlayerItem *)item asset:(AVAsset *)asset {
    if (!item || !asset) return;
    if (self.b == 0 && self.c == 0 && self.s == 0 && self.h == 0 && self.sh == 0) {
        item.videoComposition = nil;
        return;
    }
    double b_val = (double)self.b / 100.0 * 0.5;
    double c_val = 1.0 + (double)self.c / 100.0 * 0.8;
    double s_val = 1.0 + (double)self.s / 100.0;
    double h_val = (double)self.h / 100.0 * M_PI;
    double sh_val = (double)self.sh / 100.0 * 1.6;
    BOOL need_cc = (self.b != 0 || self.c != 0 || self.s != 0);
    BOOL need_hue = (self.h != 0);
    BOOL need_sh = (self.sh > 0);

    void (^applier)(AVAsynchronousCIImageFilteringRequest *) = ^(AVAsynchronousCIImageFilteringRequest *request) {
        CIImage *img = request.sourceImage;
        if (need_cc) {
            CIFilter *f = [CIFilter filterWithName:@"CIColorControls"];
            [f setValue:img forKey:kCIInputImageKey];
            [f setValue:@(b_val) forKey:kCIInputBrightnessKey];
            [f setValue:@(c_val) forKey:kCIInputContrastKey];
            [f setValue:@(s_val) forKey:kCIInputSaturationKey];
            if (f.outputImage) img = f.outputImage;
        }
        if (need_hue) {
            CIFilter *f = [CIFilter filterWithName:@"CIHueAdjust"];
            [f setValue:img forKey:kCIInputImageKey];
            [f setValue:@(h_val) forKey:kCIInputAngleKey];
            if (f.outputImage) img = f.outputImage;
        }
        if (need_sh) {
            CIFilter *f = [CIFilter filterWithName:@"CISharpenLuminance"];
            [f setValue:img forKey:kCIInputImageKey];
            [f setValue:@(sh_val) forKey:kCIInputSharpnessKey];
            if (f.outputImage) img = f.outputImage;
        }
        [request finishWithImage:img context:nil];
    };

    if ([AVVideoComposition respondsToSelector:@selector(videoCompositionWithAsset:applyingCIFiltersWithHandler:completionHandler:)]) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
        __weak AVPlayerItem *weak_item = item;
        [AVVideoComposition videoCompositionWithAsset:asset
                       applyingCIFiltersWithHandler:applier
                                  completionHandler:^(AVVideoComposition * _Nullable comp, NSError * _Nullable err) {
            if (comp) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    weak_item.videoComposition = comp;
                });
            }
        }];
#pragma clang diagnostic pop
    }
}

- (void)scheduleGifTick {
    if (self.gifTimer) {
        [self.gifTimer invalidate];
        self.gifTimer = nil;
    }
    if (self.paused || !self.gifFrames || self.gifFrames.count <= 1) return;
    double delay = 0.1;
    if (self.gifIndex < self.gifDelays.count) {
        delay = [self.gifDelays[self.gifIndex] doubleValue];
    }
    float spd = self.speed > 0.05f ? self.speed : 1.0f;
    delay = fmax(0.015, delay / spd);
    __weak typeof(self) weakSelf = self;
    self.gifTimer = [NSTimer scheduledTimerWithTimeInterval:delay repeats:NO block:^(NSTimer * _Nonnull timer) {
        typeof(self) strongSelf = weakSelf;
        if (!strongSelf || strongSelf.paused || strongSelf.gifFrames.count == 0) return;
        strongSelf.gifIndex = (strongSelf.gifIndex + 1) % strongSelf.gifFrames.count;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        strongSelf.mediaLayer.contents = strongSelf.gifFrames[strongSelf.gifIndex];
        [CATransaction commit];
        [strongSelf scheduleGifTick];
    }];
}

- (void)applyConfig:(const LwOutputConfig *)cfg {
    NSString *kind = cfg->kind ? [NSString stringWithUTF8String:cfg->kind] : @"none";
    NSString *path = cfg->path ? [NSString stringWithUTF8String:cfg->path] : @"";
    NSString *fit = cfg->fit ? [NSString stringWithUTF8String:cfg->fit] : @"fill";

    if ([kind isEqualToString:@"none"] || path.length == 0) {
        [self teardownMedia];
        [self destroyWindow];
        self.currentKind = @"none";
        self.currentPath = @"";
        return;
    }

    [self ensureWindow];

    BOOL source_changed = ![kind isEqualToString:self.currentKind] || ![path isEqualToString:self.currentPath];
    BOOL visual_changed = (self.b != cfg->brightness || self.c != cfg->contrast ||
                           self.s != cfg->saturation || self.h != cfg->hue || self.sh != cfg->sharpness);

    self.currentKind = kind;
    self.currentPath = path;
    self.currentFit = fit;
    self.currentRotation = cfg->rotation;
    self.cropX = cfg->crop_x;
    self.cropY = cfg->crop_y;
    self.cropW = cfg->crop_w;
    self.cropH = cfg->crop_h;
    self.paused = cfg->paused ? YES : NO;
    self.muted = cfg->muted ? YES : NO;
    self.volume = cfg->volume;
    self.speed = cfg->speed > 0.05f ? cfg->speed : 1.0f;
    self.b = cfg->brightness;
    self.c = cfg->contrast;
    self.s = cfg->saturation;
    self.h = cfg->hue;
    self.sh = cfg->sharpness;

    if (source_changed) {
        [self teardownMedia];
        if (cfg->transition_ms > 0) {
            CATransition *tr = [CATransition animation];
            tr.type = kCATransitionFade;
            tr.duration = (double)cfg->transition_ms / 1000.0;
            [self.hostView.layer addAnimation:tr forKey:@"lwTransition"];
        }

        if ([kind isEqualToString:@"video"]) {
            NSURL *url = [NSURL fileURLWithPath:path];
            AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:nil];
            AVPlayerItem *item = [AVPlayerItem playerItemWithAsset:asset];
            item.preferredForwardBufferDuration = 0.5;
            item.canUseNetworkResourcesForLiveStreamingWhilePaused = NO;
            // Cap decode resolution to the target display pixel size (max 2560x1440) to keep VideoToolbox IOSurface footprint lean
            CGSize hostSz = self.hostView.bounds.size;
            CGFloat sc = self.window.backingScaleFactor > 0 ? self.window.backingScaleFactor : 1.0;
            CGFloat maxW = fmin(2560.0, fmax(1280.0, hostSz.width * sc));
            CGFloat maxH = fmin(1440.0, fmax(720.0, hostSz.height * sc));
            item.preferredMaximumResolution = CGSizeMake(maxW, maxH);

            AVPlayer *player = [AVPlayer playerWithPlayerItem:item];
            player.actionAtItemEnd = AVPlayerActionAtItemEndNone;
            player.automaticallyWaitsToMinimizeStalling = NO;
            player.preventsDisplaySleepDuringVideoPlayback = NO;

            AVPlayerLayer *pl = [AVPlayerLayer playerLayerWithPlayer:player];
            pl.frame = self.hostView.bounds;
            [self.hostView.layer addSublayer:pl];
            self.player = player;
            self.playerLayer = pl;

            __weak typeof(self) weakSelf = self;
            self.endObserver = [[NSNotificationCenter defaultCenter]
                addObserverForName:AVPlayerItemDidPlayToEndTimeNotification
                            object:item
                             queue:[NSOperationQueue mainQueue]
                        usingBlock:^(NSNotification * _Nonnull note) {
                typeof(self) strongSelf = weakSelf;
                if (!strongSelf || !strongSelf.player) return;
                [strongSelf.player seekToTime:kCMTimeZero
                              toleranceBefore:kCMTimeZero
                               toleranceAfter:kCMTimeZero
                            completionHandler:^(BOOL finished) {
                    if (finished && strongSelf.player && !strongSelf.paused) {
                        strongSelf.player.rate = strongSelf.speed;
                    }
                }];
            }];

            [self applyVisualGradingToVideoItem:item asset:asset];
            [self applyLayerTransform:pl naturalSize:CGSizeZero];
            player.muted = self.muted;
            player.volume = (float)self.volume / 100.0f;
            player.rate = self.paused ? 0.0f : self.speed;
        } else if ([kind isEqualToString:@"image"]) {
            NSURL *url = [NSURL fileURLWithPath:path];
            CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
            if (src) {
                NSDictionary *opts = @{
                    (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
                    (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
                    (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @7680
                };
                CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
                if (!img) img = CGImageSourceCreateImageAtIndex(src, 0, NULL);
                CFRelease(src);
                if (img) {
                    CALayer *layer = [CALayer layer];
                    layer.contents = (__bridge id)img;
                    CGSize nat = CGSizeMake(CGImageGetWidth(img), CGImageGetHeight(img));
                    CGImageRelease(img);
                    [self.hostView.layer addSublayer:layer];
                    self.mediaLayer = layer;
                    layer.filters = [self buildCoreImageFilters];
                    [self applyLayerTransform:layer naturalSize:nat];
                }
            }
        } else if ([kind isEqualToString:@"gif"]) {
            NSURL *url = [NSURL fileURLWithPath:path];
            CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
            if (src) {
                size_t count = CGImageSourceGetCount(src);
                if (count > 240) count = 240;
                self.gifFrames = [NSMutableArray arrayWithCapacity:count];
                self.gifDelays = [NSMutableArray arrayWithCapacity:count];
                CGSize nat = CGSizeZero;
                for (size_t i = 0; i < count; i++) {
                    CGImageRef fr = CGImageSourceCreateImageAtIndex(src, i, NULL);
                    if (!fr) continue;
                    if (nat.width == 0) nat = CGSizeMake(CGImageGetWidth(fr), CGImageGetHeight(fr));
                    [self.gifFrames addObject:(__bridge_transfer id)fr];
                    NSDictionary *fp = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, i, NULL));
                    NSDictionary *gif = fp[(__bridge NSString *)kCGImagePropertyGIFDictionary];
                    double d = [gif[(__bridge NSString *)kCGImagePropertyGIFUnclampedDelayTime] doubleValue];
                    if (d <= 0.005) d = [gif[(__bridge NSString *)kCGImagePropertyGIFDelayTime] doubleValue];
                    if (d <= 0.005) d = 0.1;
                    [self.gifDelays addObject:@(d)];
                }
                CFRelease(src);
                if (self.gifFrames.count > 0) {
                    CALayer *layer = [CALayer layer];
                    layer.contents = self.gifFrames[0];
                    [self.hostView.layer addSublayer:layer];
                    self.mediaLayer = layer;
                    layer.filters = [self buildCoreImageFilters];
                    [self applyLayerTransform:layer naturalSize:nat];
                    [self scheduleGifTick];
                }
            }
        } else if ([kind isEqualToString:@"web"]) {
            Class cfgCls = lw_ensure_webkit_class("WKWebViewConfiguration");
            Class wvCls = lw_ensure_webkit_class("WKWebView");
            if (cfgCls && wvCls) {
                id wcfg = [[cfgCls alloc] init];
                SEL setMediaSel = NSSelectorFromString(@"setMediaTypesRequiringUserActionForPlayback:");
                if ([wcfg respondsToSelector:setMediaSel]) {
                    ((void (*)(id, SEL, NSUInteger))objc_msgSend)(wcfg, setMediaSel, 0);
                }
                if (cfg->web_inject_js && cfg->web_inject_js[0] != '\0') {
                    Class usCls = lw_ensure_webkit_class("WKUserScript");
                    SEL initScriptSel = NSSelectorFromString(@"initWithSource:injectionTime:forMainFrameOnly:");
                    if (usCls) {
                        NSString *js = [NSString stringWithUTF8String:cfg->web_inject_js];
                        id script = ((id (*)(id, SEL, id, NSInteger, BOOL))objc_msgSend)([usCls alloc], initScriptSel, js, 0, NO);
                        id ucc = [wcfg valueForKey:@"userContentController"];
                        SEL addSel = NSSelectorFromString(@"addUserScript:");
                        if (ucc && script && [ucc respondsToSelector:addSel]) {
                            ((void (*)(id, SEL, id))objc_msgSend)(ucc, addSel, script);
                        }
                    }
                }
                SEL initWvSel = NSSelectorFromString(@"initWithFrame:configuration:");
                NSView *wv = ((id (*)(id, SEL, CGRect, id))objc_msgSend)([wvCls alloc], initWvSel, self.hostView.bounds, wcfg);
                wv.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
                [wv setValue:@NO forKey:@"drawsBackground"];
                [self.hostView addSubview:wv];
                self.webView = wv;

                if (cfg->web_html && cfg->web_html[0] != '\0') {
                    NSString *html = [NSString stringWithUTF8String:cfg->web_html];
                    SEL loadHtmlSel = NSSelectorFromString(@"loadHTMLString:baseURL:");
                    ((id (*)(id, SEL, id, id))objc_msgSend)(wv, loadHtmlSel, html, [NSURL URLWithString:@"https://litewall.local/"]);
                } else if ([path hasPrefix:@"http://"] || [path hasPrefix:@"https://"]) {
                    NSURL *u = [NSURL URLWithString:path];
                    SEL loadReqSel = NSSelectorFromString(@"loadRequest:");
                    if (u) ((id (*)(id, SEL, id))objc_msgSend)(wv, loadReqSel, [NSURLRequest requestWithURL:u]);
                } else {
                    NSURL *u = [NSURL fileURLWithPath:path];
                    SEL loadFileSel = NSSelectorFromString(@"loadFileURL:allowingReadAccessToURL:");
                    ((id (*)(id, SEL, id, id))objc_msgSend)(wv, loadFileSel, u, [u URLByDeletingLastPathComponent]);
                }
            }
        }
    } else {
        // Incremental state updates
        if (self.player) {
            self.player.muted = self.muted;
            self.player.volume = (float)self.volume / 100.0f;
            self.player.rate = self.paused ? 0.0f : self.speed;
            [self applyLayerTransform:self.playerLayer naturalSize:CGSizeZero];
            if (visual_changed && self.player.currentItem) {
                AVPlayerItem *it = self.player.currentItem;
                if (it.asset) {
                    [self applyVisualGradingToVideoItem:it asset:it.asset];
                }
            }
        }
        if (self.mediaLayer) {
            if (visual_changed) {
                self.mediaLayer.filters = [self buildCoreImageFilters];
            }
            [self applyLayerTransform:self.mediaLayer naturalSize:CGSizeZero];
            if ([kind isEqualToString:@"gif"]) {
                if (self.paused && self.gifTimer) {
                    [self.gifTimer invalidate];
                    self.gifTimer = nil;
                } else if (!self.paused && !self.gifTimer) {
                    [self scheduleGifTick];
                }
            }
        }
        if (self.webView) {
            NSString *js = [NSString stringWithFormat:
                @"document.querySelectorAll('video,audio').forEach(function(m){m.muted=%@;m.volume=%.2f;if(%@){m.pause();}else if(m.paused){try{m.play();}catch(_){}}});",
                self.muted ? @"true" : @"false",
                (double)self.volume / 100.0,
                self.paused ? @"true" : @"false"];
            SEL evalSel = NSSelectorFromString(@"evaluateJavaScript:completionHandler:");
            if ([self.webView respondsToSelector:evalSel]) {
                ((void (*)(id, SEL, id, id))objc_msgSend)(self.webView, evalSel, js, nil);
            }
        }
    }
}

@end

// ============================================================================
// 2. Dynamic Island / Notch View & Window
// ============================================================================

@interface LwIslandView : NSView
@property (nonatomic, copy) NSString *mode;
@property (nonatomic, copy) NSString *surface;
@property (nonatomic, copy) NSString *mascot;
@property (nonatomic, copy) NSString *glowTheme;
@property (nonatomic, assign) BOOL expanded;
@property (nonatomic, assign) BOOL playing;
@property (nonatomic, assign) BOOL clock24h;
@property (nonatomic, assign) BOOL showMedia;
@property (nonatomic, assign) BOOL showClock;
@property (nonatomic, assign) BOOL showBattery;
@property (nonatomic, assign) BOOL reactiveEyes;
@property (nonatomic, copy) NSString *mediaTitle;
@property (nonatomic, copy) NSString *telemetrySummary;
@property (nonatomic, assign) NSInteger opacityPct;
@property (nonatomic, assign) NSPoint mouseWindowPos;
@property (nonatomic, assign) NSTimeInterval animPhase;
@end

@implementation LwIslandView

- (BOOL)isFlipped { return YES; }

- (uint32_t)glowHex {
    if ([self.glowTheme isEqualToString:@"mono"]) return 0xE6E6EA;
    if ([self.glowTheme isEqualToString:@"aurora"]) return 0x6E78FF;
    if ([self.glowTheme isEqualToString:@"cyan"]) return 0x38D9FF;
    if ([self.glowTheme isEqualToString:@"violet"]) return 0xA86BFF;
    if ([self.glowTheme isEqualToString:@"emerald"]) return 0x2CE69B;
    if ([self.glowTheme isEqualToString:@"amber"]) return 0xFFB020;
    if ([self.glowTheme isEqualToString:@"rose"]) return 0xFF55A3;
    return 0x7A8CFF;
}

- (void)drawRect:(NSRect)dirtyRect {
    [super drawRect:dirtyRect];
    NSRect bounds = self.bounds;
    CGFloat pad = 10.0;
    NSRect pill = NSInsetRect(bounds, pad, 6.0);
    CGFloat radius = self.expanded ? 22.0 : fmin(pill.size.height * 0.5, 16.0);

    // Glow
    uint32_t ghex = [self glowHex];
    CGFloat glowAlpha = self.expanded ? 0.34 : 0.18;
    NSBezierPath *glowPath = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(pill, -2.5, -2.5) xRadius:radius + 2 yRadius:radius + 2];
    [lw_rgb(ghex, glowAlpha) setStroke];
    glowPath.lineWidth = 3.0;
    [glowPath stroke];

    // Surface background
    CGFloat baseAlpha = fmax(0.45, fmin(0.96, (double)self.opacityPct / 100.0));
    if ([self.surface isEqualToString:@"clear"]) baseAlpha = 0.55;
    else if ([self.surface isEqualToString:@"obsidian"]) baseAlpha = 0.95;

    NSBezierPath *bgPath = [NSBezierPath bezierPathWithRoundedRect:pill xRadius:radius yRadius:radius];
    [lw_rgb(0x0A0A0C, baseAlpha) setFill];
    [bgPath fill];
    [lw_rgb(0xFFFFFF, 0.18) setStroke];
    bgPath.lineWidth = 1.0;
    [bgPath stroke];

    // Mascot on left
    CGFloat mx = pill.origin.x + 16.0;
    CGFloat my = pill.origin.y + (self.expanded ? 20.0 : pill.size.height * 0.5);
    if (![self.mascot isEqualToString:@"off"]) {
        NSPoint glob = [NSEvent mouseLocation];
        NSRect wf = self.window.frame;
        CGFloat dx = glob.x - (wf.origin.x + wf.size.width * 0.5);
        CGFloat dy = (wf.origin.y + wf.size.height * 0.5) - glob.y;
        CGFloat dist = hypot(dx, dy);
        CGFloat gx = dist > 1.0 ? (dx / dist) * 2.2 : 0.0;
        CGFloat gy = dist > 1.0 ? (dy / dist) * 1.8 : 0.0;
        if (!self.reactiveEyes) { gx = 0; gy = 0; }

        if ([self.mascot isEqualToString:@"pulse"]) {
            CGFloat r = 4.5 + 1.5 * sin(self.animPhase * 3.0);
            NSBezierPath *dot = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(mx - r, my - r, r * 2, r * 2)];
            [lw_rgb(ghex, 0.95) setFill];
            [dot fill];
        } else {
            // Eyes or Cat ears + eyes
            if ([self.mascot isEqualToString:@"cat"]) {
                NSBezierPath *ears = [NSBezierPath bezierPath];
                [ears moveToPoint:NSMakePoint(mx - 6, my - 4)];
                [ears lineToPoint:NSMakePoint(mx - 8, my - 10)];
                [ears lineToPoint:NSMakePoint(mx - 2, my - 6)];
                [ears moveToPoint:NSMakePoint(mx + 2, my - 6)];
                [ears lineToPoint:NSMakePoint(mx + 8, my - 10)];
                [ears lineToPoint:NSMakePoint(mx + 6, my - 4)];
                [lw_rgb(0xFFFFFF, 0.85) setStroke];
                ears.lineWidth = 1.2;
                [ears stroke];
            }
            for (int e = 0; e < 2; e++) {
                CGFloat ex = mx + (e == 0 ? -4.5 : 4.5) + gx;
                CGFloat ey = my + gy;
                NSBezierPath *eye = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(ex - 2.3, ey - 3.0, 4.6, 6.0)];
                [lw_rgb(0xF5F5F7, 0.95) setFill];
                [eye fill];
            }
        }
    }

    // Time string
    NSDateFormatter *df = [[NSDateFormatter alloc] init];
    df.dateFormat = self.clock24h ? @"HH:mm" : @"h:mm a";
    NSString *clockStr = [df stringFromDate:[NSDate date]];

    NSDictionary *titleAttrs = @{
        NSFontAttributeName: [NSFont monospacedDigitSystemFontOfSize:11.5 weight:NSFontWeightSemibold],
        NSForegroundColorAttributeName: lw_rgb(0xF5F5F7, 0.95)
    };
    NSDictionary *subAttrs = @{
        NSFontAttributeName: [NSFont systemFontOfSize:10.5 weight:NSFontWeightMedium],
        NSForegroundColorAttributeName: lw_rgb(0xA6A6AE, 0.92)
    };

    if (!self.expanded) {
        NSString *label = self.showMedia && self.playing && self.mediaTitle.length > 0
            ? [NSString stringWithFormat:@"%@  ·  %@", clockStr, self.mediaTitle]
            : clockStr;
        if ([self.mode isEqualToString:@"orb"]) label = @"";
        if (label.length > 0) {
            [label drawInRect:NSMakeRect(mx + 18, pill.origin.y + (pill.size.height - 15) * 0.5, pill.size.width - 42, 16)
               withAttributes:titleAttrs];
        }
    } else {
        NSString *header = [NSString stringWithFormat:@"Lite Wallpaper  ·  %@", clockStr];
        [header drawInRect:NSMakeRect(mx + 18, pill.origin.y + 12, pill.size.width - 40, 18) withAttributes:titleAttrs];
        NSString *sub = self.mediaTitle.length > 0 ? self.mediaTitle : @"Idle · Ready";
        [sub drawInRect:NSMakeRect(pill.origin.x + 16, pill.origin.y + 34, pill.size.width - 32, 16) withAttributes:subAttrs];
        if (self.telemetrySummary.length > 0) {
            [self.telemetrySummary drawInRect:NSMakeRect(pill.origin.x + 16, pill.origin.y + 52, pill.size.width - 32, 15)
                              withAttributes:subAttrs];
        }

        // Control pills at bottom
        NSArray<NSString *> *labels = @[@"Prev", self.playing ? @"Pause" : @"Play", @"Next", @"Studio", @"Lock"];
        CGFloat btnW = (pill.size.width - 32 - 4 * 6) / 5.0;
        CGFloat by = pill.origin.y + pill.size.height - 32;
        for (NSUInteger i = 0; i < labels.count; i++) {
            NSRect br = NSMakeRect(pill.origin.x + 16 + i * (btnW + 6), by, btnW, 22);
            NSBezierPath *bp = [NSBezierPath bezierPathWithRoundedRect:br xRadius:7 yRadius:7];
            [lw_rgb(0x1E1E22, 0.95) setFill];
            [bp fill];
            [lw_rgb(0xFFFFFF, 0.16) setStroke];
            [bp stroke];
            NSMutableParagraphStyle *ps = [[NSMutableParagraphStyle alloc] init];
            ps.alignment = NSTextAlignmentCenter;
            NSDictionary *ba = @{
                NSFontAttributeName: [NSFont systemFontOfSize:10.5 weight:NSFontWeightSemibold],
                NSForegroundColorAttributeName: lw_rgb(0xF5F5F7, 0.95),
                NSParagraphStyleAttributeName: ps
            };
            [labels[i] drawInRect:NSMakeRect(br.origin.x, br.origin.y + 4, br.size.width, 15) withAttributes:ba];
        }
    }
}

- (void)mouseDown:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    NSRect pill = NSInsetRect(self.bounds, 10.0, 6.0);
    if (self.expanded) {
        CGFloat by = pill.origin.y + pill.size.height - 32;
        if (p.y >= by && p.y <= by + 22) {
            CGFloat btnW = (pill.size.width - 32 - 4 * 6) / 5.0;
            for (NSUInteger i = 0; i < 5; i++) {
                CGFloat bx = pill.origin.x + 16 + i * (btnW + 6);
                if (p.x >= bx && p.x <= bx + btnW) {
                    int32_t acts[5] = {LW_ACT_PREV, LW_ACT_TOGGLE_PAUSE, LW_ACT_NEXT, LW_ACT_OPEN_STUDIO, LW_ACT_LOCK_STANDBY};
                    lw_emit_action(acts[i], "");
                    return;
                }
            }
        }
    }
    self.expanded = !self.expanded;
    [self setNeedsDisplay:YES];
}

@end

// ============================================================================
// 3. Radial App Wheel View & Window
// ============================================================================

@interface LwRadialView : NSView
@property (nonatomic, strong) NSArray<NSDictionary *> *items;
@property (nonatomic, assign) NSInteger hoverIndex;
@property (nonatomic, assign) CGFloat radiusPx;
@end

@implementation LwRadialView

- (BOOL)isFlipped { return YES; }

- (void)updateHover:(NSPoint)p {
    CGFloat cx = self.bounds.size.width * 0.5;
    CGFloat cy = self.bounds.size.height * 0.5;
    CGFloat dx = p.x - cx;
    CGFloat dy = p.y - cy;
    CGFloat dist = hypot(dx, dy);
    if (dist < 34.0 || self.items.count == 0) {
        if (self.hoverIndex != -1) {
            self.hoverIndex = -1;
            [self setNeedsDisplay:YES];
        }
        return;
    }
    CGFloat ang = atan2(dy, dx) + M_PI_2;
    if (ang < 0) ang += M_PI * 2.0;
    NSUInteger n = self.items.count;
    NSInteger idx = (NSInteger)floor((ang / (M_PI * 2.0)) * n) % (NSInteger)n;
    if (idx != self.hoverIndex) {
        self.hoverIndex = idx;
        [self setNeedsDisplay:YES];
    }
}

- (void)mouseMoved:(NSEvent *)event {
    [self updateHover:[self convertPoint:event.locationInWindow fromView:nil]];
}

- (void)mouseDown:(NSEvent *)event {
    [self updateHover:[self convertPoint:event.locationInWindow fromView:nil]];
    if (self.hoverIndex >= 0 && (NSUInteger)self.hoverIndex < self.items.count) {
        NSDictionary *it = self.items[(NSUInteger)self.hoverIndex];
        NSString *kind = it[@"kind"] ?: @"url";
        NSString *target = it[@"target"] ?: @"";
        if ([kind isEqualToString:@"action"]) {
            NSString *act = [target hasPrefix:@"action:"] ? [target substringFromIndex:7] : target;
            if ([act isEqualToString:@"pause"]) lw_emit_action(LW_ACT_TOGGLE_PAUSE, "");
            else if ([act isEqualToString:@"next"]) lw_emit_action(LW_ACT_NEXT, "");
            else if ([act isEqualToString:@"prev"]) lw_emit_action(LW_ACT_PREV, "");
            else if ([act isEqualToString:@"mute"]) lw_emit_action(LW_ACT_TOGGLE_MUTE, "");
            else if ([act isEqualToString:@"studio"] || [act isEqualToString:@"litewall"]) lw_emit_action(LW_ACT_OPEN_STUDIO, "");
            else if ([act isEqualToString:@"lock"]) lw_emit_action(LW_ACT_LOCK_STANDBY, "");
            else if ([act isEqualToString:@"restore"]) lw_emit_action(LW_ACT_RESTORE, "");
            else if ([act isEqualToString:@"thispc"] || [act isEqualToString:@"explorer"]) {
                [[NSWorkspace sharedWorkspace] openURL:[NSURL fileURLWithPath:NSHomeDirectory()]];
            } else if ([act isEqualToString:@"browser"]) {
                [[NSWorkspace sharedWorkspace] openURL:[NSURL URLWithString:@"https://www.google.com"]];
            } else if ([act isEqualToString:@"terminal"]) {
                NSURL *u = [[NSWorkspace sharedWorkspace] URLForApplicationWithBundleIdentifier:@"com.apple.Terminal"];
                if (u) [[NSWorkspace sharedWorkspace] openURL:u];
            } else if ([act isEqualToString:@"settings"]) {
                NSURL *u = [[NSWorkspace sharedWorkspace] URLForApplicationWithBundleIdentifier:@"com.apple.systempreferences"];
                if (u) [[NSWorkspace sharedWorkspace] openURL:u];
            } else if ([act isEqualToString:@"taskmgr"]) {
                NSURL *u = [[NSWorkspace sharedWorkspace] URLForApplicationWithBundleIdentifier:@"com.apple.ActivityMonitor"];
                if (u) [[NSWorkspace sharedWorkspace] openURL:u];
            } else if ([act isEqualToString:@"calc"]) {
                NSURL *u = [[NSWorkspace sharedWorkspace] URLForApplicationWithBundleIdentifier:@"com.apple.calculator"];
                if (u) [[NSWorkspace sharedWorkspace] openURL:u];
            }
        } else if ([target hasPrefix:@"http://"] || [target hasPrefix:@"https://"]) {
            [[NSWorkspace sharedWorkspace] openURL:[NSURL URLWithString:target]];
        } else if (target.length > 0) {
            NSURL *u = [NSURL fileURLWithPath:target];
            if ([[NSFileManager defaultManager] fileExistsAtPath:target]) {
                [[NSWorkspace sharedWorkspace] openURL:u];
            } else {
                NSURL *appUrl = [[NSWorkspace sharedWorkspace] URLForApplicationWithBundleIdentifier:target];
                if (appUrl) [[NSWorkspace sharedWorkspace] openURL:appUrl];
            }
        }
    }
    [self.window orderOut:nil];
}

- (void)drawRect:(NSRect)dirtyRect {
    [super drawRect:dirtyRect];
    CGFloat cx = self.bounds.size.width * 0.5;
    CGFloat cy = self.bounds.size.height * 0.5;
    CGFloat outerR = fmin(cx, cy) - 8.0;
    CGFloat innerR = 36.0;

    NSBezierPath *ring = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(cx - outerR, cy - outerR, outerR * 2, outerR * 2)];
    [lw_rgb(0x0B0B0D, 0.90) setFill];
    [ring fill];
    [lw_rgb(0xFFFFFF, 0.22) setStroke];
    ring.lineWidth = 1.5;
    [ring stroke];

    NSUInteger n = self.items.count;
    if (n > 0) {
        CGFloat step = (M_PI * 2.0) / (CGFloat)n;
        for (NSUInteger i = 0; i < n; i++) {
            CGFloat a0 = -M_PI_2 + step * i;
            CGFloat a1 = a0 + step;
            BOOL sel = ((NSInteger)i == self.hoverIndex);
            if (sel) {
                NSBezierPath *wedge = [NSBezierPath bezierPath];
                [wedge moveToPoint:NSMakePoint(cx + cos(a0) * innerR, cy + sin(a0) * innerR)];
                [wedge appendBezierPathWithArcWithCenter:NSMakePoint(cx, cy) radius:outerR startAngle:a0 * 180.0 / M_PI endAngle:a1 * 180.0 / M_PI clockwise:NO];
                [wedge appendBezierPathWithArcWithCenter:NSMakePoint(cx, cy) radius:innerR startAngle:a1 * 180.0 / M_PI endAngle:a0 * 180.0 / M_PI clockwise:YES];
                [wedge closePath];
                [lw_rgb(0xFFFFFF, 0.16) setFill];
                [wedge fill];
            }
            CGFloat mid = (a0 + a1) * 0.5;
            CGFloat lr = (innerR + outerR) * 0.54;
            CGFloat lx = cx + cos(mid) * lr;
            CGFloat ly = cy + sin(mid) * lr;
            NSString *lbl = self.items[i][@"label"] ?: @"Item";
            NSMutableParagraphStyle *ps = [[NSMutableParagraphStyle alloc] init];
            ps.alignment = NSTextAlignmentCenter;
            NSDictionary *attrs = @{
                NSFontAttributeName: [NSFont systemFontOfSize:11.5 weight:sel ? NSFontWeightBold : NSFontWeightMedium],
                NSForegroundColorAttributeName: lw_rgb(sel ? 0xFFFFFF : 0xCCCCCC, 0.96),
                NSParagraphStyleAttributeName: ps
            };
            [lbl drawInRect:NSMakeRect(lx - 48, ly - 8, 96, 18) withAttributes:attrs];
        }
    }

    NSBezierPath *hub = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(cx - innerR, cy - innerR, innerR * 2, innerR * 2)];
    [lw_rgb(0x141418, 0.96) setFill];
    [hub fill];
    [lw_rgb(0xFFFFFF, 0.25) setStroke];
    [hub stroke];

    NSMutableParagraphStyle *ps = [[NSMutableParagraphStyle alloc] init];
    ps.alignment = NSTextAlignmentCenter;
    [@"WHEEL" drawInRect:NSMakeRect(cx - 28, cy - 7, 56, 14) withAttributes:@{
        NSFontAttributeName: [NSFont systemFontOfSize:9.5 weight:NSFontWeightBold],
        NSForegroundColorAttributeName: lw_rgb(0xEAEAEF, 0.9),
        NSParagraphStyleAttributeName: ps
    }];
}

@end

// ============================================================================
// 4. Desktop Widgets & Standby Lock Overlay
// ============================================================================

@interface LwWidgetView : NSView
@property (nonatomic, copy) NSString *slug;
@property (nonatomic, copy) NSString *surface;
@property (nonatomic, copy) NSString *param;
@property (nonatomic, assign) uint32_t accentRgb;
@property (nonatomic, assign) NSInteger opacityPct;
@property (nonatomic, assign) LwTelemetry telemetry;
@property (nonatomic, copy) NSString *mediaTitle;
@property (nonatomic, assign) BOOL playing;
@property (nonatomic, assign) BOOL locked;
@property (nonatomic, assign) NSPoint dragStart;
@end

@implementation LwWidgetView

- (BOOL)isFlipped { return YES; }

- (void)mouseDown:(NSEvent *)event {
    if (!self.locked) {
        self.dragStart = event.locationInWindow;
    }
}

- (void)mouseDragged:(NSEvent *)event {
    if (self.locked) return;
    NSRect f = self.window.frame;
    NSPoint cur = event.locationInWindow;
    f.origin.x += (cur.x - self.dragStart.x);
    f.origin.y += (cur.y - self.dragStart.y);
    [self.window setFrameOrigin:f.origin];
}

- (void)drawRect:(NSRect)dirtyRect {
    [super drawRect:dirtyRect];
    NSRect b = NSInsetRect(self.bounds, 4, 4);
    NSBezierPath *card = [NSBezierPath bezierPathWithRoundedRect:b xRadius:16 yRadius:16];
    CGFloat alpha = [self.surface isEqualToString:@"clear"] ? 0.20 : fmax(0.45, (double)self.opacityPct / 100.0);
    [lw_rgb(0x0B0B0E, alpha) setFill];
    [card fill];
    [lw_rgb(0xFFFFFF, [self.surface isEqualToString:@"clear"] ? 0.10 : 0.20) setStroke];
    card.lineWidth = 1.0;
    [card stroke];

    NSDate *now = [NSDate date];
    NSDateFormatter *tf = [[NSDateFormatter alloc] init];
    tf.dateFormat = [self.param isEqualToString:@"12h"] ? @"h:mm" : @"HH:mm";
    NSString *timeStr = [tf stringFromDate:now];

    NSDateFormatter *df = [[NSDateFormatter alloc] init];
    df.dateFormat = @"EEEE, MMM d";
    NSString *dateStr = [df stringFromDate:now];

    NSDictionary *subAttrs = @{
        NSFontAttributeName: [NSFont systemFontOfSize:11.0 weight:NSFontWeightMedium],
        NSForegroundColorAttributeName: lw_rgb(0xB4B4BC, 0.90)
    };
    NSDictionary *accAttrs = @{
        NSFontAttributeName: [NSFont monospacedDigitSystemFontOfSize:12.0 weight:NSFontWeightSemibold],
        NSForegroundColorAttributeName: lw_rgb(self.accentRgb ? self.accentRgb : 0xF5F5F7, 0.96)
    };

    if ([self.slug containsString:@"clock"] || [self.slug containsString:@"calendar"] || [self.slug containsString:@"day"]) {
        NSFont *bigFont = [self.slug isEqualToString:@"mond_clock"]
            ? [NSFont fontWithName:@"NewYork-Bold" size:32.0] ?: [NSFont systemFontOfSize:32.0 weight:NSFontWeightBold]
            : [NSFont monospacedDigitSystemFontOfSize:30.0 weight:NSFontWeightBold];
        [timeStr drawInRect:NSMakeRect(b.origin.x + 14, b.origin.y + 10, b.size.width - 28, 38) withAttributes:@{
            NSFontAttributeName: bigFont,
            NSForegroundColorAttributeName: lw_rgb(self.accentRgb ? self.accentRgb : 0xF5F5F7, 0.98)
        }];
        [dateStr drawInRect:NSMakeRect(b.origin.x + 14, b.origin.y + 52, b.size.width - 28, 18) withAttributes:subAttrs];
    } else if ([self.slug containsString:@"media"] || [self.slug containsString:@"vinyl"] || [self.slug containsString:@"lyrics"] || [self.slug containsString:@"audio"]) {
        [@"NOW PLAYING" drawInRect:NSMakeRect(b.origin.x + 14, b.origin.y + 12, b.size.width - 28, 16) withAttributes:accAttrs];
        NSString *t = self.mediaTitle.length > 0 ? self.mediaTitle : @"Ambient Wallpaper Audio";
        [t drawInRect:NSMakeRect(b.origin.x + 14, b.origin.y + 32, b.size.width - 28, 20) withAttributes:subAttrs];
    } else {
        double ramPct = self.telemetry.total_ram_bytes > 0
            ? ((double)self.telemetry.used_ram_bytes * 100.0 / (double)self.telemetry.total_ram_bytes)
            : 0.0;
        NSString *title = [[self.slug stringByReplacingOccurrencesOfString:@"_" withString:@" "] uppercaseString];
        [title drawInRect:NSMakeRect(b.origin.x + 14, b.origin.y + 12, b.size.width - 28, 16) withAttributes:accAttrs];
        NSString *stats = [NSString stringWithFormat:@"CPU %.0f%%  ·  RAM %.0f%%  ·  GPU %.0f%%",
                           self.telemetry.cpu_pct, ramPct, self.telemetry.gpu_pct];
        [stats drawInRect:NSMakeRect(b.origin.x + 14, b.origin.y + 36, b.size.width - 28, 18) withAttributes:subAttrs];
    }
}

@end

@interface LwStandbyView : NSView
@property (nonatomic, copy) NSString *clockStyle;
@property (nonatomic, assign) BOOL clock24h;
@property (nonatomic, copy) NSString *mediaTitle;
@property (nonatomic, assign) BOOL lockOsOnWake;
@property (nonatomic, strong) NSImage *posterImage;
@end

@implementation LwStandbyView

- (BOOL)isFlipped { return YES; }

- (void)drawRect:(NSRect)dirtyRect {
    [super drawRect:dirtyRect];
    [lw_rgb(0x050506, 0.96) setFill];
    NSRectFill(self.bounds);
    if (self.posterImage) {
        [self.posterImage drawInRect:self.bounds fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:0.30];
    }

    NSDate *now = [NSDate date];
    NSDateFormatter *tf = [[NSDateFormatter alloc] init];
    tf.dateFormat = self.clock24h ? @"HH:mm" : @"h:mm a";
    NSDateFormatter *df = [[NSDateFormatter alloc] init];
    df.dateFormat = @"EEEE, MMMM d";

    NSFont *clockFont = [self.clockStyle isEqualToString:@"mono"]
        ? [NSFont monospacedDigitSystemFontOfSize:92.0 weight:NSFontWeightBold]
        : [NSFont systemFontOfSize:92.0 weight:NSFontWeightThin];
    NSMutableParagraphStyle *ps = [[NSMutableParagraphStyle alloc] init];
    ps.alignment = NSTextAlignmentCenter;

    CGFloat cy = self.bounds.size.height * 0.34;
    [[tf stringFromDate:now] drawInRect:NSMakeRect(0, cy, self.bounds.size.width, 110) withAttributes:@{
        NSFontAttributeName: clockFont,
        NSForegroundColorAttributeName: lw_rgb(0xF5F5F7, 0.96),
        NSParagraphStyleAttributeName: ps
    }];
    [[df stringFromDate:now] drawInRect:NSMakeRect(0, cy + 114, self.bounds.size.width, 28) withAttributes:@{
        NSFontAttributeName: [NSFont systemFontOfSize:20.0 weight:NSFontWeightMedium],
        NSForegroundColorAttributeName: lw_rgb(0xB4B4BC, 0.90),
        NSParagraphStyleAttributeName: ps
    }];
    if (self.mediaTitle.length > 0) {
        [self.mediaTitle drawInRect:NSMakeRect(0, cy + 162, self.bounds.size.width, 22) withAttributes:@{
            NSFontAttributeName: [NSFont systemFontOfSize:14.0 weight:NSFontWeightRegular],
            NSForegroundColorAttributeName: lw_rgb(0x888890, 0.90),
            NSParagraphStyleAttributeName: ps
        }];
    }
    [@"Click anywhere or press Esc to wake" drawInRect:NSMakeRect(0, self.bounds.size.height - 64, self.bounds.size.width, 20) withAttributes:@{
        NSFontAttributeName: [NSFont systemFontOfSize:12.0 weight:NSFontWeightMedium],
        NSForegroundColorAttributeName: lw_rgb(0x72727A, 0.85),
        NSParagraphStyleAttributeName: ps
    }];
}

- (void)mouseDown:(NSEvent *)event {
    [self.window orderOut:nil];
    if (self.lockOsOnWake) {
        lw_macos_lock_screen_now();
    }
}

- (void)keyDown:(NSEvent *)event {
    [self.window orderOut:nil];
    if (self.lockOsOnWake) {
        lw_macos_lock_screen_now();
    }
}

- (BOOL)acceptsFirstResponder { return YES; }

@end

// ============================================================================
// 5. Status Bar & Engine Controller Singleton
// ============================================================================

@interface LwEngineManager : NSObject
@property (nonatomic, strong) NSMutableDictionary<NSNumber *, LwWallpaperSlot *> *slots;
@property (nonatomic, strong) NSStatusItem *statusItem;
@property (nonatomic, strong) NSMenuItem *statusTitleItem;
@property (nonatomic, strong) NSMenuItem *pauseItem;
@property (nonatomic, strong) NSMenuItem *muteItem;
@property (nonatomic, strong) NSWindow *islandWindow;
@property (nonatomic, strong) LwIslandView *islandView;
@property (nonatomic, strong) NSWindow *radialWindow;
@property (nonatomic, strong) LwRadialView *radialView;
@property (nonatomic, strong) NSMutableArray<NSWindow *> *widgetWindows;
@property (nonatomic, copy) NSString *lastWidgetsJson;
@property (nonatomic, copy) NSString *lastWidgetMinute;
@property (nonatomic, strong) NSWindow *standbyWindow;
@property (nonatomic, strong) LwStandbyView *standbyView;
@property (nonatomic, strong) NSTimer *overlayTimer;
@end

@implementation LwEngineManager
+ (instancetype)shared {
    static LwEngineManager *inst = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        inst = [[LwEngineManager alloc] init];
        inst.slots = [NSMutableDictionary dictionary];
        inst.widgetWindows = [NSMutableArray array];
    });
    return inst;
}

- (void)onMenuAction:(id)sender {
    NSMenuItem *item = (NSMenuItem *)sender;
    lw_emit_action((int32_t)item.tag, "");
}
@end

static NSImage *lw_make_status_icon(void) {
    NSImage *img = [NSImage imageWithSize:NSMakeSize(16, 16) flipped:NO drawingHandler:^BOOL(NSRect dstRect) {
        NSBezierPath *outer = [NSBezierPath bezierPathWithRoundedRect:NSMakeRect(2, 2, 12, 12) xRadius:3 yRadius:3];
        [[NSColor blackColor] setStroke];
        outer.lineWidth = 1.5;
        [outer stroke];
        NSBezierPath *tri = [NSBezierPath bezierPath];
        [tri moveToPoint:NSMakePoint(6, 5)];
        [tri lineToPoint:NSMakePoint(11.5, 8)];
        [tri lineToPoint:NSMakePoint(6, 11)];
        [tri closePath];
        [[NSColor blackColor] setFill];
        [tri fill];
        return YES;
    }];
    img.template = YES;
    return img;
}

static OSStatus lw_hotkey_handler(EventHandlerCallRef nextHandler, EventRef event, void *userData) {
    EventHotKeyID hk_id;
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof(hk_id), NULL, &hk_id) == noErr) {
        lw_emit_action((int32_t)hk_id.id, "");
    }
    return noErr;
}

static EventHotKeyRef g_hotkey_refs[6] = {NULL};
static EventHandlerRef g_hotkey_handler_ref = NULL;

static void lw_parse_hotkey_tokens(const char *str, UInt32 *mods, UInt32 *vk, BOOL *valid) {
    *mods = 0;
    *vk = 0;
    *valid = NO;
    if (!str || str[0] == '\0') return;
    NSString *raw = [NSString stringWithUTF8String:str];
    NSArray<NSString *> *parts = [raw componentsSeparatedByString:@"+"];
    if (parts.count < 2) return;
    for (NSString *tok in parts) {
        NSString *up = [[tok stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceCharacterSet]] uppercaseString];
        if ([up isEqualToString:@"CTRL"] || [up isEqualToString:@"CONTROL"]) *mods |= controlKey;
        else if ([up isEqualToString:@"ALT"] || [up isEqualToString:@"OPTION"]) *mods |= optionKey;
        else if ([up isEqualToString:@"SHIFT"]) *mods |= shiftKey;
        else if ([up isEqualToString:@"WIN"] || [up isEqualToString:@"CMD"] || [up isEqualToString:@"SUPER"] || [up isEqualToString:@"META"]) *mods |= cmdKey;
        else if ([up isEqualToString:@"SPACE"]) { *vk = kVK_Space; *valid = YES; }
        else if ([up isEqualToString:@"LEFT"]) { *vk = kVK_LeftArrow; *valid = YES; }
        else if ([up isEqualToString:@"RIGHT"]) { *vk = kVK_RightArrow; *valid = YES; }
        else if ([up isEqualToString:@"UP"]) { *vk = kVK_UpArrow; *valid = YES; }
        else if ([up isEqualToString:@"DOWN"]) { *vk = kVK_DownArrow; *valid = YES; }
        else if ([up isEqualToString:@"P"]) { *vk = kVK_ANSI_P; *valid = YES; }
        else if ([up isEqualToString:@"M"]) { *vk = kVK_ANSI_M; *valid = YES; }
        else if ([up isEqualToString:@"L"]) { *vk = kVK_ANSI_L; *valid = YES; }
        else if ([up isEqualToString:@"W"]) { *vk = kVK_ANSI_W; *valid = YES; }
        else if ([up isEqualToString:@"R"]) { *vk = kVK_ANSI_R; *valid = YES; }
        else if ([up isEqualToString:@"F1"]) { *vk = kVK_F1; *valid = YES; }
        else if ([up isEqualToString:@"F2"]) { *vk = kVK_F2; *valid = YES; }
        else if ([up isEqualToString:@"F3"]) { *vk = kVK_F3; *valid = YES; }
        else if ([up isEqualToString:@"F4"]) { *vk = kVK_F4; *valid = YES; }
        else if ([up isEqualToString:@"F5"]) { *vk = kVK_F5; *valid = YES; }
        else if ([up isEqualToString:@"F6"]) { *vk = kVK_F6; *valid = YES; }
        else if ([up isEqualToString:@"F7"]) { *vk = kVK_F7; *valid = YES; }
        else if ([up isEqualToString:@"F8"]) { *vk = kVK_F8; *valid = YES; }
        else if ([up isEqualToString:@"F9"]) { *vk = kVK_F9; *valid = YES; }
        else if ([up isEqualToString:@"F10"]) { *vk = kVK_F10; *valid = YES; }
        else if ([up isEqualToString:@"F11"]) { *vk = kVK_F11; *valid = YES; }
        else if ([up isEqualToString:@"F12"]) { *vk = kVK_F12; *valid = YES; }
    }
    if (*mods == 0) *valid = NO;
}

void lw_macos_engine_init(LwActionCallback on_action, void *ctx) {
    g_action_cb = on_action;
    g_action_ctx = ctx;
    if (g_engine_initialized) return;
    g_engine_initialized = YES;

    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];

        LwEngineManager *mgr = [LwEngineManager shared];
        NSStatusItem *item = [[NSStatusBar systemStatusBar] statusItemWithLength:NSVariableStatusItemLength];
        item.button.image = lw_make_status_icon();
        item.button.imagePosition = NSImageLeft;
        item.button.toolTip = @"Lite Wallpaper";

        NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Lite Wallpaper"];
        mgr.statusTitleItem = [[NSMenuItem alloc] initWithTitle:@"Lite Wallpaper 4.1.0" action:nil keyEquivalent:@""];
        mgr.statusTitleItem.enabled = NO;
        [menu addItem:mgr.statusTitleItem];
        [menu addItem:[NSMenuItem separatorItem]];

        struct { const char *title; int32_t tag; } entries[] = {
            {"Open Studio", LW_ACT_OPEN_STUDIO},
            {"Pause Wallpaper", LW_ACT_TOGGLE_PAUSE},
            {"Next Wallpaper", LW_ACT_NEXT},
            {"Previous Wallpaper", LW_ACT_PREV},
            {"Unmute Audio", LW_ACT_TOGGLE_MUTE},
            {"Toggle App Wheel", LW_ACT_TOGGLE_RADIAL},
            {"Standby Lock Screen", LW_ACT_LOCK_STANDBY},
            {"Restore Desktop", LW_ACT_RESTORE},
            {"Quit Runtime", LW_ACT_QUIT},
        };
        for (size_t i = 0; i < sizeof(entries) / sizeof(entries[0]); i++) {
            if (entries[i].tag == LW_ACT_TOGGLE_RADIAL || entries[i].tag == LW_ACT_RESTORE) {
                [menu addItem:[NSMenuItem separatorItem]];
            }
            NSMenuItem *mi = [[NSMenuItem alloc] initWithTitle:[NSString stringWithUTF8String:entries[i].title]
                                                        action:@selector(onMenuAction:)
                                                 keyEquivalent:@""];
            mi.target = mgr;
            mi.tag = entries[i].tag;
            [menu addItem:mi];
            if (entries[i].tag == LW_ACT_TOGGLE_PAUSE) mgr.pauseItem = mi;
            if (entries[i].tag == LW_ACT_TOGGLE_MUTE) mgr.muteItem = mi;
        }
        item.menu = menu;
        mgr.statusItem = item;

        mgr.overlayTimer = [NSTimer scheduledTimerWithTimeInterval:0.50 repeats:YES block:^(NSTimer * _Nonnull timer) {
            if (mgr.islandWindow && mgr.islandWindow.visible && mgr.islandView) {
                mgr.islandView.animPhase += 0.50;
                [mgr.islandView setNeedsDisplay:YES];
            }
            if (mgr.standbyWindow && mgr.standbyWindow.visible && mgr.standbyView) {
                [mgr.standbyView setNeedsDisplay:YES];
            }
            if (mgr.widgetWindows.count > 0) {
                NSDateFormatter *mf = [[NSDateFormatter alloc] init];
                mf.dateFormat = @"HH:mm";
                NSString *curMin = [mf stringFromDate:[NSDate date]];
                BOOL minChanged = ![curMin isEqualToString:mgr.lastWidgetMinute];
                if (minChanged) mgr.lastWidgetMinute = curMin;
                for (NSWindow *ww in mgr.widgetWindows) {
                    if (!ww.visible) continue;
                    LwWidgetView *wv = (LwWidgetView *)ww.contentView;
                    BOOL isClock = [wv.slug containsString:@"clock"] || [wv.slug containsString:@"calendar"] || [wv.slug containsString:@"day"];
                    if (!isClock || minChanged) {
                        [wv setNeedsDisplay:YES];
                    }
                }
            }
        }];
        NSNotificationCenter *wsNc = [[NSWorkspace sharedWorkspace] notificationCenter];
        [wsNc addObserverForName:NSWorkspaceDidActivateApplicationNotification
                          object:nil
                           queue:[NSOperationQueue mainQueue]
                      usingBlock:^(NSNotification * _Nonnull note) {
            atomic_store(&g_focus_dirty, true);
            lw_wake_pump();
        }];
        [wsNc addObserverForName:NSWorkspaceActiveSpaceDidChangeNotification
                          object:nil
                           queue:[NSOperationQueue mainQueue]
                      usingBlock:^(NSNotification * _Nonnull note) {
            atomic_store(&g_focus_dirty, true);
            lw_wake_pump();
        }];

        malloc_zone_pressure_relief(NULL, 0);
    }
}

bool lw_macos_engine_take_focus_dirty(void) {
    return atomic_exchange(&g_focus_dirty, false);
}

void lw_macos_engine_tick_pump(uint32_t timeout_ms) {
    @autoreleasepool {
        NSDate *until = timeout_ms > 0
            ? [NSDate dateWithTimeIntervalSinceNow:(double)timeout_ms / 1000.0]
            : [NSDate distantPast];
        NSEvent *ev = nil;
        while ((ev = [NSApp nextEventMatchingMask:NSEventMaskAny
                                        untilDate:until
                                           inMode:NSDefaultRunLoopMode
                                          dequeue:YES]) != nil) {
            [NSApp sendEvent:ev];
            until = [NSDate distantPast];
        }
        [NSApp updateWindows];
    }
}

void lw_macos_engine_stop_loop(void) {
    @autoreleasepool {
        lw_macos_engine_restore_all();
        LwEngineManager *mgr = [LwEngineManager shared];
        if (mgr.overlayTimer) {
            [mgr.overlayTimer invalidate];
            mgr.overlayTimer = nil;
        }
        if (mgr.statusItem) {
            [[NSStatusBar systemStatusBar] removeStatusItem:mgr.statusItem];
            mgr.statusItem = nil;
        }
    }
}

void lw_macos_engine_apply_outputs(const LwOutputConfig *outputs, uint32_t count) {
    @autoreleasepool {
        LwEngineManager *mgr = [LwEngineManager shared];
        NSMutableSet<NSNumber *> *active_ids = [NSMutableSet set];
        for (uint32_t i = 0; i < count; i++) {
            uint32_t did = outputs[i].display_id;
            if (did == 0) did = CGMainDisplayID();
            NSNumber *key = @(did);
            [active_ids addObject:key];
            LwWallpaperSlot *slot = mgr.slots[key];
            if (!slot) {
                slot = [[LwWallpaperSlot alloc] init];
                slot.displayId = did;
                mgr.slots[key] = slot;
            }
            [slot applyConfig:&outputs[i]];
        }
        bool all_unloaded = (count == 0);
        if (!all_unloaded) {
            all_unloaded = true;
            for (uint32_t i = 0; i < count; i++) {
                if (outputs[i].kind && strcmp(outputs[i].kind, "none") != 0) {
                    all_unloaded = false;
                    break;
                }
            }
        }
        for (NSNumber *existing in [mgr.slots allKeys]) {
            if (![active_ids containsObject:existing]) {
                LwWallpaperSlot *slot = mgr.slots[existing];
                [slot teardownMedia];
                [slot destroyWindow];
                [mgr.slots removeObjectForKey:existing];
            }
        }
        if (all_unloaded) {
            malloc_zone_pressure_relief(NULL, 0);
        }
    }
}

void lw_macos_engine_restore_all(void) {
    @autoreleasepool {
        LwEngineManager *mgr = [LwEngineManager shared];
        for (LwWallpaperSlot *slot in [mgr.slots allValues]) {
            [slot teardownMedia];
            [slot destroyWindow];
        }
        [mgr.slots removeAllObjects];
        if (mgr.islandWindow) [mgr.islandWindow orderOut:nil];
        if (mgr.radialWindow) [mgr.radialWindow orderOut:nil];
        for (NSWindow *ww in mgr.widgetWindows) {
            [ww orderOut:nil];
        }
        [mgr.widgetWindows removeAllObjects];
        mgr.lastWidgetsJson = nil;
        if (mgr.standbyWindow) [mgr.standbyWindow orderOut:nil];
        malloc_zone_pressure_relief(NULL, 0);
    }
}

void lw_macos_engine_update_tray(bool running, bool paused, bool muted, const char *hud_text, const char *status_line) {
    @autoreleasepool {
        LwEngineManager *mgr = [LwEngineManager shared];
        if (!mgr.statusItem) return;
        NSString *hud = hud_text ? [NSString stringWithUTF8String:hud_text] : @"";
        if (hud.length > 0) {
            mgr.statusItem.button.title = [NSString stringWithFormat:@" %@", hud];
            mgr.statusItem.button.font = [NSFont monospacedDigitSystemFontOfSize:11.0 weight:NSFontWeightMedium];
        } else {
            mgr.statusItem.button.title = @"";
        }
        if (mgr.statusTitleItem) {
            NSString *st = status_line ? [NSString stringWithUTF8String:status_line] : @"Ready";
            mgr.statusTitleItem.title = [NSString stringWithFormat:@"Lite Wallpaper 4.1.0 · %@", st];
        }
        if (mgr.pauseItem) {
            mgr.pauseItem.title = (running && !paused) ? @"Pause Wallpaper" : @"Resume Wallpaper";
        }
        if (mgr.muteItem) {
            mgr.muteItem.title = muted ? @"Unmute Audio" : @"Mute Audio";
        }
    }
}

void lw_macos_engine_update_top_bar(const char *json_config, const char *media_title, bool playing, const char *telemetry_summary) {
    @autoreleasepool {
        LwEngineManager *mgr = [LwEngineManager shared];
        if (!json_config) return;
        NSData *data = [[NSString stringWithUTF8String:json_config] dataUsingEncoding:NSUTF8StringEncoding];
        NSDictionary *cfg = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        if (![cfg isKindOfClass:[NSDictionary class]]) return;

        BOOL enabled = [cfg[@"enabled"] boolValue];
        if (!enabled) {
            if (mgr.islandWindow) [mgr.islandWindow orderOut:nil];
            return;
        }

        if (!mgr.islandWindow) {
            NSRect r = NSMakeRect(0, 0, 340, 120);
            NSWindow *win = [[NSWindow alloc] initWithContentRect:r
                                                        styleMask:NSWindowStyleMaskBorderless
                                                          backing:NSBackingStoreBuffered
                                                            defer:NO];
            win.level = NSStatusWindowLevel + 1;
            win.opaque = NO;
            win.backgroundColor = [NSColor clearColor];
            win.hasShadow = NO;
            win.canHide = NO;
            win.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorIgnoresCycle;
            LwIslandView *iv = [[LwIslandView alloc] initWithFrame:r];
            win.contentView = iv;
            mgr.islandWindow = win;
            mgr.islandView = iv;
        }

        LwIslandView *iv = mgr.islandView;
        iv.mode = cfg[@"mode"] ?: @"split";
        iv.surface = cfg[@"surface"] ?: @"obsidian";
        iv.mascot = cfg[@"mascot"] ?: @"cat";
        iv.glowTheme = cfg[@"glow_theme"] ?: @"violet";
        iv.opacityPct = cfg[@"opacity"] ? [cfg[@"opacity"] integerValue] : 78;
        iv.clock24h = cfg[@"clock_24h"] ? [cfg[@"clock_24h"] boolValue] : YES;
        iv.showMedia = cfg[@"show_media"] ? [cfg[@"show_media"] boolValue] : YES;
        iv.showClock = cfg[@"show_clock"] ? [cfg[@"show_clock"] boolValue] : YES;
        iv.showBattery = cfg[@"show_battery"] ? [cfg[@"show_battery"] boolValue] : YES;
        iv.reactiveEyes = cfg[@"reactive_eyes"] ? [cfg[@"reactive_eyes"] boolValue] : YES;
        iv.playing = playing ? YES : NO;
        iv.mediaTitle = media_title ? [NSString stringWithUTF8String:media_title] : @"";
        iv.telemetrySummary = telemetry_summary ? [NSString stringWithUTF8String:telemetry_summary] : @"";

        CGFloat sc = cfg[@"scale_pct"] ? ([cfg[@"scale_pct"] doubleValue] / 100.0) : 1.0;
        if (sc < 0.7 || sc > 1.5) sc = 1.0;
        CGFloat w = (iv.expanded ? 348.0 : ([iv.mode isEqualToString:@"orb"] ? 56.0 : 210.0)) * sc;
        CGFloat h = (iv.expanded ? 124.0 : 44.0) * sc;
        CGRect main_b = CGDisplayBounds(CGMainDisplayID());
        NSString *pos = cfg[@"position"] ?: @"top-center";
        CGFloat cg_x = main_b.origin.x + (main_b.size.width - w) * 0.5;
        CGFloat cg_y = main_b.origin.y + 30.0;
        if ([pos containsString:@"left"]) cg_x = main_b.origin.x + 16.0;
        else if ([pos containsString:@"right"]) cg_x = main_b.origin.x + main_b.size.width - w - 16.0;
        if ([pos containsString:@"bottom"]) cg_y = main_b.origin.y + main_b.size.height - h - 78.0;

        NSRect frame = lw_cg_to_appkit_rect(CGRectMake(cg_x, cg_y, w, h));
        [mgr.islandWindow setFrame:frame display:YES];
        iv.frame = NSMakeRect(0, 0, frame.size.width, frame.size.height);
        [mgr.islandWindow orderFrontRegardless];
        [iv setNeedsDisplay:YES];
    }
}

void lw_macos_engine_update_radial(const char *json_config, int32_t command_mode) {
    @autoreleasepool {
        LwEngineManager *mgr = [LwEngineManager shared];
        if (command_mode == 2) {
            if (mgr.radialWindow) [mgr.radialWindow orderOut:nil];
            return;
        }
        if (command_mode == 3 && mgr.radialWindow && mgr.radialWindow.visible) {
            [mgr.radialWindow orderOut:nil];
            return;
        }

        NSDictionary *cfg = nil;
        if (json_config) {
            NSData *data = [[NSString stringWithUTF8String:json_config] dataUsingEncoding:NSUTF8StringEncoding];
            if (data) cfg = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        }
        BOOL enabled = cfg ? ([cfg[@"enabled"] boolValue]) : YES;
        if (!enabled) {
            if (mgr.radialWindow) [mgr.radialWindow orderOut:nil];
            return;
        }

        if (!mgr.radialWindow) {
            NSRect r = NSMakeRect(0, 0, 340, 340);
            NSWindow *win = [[NSWindow alloc] initWithContentRect:r
                                                        styleMask:NSWindowStyleMaskBorderless
                                                          backing:NSBackingStoreBuffered
                                                            defer:NO];
            win.level = NSPopUpMenuWindowLevel;
            win.opaque = NO;
            win.backgroundColor = [NSColor clearColor];
            win.hasShadow = NO;
            win.acceptsMouseMovedEvents = YES;
            win.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorIgnoresCycle;
            LwRadialView *rv = [[LwRadialView alloc] initWithFrame:r];
            rv.hoverIndex = -1;
            win.contentView = rv;
            mgr.radialWindow = win;
            mgr.radialView = rv;
        }

        if (cfg && [cfg[@"items"] isKindOfClass:[NSArray class]]) {
            mgr.radialView.items = cfg[@"items"];
        }
        if (mgr.radialView.items.count == 0) {
            mgr.radialView.items = @[
                @{@"label": @"Studio", @"kind": @"action", @"target": @"studio"},
                @{@"label": @"Pause", @"kind": @"action", @"target": @"pause"},
                @{@"label": @"Next", @"kind": @"action", @"target": @"next"},
                @{@"label": @"Mute", @"kind": @"action", @"target": @"mute"},
                @{@"label": @"Standby", @"kind": @"action", @"target": @"lock"},
                @{@"label": @"Restore", @"kind": @"action", @"target": @"restore"},
            ];
        }

        if (command_mode == 1 || command_mode == 3) {
            CGFloat sz = 340.0;
            NSPoint m = [NSEvent mouseLocation];
            NSRect frame = NSMakeRect(m.x - sz * 0.5, m.y - sz * 0.5, sz, sz);
            [mgr.radialWindow setFrame:frame display:YES];
            mgr.radialView.frame = NSMakeRect(0, 0, sz, sz);
            [mgr.radialWindow makeKeyAndOrderFront:nil];
            [mgr.radialView setNeedsDisplay:YES];
        }
    }
}

void lw_macos_engine_update_widgets(const char *json_config, const LwTelemetry *telemetry, const char *media_title, bool playing) {
    @autoreleasepool {
        LwEngineManager *mgr = [LwEngineManager shared];
        if (!json_config) return;
        NSString *jsonStr = [NSString stringWithUTF8String:json_config];
        if (!jsonStr) return;

        if (mgr.lastWidgetsJson && [mgr.lastWidgetsJson isEqualToString:jsonStr]) {
            NSString *mt = media_title ? [NSString stringWithUTF8String:media_title] : @"";
            for (NSWindow *ww in mgr.widgetWindows) {
                LwWidgetView *wv = (LwWidgetView *)ww.contentView;
                if (telemetry) wv.telemetry = *telemetry;
                wv.mediaTitle = mt;
                wv.playing = playing ? YES : NO;
                BOOL isClock = [wv.slug containsString:@"clock"] || [wv.slug containsString:@"calendar"] || [wv.slug containsString:@"day"];
                if (!isClock) {
                    [wv setNeedsDisplay:YES];
                }
            }
            return;
        }
        mgr.lastWidgetsJson = jsonStr;

        NSData *data = [jsonStr dataUsingEncoding:NSUTF8StringEncoding];
        NSDictionary *cfg = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        if (![cfg isKindOfClass:[NSDictionary class]]) return;

        BOOL enabled = [cfg[@"enabled"] boolValue];
        BOOL locked = [cfg[@"global_locked"] boolValue];
        NSArray *widgets = [cfg[@"widgets"] isKindOfClass:[NSArray class]] ? cfg[@"widgets"] : @[];

        for (NSWindow *ww in mgr.widgetWindows) {
            [ww orderOut:nil];
        }
        [mgr.widgetWindows removeAllObjects];

        if (!enabled || widgets.count == 0) return;

        CGRect main_b = CGDisplayBounds(CGMainDisplayID());
        for (NSDictionary *w in widgets) {
            if (![w isKindOfClass:[NSDictionary class]]) continue;
            if (w[@"enabled"] && ![w[@"enabled"] boolValue]) continue;
            CGFloat x = w[@"x"] ? [w[@"x"] doubleValue] : 60.0;
            CGFloat y = w[@"y"] ? [w[@"y"] doubleValue] : 80.0;
            CGFloat ww = fmax(120.0, w[@"w"] ? [w[@"w"] doubleValue] : 240.0);
            CGFloat wh = fmax(60.0, w[@"h"] ? [w[@"h"] doubleValue] : 100.0);
            NSRect appRect = lw_cg_to_appkit_rect(CGRectMake(main_b.origin.x + x, main_b.origin.y + y, ww, wh));

            NSWindow *win = [[NSWindow alloc] initWithContentRect:appRect
                                                        styleMask:NSWindowStyleMaskBorderless
                                                          backing:NSBackingStoreBuffered
                                                            defer:NO];
            win.level = (NSWindowLevel)(CGWindowLevelForKey(kCGDesktopIconWindowLevelKey) + 1);
            win.opaque = NO;
            win.backgroundColor = [NSColor clearColor];
            win.hasShadow = NO;
            win.canHide = NO;
            win.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorIgnoresCycle;

            LwWidgetView *wv = [[LwWidgetView alloc] initWithFrame:NSMakeRect(0, 0, ww, wh)];
            wv.layerContentsRedrawPolicy = NSViewLayerContentsRedrawOnSetNeedsDisplay;
            wv.slug = w[@"kind"] ?: (w[@"slug"] ?: @"mond_clock");
            wv.surface = w[@"effective_surface"] ?: (w[@"surface"] ?: @"glass");
            wv.param = w[@"param"] ?: @"24h";
            wv.accentRgb = w[@"accent_rgb"] ? [w[@"accent_rgb"] unsignedIntValue] : 0xF5F5F7;
            wv.opacityPct = w[@"opacity_pct"] ? [w[@"opacity_pct"] integerValue] : (w[@"opacity"] ? [w[@"opacity"] integerValue] : 78);
            if (telemetry) wv.telemetry = *telemetry;
            wv.mediaTitle = media_title ? [NSString stringWithUTF8String:media_title] : @"";
            wv.playing = playing ? YES : NO;
            wv.locked = locked;
            win.contentView = wv;
            [win orderFrontRegardless];
            [mgr.widgetWindows addObject:win];
        }
    }
}

void lw_macos_engine_update_lock_standby(const char *json_config, int32_t command_mode, const char *media_title, bool playing, const char *bg_poster) {
    @autoreleasepool {
        LwEngineManager *mgr = [LwEngineManager shared];
        if (command_mode == 2) {
            if (mgr.standbyWindow) [mgr.standbyWindow orderOut:nil];
            return;
        }
        NSDictionary *cfg = nil;
        if (json_config) {
            NSData *data = [[NSString stringWithUTF8String:json_config] dataUsingEncoding:NSUTF8StringEncoding];
            if (data) cfg = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        }
        if (command_mode == 1) {
            CGRect main_b = CGDisplayBounds(CGMainDisplayID());
            NSRect appRect = lw_cg_to_appkit_rect(main_b);
            if (!mgr.standbyWindow) {
                NSWindow *win = [[NSWindow alloc] initWithContentRect:appRect
                                                            styleMask:NSWindowStyleMaskBorderless
                                                              backing:NSBackingStoreBuffered
                                                                defer:NO];
                win.level = NSScreenSaverWindowLevel;
                win.opaque = YES;
                win.backgroundColor = [NSColor blackColor];
                win.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
                LwStandbyView *sv = [[LwStandbyView alloc] initWithFrame:NSMakeRect(0, 0, appRect.size.width, appRect.size.height)];
                win.contentView = sv;
                mgr.standbyWindow = win;
                mgr.standbyView = sv;
            } else {
                [mgr.standbyWindow setFrame:appRect display:YES];
                mgr.standbyView.frame = NSMakeRect(0, 0, appRect.size.width, appRect.size.height);
            }
            mgr.standbyView.clockStyle = cfg[@"clock_style"] ?: @"editorial";
            mgr.standbyView.clock24h = cfg[@"clock_24h"] ? [cfg[@"clock_24h"] boolValue] : NO;
            mgr.standbyView.lockOsOnWake = cfg[@"lock_windows_on_wake"] ? [cfg[@"lock_windows_on_wake"] boolValue] : NO;
            mgr.standbyView.mediaTitle = (playing && media_title) ? [NSString stringWithUTF8String:media_title] : @"";
            if (bg_poster && bg_poster[0] != '\0') {
                mgr.standbyView.posterImage = [[NSImage alloc] initWithContentsOfFile:[NSString stringWithUTF8String:bg_poster]];
            } else {
                mgr.standbyView.posterImage = nil;
            }
            [mgr.standbyWindow makeKeyAndOrderFront:nil];
            [mgr.standbyWindow makeFirstResponder:mgr.standbyView];
            [mgr.standbyView setNeedsDisplay:YES];
        }
    }
}

void lw_macos_engine_register_hotkeys(
    bool enabled,
    const char *pause_hk,
    const char *mute_hk,
    const char *next_hk,
    const char *prev_hk,
    const char *radial_hk,
    const char *lock_hk
) {
    for (int i = 0; i < 6; i++) {
        if (g_hotkey_refs[i]) {
            UnregisterEventHotKey(g_hotkey_refs[i]);
            g_hotkey_refs[i] = NULL;
        }
    }
    if (!enabled) return;

    if (!g_hotkey_handler_ref) {
        EventTypeSpec spec = {kEventClassKeyboard, kEventHotKeyPressed};
        InstallApplicationEventHandler(&lw_hotkey_handler, 1, &spec, NULL, &g_hotkey_handler_ref);
    }

    const char *specs[6] = {
        (pause_hk && pause_hk[0]) ? pause_hk : "Ctrl+Alt+P",
        (mute_hk && mute_hk[0]) ? mute_hk : "Ctrl+Alt+M",
        (next_hk && next_hk[0]) ? next_hk : "Ctrl+Alt+Right",
        (prev_hk && prev_hk[0]) ? prev_hk : "Ctrl+Alt+Left",
        (radial_hk && radial_hk[0]) ? radial_hk : "Ctrl+Alt+Space",
        (lock_hk && lock_hk[0]) ? lock_hk : "Ctrl+Alt+L",
    };
    int32_t actions[6] = {
        LW_ACT_TOGGLE_PAUSE,
        LW_ACT_TOGGLE_MUTE,
        LW_ACT_NEXT,
        LW_ACT_PREV,
        LW_ACT_TOGGLE_RADIAL,
        LW_ACT_LOCK_STANDBY,
    };

    for (int i = 0; i < 6; i++) {
        UInt32 mods = 0, vk = 0;
        BOOL valid = NO;
        lw_parse_hotkey_tokens(specs[i], &mods, &vk, &valid);
        if (valid) {
            EventHotKeyID hk_id = {'LWAP', (UInt32)actions[i]};
            RegisterEventHotKey(vk, mods, hk_id, GetApplicationEventTarget(), 0, &g_hotkey_refs[i]);
        }
    }
}
