/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * Cocoa helpers for the headless host check: an offscreen NSView to attach
 * the plug-in's diagnostic editor to, plus a subview census.
 */

#import <Cocoa/Cocoa.h>

extern "C" void* melo_host_check_make_nsview(int width, int height)
{
    NSView* view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, width, height)];
    return (__bridge_retained void*)view;
}

extern "C" int melo_host_check_nsview_subview_count(void* view)
{
    NSView* v = (__bridge NSView*)view;
    return v ? static_cast<int>(v.subviews.count) : -1;
}

/// Count sliders and popups anywhere under the view (the editor's controls).
static void census(NSView* v, int* sliders, int* popups)
{
    for (NSView* child in v.subviews) {
        if ([child isKindOfClass:[NSSlider class]]) {
            ++*sliders;
        } else if ([child isKindOfClass:[NSPopUpButton class]]) {
            ++*popups;
        }
        census(child, sliders, popups);
    }
}

extern "C" void melo_host_check_nsview_controls(void* view, int* sliders, int* popups)
{
    *sliders = 0;
    *popups = 0;
    census((__bridge NSView*)view, sliders, popups);
}

/// Find a slider under the view and fire its action with a new value (what
/// a drag would do); returns 1 and the slider's tag (its parameter id).
extern "C" int melo_host_check_nsview_drive_first_slider(void* view, double value, unsigned* tag)
{
    NSView* root = (__bridge NSView*)view;
    NSMutableArray* stack = [NSMutableArray arrayWithObject:root];
    while (stack.count) {
        NSView* v = stack.lastObject;
        [stack removeLastObject];
        if ([v isKindOfClass:[NSSlider class]]) {
            NSSlider* s = (NSSlider*)v;
            s.doubleValue = value;
            *tag = static_cast<unsigned>(s.tag);
            [s sendAction:s.action to:s.target];
            return 1;
        }
        [stack addObjectsFromArray:v.subviews];
    }
    return 0;
}

extern "C" void melo_host_check_release_nsview(void* view)
{
    NSView* v = (__bridge_transfer NSView*)view;
    (void)v;
}
