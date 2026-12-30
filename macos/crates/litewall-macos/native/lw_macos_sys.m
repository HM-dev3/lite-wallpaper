#import "lw_macos_bridge.h"

#import <AppKit/AppKit.h>
#import <CoreAudio/CoreAudio.h>
#import <CoreGraphics/CoreGraphics.h>
#import <IOKit/IOKitLib.h>
#import <IOKit/ps/IOPSKeys.h>
#import <IOKit/ps/IOPowerSources.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include <dlfcn.h>
#include <errno.h>
#include <ifaddrs.h>
#include <mach/mach.h>
#include <mach/mach_host.h>
#include <malloc/malloc.h>
#include <net/if.h>
#include <net/if_dl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mount.h>
#include <sys/sysctl.h>
#include <unistd.h>

static void lw_copy_cstr(char *dst, size_t cap, NSString *src) {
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

int32_t lw_macos_flock_nb(int32_t fd) {
    if (flock(fd, LOCK_EX | LOCK_NB) == 0) {
        return 0;
    }
    if (errno == EWOULDBLOCK || errno == EAGAIN) {
        return 1; // already locked by another instance
    }
    return -1;
}

uint32_t lw_macos_getuid(void) {
    return (uint32_t)getuid();
}

bool lw_macos_pid_alive(uint32_t pid) {
    if (pid == 0) return false;
    return kill((pid_t)pid, 0) == 0 || errno == EPERM;
}

void lw_macos_install_sig_handlers(void (*handler)(int)) {
    signal(SIGINT, handler);
    signal(SIGTERM, handler);
    signal(SIGPIPE, SIG_IGN);
}

uint32_t lw_macos_probe_displays(LwDisplayInfo *out, uint32_t max_count) {
    if (!out || max_count == 0) return 0;

    @autoreleasepool {
        CGDirectDisplayID ids[32];
        uint32_t count = 0;
        if (CGGetActiveDisplayList(32, ids, &count) != kCGErrorSuccess || count == 0) {
            ids[0] = CGMainDisplayID();
            count = 1;
        }
        if (count > max_count) count = max_count;

        CGDirectDisplayID main_id = CGMainDisplayID();
        CGRect main_bounds = CGDisplayBounds(main_id);
        double primary_h = main_bounds.size.height;

        NSArray<NSScreen *> *screens = [NSScreen screens];
        for (uint32_t i = 0; i < count; i++) {
            CGDirectDisplayID did = ids[i];
            CGRect bounds = CGDisplayBounds(did);

            LwDisplayInfo *info = &out[i];
            memset(info, 0, sizeof(*info));
            info->display_id = did;
            info->x = (int32_t)llround(bounds.origin.x);
            info->y = (int32_t)llround(bounds.origin.y);
            info->width = (int32_t)llround(bounds.size.width);
            info->height = (int32_t)llround(bounds.size.height);
            info->work_x = info->x;
            info->work_y = info->y;
            info->work_w = info->width;
            info->work_h = info->height;
            info->scale = 1.0f;
            info->refresh_hz = 60;
            info->is_primary = (did == main_id);

            CGDisplayModeRef mode = CGDisplayCopyDisplayMode(did);
            if (mode) {
                double hz = CGDisplayModeGetRefreshRate(mode);
                if (hz > 1.0) {
                    info->refresh_hz = (uint32_t)llround(hz);
                }
                size_t pw = CGDisplayModeGetPixelWidth(mode);
                if (bounds.size.width > 0 && pw > 0) {
                    info->scale = (float)((double)pw / bounds.size.width);
                }
                CGDisplayModeRelease(mode);
            }

            NSString *name = nil;
            for (NSScreen *scr in screens) {
                NSNumber *num = scr.deviceDescription[@"NSScreenNumber"];
                if (num && [num unsignedIntValue] == did) {
                    info->scale = (float)scr.backingScaleFactor;
                    NSRect vf = scr.visibleFrame;
                    info->work_x = (int32_t)llround(vf.origin.x);
                    info->work_y = (int32_t)llround(primary_h - (vf.origin.y + vf.size.height));
                    info->work_w = (int32_t)llround(vf.size.width);
                    info->work_h = (int32_t)llround(vf.size.height);
                    if ([scr respondsToSelector:@selector(localizedName)]) {
                        name = scr.localizedName;
                    }
                    if ([scr respondsToSelector:@selector(maximumFramesPerSecond)]) {
                        NSInteger max_fps = scr.maximumFramesPerSecond;
                        if (max_fps > 0 && info->refresh_hz == 60) {
                            info->refresh_hz = (uint32_t)max_fps;
                        }
                    }
                    break;
                }
            }
            if (!name || name.length == 0) {
                name = info->is_primary
                    ? @"Built-in Display"
                    : [NSString stringWithFormat:@"Display %u", did];
            }
            lw_copy_cstr(info->name, sizeof(info->name), name);
        }
        return count;
    }
}

static bool lw_query_other_audio_running(uint32_t self_pid) {
    NSOperatingSystemVersion mac142 = {14, 2, 0};
    if ([[NSProcessInfo processInfo] isOperatingSystemAtLeastVersion:mac142]) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
        AudioObjectPropertyAddress plist_addr = {
            kAudioHardwarePropertyProcessObjectList,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain
        };
        UInt32 plist_size = 0;
        if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &plist_addr, 0, NULL, &plist_size) == noErr && plist_size > 0) {
            uint32_t pcount = plist_size / sizeof(AudioObjectID);
            if (pcount > 128) pcount = 128;
            AudioObjectID procs[128];
            plist_size = pcount * sizeof(AudioObjectID);
            if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &plist_addr, 0, NULL, &plist_size, procs) == noErr) {
                pcount = plist_size / sizeof(AudioObjectID);
                for (uint32_t i = 0; i < pcount; i++) {
                    AudioObjectPropertyAddress pid_addr = {
                        kAudioProcessPropertyPID,
                        kAudioObjectPropertyScopeGlobal,
                        kAudioObjectPropertyElementMain
                    };
                    pid_t pid = 0;
                    UInt32 pid_sz = sizeof(pid);
                    if (AudioObjectGetPropertyData(procs[i], &pid_addr, 0, NULL, &pid_sz, &pid) != noErr) {
                        continue;
                    }
                    if ((uint32_t)pid == self_pid || pid <= 0) {
                        continue;
                    }
                    AudioObjectPropertyAddress run_addr = {
                        kAudioProcessPropertyIsRunningOutput,
                        kAudioObjectPropertyScopeGlobal,
                        kAudioObjectPropertyElementMain
                    };
                    UInt32 running_out = 0;
                    UInt32 run_sz = sizeof(running_out);
                    if (AudioObjectGetPropertyData(procs[i], &run_addr, 0, NULL, &run_sz, &running_out) == noErr && running_out != 0) {
                        return true;
                    }
                }
                return false;
            }
        }
#pragma clang diagnostic pop
    }

    AudioObjectPropertyAddress addr = {
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    UInt32 data_size = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &addr, 0, NULL, &data_size) != noErr || data_size == 0) {
        return false;
    }
    uint32_t count = data_size / sizeof(AudioDeviceID);
    if (count > 64) count = 64;
    AudioDeviceID devices[64];
    data_size = count * sizeof(AudioDeviceID);
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &data_size, devices) != noErr) {
        return false;
    }
    count = data_size / sizeof(AudioDeviceID);

    for (uint32_t i = 0; i < count; i++) {
        // Only check devices with output streams
        AudioObjectPropertyAddress out_addr = {
            kAudioDevicePropertyStreams,
            kAudioDevicePropertyScopeOutput,
            kAudioObjectPropertyElementMain
        };
        UInt32 stream_size = 0;
        if (AudioObjectGetPropertyDataSize(devices[i], &out_addr, 0, NULL, &stream_size) != noErr || stream_size == 0) {
            continue;
        }
        AudioObjectPropertyAddress run_addr = {
            kAudioDevicePropertyDeviceIsRunningSomewhere,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain
        };
        UInt32 running = 0;
        UInt32 run_size = sizeof(running);
        if (AudioObjectGetPropertyData(devices[i], &run_addr, 0, NULL, &run_size, &running) == noErr && running != 0) {
            return true;
        }
    }
    return false;
}

static void lw_query_battery(bool *on_battery, uint8_t *pct) {
    *on_battery = false;
    *pct = 100;
    CFTypeRef info = IOPSCopyPowerSourcesInfo();
    if (!info) return;
    CFArrayRef list = IOPSCopyPowerSourcesList(info);
    if (!list) {
        CFRelease(info);
        return;
    }
    CFIndex count = CFArrayGetCount(list);
    for (CFIndex i = 0; i < count; i++) {
        CFTypeRef ps = CFArrayGetValueAtIndex(list, i);
        CFDictionaryRef desc = IOPSGetPowerSourceDescription(info, ps);
        if (!desc) continue;
        CFStringRef state = CFDictionaryGetValue(desc, CFSTR(kIOPSPowerSourceStateKey));
        if (state && CFStringCompare(state, CFSTR(kIOPSBatteryPowerValue), 0) == kCFCompareEqualTo) {
            *on_battery = true;
        }
        CFNumberRef cap = CFDictionaryGetValue(desc, CFSTR(kIOPSCurrentCapacityKey));
        CFNumberRef max_cap = CFDictionaryGetValue(desc, CFSTR(kIOPSMaxCapacityKey));
        int cur_v = 100, max_v = 100;
        if (cap && max_cap &&
            CFNumberGetValue(cap, kCFNumberIntType, &cur_v) &&
            CFNumberGetValue(max_cap, kCFNumberIntType, &max_v) &&
            max_v > 0) {
            int p = (cur_v * 100) / max_v;
            if (p < 0) p = 0;
            if (p > 100) p = 100;
            *pct = (uint8_t)p;
        }
    }
    CFRelease(list);
    CFRelease(info);
}

void lw_macos_query_env(LwEnvSnapshot *out, uint32_t self_pid) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    out->battery_pct = 100;

    @autoreleasepool {
        // Appearance (Light vs Dark)
        NSString *style = [[NSUserDefaults standardUserDefaults] stringForKey:@"AppleInterfaceStyle"];
        out->is_light = !(style && [style caseInsensitiveCompare:@"Dark"] == NSOrderedSame);

        // Screen lock state via CGSession
        CFDictionaryRef sess = CGSessionCopyCurrentDictionary();
        if (sess) {
            CFBooleanRef locked = CFDictionaryGetValue(sess, CFSTR("CGSSessionScreenIsLocked"));
            if (locked && CFGetTypeID(locked) == CFBooleanGetTypeID()) {
                out->screen_locked = CFBooleanGetValue(locked);
            }
            CFRelease(sess);
        }

        // Display sleep check (main display)
        out->display_sleeping = CGDisplayIsAsleep(CGMainDisplayID());

        // Battery & Low Power mode
        lw_query_battery(&out->on_battery, &out->battery_pct);
        if ([[NSProcessInfo processInfo] respondsToSelector:@selector(isLowPowerModeEnabled)]) {
            out->power_saver = [[NSProcessInfo processInfo] isLowPowerModeEnabled];
        }

        // CoreAudio running state (excluding self_pid on macOS 14.2+)
        out->other_audio_active = lw_query_other_audio_running(self_pid);

        // Frontmost application
        NSRunningApplication *front = [[NSWorkspace sharedWorkspace] frontmostApplication];
        BOOL front_is_finder = NO;
        if (front) {
            NSString *name = front.localizedName ?: front.executableURL.lastPathComponent;
            lw_copy_cstr(out->frontmost_app, sizeof(out->frontmost_app), name);
            front_is_finder = (front.bundleIdentifier && [front.bundleIdentifier isEqualToString:@"com.apple.finder"]) ||
                              (name && [name isEqualToString:@"Finder"]);
        }

        // Window list for fullscreen, desktop coverage, and visible apps (Z-order: front to back)
        CGDirectDisplayID displays[8];
        uint32_t dcount = 0;
        if (CGGetActiveDisplayList(8, displays, &dcount) != kCGErrorSuccess || dcount == 0) {
            displays[0] = CGMainDisplayID();
            dcount = 1;
        }
        BOOL saw_first_normal_win = NO;
        BOOL first_normal_is_finder = NO;
        CFArrayRef win_list = CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
            kCGNullWindowID
        );
        if (win_list) {
            NSMutableArray<NSString *> *vis = [NSMutableArray array];
            CFIndex n = CFArrayGetCount(win_list);
            for (CFIndex i = 0; i < n; i++) {
                NSDictionary *w = (__bridge NSDictionary *)CFArrayGetValueAtIndex(win_list, i);
                NSNumber *owner_pid = w[(__bridge NSString *)kCGWindowOwnerPID];
                if (owner_pid && [owner_pid unsignedIntValue] == self_pid) {
                    continue;
                }
                NSNumber *layer_num = w[(__bridge NSString *)kCGWindowLayer];
                int layer = layer_num ? [layer_num intValue] : 0;
                if (layer != 0) {
                    continue;
                }
                NSNumber *alpha_num = w[(__bridge NSString *)kCGWindowAlpha];
                if (alpha_num && [alpha_num doubleValue] <= 0.01) {
                    continue;
                }
                NSNumber *onscreen_num = w[(__bridge NSString *)kCGWindowIsOnscreen];
                if (onscreen_num && ![onscreen_num boolValue]) {
                    continue;
                }
                NSString *owner = w[(__bridge NSString *)kCGWindowOwnerName];
                if (!owner || owner.length == 0) continue;
                if ([owner isEqualToString:@"Dock"] ||
                    [owner isEqualToString:@"Window Server"] ||
                    [owner isEqualToString:@"WindowServer"] ||
                    [owner isEqualToString:@"WindowManager"] ||
                    [owner isEqualToString:@"Wallpaper"] ||
                    [owner isEqualToString:@"SystemUIServer"] ||
                    [owner isEqualToString:@"Control Center"] ||
                    [owner isEqualToString:@"Control Centre"] ||
                    [owner isEqualToString:@"Notification Center"] ||
                    [owner isEqualToString:@"Notification Centre"] ||
                    [owner isEqualToString:@"Spotlight"] ||
                    [owner isEqualToString:@"Screenshot"] ||
                    [owner isEqualToString:@"screencaptureui"] ||
                    [owner isEqualToString:@"UniversalControl"] ||
                    [owner isEqualToString:@"TextInputMenuAgent"] ||
                    [owner isEqualToString:@"CoreServicesUIAgent"] ||
                    [owner isEqualToString:@"UserNotificationCenter"] ||
                    [owner isEqualToString:@"OSDUIHelper"] ||
                    [owner isEqualToString:@"Lite Wallpaper"] ||
                    [owner isEqualToString:@"LiteWallpaper"]) {
                    continue;
                }

                NSDictionary *bdict = w[(__bridge NSString *)kCGWindowBounds];
                CGRect wb = CGRectZero;
                if (!bdict || !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bdict, &wb)) {
                    continue;
                }
                if (wb.size.width < 32 || wb.size.height < 32) {
                    continue;
                }

                if ([owner isEqualToString:@"Finder"]) {
                    NSString *win_name = w[(__bridge NSString *)kCGWindowName];
                    if (!win_name || win_name.length == 0) {
                        continue;
                    }
                    BOOL finder_backdrop = NO;
                    for (uint32_t d = 0; d < dcount; d++) {
                        CGRect db = CGDisplayBounds(displays[d]);
                        if (wb.size.width >= db.size.width * 0.98 &&
                            wb.size.height >= db.size.height * 0.98) {
                            finder_backdrop = YES;
                            break;
                        }
                    }
                    if (finder_backdrop) {
                        continue;
                    }
                }

                double win_area = (double)wb.size.width * (double)wb.size.height;
                double vis_area = 0.0;
                CGFloat max_iw = 0.0;
                CGFloat max_ih = 0.0;
                BOOL covers_full_display = NO;
                for (uint32_t d = 0; d < dcount; d++) {
                    CGRect db = CGDisplayBounds(displays[d]);
                    CGRect inter = CGRectIntersection(wb, db);
                    if (!CGRectIsNull(inter) && inter.size.width > 0 && inter.size.height > 0) {
                        vis_area += (double)inter.size.width * (double)inter.size.height;
                        if (inter.size.width > max_iw) max_iw = inter.size.width;
                        if (inter.size.height > max_ih) max_ih = inter.size.height;
                        if (inter.size.width >= db.size.width * 0.98 &&
                            inter.size.height >= db.size.height * 0.98) {
                            covers_full_display = YES;
                        }
                    }
                }
                // Ignore windows off-screen or pushed to screen margins (e.g. Reveal Desktop)
                if (max_iw < 48.0 || max_ih < 48.0 || win_area <= 0.0 || vis_area < win_area * 0.20) {
                    continue;
                }

                if (!saw_first_normal_win) {
                    saw_first_normal_win = YES;
                    first_normal_is_finder = [owner isEqualToString:@"Finder"];
                }

                if (![vis containsObject:owner]) {
                    [vis addObject:owner];
                }

                if (covers_full_display) {
                    out->has_fullscreen = true;
                }

                if (out->covered_rect_count < 32) {
                    LwRect *r = &out->covered_rects[out->covered_rect_count++];
                    r->left = (int32_t)llround(wb.origin.x);
                    r->top = (int32_t)llround(wb.origin.y);
                    r->right = (int32_t)llround(wb.origin.x + wb.size.width);
                    r->bottom = (int32_t)llround(wb.origin.y + wb.size.height);
                }
            }
            if (vis.count > 0) {
                lw_copy_cstr(out->visible_apps, sizeof(out->visible_apps), [vis componentsJoinedByString:@"\n"]);
            }
            CFRelease(win_list);
        }
        out->desktop_focused = !saw_first_normal_win || (front_is_finder && !first_normal_is_finder);
    }
}

static void lw_query_gpu_stats(float *gpu_pct, uint64_t *vram_used, uint64_t *vram_total, char *gpu_name, size_t name_cap) {
    *gpu_pct = 0.0f;
    *vram_used = 0;
    *vram_total = 0;

    @autoreleasepool {
        CFMutableDictionaryRef match = IOServiceMatching("IOAccelerator");
        if (!match) return;
        io_iterator_t iter = 0;
        if (IOServiceGetMatchingServices(kIOMainPortDefault, match, &iter) != KERN_SUCCESS) {
            return;
        }
        io_object_t service = 0;
        while ((service = IOIteratorNext(iter)) != 0) {
            CFMutableDictionaryRef props = NULL;
            if (IORegistryEntryCreateCFProperties(service, &props, kCFAllocatorDefault, 0) == KERN_SUCCESS && props) {
                NSDictionary *dict = (__bridge NSDictionary *)props;
                NSString *model = dict[@"model"];
                if (model && gpu_name[0] == '\0') {
                    lw_copy_cstr(gpu_name, name_cap, model);
                }
                NSDictionary *perf = dict[@"PerformanceStatistics"];
                if ([perf isKindOfClass:[NSDictionary class]]) {
                    NSNumber *util = perf[@"Device Utilization %"]
                        ?: perf[@"GPU Activity(%)"]
                        ?: perf[@"Renderer Utilization %"];
                    if (util) {
                        *gpu_pct = [util floatValue];
                    }
                    NSNumber *in_use = perf[@"In use system memory"] ?: perf[@"vramUsedBytes"];
                    NSNumber *alloc = perf[@"Alloc system memory"] ?: perf[@"vramTotalBytes"];
                    if (in_use) *vram_used = [in_use unsignedLongLongValue];
                    if (alloc) *vram_total = [alloc unsignedLongLongValue];
                }
                CFRelease(props);
            }
            IOObjectRelease(service);
            if (*gpu_pct > 0.0f || gpu_name[0] != '\0') break;
        }
        IOObjectRelease(iter);
    }
}

static uint64_t lw_query_self_footprint(void) {
    task_vm_info_data_t vm_info;
    mach_msg_type_number_t vm_count = TASK_VM_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&vm_info, &vm_count) == KERN_SUCCESS) {
        return vm_info.phys_footprint;
    }
    mach_task_basic_info_data_t info;
    mach_msg_type_number_t count = MACH_TASK_BASIC_INFO_COUNT;
    if (task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&info, &count) == KERN_SUCCESS) {
        return info.resident_size;
    }
    return 0;
}

void lw_macos_telemetry_lite(LwTelemetry *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    out->process_rss_bytes = lw_query_self_footprint();
    out->total_ram_bytes = [[NSProcessInfo processInfo] physicalMemory];
    out->logical_cpus = (uint32_t)[[NSProcessInfo processInfo] processorCount];
}

void lw_macos_reclaim_memory(void) {
    malloc_zone_pressure_relief(NULL, 0);
}

void lw_macos_telemetry(LwTelemetry *out, uint32_t target_pid) {
    if (!out) return;
    memset(out, 0, sizeof(*out));

    if (target_pid == 0 || target_pid == (uint32_t)getpid()) {
        out->process_rss_bytes = lw_query_self_footprint();
    }

    // Physical RAM & CPUs
    uint64_t total_mem = [[NSProcessInfo processInfo] physicalMemory];
    out->total_ram_bytes = total_mem;
    out->logical_cpus = (uint32_t)[[NSProcessInfo processInfo] processorCount];

    vm_statistics64_data_t vm_stat;
    mach_msg_type_number_t vm_count = HOST_VM_INFO64_COUNT;
    vm_size_t page_size = 4096;
    host_page_size(mach_host_self(), &page_size);
    if (host_statistics64(mach_host_self(), HOST_VM_INFO64, (host_info64_t)&vm_stat, &vm_count) == KERN_SUCCESS) {
        uint64_t used = ((uint64_t)vm_stat.active_count +
                         (uint64_t)vm_stat.wire_count +
                         (uint64_t)vm_stat.compressor_page_count) * (uint64_t)page_size;
        out->used_ram_bytes = used > total_mem ? total_mem : used;
    }

    // System CPU delta across static snapshot
    static uint64_t prev_user = 0, prev_sys = 0, prev_idle = 0, prev_nice = 0;
    host_cpu_load_info_data_t cpu_load;
    mach_msg_type_number_t cpu_count = HOST_CPU_LOAD_INFO_COUNT;
    if (host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, (host_info_t)&cpu_load, &cpu_count) == KERN_SUCCESS) {
        uint64_t u = cpu_load.cpu_ticks[CPU_STATE_USER];
        uint64_t s = cpu_load.cpu_ticks[CPU_STATE_SYSTEM];
        uint64_t id = cpu_load.cpu_ticks[CPU_STATE_IDLE];
        uint64_t n = cpu_load.cpu_ticks[CPU_STATE_NICE];
        uint64_t du = u >= prev_user ? u - prev_user : 0;
        uint64_t ds = s >= prev_sys ? s - prev_sys : 0;
        uint64_t did = id >= prev_idle ? id - prev_idle : 0;
        uint64_t dn = n >= prev_nice ? n - prev_nice : 0;
        uint64_t tot = du + ds + did + dn;
        if (prev_user + prev_sys + prev_idle + prev_nice > 0 && tot > 0) {
            out->cpu_pct = (float)(((double)(du + ds + dn) * 100.0) / (double)tot);
        }
        prev_user = u;
        prev_sys = s;
        prev_idle = id;
        prev_nice = n;
    }

    uint64_t freq_hz = 0;
    size_t freq_sz = sizeof(freq_hz);
    if (sysctlbyname("hw.cpufrequency", &freq_hz, &freq_sz, NULL, 0) == 0 && freq_hz > 0) {
        out->cpu_ghz = (float)((double)freq_hz / 1e9);
    } else {
        out->cpu_ghz = 3.2f;
    }

    // GPU stats
    lw_query_gpu_stats(&out->gpu_pct, &out->gpu_vram_used_bytes, &out->gpu_vram_total_bytes, out->gpu_name, sizeof(out->gpu_name));
    if (out->gpu_name[0] == '\0') {
        strlcpy(out->gpu_name, "Apple Silicon GPU", sizeof(out->gpu_name));
    }

    // Network cumulative bytes
    struct ifaddrs *ifap = NULL;
    if (getifaddrs(&ifap) == 0 && ifap) {
        for (struct ifaddrs *ifa = ifap; ifa != NULL; ifa = ifa->ifa_next) {
            if (!ifa->ifa_addr || ifa->ifa_addr->sa_family != AF_LINK) continue;
            if ((ifa->ifa_flags & IFF_LOOPBACK) != 0) continue;
            if (!ifa->ifa_data) continue;
            struct if_data *ifd = (struct if_data *)ifa->ifa_data;
            out->net_rx_bytes += (uint64_t)ifd->ifi_ibytes;
            out->net_tx_bytes += (uint64_t)ifd->ifi_obytes;
        }
        freeifaddrs(ifap);
    }

    // Disk capacity
    struct statfs fs;
    if (statfs("/", &fs) == 0) {
        out->disk_free_bytes = (uint64_t)fs.f_bavail * (uint64_t)fs.f_bsize;
        out->disk_total_bytes = (uint64_t)fs.f_blocks * (uint64_t)fs.f_bsize;
    }
}

bool lw_macos_open_url(const char *url) {
    if (!url) return false;
    @autoreleasepool {
        NSURL *u = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
        if (!u) return false;
        return [[NSWorkspace sharedWorkspace] openURL:u];
    }
}

bool lw_macos_reveal_in_finder(const char *path) {
    if (!path) return false;
    @autoreleasepool {
        NSURL *u = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        if (!u) return false;
        [[NSWorkspace sharedWorkspace] activateFileViewerSelectingURLs:@[u]];
        return true;
    }
}

bool lw_macos_pick_files(bool allow_multi, bool videos, bool images, bool gifs, char *out_buf, size_t cap) {
    if (!out_buf || cap == 0) return false;
    out_buf[0] = '\0';

    __block BOOL ok = NO;
    void (^run_panel)(void) = ^{
        @autoreleasepool {
            [NSApplication sharedApplication];
            NSOpenPanel *panel = [NSOpenPanel openPanel];
            panel.canChooseFiles = YES;
            panel.canChooseDirectories = NO;
            panel.allowsMultipleSelection = allow_multi ? YES : NO;
            panel.resolvesAliases = YES;

            NSMutableArray<UTType *> *types = [NSMutableArray array];
            if (videos) {
                [types addObject:UTTypeMovie];
                [types addObject:UTTypeMPEG4Movie];
                [types addObject:UTTypeQuickTimeMovie];
                UTType *mkv = [UTType typeWithFilenameExtension:@"mkv"];
                if (mkv) [types addObject:mkv];
                UTType *webm = [UTType typeWithFilenameExtension:@"webm"];
                if (webm) [types addObject:webm];
            }
            if (gifs) {
                [types addObject:UTTypeGIF];
            }
            if (images) {
                [types addObject:UTTypeImage];
            }
            if (types.count > 0) {
                panel.allowedContentTypes = types;
            }

            if ([panel runModal] == NSModalResponseOK) {
                NSMutableArray<NSString *> *paths = [NSMutableArray array];
                for (NSURL *u in panel.URLs) {
                    if (u.isFileURL && u.path) {
                        [paths addObject:u.path];
                    }
                }
                if (paths.count > 0) {
                    NSString *joined = [paths componentsJoinedByString:@"\n"];
                    lw_copy_cstr(out_buf, cap, joined);
                    ok = YES;
                }
            }
        }
    };

    if ([NSThread isMainThread]) {
        run_panel();
    } else {
        dispatch_sync(dispatch_get_main_queue(), run_panel);
    }
    return ok ? true : false;
}

bool lw_macos_snapshot_desktop_wallpapers(char *out_json, size_t cap) {
    if (!out_json || cap == 0) return false;
    @autoreleasepool {
        NSMutableArray *items = [NSMutableArray array];
        for (NSScreen *scr in [NSScreen screens]) {
            NSNumber *num = scr.deviceDescription[@"NSScreenNumber"];
            uint32_t did = num ? [num unsignedIntValue] : 0;
            NSURL *url = [[NSWorkspace sharedWorkspace] desktopImageURLForScreen:scr];
            if (url && url.path) {
                [items addObject:@{
                    @"display_id": @(did),
                    @"path": url.path
                }];
            }
        }
        NSData *data = [NSJSONSerialization dataWithJSONObject:items options:0 error:nil];
        if (!data) return false;
        NSString *str = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
        lw_copy_cstr(out_json, cap, str);
        return true;
    }
}

bool lw_macos_set_desktop_wallpaper(const char *image_path, uint32_t display_id) {
    if (!image_path) return false;
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:image_path]];
        if (!url) return false;
        BOOL any_ok = NO;
        for (NSScreen *scr in [NSScreen screens]) {
            NSNumber *num = scr.deviceDescription[@"NSScreenNumber"];
            uint32_t did = num ? [num unsignedIntValue] : 0;
            if (display_id == 0 || did == display_id) {
                NSError *err = nil;
                if ([[NSWorkspace sharedWorkspace] setDesktopImageURL:url forScreen:scr options:@{} error:&err]) {
                    any_ok = YES;
                }
            }
        }
        return any_ok ? true : false;
    }
}

bool lw_macos_lock_screen_now(void) {
    void *handle = dlopen("/System/Library/PrivateFrameworks/login.framework/Versions/Current/login", RTLD_LAZY);
    if (handle) {
        typedef void (*LockFn)(void);
        LockFn fn = (LockFn)dlsym(handle, "SACLockScreenImmediate");
        if (fn) {
            fn();
            return true;
        }
    }
    return false;
}

void lw_macos_copy_to_clipboard(const char *text) {
    if (!text) return;
    @autoreleasepool {
        NSString *str = [NSString stringWithUTF8String:text];
        if (!str) return;
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        [pb setString:str forType:NSPasteboardTypeString];
    }
}
