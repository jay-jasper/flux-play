// Native macOS Window Privacy (NSWindowSharingNone, alpha, title) and
// Local Offline Camera Vision Engine (Apple Vision HandPose + Multi-Face Guard).
// Runs 100% locally on Apple Neural Engine; zero frames are ever saved or transmitted.

#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreAudio/CoreAudio.h>
#import <CoreMedia/CoreMedia.h>
#import <Vision/Vision.h>

typedef void (*FluxVisionCallback)(const char *kind, const char *name, int count);

static FluxVisionCallback g_system_cb = NULL;
static id g_blur_observer = nil;
static id g_lock_observer = nil;
static id g_hotkey_monitor = nil;
static BOOL g_audio_listener_installed = NO;

// ---------------- Window, Dock & Mission Control Privacy ----------------

void flux_macos_set_screen_capture_hidden(bool hidden) {
    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindowSharingType mode = hidden ? NSWindowSharingNone : NSWindowSharingReadOnly;
        for (NSWindow *win in [NSApp windows]) {
            [win setSharingType:mode];
        }
    });
}

void flux_macos_set_window_alpha(double alpha) {
    double clamped = alpha < 0.20 ? 0.20 : (alpha > 1.0 ? 1.0 : alpha);
    dispatch_async(dispatch_get_main_queue(), ^{
        for (NSWindow *win in [NSApp windows]) {
            [win setAlphaValue:(CGFloat)clamped];
        }
    });
}

void flux_macos_set_window_title(const char *title_utf8) {
    if (!title_utf8) return;
    NSString *title = [NSString stringWithUTF8String:title_utf8];
    if (!title) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        for (NSWindow *win in [NSApp windows]) {
            [win setTitle:title];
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

void flux_macos_install_system_guards(FluxVisionCallback callback) {
    g_system_cb = callback;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!g_blur_observer) {
            g_blur_observer = [[NSNotificationCenter defaultCenter]
                addObserverForName:NSApplicationDidResignActiveNotification
                            object:nil
                             queue:[NSOperationQueue mainQueue]
                        usingBlock:^(NSNotification *note) {
                            (void)note;
                            if (g_system_cb) g_system_cb("window", "blur", 1);
                        }];
        }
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
        if (!g_hotkey_monitor) {
            g_hotkey_monitor = [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^(NSEvent *event) {
                NSEventModifierFlags flags = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
                BOOL cmdShift = (flags & NSEventModifierFlagCommand) && (flags & NSEventModifierFlagShift);
                if (!cmdShift) return;
                NSString *chars = event.charactersIgnoringModifiers.lowercaseString;
                if ([chars isEqualToString:@"w"]) {
                    if (g_system_cb) g_system_cb("hotkey", "disguise", 1);
                } else if ([chars isEqualToString:@"t"]) {
                    if (g_system_cb) g_system_cb("hotkey", "click_through", 1);
                } else if ([chars isEqualToString:@"o"]) {
                    if (g_system_cb) g_system_cb("hotkey", "office", 1);
                }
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
                if (g_system_cb) g_system_cb("audio_route", "changed", 1);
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

// ---------------- Camera Vision Engine ----------------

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
    if (self.callback) {
        self.callback(kind, name, count);
    }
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

bool flux_macos_vision_start(bool gestures, bool face_guard, FluxVisionCallback callback) {
    if (!gestures && !face_guard) {
        return false;
    }
    @synchronized([FluxVisionRunner class]) {
        if (g_runner && g_runner.session.isRunning) {
            g_runner.enableGestures = gestures;
            g_runner.enableFaceGuard = face_guard;
            g_runner.callback = callback;
            return true;
        }
        AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
        if (status == AVAuthorizationStatusDenied || status == AVAuthorizationStatusRestricted) {
            return false;
        }
        void (^startSession)(void) = ^{
            @synchronized([FluxVisionRunner class]) {
                AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
                if (!device) return;
                NSError *err = nil;
                AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:&err];
                if (!input || err) return;

                AVCaptureSession *session = [[AVCaptureSession alloc] init];
                if ([session canSetSessionPreset:AVCaptureSessionPresetLow]) {
                    session.sessionPreset = AVCaptureSessionPresetLow;
                }
                if (![session canAddInput:input]) return;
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
                if (![session canAddOutput:output]) return;
                [session addOutput:output];

                g_runner = runner;
                [session startRunning];
            }
        };

        if (status == AVAuthorizationStatusNotDetermined) {
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
                if (granted) startSession();
            }];
        } else {
            startSession();
        }
        return true;
    }
}

void flux_macos_vision_stop(void) {
    @synchronized([FluxVisionRunner class]) {
        if (g_runner) {
            [g_runner.session stopRunning];
            g_runner.callback = NULL;
            g_runner = nil;
        }
    }
}

bool flux_macos_vision_running(void) {
    @synchronized([FluxVisionRunner class]) {
        return g_runner != nil && g_runner.session.isRunning;
    }
}
