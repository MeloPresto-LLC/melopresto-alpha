// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#import "JammerVolumeButtons.h"
#import <objc/runtime.h>

// Both configurations of this privately installed instrument use non-public UIKit input.
@interface NSObject (JammerPhysicalButtons)
+ (NSSet *)_volumeConfigurations;
- (instancetype)initWithConfigurations:(NSSet *)configurations delegate:(id)delegate;
- (void)_setEnabled:(BOOL)enabled;
- (NSUInteger)_button;
- (NSUInteger)_state;
- (NSTimeInterval)_timestamp;
@end

@implementation JammerVolumeButtons {
    void (^_handler)(BOOL, BOOL, BOOL, NSTimeInterval);
    id<UIInteraction> _interaction;
}

- (instancetype)initWithHandler:(void (^)(BOOL, BOOL, BOOL, NSTimeInterval))handler {
    self = [super init];
    if (self) _handler = [handler copy];
    return self;
}

- (void)attachToView:(UIView *)view {
    if (_interaction.view == view) return;
    [self detach];
    Class configuration = NSClassFromString(@"_UIPhysicalButtonConfiguration");
    Class interaction = NSClassFromString(@"_UIPhysicalButtonInteraction");
    Protocol *delegate = objc_getProtocol("_UIPhysicalButtonInteractionDelegate");
    if (![configuration respondsToSelector:@selector(_volumeConfigurations)] ||
        ![interaction instancesRespondToSelector:@selector(initWithConfigurations:delegate:)] ||
        ![interaction instancesRespondToSelector:@selector(_setEnabled:)] || !delegate) return;

    class_addProtocol(self.class, delegate);
    NSSet *buttons = [configuration _volumeConfigurations];
    _interaction = [[interaction alloc] initWithConfigurations:buttons delegate:self];
    if (!_interaction) return;
    [view addInteraction:_interaction];
    [(id)_interaction _setEnabled:YES];
}

- (void)detach {
    if (!_interaction) return;
    id<UIInteraction> old = _interaction;
    _interaction = nil;
    [(id)old _setEnabled:NO];
    [old.view removeInteraction:old];
}

- (void)_physicalButtonInteraction:(id)interaction handleAction:(id)action withActiveActions:(NSArray *)actions {
    if (interaction != _interaction || ![action respondsToSelector:@selector(_button)] ||
        ![action respondsToSelector:@selector(_state)]) return;
    NSUInteger button = [action _button];
    if (button != 1 && button != 2) return;
    NSTimeInterval timestamp = [action respondsToSelector:@selector(_timestamp)] ? [action _timestamp] : 0;
    switch ([action _state]) {
        case 0: _handler(button == 1, YES, NO, timestamp); break;
        case 2: _handler(button == 1, NO, NO, timestamp); break;
        case 3: _handler(button == 1, NO, YES, timestamp); break;
    }
}
@end
