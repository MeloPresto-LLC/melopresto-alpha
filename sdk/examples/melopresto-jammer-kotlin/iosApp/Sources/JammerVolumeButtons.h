// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

@interface JammerVolumeButtons : NSObject
- (instancetype)initWithHandler:(void (^)(BOOL up, BOOL pressed, BOOL cancelled, NSTimeInterval timestamp))handler;
- (void)attachToView:(UIView *)view;
- (void)detach;
@end

NS_ASSUME_NONNULL_END
