// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#import <AudioToolbox/AudioToolbox.h>
#import <Foundation/Foundation.h>

FOUNDATION_EXPORT BOOL MeloPrestoIsBuiltInInstrument(AudioComponentDescription component);
FOUNDATION_EXPORT void MeloPrestoRegisterBuiltInInstruments(void);
