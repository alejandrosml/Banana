#import <AppKit/AppKit.h>
#import <QuartzCore/CAMetalLayer.h>
#import <QuartzCore/CATransaction.h>
#include <stdbool.h>
#include <stdint.h>
#include <math.h>

typedef void (*BananaWakeWindow)(uint32_t);

// Une image à présenter et une en cours de composition. Une troisième image
// en attente ajoutait un rafraîchissement de latence aux changements de sens.
void banana_metal_double_buffer(void *metal_layer) {
    CAMetalLayer *layer = (__bridge CAMetalLayer *)metal_layer;
    layer.maximumDrawableCount = 2;
}

int banana_window_title_height(void *native_window) {
    NSWindow *window = (__bridge NSWindow *)native_window;
    NSRect frame = window.frame;
    return (int)ceil(NSMaxY(frame) - NSMaxY([window contentRectForFrameRect:frame]));
}

@interface BananaMetalResize : NSObject {
    CAMetalLayer *_layer;
    __weak NSWindow *_window;
    CGSize _logical;
    CGSize _lastSize;
    NSString *_gravity;
    uint32_t _windowID;
    BananaWakeWindow _wake;
    NSTimer *_settle;
    CFTimeInterval _lastResize;
    BOOL _stableSurface;
    BOOL _live;
    BOOL _changed;
}
- (instancetype)initWithLayer:(CAMetalLayer *)layer logical:(CGSize)logical
                       window:(NSWindow *)window windowID:(uint32_t)windowID wake:(BananaWakeWindow)wake;
- (BOOL)takeChange;
- (void)detach;
@end

@implementation BananaMetalResize

- (CGSize)windowPixels {
    NSView *content = _window.contentView;
    CGSize backing = [content convertRectToBacking:content.bounds].size;
    return CGSizeMake(round(backing.width), round(backing.height));
}

- (void)updateBackingScale {
    NSView *content = _window.contentView;
    CGFloat height = content.bounds.size.height;
    if (height <= 0) return;
    CGFloat scale = [content convertSizeToBacking:content.bounds.size].height / height;
    if (scale > 0 && scale != _layer.contentsScale) {
        _layer.contentsScale = scale;
        _changed = YES;
    }
}

- (void)applySize:(CGSize)size gravity:(NSString *)gravity {
    if (size.width < 1 || size.height < 1) return;
    if (CGSizeEqualToSize(_layer.drawableSize, size) && [_layer.contentsGravity isEqual:gravity]) return;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _layer.contentsGravity = gravity;
    _layer.drawableSize = size;
    [CATransaction commit];
    _changed = YES;
}

- (void)stabilize {
    if (_stableSurface) return;
    CGSize px = [self windowPixels];
    // Échelle entière de la scène, sans bandes dans la surface intermédiaire.
    // AppKit ajuste ensuite ce rectangle au contenant par une homothétie.
    CGFloat k = fmax(1, ceil(fmin(px.width / _logical.width, px.height / _logical.height)));
    _stableSurface = YES;
    [self applySize:CGSizeMake(_logical.width * k, _logical.height * k) gravity:kCAGravityResizeAspect];
}

- (void)finish {
    [_settle invalidate];
    _settle = nil;
    _stableSurface = NO;
    _lastSize = [self windowPixels];
    [self applySize:_lastSize gravity:_gravity];
    // Une fenêtre Options inactive doit elle aussi redessiner à la taille native.
    _changed = YES;
    if (_wake) _wake(_windowID);
}

- (void)liveStarted:(NSNotification *)event {
    _live = YES;
    [_settle invalidate];
    _settle = nil;
    [self stabilize];
}

- (void)liveEnded:(NSNotification *)event {
    _live = NO;
    _lastResize = 0;
    [self finish];
}

- (void)resized:(NSNotification *)event {
    [self updateBackingScale];
    CGSize size = [self windowPixels];
    if (size.width < 1 || size.height < 1 || CGSizeEqualToSize(_lastSize, size)) return;
    _lastSize = size;
    if (_live) return;
    CFTimeInterval now = CACurrentMediaTime();
    BOOL repeated = _lastResize > 0 && now - _lastResize <= 0.075;
    _lastResize = now;
    if (!repeated && !_stableSurface) {
        [self applySize:size gravity:_gravity];
        return;
    }
    // Une taille isolée s'applique immédiatement. Une animation de maximisation
    // ou une succession de dimensions partage une seule surface jusqu'au repos.
    [self stabilize];
    [_settle invalidate];
    __weak BananaMetalResize *weakSelf = self;
    _settle = [NSTimer timerWithTimeInterval:0.080 repeats:NO block:^(NSTimer *timer) {
        [weakSelf finish];
    }];
    [NSRunLoop.mainRunLoop addTimer:_settle forMode:NSRunLoopCommonModes];
}

- (instancetype)initWithLayer:(CAMetalLayer *)layer logical:(CGSize)logical
                       window:(NSWindow *)window windowID:(uint32_t)windowID wake:(BananaWakeWindow)wake {
    self = [super init];
    if (!self) return nil;
    _layer = layer;
    _layer.backgroundColor = [NSColor colorWithDeviceWhite:192.0/255.0 alpha:1.0].CGColor;
    _window = window;
    _logical = logical;
    _windowID = windowID;
    _wake = wake;
    _gravity = [layer.contentsGravity copy];
    [self updateBackingScale];
    _lastSize = [self windowPixels];
    [self applySize:_lastSize gravity:_gravity];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(liveStarted:) name:NSWindowWillStartLiveResizeNotification object:window];
    [center addObserver:self selector:@selector(liveEnded:) name:NSWindowDidEndLiveResizeNotification object:window];
    [center addObserver:self selector:@selector(resized:) name:NSWindowDidResizeNotification object:window];
    [center addObserver:self selector:@selector(resized:) name:NSWindowDidChangeBackingPropertiesNotification object:window];
    return self;
}

- (BOOL)takeChange {
    BOOL changed = _changed;
    _changed = NO;
    return changed;
}

- (void)detach {
    [NSNotificationCenter.defaultCenter removeObserver:self];
    [_settle invalidate];
    _settle = nil;
    [self applySize:[self windowPixels] gravity:_gravity];
}
@end

void *banana_metal_resize_attach(void *ca_metal_layer, int logical_w, int logical_h,
                                uint32_t window_id, BananaWakeWindow wake) {
    if (![NSThread isMainThread] || !ca_metal_layer || logical_w <= 0 || logical_h <= 0) return NULL;
    CAMetalLayer *layer = (__bridge CAMetalLayer *)ca_metal_layer;
    if (![layer isKindOfClass:CAMetalLayer.class] || ![layer.delegate isKindOfClass:NSView.class]) return NULL;
    NSWindow *window = ((NSView *)layer.delegate).window;
    if (!window) return NULL;
    BananaMetalResize *context = [[BananaMetalResize alloc] initWithLayer:layer logical:CGSizeMake(logical_w, logical_h)
                                                                   window:window windowID:window_id wake:wake];
    return (__bridge_retained void *)context;
}

bool banana_metal_resize_changed(void *context) {
    return [(__bridge BananaMetalResize *)context takeChange];
}

void banana_metal_resize_detach(void *context) {
    BananaMetalResize *owner = (__bridge_transfer BananaMetalResize *)context;
    [owner detach];
}
