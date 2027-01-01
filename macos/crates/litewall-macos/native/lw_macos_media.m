#import "lw_macos_bridge.h"

#import <AVFoundation/AVFoundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include <math.h>
#include <string.h>

static void lw_media_copy_cstr(char *dst, size_t cap, NSString *src) {
    if (!dst || cap == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    const char *utf8 = [src UTF8String];
    if (!utf8) {
        dst[0] = '\0';
        return;
    }
    strlcpy(dst, utf8, cap);
}

static void lw_fourcc_to_str(FourCharCode code, char out[32]) {
    uint8_t c[4] = {
        (uint8_t)((code >> 24) & 0xFF),
        (uint8_t)((code >> 16) & 0xFF),
        (uint8_t)((code >> 8) & 0xFF),
        (uint8_t)(code & 0xFF),
    };
    char raw[5] = {
        (char)(c[0] >= 32 && c[0] < 127 ? c[0] : '?'),
        (char)(c[1] >= 32 && c[1] < 127 ? c[1] : '?'),
        (char)(c[2] >= 32 && c[2] < 127 ? c[2] : '?'),
        (char)(c[3] >= 32 && c[3] < 127 ? c[3] : '?'),
        '\0'
    };
    if (strcmp(raw, "avc1") == 0) strlcpy(out, "h264", 32);
    else if (strcmp(raw, "hvc1") == 0 || strcmp(raw, "hev1") == 0) strlcpy(out, "hevc", 32);
    else if (strcmp(raw, "av01") == 0) strlcpy(out, "av1", 32);
    else if (strcmp(raw, "vp09") == 0) strlcpy(out, "vp9", 32);
    else strlcpy(out, raw, 32);
}

static bool lw_save_cgimage_png(CGImageRef img, const char *dst_png_path) {
    if (!img || !dst_png_path) return false;
    NSURL *dst_url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:dst_png_path]];
    if (!dst_url) return false;
    CGImageDestinationRef dest = CGImageDestinationCreateWithURL(
        (__bridge CFURLRef)dst_url,
        (__bridge CFStringRef)UTTypePNG.identifier,
        1,
        NULL
    );
    if (!dest) return false;
    CGImageDestinationAddImage(dest, img, NULL);
    bool ok = CGImageDestinationFinalize(dest);
    CFRelease(dest);
    return ok;
}

static bool lw_is_image_or_gif_ext(NSString *ext) {
    NSString *low = [ext lowercaseString];
    return [low isEqualToString:@"png"] ||
           [low isEqualToString:@"jpg"] ||
           [low isEqualToString:@"jpeg"] ||
           [low isEqualToString:@"bmp"] ||
           [low isEqualToString:@"webp"] ||
           [low isEqualToString:@"tif"] ||
           [low isEqualToString:@"tiff"] ||
           [low isEqualToString:@"heic"] ||
           [low isEqualToString:@"gif"];
}

void lw_macos_probe_media(const char *path, LwMediaInfo *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    if (!path) {
        strlcpy(out->reason, "Empty path", sizeof(out->reason));
        return;
    }

    @autoreleasepool {
        NSString *ns_path = [NSString stringWithUTF8String:path];
        if (!ns_path || ![[NSFileManager defaultManager] fileExistsAtPath:ns_path]) {
            strlcpy(out->reason, "File does not exist", sizeof(out->reason));
            return;
        }
        NSString *ext = [ns_path pathExtension];
        NSURL *url = [NSURL fileURLWithPath:ns_path];

        if (lw_is_image_or_gif_ext(ext)) {
            CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
            if (!src) {
                strlcpy(out->compatibility, "Unsupported", sizeof(out->compatibility));
                strlcpy(out->reason, "Could not decode image via ImageIO", sizeof(out->reason));
                return;
            }
            size_t count = CGImageSourceGetCount(src);
            if (count == 0) {
                CFRelease(src);
                strlcpy(out->compatibility, "Unsupported", sizeof(out->compatibility));
                strlcpy(out->reason, "Empty image container", sizeof(out->reason));
                return;
            }
            NSDictionary *props = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
            int w = [props[(__bridge NSString *)kCGImagePropertyPixelWidth] intValue];
            int h = [props[(__bridge NSString *)kCGImagePropertyPixelHeight] intValue];
            if (w <= 0 || h <= 0 || w > 16384 || h > 16384) {
                CFRelease(src);
                strlcpy(out->compatibility, "Unsupported", sizeof(out->compatibility));
                strlcpy(out->reason, "Image dimensions out of supported range", sizeof(out->reason));
                return;
            }
            out->ok = true;
            out->playable = true;
            out->width = (uint32_t)w;
            out->height = (uint32_t)h;
            if ([[ext lowercaseString] isEqualToString:@"gif"]) {
                double total_sec = 0.0;
                for (size_t i = 0; i < count; i++) {
                    NSDictionary *fp = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, i, NULL));
                    NSDictionary *gif = fp[(__bridge NSString *)kCGImagePropertyGIFDictionary];
                    double d = [gif[(__bridge NSString *)kCGImagePropertyGIFUnclampedDelayTime] doubleValue];
                    if (d <= 0.005) {
                        d = [gif[(__bridge NSString *)kCGImagePropertyGIFDelayTime] doubleValue];
                    }
                    if (d <= 0.005) d = 0.1;
                    total_sec += d;
                }
                out->seconds = total_sec;
                out->fps = total_sec > 0.0 ? ((double)count / total_sec) : 10.0;
                out->fps_num = (uint32_t)llround(out->fps);
                out->fps_den = 1;
                strlcpy(out->codec, "gif", sizeof(out->codec));
            } else {
                strlcpy(out->codec, "image", sizeof(out->codec));
            }
            strlcpy(out->compatibility, "Supported", sizeof(out->compatibility));
            CFRelease(src);
            return;
        }

        // Video probing via AVURLAsset
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:@{
            AVURLAssetPreferPreciseDurationAndTimingKey: @YES
        }];
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        __block NSArray<AVAssetTrack *> *tracks = nil;
        __block NSError *track_err = nil;
        [asset loadTracksWithMediaType:AVMediaTypeVideo completionHandler:^(NSArray<AVAssetTrack *> * _Nullable loaded, NSError * _Nullable err) {
            tracks = loaded;
            track_err = err;
            dispatch_semaphore_signal(sem);
        }];
        dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(8 * NSEC_PER_SEC)));

        if (!tracks || tracks.count == 0) {
            strlcpy(out->compatibility, "Optimize Needed", sizeof(out->compatibility));
            lw_media_copy_cstr(
                out->reason,
                sizeof(out->reason),
                track_err ? track_err.localizedDescription : @"No native AVFoundation video track found (convert MKV/WebM/AVI to MP4)"
            );
            return;
        }

        AVAssetTrack *track = tracks[0];
        // Load properties asynchronously
        dispatch_semaphore_t psem = dispatch_semaphore_create(0);
        [asset loadValuesAsynchronouslyForKeys:@[@"duration", @"playable"] completionHandler:^{
            dispatch_semaphore_signal(psem);
        }];
        dispatch_semaphore_wait(psem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5 * NSEC_PER_SEC)));

        CGSize nat = track.naturalSize;
        CGAffineTransform xf = track.preferredTransform;
        CGSize disp_size = CGSizeApplyAffineTransform(nat, xf);
        uint32_t w = (uint32_t)llround(fabs(disp_size.width));
        uint32_t h = (uint32_t)llround(fabs(disp_size.height));
        if (w == 0 || h == 0 || w > 7680 || h > 7680) {
            strlcpy(out->compatibility, "Unsupported", sizeof(out->compatibility));
            strlcpy(out->reason, "Unsupported video resolution", sizeof(out->reason));
            return;
        }

        double fps = track.nominalFrameRate > 0.0 ? (double)track.nominalFrameRate : 30.0;
        double secs = CMTimeGetSeconds(asset.duration);
        if (!isfinite(secs) || secs < 0.0) secs = 0.0;
        uint32_t bitrate = (uint32_t)llround(track.estimatedDataRate);

        NSArray *fmts = track.formatDescriptions;
        if (fmts.count > 0) {
            CMFormatDescriptionRef fd = (__bridge CMFormatDescriptionRef)fmts[0];
            FourCharCode sub = CMFormatDescriptionGetMediaSubType(fd);
            lw_fourcc_to_str(sub, out->codec);
        } else {
            strlcpy(out->codec, "video", sizeof(out->codec));
        }

        out->ok = true;
        out->playable = asset.playable ? true : false;
        out->width = w;
        out->height = h;
        out->fps = fps;
        out->fps_num = (uint32_t)llround(fps * 1000.0);
        out->fps_den = 1000;
        out->seconds = secs;
        out->bitrate = bitrate;
        if (out->playable) {
            strlcpy(out->compatibility, "Supported", sizeof(out->compatibility));
        } else {
            strlcpy(out->compatibility, "Optimize Needed", sizeof(out->compatibility));
            strlcpy(out->reason, "Video codec/container is not directly playable by AVFoundation", sizeof(out->reason));
        }
    }
}

bool lw_macos_extract_poster(const char *src_path, const char *dst_png_path, char *err_buf, size_t err_cap) {
    if (!src_path || !dst_png_path) {
        if (err_buf && err_cap) strlcpy(err_buf, "Invalid path", err_cap);
        return false;
    }

    @autoreleasepool {
        NSString *ns_src = [NSString stringWithUTF8String:src_path];
        NSURL *src_url = [NSURL fileURLWithPath:ns_src];
        NSString *ext = [ns_src pathExtension];

        if (lw_is_image_or_gif_ext(ext)) {
            CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)src_url, NULL);
            if (!src) {
                if (err_buf && err_cap) strlcpy(err_buf, "Failed to open image", err_cap);
                return false;
            }
            NSDictionary *opts = @{
                (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @1920,
                (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
                (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES
            };
            CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
            if (!img) {
                img = CGImageSourceCreateImageAtIndex(src, 0, NULL);
            }
            CFRelease(src);
            if (!img) {
                if (err_buf && err_cap) strlcpy(err_buf, "Failed to decode frame 0", err_cap);
                return false;
            }
            bool saved = lw_save_cgimage_png(img, dst_png_path);
            CGImageRelease(img);
            if (!saved && err_buf && err_cap) {
                strlcpy(err_buf, "Failed to write poster PNG", err_cap);
            }
            return saved;
        }

        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:src_url options:nil];
        AVAssetImageGenerator *gen = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
        gen.appliesPreferredTrackTransform = YES;
        gen.maximumSize = CGSizeMake(1920, 1080);

        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        __block CGImageRef frame = NULL;
        __block NSError *gen_err = nil;
        CMTime t0 = CMTimeMakeWithSeconds(0.0, 600);
        [gen generateCGImageAsynchronouslyForTime:t0 completionHandler:^(CGImageRef _Nullable image, CMTime actualTime, NSError * _Nullable error) {
            if (image) {
                frame = CGImageRetain(image);
            }
            gen_err = error;
            dispatch_semaphore_signal(sem);
        }];
        dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(10 * NSEC_PER_SEC)));

        if (!frame) {
            if (err_buf && err_cap) {
                lw_media_copy_cstr(err_buf, err_cap, gen_err ? gen_err.localizedDescription : @"Poster extraction timed out");
            }
            return false;
        }
        bool saved = lw_save_cgimage_png(frame, dst_png_path);
        CGImageRelease(frame);
        if (!saved && err_buf && err_cap) {
            strlcpy(err_buf, "Failed to save video poster PNG", err_cap);
        }
        return saved;
    }
}

bool lw_macos_optimize_video(
    const char *src_path,
    const char *dst_mp4_path,
    int32_t max_w,
    int32_t max_h,
    bool prefer_hevc,
    char *err_buf,
    size_t err_cap
) {
    if (!src_path || !dst_mp4_path) {
        if (err_buf && err_cap) strlcpy(err_buf, "Invalid optimizer path", err_cap);
        return false;
    }

    @autoreleasepool {
        NSURL *src_url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:src_path]];
        NSURL *dst_url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:dst_mp4_path]];
        [[NSFileManager defaultManager] removeItemAtURL:dst_url error:nil];

        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:src_url options:nil];
        NSString *preset = AVAssetExportPreset1920x1080;
        if (prefer_hevc && (max_w > 1920 || max_h > 1080)) {
            preset = AVAssetExportPresetHEVCHighestQuality;
        } else if (max_w > 0 && max_w <= 1280 && max_h > 0 && max_h <= 720) {
            preset = AVAssetExportPreset1280x720;
        } else if (max_w > 1920 || max_h > 1080) {
            preset = AVAssetExportPreset3840x2160;
        }

        AVAssetExportSession *session = [AVAssetExportSession exportSessionWithAsset:asset presetName:preset];
        if (!session) {
            session = [AVAssetExportSession exportSessionWithAsset:asset presetName:AVAssetExportPresetHighestQuality];
        }
        if (!session) {
            if (err_buf && err_cap) strlcpy(err_buf, "AVAssetExportSession unsupported for this source", err_cap);
            return false;
        }
        session.outputURL = dst_url;
        session.outputFileType = AVFileTypeMPEG4;
        session.shouldOptimizeForNetworkUse = YES;

        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        [session exportAsynchronouslyWithCompletionHandler:^{
            dispatch_semaphore_signal(sem);
        }];
        dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(300 * NSEC_PER_SEC)));

        if (session.status == AVAssetExportSessionStatusCompleted) {
            return true;
        }
        if (err_buf && err_cap) {
            lw_media_copy_cstr(
                err_buf,
                err_cap,
                session.error ? session.error.localizedDescription : @"Video optimization failed"
            );
        }
        return false;
    }
}
