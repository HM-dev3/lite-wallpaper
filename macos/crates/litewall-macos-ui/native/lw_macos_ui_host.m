#import "lw_macos_ui_host.h"

#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreText/CoreText.h>
#import <ImageIO/ImageIO.h>
#import <QuartzCore/QuartzCore.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include <malloc/malloc.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

@interface LwLayerContainer : NSObject
@property (nonatomic, strong) CALayer *layer;
@property (nonatomic, strong) NSMutableArray<CALayer *> *children;
@property (nonatomic, assign) CGFloat ox;
@property (nonatomic, assign) CGFloat oy;
@property (nonatomic, assign) CGFloat h;
@end

@implementation LwLayerContainer
@end

@interface LwLayerScene : NSObject
@property (nonatomic, strong) CALayer *sceneLayer;
@property (nonatomic, strong) NSMutableArray<CALayer *> *rectPool;
@property (nonatomic, strong) NSMutableArray<CAGradientLayer *> *gradPool;
@property (nonatomic, strong) NSMutableArray<CATextLayer *> *textPool;
@property (nonatomic, strong) NSMutableArray<LwLayerContainer *> *stack;
@property (nonatomic, strong) NSMutableArray<LwLayerContainer *> *contPool;
@property (nonatomic, assign) NSUInteger rectUsed;
@property (nonatomic, assign) NSUInteger gradUsed;
@property (nonatomic, assign) NSUInteger textUsed;
@property (nonatomic, assign) NSUInteger contUsed;
@property (nonatomic, assign) CGFloat width;
@property (nonatomic, assign) CGFloat height;
@property (nonatomic, assign) CGFloat scale;
@end

@implementation LwLayerScene
- (instancetype)initWithRoot:(CALayer *)root {
    if ((self = [super init])) {
        _sceneLayer = root;
        _rectPool = [NSMutableArray arrayWithCapacity:128];
        _gradPool = [NSMutableArray arrayWithCapacity:24];
        _textPool = [NSMutableArray arrayWithCapacity:96];
        _stack = [NSMutableArray arrayWithCapacity:8];
        _contPool = [NSMutableArray arrayWithCapacity:8];
    }
    return self;
}
@end

struct LwCanvas {
    uint32_t logical_w;
    uint32_t logical_h;
    uint32_t pixel_w;
    uint32_t pixel_h;
    float scale;
    CGContextRef cg;
    CGColorSpaceRef cs;
    LwLayerScene * __unsafe_unretained layers;
    bool owns_cg;
};

struct LwImage {
    CGImageRef cg_img;
    uint32_t w;
    uint32_t h;
};

static CGColorSpaceRef lw_shared_srgb(void) {
    static CGColorSpaceRef cs = NULL;
    if (!cs) {
        cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    }
    return cs;
}

static CGColorRef lw_cg_color(CGColorSpaceRef cs, uint32_t rgb, float alpha) {
    CGFloat comps[4] = {
        ((rgb >> 16) & 0xFF) / 255.0,
        ((rgb >> 8) & 0xFF) / 255.0,
        (rgb & 0xFF) / 255.0,
        alpha
    };
    return CGColorCreate(cs, comps);
}

static CGPathRef lw_create_round_path(CGRect r, CGFloat radius) {
    CGFloat maxR = fmin(r.size.width, r.size.height) * 0.5;
    CGFloat rad = fmax(0.0, fmin(radius, maxR));
    if (rad <= 0.25) {
        CGMutablePathRef p = CGPathCreateMutable();
        CGPathAddRect(p, NULL, r);
        return p;
    }
    return CGPathCreateWithRoundedRect(r, rad, rad, NULL);
}

static void lw_canvas_alloc_ctx(LwCanvas *c) {
    uint32_t pw = (uint32_t)llround(fmax(1.0, (double)c->logical_w * c->scale));
    uint32_t ph = (uint32_t)llround(fmax(1.0, (double)c->logical_h * c->scale));
    c->pixel_w = pw;
    c->pixel_h = ph;
    c->owns_cg = true;
    c->cg = CGBitmapContextCreate(
        NULL,
        pw,
        ph,
        8,
        (size_t)pw * 4,
        c->cs,
        (CGBitmapInfo)(kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Host)
    );
    if (c->cg) {
        CGContextTranslateCTM(c->cg, 0, ph);
        CGContextScaleCTM(c->cg, c->scale, -c->scale);
        CGContextSetAllowsAntialiasing(c->cg, true);
        CGContextSetShouldAntialias(c->cg, true);
        CGContextSetAllowsFontSmoothing(c->cg, true);
        CGContextSetShouldSmoothFonts(c->cg, true);
    }
}

LwCanvas *lw_ui_canvas_create(uint32_t logical_w, uint32_t logical_h, float scale) {
    LwCanvas *c = (LwCanvas *)calloc(1, sizeof(LwCanvas));
    if (!c) return NULL;
    c->logical_w = logical_w > 0 ? logical_w : 1;
    c->logical_h = logical_h > 0 ? logical_h : 1;
    c->scale = (scale >= 1.0f && scale <= 4.0f) ? scale : 1.0f;
    c->cs = lw_shared_srgb();
    lw_canvas_alloc_ctx(c);
    return c;
}

void lw_ui_canvas_resize(LwCanvas *c, uint32_t logical_w, uint32_t logical_h, float scale) {
    if (!c || !c->owns_cg) return;
    uint32_t w = logical_w > 0 ? logical_w : 1;
    uint32_t h = logical_h > 0 ? logical_h : 1;
    float s = (scale >= 1.0f && scale <= 4.0f) ? scale : 1.0f;
    if (c->logical_w == w && c->logical_h == h && fabsf(c->scale - s) < 0.01f && c->cg) {
        return;
    }
    if (c->cg) {
        CGContextRelease(c->cg);
        c->cg = NULL;
    }
    c->logical_w = w;
    c->logical_h = h;
    c->scale = s;
    lw_canvas_alloc_ctx(c);
}

void lw_ui_canvas_destroy(LwCanvas *c) {
    if (!c) return;
    if (c->owns_cg && c->cg) CGContextRelease(c->cg);
    free(c);
}

static CGRect lw_to_ca_rect(LwLayerScene *sc, float x, float y, float w, float h) {
    LwLayerContainer *top = sc.stack.lastObject;
    CGFloat lx = (CGFloat)x - top.ox;
    CGFloat ly = (CGFloat)y - top.oy;
    return CGRectMake(lx, ly, (CGFloat)w, (CGFloat)h);
}

static CALayer *lw_next_rect_layer(LwLayerScene *sc) {
    CALayer *l = nil;
    if (sc.rectUsed < sc.rectPool.count) {
        l = sc.rectPool[sc.rectUsed];
    } else {
        l = [CALayer layer];
        [sc.rectPool addObject:l];
    }
    sc.rectUsed++;
    l.contents = nil;
    l.backgroundColor = nil;
    l.borderColor = nil;
    l.borderWidth = 0.0;
    l.cornerRadius = 0.0;
    l.masksToBounds = NO;
    l.opacity = 1.0f;
    l.contentsGravity = kCAGravityResize;
    return l;
}

static CAGradientLayer *lw_next_grad_layer(LwLayerScene *sc) {
    CAGradientLayer *g = nil;
    if (sc.gradUsed < sc.gradPool.count) {
        g = sc.gradPool[sc.gradUsed];
    } else {
        g = [CAGradientLayer layer];
        [sc.gradPool addObject:g];
    }
    sc.gradUsed++;
    g.cornerRadius = 0.0;
    g.masksToBounds = NO;
    g.opacity = 1.0f;
    return g;
}

static CATextLayer *lw_next_text_layer(LwLayerScene *sc) {
    CATextLayer *t = nil;
    if (sc.textUsed < sc.textPool.count) {
        t = sc.textPool[sc.textUsed];
    } else {
        t = [CATextLayer layer];
        t.wrapped = NO;
        t.truncationMode = kCATruncationEnd;
        [sc.textPool addObject:t];
    }
    sc.textUsed++;
    t.contentsScale = sc.scale;
    t.opacity = 1.0f;
    return t;
}

static LwLayerContainer *lw_next_container(LwLayerScene *sc, CALayer *layer, CGFloat ox, CGFloat oy, CGFloat h) {
    LwLayerContainer *c = nil;
    if (sc.contUsed < sc.contPool.count) {
        c = sc.contPool[sc.contUsed];
    } else {
        c = [[LwLayerContainer alloc] init];
        c.children = [NSMutableArray arrayWithCapacity:64];
        [sc.contPool addObject:c];
    }
    sc.contUsed++;
    c.layer = layer;
    [c.children removeAllObjects];
    c.ox = ox;
    c.oy = oy;
    c.h = h;
    return c;
}

static void lw_layer_scene_begin(LwLayerScene *sc, CGFloat w, CGFloat h, CGFloat scale) {
    sc.width = w;
    sc.height = h;
    sc.scale = scale;
    sc.rectUsed = 0;
    sc.gradUsed = 0;
    sc.textUsed = 0;
    sc.contUsed = 0;
    [sc.stack removeAllObjects];
    sc.sceneLayer.geometryFlipped = NO;
    sc.sceneLayer.frame = CGRectMake(0, 0, w, h);
    LwLayerContainer *rootCont = lw_next_container(sc, sc.sceneLayer, 0.0, 0.0, h);
    [sc.stack addObject:rootCont];
}

static void lw_layer_scene_end(LwLayerScene *sc) {
    while (sc.stack.count > 1) {
        LwLayerContainer *top = sc.stack.lastObject;
        [top.layer setSublayers:top.children];
        [sc.stack removeLastObject];
    }
    LwLayerContainer *rootCont = sc.stack.lastObject;
    if (rootCont) {
        [rootCont.layer setSublayers:rootCont.children];
        [rootCont.children removeAllObjects];
        [sc.stack removeAllObjects];
    }
    while (sc.rectPool.count > sc.rectUsed + 32) [sc.rectPool removeLastObject];
    while (sc.gradPool.count > sc.gradUsed + 16) [sc.gradPool removeLastObject];
    while (sc.textPool.count > sc.textUsed + 24) [sc.textPool removeLastObject];
}

static void lw_scene_append(LwLayerScene *sc, CALayer *layer) {
    LwLayerContainer *top = sc.stack.lastObject;
    if (top) {
        [top.children addObject:layer];
    }
}

void lw_ui_canvas_clear(LwCanvas *c, uint32_t rgb, float alpha) {
    if (!c) return;
    if (c->layers) {
        CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
        c->layers.sceneLayer.backgroundColor = col;
        CGColorRelease(col);
        return;
    }
    if (!c->cg) return;
    CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
    CGContextSetFillColorWithColor(c->cg, col);
    CGContextFillRect(c->cg, CGRectMake(0, 0, c->logical_w, c->logical_h));
    CGColorRelease(col);
}

void lw_ui_canvas_fill_rect(LwCanvas *c, float x, float y, float w, float h, float r, uint32_t rgb, float alpha) {
    if (!c || w <= 0 || h <= 0 || alpha <= 0.001f) return;
    if (c->layers) {
        CALayer *l = lw_next_rect_layer(c->layers);
        CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
        l.frame = lw_to_ca_rect(c->layers, x, y, w, h);
        l.backgroundColor = col;
        l.cornerRadius = fmax(0.0, fmin((CGFloat)r, fmin((CGFloat)w, (CGFloat)h) * 0.5));
        CGColorRelease(col);
        lw_scene_append(c->layers, l);
        return;
    }
    if (!c->cg) return;
    CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
    CGContextSetFillColorWithColor(c->cg, col);
    CGPathRef p = lw_create_round_path(CGRectMake(x, y, w, h), r);
    CGContextAddPath(c->cg, p);
    CGContextFillPath(c->cg);
    CGPathRelease(p);
    CGColorRelease(col);
}

void lw_ui_canvas_fill_linear(
    LwCanvas *c,
    float x,
    float y,
    float w,
    float h,
    float r,
    uint32_t top_rgb,
    float top_alpha,
    uint32_t bot_rgb,
    float bot_alpha
) {
    if (!c || w <= 0 || h <= 0) return;
    if (c->layers) {
        CAGradientLayer *g = lw_next_grad_layer(c->layers);
        CGColorRef c0 = lw_cg_color(c->cs, top_rgb, top_alpha);
        CGColorRef c1 = lw_cg_color(c->cs, bot_rgb, bot_alpha);
        g.frame = lw_to_ca_rect(c->layers, x, y, w, h);
        g.colors = @[(__bridge id)c0, (__bridge id)c1];
        g.locations = @[@0.0, @1.0];
        g.startPoint = CGPointMake(0.5, 0.0);
        g.endPoint = CGPointMake(0.5, 1.0);
        g.cornerRadius = fmax(0.0, fmin((CGFloat)r, fmin((CGFloat)w, (CGFloat)h) * 0.5));
        CGColorRelease(c0);
        CGColorRelease(c1);
        lw_scene_append(c->layers, g);
        return;
    }
    if (!c->cg) return;
    CGColorRef c0 = lw_cg_color(c->cs, top_rgb, top_alpha);
    CGColorRef c1 = lw_cg_color(c->cs, bot_rgb, bot_alpha);
    CFArrayRef colors = (__bridge CFArrayRef)@[(__bridge id)c0, (__bridge id)c1];
    CGFloat locs[2] = {0.0, 1.0};
    CGGradientRef grad = CGGradientCreateWithColors(c->cs, colors, locs);
    CGPathRef p = lw_create_round_path(CGRectMake(x, y, w, h), r);

    CGContextSaveGState(c->cg);
    CGContextAddPath(c->cg, p);
    CGContextClip(c->cg);
    CGContextDrawLinearGradient(
        c->cg,
        grad,
        CGPointMake(x, y),
        CGPointMake(x, y + h),
        kCGGradientDrawsBeforeStartLocation | kCGGradientDrawsAfterEndLocation
    );
    CGContextRestoreGState(c->cg);

    CGPathRelease(p);
    CGGradientRelease(grad);
    CGColorRelease(c0);
    CGColorRelease(c1);
}

void lw_ui_canvas_stroke_rect(LwCanvas *c, float x, float y, float w, float h, float r, float stroke_w, uint32_t rgb, float alpha) {
    if (!c || w <= 0 || h <= 0 || stroke_w <= 0 || alpha <= 0.001f) return;
    if (c->layers) {
        CALayer *l = lw_next_rect_layer(c->layers);
        CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
        l.frame = lw_to_ca_rect(c->layers, x, y, w, h);
        l.borderColor = col;
        l.borderWidth = stroke_w;
        l.cornerRadius = fmax(0.0, fmin((CGFloat)r, fmin((CGFloat)w, (CGFloat)h) * 0.5));
        CGColorRelease(col);
        lw_scene_append(c->layers, l);
        return;
    }
    if (!c->cg) return;
    CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
    CGContextSetStrokeColorWithColor(c->cg, col);
    CGContextSetLineWidth(c->cg, stroke_w);
    float half = stroke_w * 0.5f;
    CGPathRef p = lw_create_round_path(
        CGRectMake(x + half, y + half, fmax(0.5f, w - stroke_w), fmax(0.5f, h - stroke_w)),
        fmax(0.0f, r - half)
    );
    CGContextAddPath(c->cg, p);
    CGContextStrokePath(c->cg);
    CGPathRelease(p);
    CGColorRelease(col);
}

void lw_ui_canvas_fill_circle(LwCanvas *c, float cx, float cy, float radius, uint32_t rgb, float alpha) {
    if (!c || radius <= 0 || alpha <= 0.001f) return;
    if (c->layers) {
        CALayer *l = lw_next_rect_layer(c->layers);
        CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
        l.frame = lw_to_ca_rect(c->layers, cx - radius, cy - radius, radius * 2.0f, radius * 2.0f);
        l.backgroundColor = col;
        l.cornerRadius = radius;
        CGColorRelease(col);
        lw_scene_append(c->layers, l);
        return;
    }
    if (!c->cg) return;
    CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
    CGContextSetFillColorWithColor(c->cg, col);
    CGContextFillEllipseInRect(c->cg, CGRectMake(cx - radius, cy - radius, radius * 2.0, radius * 2.0));
    CGColorRelease(col);
}

void lw_ui_canvas_draw_line(LwCanvas *c, float x1, float y1, float x2, float y2, float stroke_w, uint32_t rgb, float alpha) {
    if (!c || alpha <= 0.001f) return;
    if (c->layers) {
        CALayer *l = lw_next_rect_layer(c->layers);
        CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
        float rx = fminf(x1, x2) - (fabsf(x1 - x2) < 0.01f ? stroke_w * 0.5f : 0.0f);
        float ry = fminf(y1, y2) - (fabsf(y1 - y2) < 0.01f ? stroke_w * 0.5f : 0.0f);
        float rw = fmaxf(fabsf(x2 - x1), stroke_w);
        float rh = fmaxf(fabsf(y2 - y1), stroke_w);
        l.frame = lw_to_ca_rect(c->layers, rx, ry, rw, rh);
        l.backgroundColor = col;
        CGColorRelease(col);
        lw_scene_append(c->layers, l);
        return;
    }
    if (!c->cg) return;
    CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
    CGContextSetStrokeColorWithColor(c->cg, col);
    CGContextSetLineWidth(c->cg, stroke_w);
    CGContextBeginPath(c->cg);
    CGContextMoveToPoint(c->cg, x1, y1);
    CGContextAddLineToPoint(c->cg, x2, y2);
    CGContextStrokePath(c->cg);
    CGColorRelease(col);
}

void lw_ui_canvas_push_clip(LwCanvas *c, float x, float y, float w, float h, float r) {
    if (!c) return;
    if (c->layers) {
        CALayer *clipLayer = lw_next_rect_layer(c->layers);
        clipLayer.frame = lw_to_ca_rect(c->layers, x, y, fmaxf(0.0f, w), fmaxf(0.0f, h));
        clipLayer.cornerRadius = fmax(0.0, fmin((CGFloat)r, fmin((CGFloat)w, (CGFloat)h) * 0.5));
        clipLayer.masksToBounds = YES;
        lw_scene_append(c->layers, clipLayer);
        LwLayerContainer *cont = lw_next_container(c->layers, clipLayer, x, y, fmaxf(0.0f, h));
        [c->layers.stack addObject:cont];
        return;
    }
    if (!c->cg) return;
    CGContextSaveGState(c->cg);
    CGPathRef p = lw_create_round_path(CGRectMake(x, y, fmax(0.0f, w), fmax(0.0f, h)), r);
    CGContextAddPath(c->cg, p);
    CGContextClip(c->cg);
    CGPathRelease(p);
}

void lw_ui_canvas_pop_clip(LwCanvas *c) {
    if (!c) return;
    if (c->layers) {
        if (c->layers.stack.count > 1) {
            LwLayerContainer *top = c->layers.stack.lastObject;
            [top.layer setSublayers:top.children];
            [top.children removeAllObjects];
            [c->layers.stack removeLastObject];
        }
        return;
    }
    if (!c->cg) return;
    CGContextRestoreGState(c->cg);
}

static NSFont *lw_cached_font(float font_size, bool bold, bool mono, bool serif) {
    static NSCache<NSString *, NSFont *> *cache = nil;
    if (!cache) cache = [[NSCache alloc] init];
    NSString *key = [NSString stringWithFormat:@"%.1f-%d-%d-%d", font_size, bold, mono, serif];
    NSFont *f = [cache objectForKey:key];
    if (f) return f;
    if (mono) {
        f = [NSFont monospacedSystemFontOfSize:font_size weight:bold ? NSFontWeightSemibold : NSFontWeightRegular];
    } else if (serif) {
        f = [NSFont fontWithName:@"NewYork-Bold" size:font_size]
            ?: [NSFont fontWithName:@"Georgia-Bold" size:font_size]
            ?: [NSFont systemFontOfSize:font_size weight:NSFontWeightBold];
    } else {
        f = [NSFont systemFontOfSize:font_size weight:bold ? NSFontWeightSemibold : NSFontWeightRegular];
    }
    if (f) [cache setObject:f forKey:key];
    return f;
}

void lw_ui_canvas_draw_text(
    LwCanvas *c,
    const char *utf8,
    float x,
    float y,
    float w,
    float h,
    float font_size,
    bool bold,
    bool mono,
    bool serif,
    uint32_t rgb,
    float alpha,
    int32_t align
) {
    if (!c || !utf8 || utf8[0] == '\0' || w <= 1 || h <= 1 || alpha <= 0.001f) return;
    if (c->layers) {
        @autoreleasepool {
            NSString *str = [NSString stringWithUTF8String:utf8];
            if (!str || str.length == 0) return;
            NSFont *font = lw_cached_font(font_size, bold, mono, serif);
            CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
            CGSize sz = [str sizeWithAttributes:@{NSFontAttributeName: font}];
            CGFloat textH = ceil(font.ascender - font.descender) + 2.0;
            CGFloat boxW = fmin((CGFloat)w, ceil(sz.width) + 4.0);
            CGFloat boxH = fmin((CGFloat)h + 4.0, textH);
            CGFloat boxX = x;
            if (align == 1) {
                boxX = x + ((CGFloat)w - boxW) * 0.5;
            } else if (align == 2) {
                boxX = x + ((CGFloat)w - boxW);
            }
            CGFloat boxY = y + ((CGFloat)h - boxH) * 0.5;

            CATextLayer *tl = lw_next_text_layer(c->layers);
            tl.frame = lw_to_ca_rect(c->layers, (float)boxX, (float)boxY, (float)boxW, (float)boxH);
            tl.font = (__bridge CFTypeRef)font;
            tl.fontSize = font_size;
            tl.foregroundColor = col;
            tl.string = str;
            tl.alignmentMode = (align == 1) ? kCAAlignmentCenter : (align == 2 ? kCAAlignmentRight : kCAAlignmentLeft);
            CGColorRelease(col);
            lw_scene_append(c->layers, tl);
        }
        return;
    }
    if (!c->cg) return;
    @autoreleasepool {
        NSString *str = [NSString stringWithUTF8String:utf8];
        if (!str || str.length == 0) return;

        NSFont *font = lw_cached_font(font_size, bold, mono, serif);
        CGColorRef col = lw_cg_color(c->cs, rgb, alpha);
        NSDictionary *attrs = @{
            (NSString *)kCTFontAttributeName: (__bridge id)(__bridge CTFontRef)font,
            (NSString *)kCTForegroundColorAttributeName: (__bridge id)col
        };
        NSAttributedString *attrStr = [[NSAttributedString alloc] initWithString:str attributes:attrs];
        CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)attrStr);

        CGFloat ascent = 0, descent = 0, leading = 0;
        double line_w = CTLineGetTypographicBounds(line, &ascent, &descent, &leading);
        double draw_w = line_w;
        CTLineRef clipped_line = NULL;
        if (line_w > w && w > 12.0) {
            NSAttributedString *ell = [[NSAttributedString alloc] initWithString:@"..." attributes:attrs];
            CTLineRef token = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)ell);
            clipped_line = CTLineCreateTruncatedLine(line, w, kCTLineTruncationEnd, token);
            CFRelease(token);
            if (clipped_line) {
                draw_w = CTLineGetTypographicBounds(clipped_line, &ascent, &descent, &leading);
            }
        }
        CTLineRef final_line = clipped_line ? clipped_line : line;

        CGFloat draw_x = x;
        if (align == 1) {
            draw_x = x + (w - draw_w) * 0.5;
        } else if (align == 2) {
            draw_x = x + (w - draw_w);
        }
        CGFloat text_h = ascent + descent;
        CGFloat baseline_y = y + (h - text_h) * 0.5 + ascent;

        CGContextSaveGState(c->cg);
        CGContextClipToRect(c->cg, CGRectMake(x, y, w, h));
        CGContextSetTextMatrix(c->cg, CGAffineTransformMakeScale(1.0, -1.0));
        CGContextSetTextPosition(c->cg, draw_x, baseline_y);
        CTLineDraw(final_line, c->cg);
        CGContextRestoreGState(c->cg);

        if (clipped_line) CFRelease(clipped_line);
        CFRelease(line);
        CGColorRelease(col);
    }
}

LwImage *lw_ui_image_load_file(const char *path, uint32_t max_pixel_size) {
    if (!path) return NULL;
    uint32_t cap_px = max_pixel_size > 0 ? max_pixel_size : 960;
    @autoreleasepool {
        NSURL *u = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        NSDictionary *srcOpts = @{(__bridge NSString *)kCGImageSourceShouldCache: @NO};
        CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)u, (__bridge CFDictionaryRef)srcOpts);
        if (!src) return NULL;
        NSDictionary *opts = @{
            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
            (__bridge NSString *)kCGImageSourceShouldCacheImmediately: @NO,
            (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @(cap_px)
        };
        CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
        if (!img) img = CGImageSourceCreateImageAtIndex(src, 0, NULL);
        CFRelease(src);
        if (!img) return NULL;
        LwImage *out = (LwImage *)calloc(1, sizeof(LwImage));
        out->cg_img = img;
        out->w = (uint32_t)CGImageGetWidth(img);
        out->h = (uint32_t)CGImageGetHeight(img);
        return out;
    }
}

LwImage *lw_ui_image_load_bytes(const uint8_t *bytes, size_t len) {
    if (!bytes || len == 0) return NULL;
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:bytes length:len];
        CGImageSourceRef src = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
        if (!src) return NULL;
        NSDictionary *opts = @{
            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @96
        };
        CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
        if (!img) img = CGImageSourceCreateImageAtIndex(src, 0, NULL);
        CFRelease(src);
        if (!img) return NULL;
        LwImage *out = (LwImage *)calloc(1, sizeof(LwImage));
        out->cg_img = img;
        out->w = (uint32_t)CGImageGetWidth(img);
        out->h = (uint32_t)CGImageGetHeight(img);
        return out;
    }
}

void lw_ui_image_free(LwImage *img) {
    if (!img) return;
    if (img->cg_img) CGImageRelease(img->cg_img);
    free(img);
}

void lw_ui_image_size(const LwImage *img, uint32_t *out_w, uint32_t *out_h) {
    if (out_w) *out_w = img ? img->w : 0;
    if (out_h) *out_h = img ? img->h : 0;
}

void lw_ui_canvas_draw_image(
    LwCanvas *c,
    const LwImage *img,
    float x,
    float y,
    float w,
    float h,
    int32_t fit_mode,
    float radius,
    float alpha
) {
    if (!c || !img || !img->cg_img || w <= 0 || h <= 0 || alpha <= 0.001f) return;
    if (c->layers) {
        CALayer *l = lw_next_rect_layer(c->layers);
        l.frame = lw_to_ca_rect(c->layers, x, y, w, h);
        l.cornerRadius = fmax(0.0, fmin((CGFloat)radius, fmin((CGFloat)w, (CGFloat)h) * 0.5));
        l.masksToBounds = YES;
        l.opacity = alpha;
        l.contents = (__bridge id)img->cg_img;
        if (fit_mode == 0) {
            l.contentsGravity = kCAGravityResizeAspectFill;
        } else if (fit_mode == 1) {
            l.contentsGravity = kCAGravityResizeAspect;
        } else if (fit_mode == 3) {
            l.contentsGravity = ((CGFloat)img->w > w || (CGFloat)img->h > h) ? kCAGravityResizeAspect : kCAGravityCenter;
        } else {
            l.contentsGravity = kCAGravityResize;
        }
        lw_scene_append(c->layers, l);
        return;
    }
    if (!c->cg) return;
    CGFloat iw = fmax(1.0, (CGFloat)img->w);
    CGFloat ih = fmax(1.0, (CGFloat)img->h);
    CGRect dst = CGRectMake(x, y, w, h);

    if (fit_mode == 0) {
        CGFloat sc = fmax(w / iw, h / ih);
        CGFloat dw = iw * sc;
        CGFloat dh = ih * sc;
        dst = CGRectMake(x + (w - dw) * 0.5, y + (h - dh) * 0.5, dw, dh);
    } else if (fit_mode == 1) {
        CGFloat sc = fmin(w / iw, h / ih);
        CGFloat dw = iw * sc;
        CGFloat dh = ih * sc;
        dst = CGRectMake(x + (w - dw) * 0.5, y + (h - dh) * 0.5, dw, dh);
    } else if (fit_mode == 3) {
        CGFloat sc = fmin(1.0, fmin(w / iw, h / ih));
        CGFloat dw = iw * sc;
        CGFloat dh = ih * sc;
        dst = CGRectMake(x + (w - dw) * 0.5, y + (h - dh) * 0.5, dw, dh);
    }

    CGContextSaveGState(c->cg);
    CGPathRef clip = lw_create_round_path(CGRectMake(x, y, w, h), radius);
    CGContextAddPath(c->cg, clip);
    CGContextClip(c->cg);
    CGPathRelease(clip);

    CGContextTranslateCTM(c->cg, dst.origin.x, dst.origin.y + dst.size.height);
    CGContextScaleCTM(c->cg, 1.0, -1.0);
    CGContextSetAlpha(c->cg, alpha);
    CGContextSetInterpolationQuality(c->cg, kCGInterpolationMedium);
    CGContextDrawImage(c->cg, CGRectMake(0, 0, dst.size.width, dst.size.height), img->cg_img);
    CGContextRestoreGState(c->cg);
}

bool lw_ui_canvas_save_png(LwCanvas *c, const char *path) {
    if (!c || !c->cg || !path) return false;
    @autoreleasepool {
        CGImageRef snap = CGBitmapContextCreateImage(c->cg);
        if (!snap) return false;
        NSURL *u = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        CGImageDestinationRef dest = CGImageDestinationCreateWithURL(
            (__bridge CFURLRef)u,
            (__bridge CFStringRef)UTTypePNG.identifier,
            1,
            NULL
        );
        if (!dest) {
            CGImageRelease(snap);
            return false;
        }
        CGImageDestinationAddImage(dest, snap, NULL);
        bool ok = CGImageDestinationFinalize(dest);
        CFRelease(dest);
        CGImageRelease(snap);
        return ok;
    }
}

// ============================================================================
// Native AppKit Zero-Copy drawRect Window Host
// ============================================================================

static LwUiEventCallback g_ui_cb = NULL;
static void *g_ui_ctx = NULL;
static NSWindow *g_ui_win = nil;
static NSView *g_ui_view = nil;
static id g_ui_delegate = nil;
static LwLayerScene *g_layer_scene = nil;
static bool g_render_scheduled = false;

static void lw_emit_ui_event(LwUiEvent ev) {
    if (g_ui_cb) {
        g_ui_cb(g_ui_ctx, &ev);
    }
}

static void lw_render_layer_frame(void) {
    g_render_scheduled = false;
    if (!g_ui_view || !g_layer_scene || !g_ui_cb) return;
    @autoreleasepool {
        NSRect bounds = g_ui_view.bounds;
        uint32_t lw = (uint32_t)llround(fmax(1.0, bounds.size.width));
        uint32_t lh = (uint32_t)llround(fmax(1.0, bounds.size.height));
        CGFloat sc = (g_ui_win && g_ui_win.backingScaleFactor >= 1.0) ? g_ui_win.backingScaleFactor : 1.0;

        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        lw_layer_scene_begin(g_layer_scene, (CGFloat)lw, (CGFloat)lh, sc);
        LwCanvas transient = {
            .logical_w = lw,
            .logical_h = lh,
            .pixel_w = (uint32_t)llround((double)lw * sc),
            .pixel_h = (uint32_t)llround((double)lh * sc),
            .scale = (float)sc,
            .cg = NULL,
            .cs = lw_shared_srgb(),
            .layers = g_layer_scene,
            .owns_cg = false
        };
        LwUiEvent ev = {
            .kind = LW_UI_EV_RENDER,
            .width = lw,
            .height = lh,
            .scale = (float)sc,
            .canvas = &transient,
        };
        lw_emit_ui_event(ev);
        lw_layer_scene_end(g_layer_scene);
        [CATransaction commit];
    }
}

static uint32_t lw_extract_mods(NSEventModifierFlags flags) {
    uint32_t m = 0;
    if (flags & NSEventModifierFlagControl) m |= 1;
    if (flags & NSEventModifierFlagOption) m |= 2;
    if (flags & NSEventModifierFlagShift) m |= 4;
    if (flags & NSEventModifierFlagCommand) m |= 8;
    return m;
}

@interface LwStudioView : NSView <NSDraggingDestination>
@property (nonatomic, strong) NSTimer *tickTimer;
@end

@implementation LwStudioView

- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)wantsUpdateLayer { return NO; }

- (NSPoint)logicalPointFromEvent:(NSEvent *)event {
    return [self convertPoint:event.locationInWindow fromView:nil];
}

- (void)mouseMoved:(NSEvent *)event {
    NSPoint p = [self logicalPointFromEvent:event];
    LwUiEvent ev = {.kind = LW_UI_EV_MOUSE_MOVE, .x = (float)p.x, .y = (float)p.y};
    lw_emit_ui_event(ev);
}

- (void)mouseDragged:(NSEvent *)event {
    NSPoint p = [self logicalPointFromEvent:event];
    LwUiEvent ev = {.kind = LW_UI_EV_MOUSE_MOVE, .x = (float)p.x, .y = (float)p.y};
    lw_emit_ui_event(ev);
}

- (void)mouseDown:(NSEvent *)event {
    [self.window makeFirstResponder:self];
    NSPoint p = [self logicalPointFromEvent:event];
    LwUiEvent ev = {
        .kind = LW_UI_EV_MOUSE_DOWN,
        .x = (float)p.x,
        .y = (float)p.y,
        .modifiers = lw_extract_mods(event.modifierFlags)
    };
    lw_emit_ui_event(ev);
}

- (void)mouseUp:(NSEvent *)event {
    NSPoint p = [self logicalPointFromEvent:event];
    LwUiEvent ev = {
        .kind = LW_UI_EV_MOUSE_UP,
        .x = (float)p.x,
        .y = (float)p.y,
        .modifiers = lw_extract_mods(event.modifierFlags)
    };
    lw_emit_ui_event(ev);
}

- (void)scrollWheel:(NSEvent *)event {
    NSPoint p = [self logicalPointFromEvent:event];
    LwUiEvent ev = {
        .kind = LW_UI_EV_SCROLL,
        .x = (float)p.x,
        .y = (float)p.y,
        .delta_x = (float)event.scrollingDeltaX,
        .delta_y = (float)event.scrollingDeltaY,
    };
    lw_emit_ui_event(ev);
}

- (void)keyDown:(NSEvent *)event {
    uint32_t mods = lw_extract_mods(event.modifierFlags);
    const char *chars = event.characters ? [event.characters UTF8String] : "";
    LwUiEvent kev = {
        .kind = LW_UI_EV_KEY_DOWN,
        .key_code = event.keyCode,
        .modifiers = mods,
        .text = chars
    };
    lw_emit_ui_event(kev);

    if ((mods & (1 | 2 | 8)) == 0 && event.characters && event.characters.length > 0) {
        unichar ch = [event.characters characterAtIndex:0];
        if (ch >= 32 && ch != 127 && !(ch >= 0xF700 && ch <= 0xF8FF)) {
            LwUiEvent tev = {
                .kind = LW_UI_EV_TEXT_INPUT,
                .text = [event.characters UTF8String]
            };
            lw_emit_ui_event(tev);
        }
    }
}

- (void)paste:(id)sender {
    NSString *s = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
    if (s && s.length > 0) {
        LwUiEvent tev = {
            .kind = LW_UI_EV_TEXT_INPUT,
            .text = [s UTF8String]
        };
        lw_emit_ui_event(tev);
    }
}

- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    if ([[sender draggingPasteboard] canReadObjectForClasses:@[[NSURL class]] options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}]) {
        return NSDragOperationCopy;
    }
    return NSDragOperationNone;
}

- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    NSArray<NSURL *> *urls = [[sender draggingPasteboard] readObjectsForClasses:@[[NSURL class]] options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}];
    if (!urls || urls.count == 0) return NO;
    NSMutableArray<NSString *> *paths = [NSMutableArray array];
    for (NSURL *u in urls) {
        if (u.path) [paths addObject:u.path];
    }
    if (paths.count == 0) return NO;
    NSString *joined = [paths componentsJoinedByString:@"\n"];
    LwUiEvent ev = {.kind = LW_UI_EV_FILE_DROP, .text = [joined UTF8String]};
    lw_emit_ui_event(ev);
    return YES;
}

@end

@interface LwStudioDelegate : NSObject <NSApplicationDelegate, NSWindowDelegate>
@end

@implementation LwStudioDelegate

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    return YES;
}

- (void)windowDidBecomeKey:(NSNotification *)notification {
    LwUiEvent ev = {.kind = LW_UI_EV_FOCUS, .focused = true};
    lw_emit_ui_event(ev);
}

- (void)windowDidResignKey:(NSNotification *)notification {
    LwUiEvent ev = {.kind = LW_UI_EV_FOCUS, .focused = false};
    lw_emit_ui_event(ev);
    malloc_zone_pressure_relief(NULL, 0);
}

- (void)windowDidResize:(NSNotification *)notification {
    lw_render_layer_frame();
}

- (void)windowDidChangeBackingProperties:(NSNotification *)notification {
    lw_render_layer_frame();
}

- (void)windowWillClose:(NSNotification *)notification {
    LwUiEvent ev = {.kind = LW_UI_EV_CLOSE};
    lw_emit_ui_event(ev);
}

- (void)onTick:(NSTimer *)timer {
    LwUiEvent ev = {.kind = LW_UI_EV_TICK};
    lw_emit_ui_event(ev);
}

@end

static void lw_build_app_menu(NSString *appName) {
    NSMenu *menubar = [[NSMenu alloc] init];
    NSMenuItem *appMenuItem = [[NSMenuItem alloc] init];
    [menubar addItem:appMenuItem];
    NSMenu *appMenu = [[NSMenu alloc] initWithTitle:appName];
    [appMenu addItemWithTitle:[NSString stringWithFormat:@"Quit %@", appName]
                       action:@selector(terminate:)
                keyEquivalent:@"q"];
    [appMenuItem setSubmenu:appMenu];

    NSMenuItem *editMenuItem = [[NSMenuItem alloc] init];
    [menubar addItem:editMenuItem];
    NSMenu *editMenu = [[NSMenu alloc] initWithTitle:@"Edit"];
    [editMenu addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [editMenu addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [editMenu addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [editMenu addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    [editMenuItem setSubmenu:editMenu];

    [NSApp setMainMenu:menubar];
}

void lw_ui_host_run(
    const char *title,
    uint32_t width,
    uint32_t height,
    uint32_t run_for_secs,
    LwUiEventCallback cb,
    void *ctx
) {
    g_ui_cb = cb;
    g_ui_ctx = ctx;

    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        NSString *nsTitle = title ? [NSString stringWithUTF8String:title] : @"Lite Wallpaper";
        lw_build_app_menu(nsTitle);

        LwStudioDelegate *del = [[LwStudioDelegate alloc] init];
        g_ui_delegate = del;
        [NSApp setDelegate:del];

        NSRect frame = NSMakeRect(0, 0, fmax(1060.0, width), fmax(640.0, height));
        NSWindowStyleMask mask = NSWindowStyleMaskTitled |
                                 NSWindowStyleMaskClosable |
                                 NSWindowStyleMaskMiniaturizable |
                                 NSWindowStyleMaskResizable |
                                 NSWindowStyleMaskFullSizeContentView;
        NSWindow *win = [[NSWindow alloc] initWithContentRect:frame
                                                    styleMask:mask
                                                      backing:NSBackingStoreBuffered
                                                        defer:NO];
        win.title = nsTitle;
        win.titleVisibility = NSWindowTitleHidden;
        win.titlebarAppearsTransparent = YES;
        win.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        win.colorSpace = [NSColorSpace sRGBColorSpace];
        win.backgroundColor = [NSColor colorWithSRGBRed:0.02 green:0.02 blue:0.02 alpha:1.0];
        win.minSize = NSMakeSize(1020.0, 620.0);
        win.acceptsMouseMovedEvents = YES;
        win.delegate = del;
        [win center];

        LwStudioView *view = [[LwStudioView alloc] initWithFrame:NSMakeRect(0, 0, frame.size.width, frame.size.height)];
        CALayer *rootLayer = [CALayer layer];
        CALayer *sceneLayer = [CALayer layer];
        sceneLayer.geometryFlipped = NO;
        sceneLayer.frame = view.bounds;
        sceneLayer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
        [rootLayer addSublayer:sceneLayer];
        view.wantsLayer = YES;
        view.layer = rootLayer;
        [view registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
        win.contentView = view;
        [win makeFirstResponder:view];

        g_ui_win = win;
        g_ui_view = view;
        g_layer_scene = [[LwLayerScene alloc] initWithRoot:sceneLayer];

        lw_render_layer_frame();
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];

        view.tickTimer = [NSTimer scheduledTimerWithTimeInterval:0.05
                                                          target:del
                                                        selector:@selector(onTick:)
                                                        userInfo:nil
                                                         repeats:YES];

        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(400 * NSEC_PER_MSEC)), dispatch_get_main_queue(), ^{
            malloc_zone_pressure_relief(NULL, 0);
        });
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(2200 * NSEC_PER_MSEC)), dispatch_get_main_queue(), ^{
            malloc_zone_pressure_relief(NULL, 0);
        });

        if (run_for_secs > 0) {
            [NSTimer scheduledTimerWithTimeInterval:(double)run_for_secs repeats:NO block:^(NSTimer * _Nonnull t) {
                [NSApp terminate:nil];
            }];
        }

        [NSApp run];
    }
}

void lw_ui_host_request_redraw(void) {
    if (!g_ui_view || !g_layer_scene || g_render_scheduled) return;
    g_render_scheduled = true;
    dispatch_async(dispatch_get_main_queue(), ^{
        lw_render_layer_frame();
    });
}

void lw_ui_host_quit(void) {
    [NSApp terminate:nil];
}

bool lw_ui_clipboard_get_text(char *out_buf, size_t cap) {
    if (!out_buf || cap == 0) return false;
    out_buf[0] = '\0';
    @autoreleasepool {
        NSString *s = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
        if (!s || s.length == 0) return false;
        const char *u = [s UTF8String];
        if (!u) return false;
        strlcpy(out_buf, u, cap);
        return true;
    }
}
