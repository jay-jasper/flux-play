// What FluxPlay asks of macOS itself: windows, the Dock, what the system tells of locking and sound,
// the desktop's picture, the camera (Apple Vision) and the microphone. Pictures of the camera are
// looked at in memory and go nowhere.

#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreAudio/CoreAudio.h>
#import <CoreMedia/CoreMedia.h>
#import <Vision/Vision.h>
#import <stdatomic.h>

typedef void (*FluxVisionCallback)(const char *kind, const char *name, int count);

static FluxVisionCallback g_system_cb = NULL;
static id g_lock_observer = nil;
static BOOL g_audio_listener_installed = NO;

// How asking for the camera or the microphone ended. As `Device` in privacy.rs.
enum { FluxOn = 0, FluxDenied = 1, FluxMissing = 2, FluxTakenBack = 3 };

/// Notes the wish `turn`; wishes may arrive in another order than they were made in.
static void flux_hear(_Atomic int64_t *last, int64_t turn) {
    int64_t now = atomic_load(last);
    while (now < turn && !atomic_compare_exchange_weak(last, &now, turn)) {}
}

/// Asks the user once for `type` and waits for the answer. Not on the main thread.
static bool flux_allowed(AVMediaType type) {
    AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:type];
    if (status == AVAuthorizationStatusAuthorized) return true;
    if (status != AVAuthorizationStatusNotDetermined) return false;
    dispatch_semaphore_t answered = dispatch_semaphore_create(0);
    __block BOOL yes = NO;
    [AVCaptureDevice requestAccessForMediaType:type completionHandler:^(BOOL granted) {
        yes = granted;
        dispatch_semaphore_signal(answered);
    }];
    dispatch_semaphore_wait(answered, DISPATCH_TIME_FOREVER);
    return yes;
}

/// Runs `work` on the main thread and waits for it a while: whether it ran.
static bool flux_on_main(void (^work)(void)) {
    if ([NSThread isMainThread]) {
        work();
        return true;
    }
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(dispatch_get_main_queue(), ^{
        work();
        dispatch_semaphore_signal(done);
    });
    return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)) == 0;
}

static char *flux_copy(NSString *text) {
    return strdup(text.UTF8String ?: "");
}

void flux_macos_free(char *text) {
    free(text);
}

// ---------------- Windows and the Dock ----------------

void flux_macos_set_window_alpha(double alpha) {
    double clamped = alpha < 0.20 ? 0.20 : (alpha > 1.0 ? 1.0 : alpha);
    dispatch_async(dispatch_get_main_queue(), ^{
        for (NSWindow *win in [NSApp windows]) {
            [win setAlphaValue:(CGFloat)clamped];
        }
    });
}

void flux_macos_set_click_through(bool enabled) {
    dispatch_async(dispatch_get_main_queue(), ^{
        for (NSWindow *win in [NSApp windows]) {
            [win setIgnoresMouseEvents:enabled];
        }
    });
}

void flux_macos_set_dock_hidden(bool hidden) {
    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindowCollectionBehavior managedFlags =
            NSWindowCollectionBehaviorManaged |
            NSWindowCollectionBehaviorParticipatesInCycle;
        NSWindowCollectionBehavior stealthFlags =
            NSWindowCollectionBehaviorTransient |
            NSWindowCollectionBehaviorIgnoresCycle |
            NSWindowCollectionBehaviorStationary;
        for (NSWindow *win in [NSApp windows]) {
            if (hidden) {
                win.collectionBehavior = (win.collectionBehavior & ~managedFlags) | stealthFlags;
            } else {
                win.collectionBehavior = (win.collectionBehavior & ~stealthFlags) | managedFlags;
            }
        }
        if (hidden) {
            [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        } else {
            [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
            [NSApp activateIgnoringOtherApps:YES];
        }
    });
}

/// Whether sound now comes out of the computer's own speakers, for all to hear.
static bool flux_sound_is_out_loud(void) {
    AudioObjectPropertyAddress at = {kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    AudioDeviceID device = kAudioObjectUnknown;
    UInt32 size = sizeof(device);
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &at, 0, NULL, &size, &device) != noErr) return true;
    UInt32 transport = 0;
    size = sizeof(transport);
    at.mSelector = kAudioDevicePropertyTransportType;
    if (AudioObjectGetPropertyData(device, &at, 0, NULL, &size, &transport) != noErr) return true;
    if (transport != kAudioDeviceTransportTypeBuiltIn) return false;
    // The headphone socket is built in too.
    UInt32 source = 0;
    size = sizeof(source);
    at.mSelector = kAudioDevicePropertyDataSource;
    at.mScope = kAudioObjectPropertyScopeOutput;
    if (AudioObjectGetPropertyData(device, &at, 0, NULL, &size, &source) != noErr) return true;
    return source != 'hdpn';
}

void flux_macos_install_system_guards(FluxVisionCallback callback) {
    g_system_cb = callback;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!g_lock_observer) {
            g_lock_observer = [[NSDistributedNotificationCenter defaultCenter]
                addObserverForName:@"com.apple.screenIsLocked"
                            object:nil
                             queue:[NSOperationQueue mainQueue]
                        usingBlock:^(NSNotification *note) {
                            (void)note;
                            if (g_system_cb) g_system_cb("window", "screen_lock", 1);
                        }];
        }
    });
    if (!g_audio_listener_installed) {
        g_audio_listener_installed = YES;
        AudioObjectPropertyAddress addr = {
            kAudioHardwarePropertyDefaultOutputDevice,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain
        };
        AudioObjectAddPropertyListenerBlock(
            kAudioObjectSystemObject,
            &addr,
            dispatch_get_global_queue(QOS_CLASS_UTILITY, 0),
            ^(UInt32 inNumberAddresses, const AudioObjectPropertyAddress *inAddresses) {
                (void)inNumberAddresses;
                (void)inAddresses;
                if (g_system_cb && flux_sound_is_out_loud()) g_system_cb("audio_route", "speaker", 1);
            }
        );
    }
}

bool flux_macos_meeting_app_running(void) {
    NSArray<NSRunningApplication *> *apps = [[NSWorkspace sharedWorkspace] runningApplications];
    NSArray<NSString *> *targets = @[
        @"us.zoom.xos", @"com.tencent.meeting", @"com.electron.lark", @"com.bytedance.feishu",
        @"com.microsoft.teams", @"com.microsoft.teams2", @"com.obsproject.obs-studio", @"com.cisco.webexmeetingsapp"
    ];
    for (NSRunningApplication *app in apps) {
        NSString *bid = app.bundleIdentifier.lowercaseString;
        if (!bid) continue;
        for (NSString *t in targets) {
            if ([bid containsString:t]) return true;
        }
    }
    return false;
}

// ---------------- The desktop's picture ----------------

/// The displays' names, a line each, to be freed.
char *flux_macos_screen_names(void) {
    __block NSMutableArray<NSString *> *names = [NSMutableArray array];
    bool ran = flux_on_main(^{
        for (NSScreen *screen in [NSScreen screens]) [names addObject:[screen localizedName]];
    });
    return flux_copy(ran ? [names componentsJoinedByString:@"\n"] : @"");
}

/// Sets the picture of one display, or of all for a negative `index`: `NULL`, or why not, to be freed.
char *flux_macos_set_wallpaper(const char *path_utf8, int index) {
    NSURL *file = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path_utf8]];
    __block NSString *why = nil;
    bool ran = flux_on_main(^{
        NSArray<NSScreen *> *screens = [NSScreen screens];
        if (index >= (int)screens.count) {
            why = @"这个显示器已经断开";
            return;
        }
        for (NSUInteger i = 0; i < screens.count; i++) {
            if (index >= 0 && (NSUInteger)index != i) continue;
            NSError *error = nil;
            NSDictionary *options = [[NSWorkspace sharedWorkspace] desktopImageOptionsForScreen:screens[i]] ?: @{};
            if (![[NSWorkspace sharedWorkspace] setDesktopImageURL:file forScreen:screens[i] options:options error:&error]) {
                why = error.localizedDescription ?: @"系统没有接受这张壁纸";
            }
        }
    });
    if (!ran) why = @"系统没有回应";
    return why ? flux_copy(why) : NULL;
}

// ---------------- The camera ----------------

@interface FluxVisionRunner : NSObject <AVCaptureVideoDataOutputSampleBufferDelegate>
@property (nonatomic, strong) AVCaptureSession *session;
@property (nonatomic, strong) dispatch_queue_t queue;
@property (nonatomic, assign) BOOL enableGestures;
@property (nonatomic, assign) BOOL enableFaceGuard;
@property (nonatomic, assign) FluxVisionCallback callback;
@property (nonatomic, assign) NSTimeInterval lastFrameTime;
@property (nonatomic, assign) NSTimeInterval lastGestureTime;
@property (nonatomic, assign) NSTimeInterval lastPeekTime;
@property (nonatomic, assign) NSInteger peekStreak;
@property (nonatomic, copy) NSString *pendingStatic;
@property (nonatomic, assign) NSInteger staticStreak;
@property (nonatomic, assign) BOOL hasSwipeAnchor;
@property (nonatomic, assign) CGFloat swipeAnchorY;
@property (nonatomic, assign) NSTimeInterval swipeAnchorTime;
@end

static FluxVisionRunner *g_runner = nil;
/// The last wish heard of, starts and stops alike: a start that waited for the user is off when a later one came.
static _Atomic int64_t g_camera_turn = 0;
static atomic_bool g_camera_on = false;

static CGFloat distPts(CGPoint a, CGPoint b) {
    CGFloat dx = a.x - b.x;
    CGFloat dy = a.y - b.y;
    return hypot(dx, dy);
}

static BOOL isExtended(VNHumanHandPoseObservation *obs, VNHumanHandPoseObservationJointName tipKey, VNHumanHandPoseObservationJointName pipKey, CGPoint wrist) {
    NSError *err1 = nil, *err2 = nil;
    VNRecognizedPoint *tip = [obs recognizedPointForJointName:tipKey error:&err1];
    VNRecognizedPoint *pip = [obs recognizedPointForJointName:pipKey error:&err2];
    if (!tip || !pip || tip.confidence < 0.35 || pip.confidence < 0.35) return NO;
    return distPts(tip.location, wrist) > distPts(pip.location, wrist) * 1.15;
}

@implementation FluxVisionRunner

- (void)emitKind:(const char *)kind name:(const char *)name count:(int)count {
    // It may be taken away meanwhile.
    FluxVisionCallback callback = self.callback;
    if (callback) callback(kind, name, count);
}

- (void)captureOutput:(AVCaptureOutput *)output
didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer
       fromConnection:(AVCaptureConnection *)connection {
    NSTimeInterval now = [[NSDate date] timeIntervalSince1970];
    if (now - self.lastFrameTime < 0.125) return; // ~8 FPS cap
    self.lastFrameTime = now;

    CVPixelBufferRef pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer);
    if (!pixelBuffer) return;

    NSMutableArray<VNRequest *> *requests = [NSMutableArray array];
    VNDetectFaceRectanglesRequest *faceReq = nil;
    VNDetectHumanHandPoseRequest *handReq = nil;

    if (self.enableFaceGuard) {
        faceReq = [[VNDetectFaceRectanglesRequest alloc] init];
        [requests addObject:faceReq];
    }
    if (self.enableGestures) {
        handReq = [[VNDetectHumanHandPoseRequest alloc] init];
        handReq.maximumHandCount = 1;
        [requests addObject:handReq];
    }
    if (requests.count == 0) return;

    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCVPixelBuffer:pixelBuffer options:@{}];
    NSError *error = nil;
    if (![handler performRequests:requests error:&error]) return;

    // 1. Multi-face peek detection
    if (faceReq) {
        NSUInteger faces = faceReq.results.count;
        if (faces >= 2) {
            self.peekStreak += 1;
            if (self.peekStreak >= 2 && (now - self.lastPeekTime) > 4.0) {
                self.lastPeekTime = now;
                self.peekStreak = 0;
                [self emitKind:"peek" name:"multi_face" count:(int)faces];
            }
        } else {
            self.peekStreak = 0;
        }
    }

    // 2. Hand pose gesture classification
    if (handReq) {
        VNHumanHandPoseObservation *obs = handReq.results.firstObject;
        if (!obs) {
            self.staticStreak = 0;
            self.pendingStatic = nil;
            self.hasSwipeAnchor = NO;
            return;
        }

        NSError *wErr = nil;
        VNRecognizedPoint *wristPt = [obs recognizedPointForJointName:VNHumanHandPoseObservationJointNameWrist error:&wErr];
        if (!wristPt || wristPt.confidence < 0.35) return;
        CGPoint wrist = wristPt.location;

        // Dynamic vertical swipe detection (wrist Y in Vision is 0=bottom, 1=top)
        if (!self.hasSwipeAnchor || (now - self.swipeAnchorTime) > 0.50) {
            self.hasSwipeAnchor = YES;
            self.swipeAnchorY = wrist.y;
            self.swipeAnchorTime = now;
        } else if ((now - self.lastGestureTime) > 1.1) {
            CGFloat dy = wrist.y - self.swipeAnchorY;
            if (fabs(dy) > 0.22) {
                self.lastGestureTime = now;
                self.hasSwipeAnchor = NO;
                self.staticStreak = 0;
                [self emitKind:"gesture" name:(dy > 0 ? "swipe_up" : "swipe_down") count:1];
                return;
            }
        }

        BOOL idxExt = isExtended(obs, VNHumanHandPoseObservationJointNameIndexTip, VNHumanHandPoseObservationJointNameIndexPIP, wrist);
        BOOL midExt = isExtended(obs, VNHumanHandPoseObservationJointNameMiddleTip, VNHumanHandPoseObservationJointNameMiddlePIP, wrist);
        BOOL rngExt = isExtended(obs, VNHumanHandPoseObservationJointNameRingTip, VNHumanHandPoseObservationJointNameRingPIP, wrist);
        BOOL litExt = isExtended(obs, VNHumanHandPoseObservationJointNameLittleTip, VNHumanHandPoseObservationJointNameLittlePIP, wrist);

        VNRecognizedPoint *thumbTip = [obs recognizedPointForJointName:VNHumanHandPoseObservationJointNameThumbTip error:nil];
        VNRecognizedPoint *thumbIP = [obs recognizedPointForJointName:VNHumanHandPoseObservationJointNameThumbIP error:nil];
        BOOL thumbUp = (thumbTip && thumbIP && thumbTip.confidence > 0.35 && (thumbTip.location.y - wrist.y) > 0.14 && thumbTip.location.y > thumbIP.location.y);

        NSString *detected = nil;
        if (idxExt && midExt && rngExt && litExt) {
            detected = @"palm";
        } else if (idxExt && midExt && !rngExt && !litExt) {
            detected = @"peace";
        } else if (!idxExt && !midExt && !rngExt && !litExt && thumbUp) {
            detected = @"thumb_up";
        } else if (!idxExt && !midExt && !rngExt && !litExt) {
            detected = @"fist";
        }

        if (detected && [detected isEqualToString:self.pendingStatic]) {
            self.staticStreak += 1;
            if (self.staticStreak >= 3 && (now - self.lastGestureTime) > 1.2) {
                self.lastGestureTime = now;
                self.staticStreak = 0;
                self.pendingStatic = nil;
                [self emitKind:"gesture" name:[detected UTF8String] count:1];
            }
        } else {
            self.pendingStatic = detected;
            self.staticStreak = detected ? 1 : 0;
        }
    }
}

@end

/// Starts the camera, or changes what is looked for. Waits for the user's answer when asked for the first time, so not on the main thread.
int flux_macos_vision_start(int64_t turn, bool gestures, bool face_guard, FluxVisionCallback callback) {
    flux_hear(&g_camera_turn, turn);
    if (!flux_allowed(AVMediaTypeVideo)) return FluxDenied;
    @synchronized([FluxVisionRunner class]) {
        // Switched off, or on again, while the user was asked.
        if (atomic_load(&g_camera_turn) != turn) return FluxTakenBack;
        if (g_runner && g_runner.session.isRunning) {
            g_runner.enableGestures = gestures;
            g_runner.enableFaceGuard = face_guard;
            g_runner.callback = callback;
            return FluxOn;
        }
        AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
        AVCaptureDeviceInput *input = device ? [AVCaptureDeviceInput deviceInputWithDevice:device error:nil] : nil;
        if (!input) return FluxMissing;

        AVCaptureSession *session = [[AVCaptureSession alloc] init];
        if ([session canSetSessionPreset:AVCaptureSessionPresetLow]) {
            session.sessionPreset = AVCaptureSessionPresetLow;
        }
        if (![session canAddInput:input]) return FluxMissing;
        [session addInput:input];

        FluxVisionRunner *runner = [[FluxVisionRunner alloc] init];
        runner.session = session;
        runner.enableGestures = gestures;
        runner.enableFaceGuard = face_guard;
        runner.callback = callback;
        dispatch_queue_attr_t attr = dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_UTILITY, 0);
        runner.queue = dispatch_queue_create("dev.fluxplay.vision", attr);

        AVCaptureVideoDataOutput *output = [[AVCaptureVideoDataOutput alloc] init];
        output.alwaysDiscardsLateVideoFrames = YES;
        [output setSampleBufferDelegate:runner queue:runner.queue];
        if (![session canAddOutput:output]) return FluxMissing;
        [session addOutput:output];

        [session startRunning];
        if (!session.isRunning) return FluxMissing;
        g_runner = runner;
        atomic_store(&g_camera_on, true);
        return FluxOn;
    }
}

/// Lets the camera go, also one that is about to start. May wait for that start, so not on the main thread.
void flux_macos_vision_stop(int64_t turn) {
    flux_hear(&g_camera_turn, turn);
    @synchronized([FluxVisionRunner class]) {
        if (atomic_load(&g_camera_turn) != turn) return;
        if (g_runner) {
            g_runner.callback = NULL;
            [g_runner.session stopRunning];
            g_runner = nil;
        }
        atomic_store(&g_camera_on, false);
    }
}

bool flux_macos_vision_running(void) {
    return atomic_load(&g_camera_on);
}

// ---------------- The microphone ----------------

static AVAudioRecorder *g_recorder = nil;
static _Atomic int64_t g_microphone_turn = 0;

/// Records the user's voice to `path`, at most two minutes. Waits as `flux_macos_vision_start`.
int flux_macos_record_start(int64_t turn, const char *path_utf8) {
    flux_hear(&g_microphone_turn, turn);
    NSURL *file = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path_utf8]];
    if (!flux_allowed(AVMediaTypeAudio)) return FluxDenied;
    @synchronized([AVAudioRecorder class]) {
        if (atomic_load(&g_microphone_turn) != turn) return FluxTakenBack;
        [g_recorder stop];
        g_recorder = [[AVAudioRecorder alloc] initWithURL:file
                                                 settings:@{AVFormatIDKey: @(kAudioFormatMPEG4AAC), AVSampleRateKey: @44100, AVNumberOfChannelsKey: @1}
                                                    error:nil];
        if (![g_recorder recordForDuration:120]) {
            g_recorder = nil;
            return FluxMissing;
        }
        return FluxOn;
    }
}

/// Ends the recording and lets the microphone go: whether there was one.
bool flux_macos_record_stop(int64_t turn) {
    flux_hear(&g_microphone_turn, turn);
    @synchronized([AVAudioRecorder class]) {
        if (atomic_load(&g_microphone_turn) != turn) return false;
        bool had = g_recorder != nil;
        [g_recorder stop];
        g_recorder = nil;
        return had;
    }
}
