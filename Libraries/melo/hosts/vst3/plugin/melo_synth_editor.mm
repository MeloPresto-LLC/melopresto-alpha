/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * MeloPresto Synth minimal diagnostic editor — Cocoa implementation. See
 * melo_synth_editor.h.
 */

#include "melo_synth_editor.h"

#include "melo_synth_controller.h"

#include "pluginterfaces/base/ustring.h"

#import <Cocoa/Cocoa.h>

#include <map>
#include <string>
#include <vector>

using namespace Steinberg;
using namespace Steinberg::Vst;

namespace melo {
namespace vst3 {
class EditorView;
}
}

/// Objective-C action target bridging the Cocoa controls to the C++ view.
@interface MeloSynthEditorTarget : NSObject
@property (nonatomic, assign) melo::vst3::EditorView* owner;
- (void)sliderChanged:(NSSlider*)sender;
- (void)popupChanged:(NSPopUpButton*)sender;
@end

/// Draw the semantic background in AppKit's active appearance.  A layer's
/// cached CGColor would otherwise retain the appearance active at attachment.
@interface MeloSynthEditorRootView : NSView
- (void)refreshAppearanceColors;
@end

@implementation MeloSynthEditorRootView
- (void)refreshAppearanceColors
{
    [self setNeedsDisplay:YES];
}

- (void)drawRect:(NSRect)dirtyRect
{
    [NSColor.windowBackgroundColor setFill];
    NSRectFill(dirtyRect);
}

- (void)viewDidChangeEffectiveAppearance
{
    [super viewDidChangeEffectiveAppearance];
    [self refreshAppearanceColors];
}
@end

namespace melo {
namespace vst3 {

namespace {

constexpr int kWidth = 420;
constexpr int kRowHeight = 34;
constexpr int kMargin = 14;
constexpr int kLabelWidth = 118;
constexpr int kValueWidth = 92;

NSString* fromString128(const String128 s)
{
    char ascii[256];
    UString(const_cast<TChar*>(s), 128).toAscii(ascii, sizeof(ascii));
    return [NSString stringWithUTF8String:ascii];
}

} // namespace

/// The IPlugView: one NSView (flipped, top-left origin) holding a title, the
/// instrument popup and a slider row per continuous parameter.
class EditorView : public CPluginView
{
public:
    explicit EditorView(Controller& controller)
        : m_controller(controller)
    {
        const int rows = static_cast<int>(controller.getParameterCount());
        rect = ViewRect(0, 0, kWidth, kMargin * 2 + kRowHeight * (rows + 1));
        m_controller.addRef();
    }

    ~EditorView() override
    {
        detachWidgets();
        m_controller.release();
    }

    tresult PLUGIN_API isPlatformTypeSupported(FIDString type) override
    {
        return strcmp(type, kPlatformTypeNSView) == 0 ? kResultTrue : kResultFalse;
    }

    tresult PLUGIN_API attached(void* parent, FIDString type) override
    {
        if (!parent || strcmp(type, kPlatformTypeNSView) != 0) {
            return kResultFalse;
        }
        @autoreleasepool {
            NSView* parentView = (__bridge NSView*)parent;
            buildWidgets();
            [parentView addSubview:m_root];
            m_root.frame = NSMakeRect(0, 0, rect.getWidth(), rect.getHeight());
            [m_root refreshAppearanceColors];
        }
        m_controller.setEditor(this);
        return CPluginView::attached(parent, type);
    }

    tresult PLUGIN_API removed() override
    {
        m_controller.setEditor(nullptr);
        detachWidgets();
        return CPluginView::removed();
    }

    tresult PLUGIN_API canResize() override { return kResultFalse; }

    /// Host → widgets (called on the UI thread via Controller::setParamNormalized).
    void parameterChanged(ParamID id, ParamValue normalized)
    {
        auto it = m_controls.find(id);
        if (it == m_controls.end()) {
            return;
        }
        Control& c = it->second;
        c.updating = true;
        if (c.popup) {
            const int32 steps = c.stepCount;
            const int index = static_cast<int>(std::lround(normalized * steps));
            [c.popup selectItemAtIndex:index];
        } else if (c.slider) {
            c.slider.doubleValue = normalized;
        }
        refreshValueLabel(c, normalized);
        c.updating = false;
    }

    /// Widgets → host.
    void controlEdited(ParamID id, double normalized)
    {
        auto it = m_controls.find(id);
        if (it == m_controls.end() || it->second.updating) {
            return;
        }
        m_controller.beginEdit(id);
        m_controller.setParamNormalized(id, normalized);
        m_controller.performEdit(id, normalized);
        m_controller.endEdit(id);
        refreshValueLabel(it->second, normalized);
    }

private:
    struct Control {
        ParamID id = 0;
        int32 stepCount = 0;
        NSSlider* slider = nil;
        NSPopUpButton* popup = nil;
        NSTextField* valueLabel = nil;
        bool updating = false;
    };

    void refreshValueLabel(Control& c, ParamValue normalized)
    {
        String128 text;
        if (m_controller.getParamStringByValue(c.id, normalized, text) == kResultOk) {
            c.valueLabel.stringValue = fromString128(text);
        }
    }

    NSTextField* makeLabel(NSString* text, NSRect frame, bool bold)
    {
        NSTextField* label = [[NSTextField alloc] initWithFrame:frame];
        label.stringValue = text;
        label.editable = NO;
        label.bezeled = NO;
        label.drawsBackground = NO;
        label.selectable = NO;
        label.textColor = NSColor.labelColor;
        label.font = bold ? [NSFont boldSystemFontOfSize:13] : [NSFont systemFontOfSize:12];
        label.alignment = NSTextAlignmentLeft;
        return label;
    }

    void buildWidgets()
    {
        if (m_root) {
            return;
        }
        m_target = [[MeloSynthEditorTarget alloc] init];
        m_target.owner = this;
        // A flipped view keeps the row maths top-down like the rect.
        m_root = [[MeloSynthEditorRootView alloc] initWithFrame:NSMakeRect(0, 0, rect.getWidth(), rect.getHeight())];

        int y = rect.getHeight() - kMargin - 22;
        [m_root addSubview:makeLabel(@"MeloPresto Synth — Sound controls",
                                     NSMakeRect(kMargin, y, kWidth - 2 * kMargin, 22), true)];
        y -= kRowHeight;

        const int32 count = m_controller.getParameterCount();
        for (int32 i = 0; i < count; ++i) {
            ParameterInfo info;
            if (m_controller.getParameterInfo(i, info) != kResultOk) {
                continue;
            }
            Control c;
            c.id = info.id;
            c.stepCount = info.stepCount;
            [m_root addSubview:makeLabel(fromString128(info.title), NSMakeRect(kMargin, y, kLabelWidth, 22), false)];
            const int controlX = kMargin + kLabelWidth + 6;
            const int controlW = kWidth - controlX - kValueWidth - kMargin - 6;
            const ParamValue current = m_controller.getParamNormalized(info.id);
            if (info.flags & ParameterInfo::kIsList) {
                c.popup = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(controlX, y - 2, controlW, 26) pullsDown:NO];
                for (int32 k = 0; k <= info.stepCount; ++k) {
                    String128 entry;
                    const ParamValue norm = info.stepCount > 0 ? static_cast<ParamValue>(k) / info.stepCount : 0.0;
                    if (m_controller.getParamStringByValue(info.id, norm, entry) == kResultOk) {
                        [c.popup addItemWithTitle:fromString128(entry)];
                    } else {
                        [c.popup addItemWithTitle:[NSString stringWithFormat:@"%d", k]];
                    }
                }
                c.popup.tag = static_cast<NSInteger>(info.id);
                c.popup.target = m_target;
                c.popup.action = @selector(popupChanged:);
                [c.popup selectItemAtIndex:static_cast<int>(std::lround(current * info.stepCount))];
                [m_root addSubview:c.popup];
            } else {
                c.slider = [[NSSlider alloc] initWithFrame:NSMakeRect(controlX, y, controlW, 22)];
                c.slider.minValue = 0.0;
                c.slider.maxValue = 1.0;
                c.slider.doubleValue = current;
                c.slider.continuous = YES;
                c.slider.tag = static_cast<NSInteger>(info.id);
                c.slider.target = m_target;
                c.slider.action = @selector(sliderChanged:);
                [m_root addSubview:c.slider];
            }
            c.valueLabel = makeLabel(@"", NSMakeRect(kWidth - kMargin - kValueWidth, y, kValueWidth, 22), false);
            c.valueLabel.alignment = NSTextAlignmentRight;
            [m_root addSubview:c.valueLabel];
            m_controls[info.id] = c;
            refreshValueLabel(m_controls[info.id], current);
            y -= kRowHeight;
        }
    }

    void detachWidgets()
    {
        @autoreleasepool {
            if (m_root) {
                [m_root removeFromSuperview];
                m_root = nil;
            }
            m_controls.clear();
            m_target.owner = nullptr;
            m_target = nil;
        }
    }

    Controller& m_controller;
    MeloSynthEditorRootView* m_root = nil;
    MeloSynthEditorTarget* m_target = nil;
    std::map<ParamID, Control> m_controls;
};

IPlugView* createEditorView(Controller& controller)
{
    return new EditorView(controller);
}

void editorParameterChanged(Controller& controller, ParamID id, ParamValue normalized)
{
    if (EditorView* view = static_cast<EditorView*>(controller.editor())) {
        view->parameterChanged(id, normalized);
    }
}

} // namespace vst3
} // namespace melo

@implementation MeloSynthEditorTarget
- (void)sliderChanged:(NSSlider*)sender
{
    if (self.owner) {
        self.owner->controlEdited(static_cast<Steinberg::Vst::ParamID>(sender.tag), sender.doubleValue);
    }
}

- (void)popupChanged:(NSPopUpButton*)sender
{
    if (self.owner) {
        const NSInteger steps = sender.numberOfItems - 1;
        const double normalized = steps > 0 ? static_cast<double>(sender.indexOfSelectedItem) / steps : 0.0;
        self.owner->controlEdited(static_cast<Steinberg::Vst::ParamID>(sender.tag), normalized);
    }
}
@end
