// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#import <AudioToolbox/AUAudioUnitImplementation.h>
#import <AVFoundation/AVFoundation.h>

#include "MeloPrestoBuiltInInstruments.h"
#include "melopresto_instruments_ios.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstring>
#include <memory>
#include <vector>

namespace {

constexpr OSType fourCC(char a, char b, char c, char d) {
    return (static_cast<OSType>(a) << 24) | (static_cast<OSType>(b) << 16) |
           (static_cast<OSType>(c) << 8) | static_cast<OSType>(d);
}

constexpr OSType manufacturer = fourCC('M', 'e', 'l', 'o');
constexpr OSType singer = fourCC('S', 'i', 'n', 'g');
constexpr OSType synth = fourCC('S', 'y', 'n', 't');

uint32_t instrumentKind(AudioComponentDescription component) {
    if (component.componentType != kAudioUnitType_MusicDevice ||
        component.componentManufacturer != manufacturer) {
        return 0;
    }
    if (component.componentSubType == synth) {
        return MELOPRESTO_SYNTH;
    }
    if (component.componentSubType == singer) {
        return MELOPRESTO_SINGER;
    }
    return 0;
}

BOOL refuse(NSError **error, OSStatus status, NSString *reason) {
    if (error) {
        *error = [NSError errorWithDomain:NSOSStatusErrorDomain
                                     code:status
                                 userInfo:@{NSLocalizedDescriptionKey: reason}];
    }
    return NO;
}

bool supportedFormat(AVAudioFormat *format) {
    return format.commonFormat == AVAudioPCMFormatFloat32 &&
           !format.interleaved && format.channelCount == 2;
}

// Owned outside the render callback. Audio Unit hosts serialize render resource
// allocation and deallocation against rendering. The Rust reset operation is atomic.
class RenderState {
public:
    bool prepare(uint32_t kind, NSData *library, double sampleRate, uint32_t maxFrames) {
        release();
        if (maxFrames == 0 || maxFrames > MELOPRESTO_INSTRUMENT_MAX_FRAMES) {
            return false;
        }
        instrument_.reset(melo_ios_instrument_create(
            kind, static_cast<const uint8_t *>(library.bytes), library.length, sampleRate, maxFrames));
        if (!instrument_) {
            return false;
        }
        maxFrames_ = maxFrames;
        return true;
    }

    NSArray<AUAudioUnitPreset *> *presets() const {
        NSMutableArray<AUAudioUnitPreset *> *result = [NSMutableArray array];
        const auto count = melo_ios_instrument_preset_count(instrument_.get());
        for (size_t index = 0; index < count; ++index) {
            const auto length = melo_ios_instrument_preset_name(instrument_.get(), index, nullptr, 0);
            std::vector<uint8_t> name(length + 1);
            melo_ios_instrument_preset_name(instrument_.get(), index, name.data(), name.size());
            AUAudioUnitPreset *preset = [AUAudioUnitPreset new];
            preset.number = index;
            preset.name = [NSString stringWithUTF8String:reinterpret_cast<const char *>(name.data())];
            [result addObject:preset];
        }
        return result;
    }

    bool selectPreset(NSInteger number) {
        return number >= 0 && melo_ios_instrument_select_preset(instrument_.get(), static_cast<uint32_t>(number));
    }

    void release() {
        instrument_.reset();
        maxFrames_ = 0;
    }

    void reset() {
        melo_ios_instrument_reset(instrument_.get());
    }

    AUAudioUnitStatus render(
        AudioUnitRenderActionFlags *flags, const AudioTimeStamp *timestamp,
        AUAudioFrameCount frames, NSInteger outputBus, AudioBufferList *output,
        const AURenderEvent *events
    ) {
        if (!instrument_) {
            return kAudioUnitErr_Uninitialized;
        }
        if (outputBus != 0) {
            return kAudioUnitErr_InvalidElement;
        }
        if (frames > maxFrames_) {
            return kAudioUnitErr_TooManyFramesToProcess;
        }
        if (!output || output->mNumberBuffers != 2) {
            return kAudioUnitErr_FormatNotSupported;
        }
        if (frames == 0) {
            return noErr;
        }

        const auto bytes = static_cast<UInt32>(frames * sizeof(float));
        for (size_t channel = 0; channel < 2; ++channel) {
            const auto &buffer = output->mBuffers[channel];
            if (buffer.mNumberChannels != 1 || (buffer.mData && buffer.mDataByteSize < bytes)) {
                return kAudioUnitErr_FormatNotSupported;
            }
        }
        for (size_t channel = 0; channel < 2; ++channel) {
            auto &buffer = output->mBuffers[channel];
            if (!buffer.mData) {
                buffer.mData = scratch_[channel].data();
            }
            buffer.mDataByteSize = bytes;
        }
        auto *left = static_cast<float *>(output->mBuffers[0].mData);
        auto *right = static_cast<float *>(output->mBuffers[1].mData);

        size_t count = 0;
        uint32_t position = 0;
        const bool validTime = timestamp && (timestamp->mFlags & kAudioTimeStampSampleTimeValid);
        const double blockStart = validTime ? timestamp->mSampleTime : 0.0;

        if (flags) {
            *flags &= ~kAudioUnitRenderAction_OutputIsSilence;
        }
        for (const AURenderEvent *event = events; event; event = event->head.next) {
            if (event->head.eventType != AURenderEventMIDI &&
                event->head.eventType != AURenderEventMIDIEventList) {
                continue;
            }

            // The linked list carries audio sample timestamps. Internal Core MIDI
            // event-list packet timestamps use a different clock and do not give
            // independent AU render offsets.
            const double delta = validTime ? static_cast<double>(event->head.eventSampleTime) - blockStart : 0.0;
            const auto offset = std::isfinite(delta)
                ? static_cast<uint32_t>(std::clamp(delta, 0.0, static_cast<double>(frames - 1)))
                : position;
            if (offset > position) {
                renderRange(left, right, position, offset, count);
                position = offset;
                count = 0;
            }
            if (!append(*event, count)) {
                // A burst larger than our bounded staging area can omit an Off.
                // Silence this cycle and reset the voice state on the next render.
                reset();
                std::fill_n(left, frames, 0.0f);
                std::fill_n(right, frames, 0.0f);
                if (flags) {
                    *flags |= kAudioUnitRenderAction_OutputIsSilence;
                }
                return noErr;
            }
        }
        renderRange(left, right, position, frames, count);
        return noErr;
    }

private:
    void renderRange(float *left, float *right, uint32_t start, uint32_t end, size_t words) {
        melo_ios_instrument_render(
            instrument_.get(), staging_.data(), words, left + start, right + start, end - start);
    }

    bool append(const AURenderEvent &event, size_t &count) {
        if (event.head.eventType == AURenderEventMIDI) {
            const auto &midi = event.MIDI;
            if (midi.length < 1 || midi.length > 3 ||
                midi.data[0] < 0x80 || midi.data[0] >= 0xF0) {
                return true;
            }
            if (count == staging_.size()) {
                return false;
            }
            const uint32_t byte1 = midi.length >= 2 ? midi.data[1] : 0;
            const uint32_t byte2 = midi.length == 3 ? midi.data[2] : 0;
            staging_[count++] = 0x20000000u | ((static_cast<uint32_t>(midi.cable) & 0x0Fu) << 24) |
                (static_cast<uint32_t>(midi.data[0]) << 16) | (byte1 << 8) | byte2;
            return true;
        }

        const auto &list = event.MIDIEventsList.eventList;
        const MIDIEventPacket *packet = &list.packet[0];
        for (UInt32 i = 0; i < list.numPackets; ++i, packet = MIDIEventPacketNext(packet)) {
            if (packet->wordCount > staging_.size() - count) {
                return false;
            }
            std::memcpy(staging_.data() + count, packet->words, packet->wordCount * sizeof(uint32_t));
            count += packet->wordCount;
        }
        return true;
    }

    std::unique_ptr<MeloPrestoInstrument, decltype(&melo_ios_instrument_destroy)>
        instrument_{nullptr, melo_ios_instrument_destroy};
    uint32_t maxFrames_ = 0;
    std::array<std::array<float, MELOPRESTO_INSTRUMENT_MAX_FRAMES>, 2> scratch_{};
    std::array<uint32_t, MELOPRESTO_INSTRUMENT_MAX_WORDS> staging_{};
};

} // namespace

@interface MeloPrestoInstrumentAudioUnit : AUAudioUnit
@end

@implementation MeloPrestoInstrumentAudioUnit {
    AUAudioUnitBusArray *_inputBusses;
    AUAudioUnitBusArray *_outputBusses;
    AUAudioUnitBus *_outputBus;
    AUInternalRenderBlock _kernelBlock;
    std::shared_ptr<RenderState> _state;
    uint32_t _kind;
    NSArray<AUAudioUnitPreset *> *_presets;
    AUAudioUnitPreset *_currentPreset;
}

- (instancetype)initWithComponentDescription:(AudioComponentDescription)component
                                    options:(AudioComponentInstantiationOptions)options
                                      error:(NSError **)error {
    const uint32_t kind = instrumentKind(component);
    if (kind == 0) {
        refuse(error, kAudioUnitErr_InvalidPropertyValue, @"Unknown MeloPresto instrument component.");
        return nil;
    }
    self = [super initWithComponentDescription:component options:options error:error];
    if (!self) {
        return nil;
    }
    AVAudioFormat *format = [[AVAudioFormat alloc] initStandardFormatWithSampleRate:48000 channels:2];
    _outputBus = [[AUAudioUnitBus alloc] initWithFormat:format error:error];
    if (!_outputBus) {
        return nil;
    }

    _kind = kind;
    _inputBusses = [[AUAudioUnitBusArray alloc] initWithAudioUnit:self busType:AUAudioUnitBusTypeInput busses:@[]];
    _outputBusses = [[AUAudioUnitBusArray alloc] initWithAudioUnit:self
                                                         busType:AUAudioUnitBusTypeOutput
                                                          busses:@[_outputBus]];
    _state = std::make_shared<RenderState>();
    NSBundle *bundle = [NSBundle bundleForClass:MeloPrestoInstrumentAudioUnit.class];
    NSData *library = [NSData dataWithContentsOfURL:[bundle URLForResource:@"melo_sound_library" withExtension:@"json"]];
    if (!library || !_state->prepare(_kind, library, 48000, self.maximumFramesToRender)) {
        refuse(error, kAudioUnitErr_FailedInitialization, @"The MeloPresto preset catalog could not load.");
        return nil;
    }
    _presets = _state->presets();
    const auto state = _state;
    _kernelBlock = ^AUAudioUnitStatus(AudioUnitRenderActionFlags *flags, const AudioTimeStamp *timestamp,
                                      AUAudioFrameCount frames, NSInteger outputBus, AudioBufferList *output,
                                      const AURenderEvent *events, AURenderPullInputBlock) {
        return state->render(flags, timestamp, frames, outputBus, output, events);
    };
    return self;
}

- (AUAudioUnitBusArray *)inputBusses { return _inputBusses; }
- (AUAudioUnitBusArray *)outputBusses { return _outputBusses; }
- (AUInternalRenderBlock)internalRenderBlock { return _kernelBlock; }
- (NSArray<AUAudioUnitPreset *> *)factoryPresets { return _presets; }
- (AUAudioUnitPreset *)currentPreset { return _currentPreset; }
- (void)setCurrentPreset:(AUAudioUnitPreset *)preset {
    if (!preset) { return; }
    for (AUAudioUnitPreset *known in _presets) {
        if (known.number == preset.number) {
            if (!self.renderResourcesAllocated || _state->selectPreset(known.number)) {
                _currentPreset = known;
            }
            return;
        }
    }
}

- (NSInteger)virtualMIDICableCount { return 1; }
- (MIDIProtocolID)AudioUnitMIDIProtocol { return kMIDIProtocol_2_0; }

- (BOOL)shouldChangeToFormat:(AVAudioFormat *)format forBus:(AUAudioUnitBus *)bus {
    return bus == _outputBus && supportedFormat(format);
}

- (BOOL)allocateRenderResourcesAndReturnError:(NSError **)error {
    AVAudioFormat *format = _outputBus.format;
    if (!supportedFormat(format)) {
        return refuse(error, kAudioUnitErr_FormatNotSupported, @"MeloPresto instruments require planar stereo Float32 output.");
    }
    NSBundle *bundle = [NSBundle bundleForClass:MeloPrestoInstrumentAudioUnit.class];
    NSURL *url = [bundle URLForResource:@"melo_sound_library" withExtension:@"json"];
    if (!url) {
        return refuse(error, kAudioUnitErr_FailedInitialization, @"The MeloPresto Sound library is missing.");
    }
    NSData *library = [NSData dataWithContentsOfURL:url options:NSDataReadingMappedIfSafe error:error];
    if (!library || ![super allocateRenderResourcesAndReturnError:error]) {
        return NO;
    }
    if (!_state->prepare(_kind, library, format.sampleRate, self.maximumFramesToRender)) {
        [super deallocateRenderResources];
        return refuse(error, kAudioUnitErr_FailedInitialization, @"The MeloPresto engine could not prepare this audio format or sound library.");
    }
    if (_currentPreset && !_state->selectPreset(_currentPreset.number)) {
        _state->release();
        [super deallocateRenderResources];
        return refuse(error, kAudioUnitErr_InvalidPropertyValue, @"The selected MeloPresto preset could not load.");
    }
    return YES;
}

- (void)deallocateRenderResources {
    _state->release();
    [super deallocateRenderResources];
}

- (void)reset {
    _state->reset();
    [super reset];
}

@end

@interface MeloPrestoInstrumentFactory : NSObject <AUAudioUnitFactory>
@end

@implementation MeloPrestoInstrumentFactory

- (void)beginRequestWithExtensionContext:(NSExtensionContext *)context {
    (void)context;
}

- (AUAudioUnit *)createAudioUnitWithComponentDescription:(AudioComponentDescription)component
                                                  error:(NSError **)error {
    return [[MeloPrestoInstrumentAudioUnit alloc] initWithComponentDescription:component options:0 error:error];
}

@end


BOOL MeloPrestoIsBuiltInInstrument(AudioComponentDescription component) {
    return instrumentKind(component) != 0;
}

void MeloPrestoRegisterBuiltInInstruments(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const uint32_t flags = kAudioComponentFlag_IsV3AudioUnit;
        const uint32_t version = 0x00010000;
        AudioComponentDescription singerDescription{
            kAudioUnitType_MusicDevice, singer, manufacturer, flags, 0
        };
        AudioComponentDescription synthDescription{
            kAudioUnitType_MusicDevice, synth, manufacturer, flags, 0
        };
        [AUAudioUnit registerSubclass:MeloPrestoInstrumentAudioUnit.class
                       asComponentDescription:singerDescription
                       name:@"MeloPresto: MeloPresto Singer"
                       version:version];
        [AUAudioUnit registerSubclass:MeloPrestoInstrumentAudioUnit.class
                       asComponentDescription:synthDescription
                       name:@"MeloPresto: MeloPresto Synth"
                       version:version];
    });
}
