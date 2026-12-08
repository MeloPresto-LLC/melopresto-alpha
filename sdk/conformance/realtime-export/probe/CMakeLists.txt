# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
cmake_minimum_required(VERSION 3.25)
project(MeloPrestoVst3PitchProbe VERSION 1.0.0 LANGUAGES C CXX)
set(CMAKE_CXX_STANDARD 17)
if(NOT APPLE)
  message(FATAL_ERROR "The pitch probe is built on the Mac only")
endif()
if(NOT EXISTS "${MELO_VST3_SDK}/CMakeLists.txt")
  message(FATAL_ERROR "MELO_VST3_SDK must point to the pinned VST3 SDK")
endif()
set(SMTG_ENABLE_VST3_PLUGIN_EXAMPLES OFF CACHE BOOL "" FORCE)
set(SMTG_ENABLE_VSTGUI_SUPPORT OFF CACHE BOOL "" FORCE)
set(SMTG_ENABLE_VST3_HOSTING_EXAMPLES OFF CACHE BOOL "" FORCE)
set(SMTG_CREATE_PLUGIN_LINK OFF CACHE BOOL "" FORCE)
set(vst3sdk_SOURCE_DIR "${MELO_VST3_SDK}")
add_subdirectory("${MELO_VST3_SDK}" "vst3sdk" EXCLUDE_FROM_ALL)
smtg_enable_vst3_sdk()
set(module_loader "${MELO_VST3_SDK}/public.sdk/source/vst/hosting/module_mac.mm")
set_source_files_properties("${module_loader}" PROPERTIES COMPILE_FLAGS "-fobjc-arc")
add_executable(vst3_pitch_probe vst3_pitch_probe.cpp
  "${MELO_VST3_SDK}/public.sdk/source/vst/hosting/plugprovider.cpp"
  "${module_loader}")
target_link_libraries(vst3_pitch_probe PRIVATE sdk_hosting base pluginterfaces "-framework CoreFoundation" "-framework Foundation" "-framework Cocoa")
# MTS-ESP (ODDSound's shared tuning table): with its sources at hand the VST3
# probe can register as the master and set the table (mode "mts").
if(EXISTS "${MELO_MTS_ESP_SDK}/Master/libMTSMaster.cpp")
  target_sources(vst3_pitch_probe PRIVATE "${MELO_MTS_ESP_SDK}/Master/libMTSMaster.cpp")
  target_include_directories(vst3_pitch_probe PRIVATE "${MELO_MTS_ESP_SDK}/Master")
  target_compile_definitions(vst3_pitch_probe PRIVATE MELO_WITH_MTS_ESP)
endif()
# The CLAP probe needs only the CLAP headers.
if(EXISTS "${MELO_CLAP_SDK}/include/clap/clap.h")
  add_executable(clap_pitch_probe clap_pitch_probe.cpp)
  target_include_directories(clap_pitch_probe PRIVATE "${MELO_CLAP_SDK}/include")
  target_link_libraries(clap_pitch_probe PRIVATE "-framework CoreFoundation")
  set_target_properties(clap_pitch_probe PROPERTIES RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin/Release")
endif()
