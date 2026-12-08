# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
cmake_minimum_required(VERSION 3.25)
project(JammerLatticeReplay VERSION 1.0.0 LANGUAGES C CXX)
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
add_executable(vst3_lattice_replay vst3_lattice_replay.cpp
  "${MELO_VST3_SDK}/public.sdk/source/vst/hosting/plugprovider.cpp"
  "${module_loader}"
  "${MELO_VST3_SDK}/public.sdk/source/vst/vstpresetfile.cpp")
target_link_libraries(vst3_lattice_replay PRIVATE sdk_hosting base pluginterfaces "-framework CoreFoundation" "-framework Foundation" "-framework Cocoa")

add_executable(clap_lattice_replay clap_lattice_replay.cpp)
target_include_directories(clap_lattice_replay PRIVATE "${MELO_CLAP_SDK}/include")
target_link_libraries(clap_lattice_replay PRIVATE "-framework CoreFoundation")
