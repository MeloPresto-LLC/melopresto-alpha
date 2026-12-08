# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
#
# The MeloPresto Synth VST3 bundle. Requires MELO_SYNTH_VST3_SDK_DIR (the pinned
# Steinberg VST3 SDK checkout; see ../../../LICENSE_ARCHITECTURE.md §4.1).

if(NOT MELO_SYNTH_VST3_SDK_DIR OR NOT EXISTS "${MELO_SYNTH_VST3_SDK_DIR}/CMakeLists.txt")
    message(FATAL_ERROR "MELO_SYNTH_VST3_SDK_DIR must point to the pinned VST3 SDK checkout")
endif()

# SDK options: no examples, no VSTGUI (no custom editor), keep the hosting
# samples (the validator), do not auto-run the validator or link the bundle
# into ~/Library (tools/test_melo_synth_vst3.sh does both explicitly).
set(SMTG_ENABLE_VST3_PLUGIN_EXAMPLES OFF CACHE BOOL "" FORCE)
set(SMTG_ENABLE_VSTGUI_SUPPORT OFF CACHE BOOL "" FORCE)
set(SMTG_ENABLE_VST3_HOSTING_EXAMPLES ON CACHE BOOL "" FORCE)
set(SMTG_RUN_VST_VALIDATOR OFF CACHE BOOL "" FORCE)
set(SMTG_CREATE_PLUGIN_LINK OFF CACHE BOOL "" FORCE)
set(SMTG_CREATE_MODULE_INFO ON CACHE BOOL "" FORCE)
set(SMTG_CREATE_BUNDLE_FOR_WINDOWS OFF CACHE BOOL "" FORCE)

set(vst3sdk_SOURCE_DIR "${MELO_SYNTH_VST3_SDK_DIR}")
add_subdirectory("${vst3sdk_SOURCE_DIR}" "${CMAKE_BINARY_DIR}/vst3sdk" EXCLUDE_FROM_ALL)
smtg_enable_vst3_sdk()

set(MELO_SYNTH_VERSION "0.1.0")
project(MeloPrestoSynth VERSION ${MELO_SYNTH_VERSION})

set(MELO_SYNTH_SOURCES
    melo_synth_ids.h
    melo_synth_processor.h
    melo_synth_processor.cpp
    melo_synth_controller.h
    melo_synth_controller.cpp
    melo_synth_editor.h
    melo_synth_factory.cpp
    melo_synth_library.h
    melo_synth_library.cpp
)
if(SMTG_MAC)
    # Minimal Cocoa diagnostic editor (macOS only; optional per the plan).
    list(APPEND MELO_SYNTH_SOURCES melo_synth_editor.mm)
    set_source_files_properties(melo_synth_editor.mm PROPERTIES COMPILE_FLAGS "-fobjc-arc")
else()
    list(APPEND MELO_SYNTH_SOURCES melo_synth_editor_stub.cpp)
endif()

smtg_add_vst3plugin(MeloPrestoSynth
    PACKAGE_NAME "MeloPresto Synth"
    SOURCES_LIST ${MELO_SYNTH_SOURCES}
)
target_link_libraries(MeloPrestoSynth PRIVATE sdk melo_synth_bridge)
if(SMTG_MAC)
    target_link_libraries(MeloPrestoSynth PRIVATE "-framework Cocoa")
endif()
target_compile_options(MeloPrestoSynth PRIVATE -Wall -Wextra)
target_include_directories(MeloPrestoSynth PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}")
smtg_target_configure_version_file(MeloPrestoSynth)

# The MeloPresto Sound library text goes into the bundle's Contents/Resources/
# (a sibling of the binary's folder); the processor and controller read it
# there when they are initialized (melo_synth_library.cpp).
add_dependencies(MeloPrestoSynth melo_sound_library_text)
add_custom_command(TARGET MeloPrestoSynth POST_BUILD
    COMMAND "${CMAKE_COMMAND}" -E make_directory "$<TARGET_FILE_DIR:MeloPrestoSynth>/../Resources"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${MELO_SOUND_LIBRARY_TEXT}"
            "$<TARGET_FILE_DIR:MeloPrestoSynth>/../Resources/melo_sound_library.json"
    VERBATIM)

if(SMTG_MAC)
    # Bundle identity for the Ninja/Makefile generators (the SDK only sets
    # these under Xcode): our own Info.plist template, no Steinberg marks.
    set(MACOSX_BUNDLE_COPYRIGHT "© 2026 Jim Plamondon. Apache-2.0.")
    set_target_properties(MeloPrestoSynth PROPERTIES
        MACOSX_BUNDLE_INFO_PLIST "${CMAKE_CURRENT_SOURCE_DIR}/Info.plist.in"
        MACOSX_BUNDLE_GUI_IDENTIFIER "org.melopresto.synth"
        MACOSX_BUNDLE_BUNDLE_NAME "MeloPresto Synth"
        MACOSX_BUNDLE_EXECUTABLE_NAME "MeloPresto Synth"
        MACOSX_BUNDLE_SHORT_VERSION_STRING "${MELO_SYNTH_VERSION}"
        MACOSX_BUNDLE_BUNDLE_VERSION "${MELO_SYNTH_VERSION}"
        MACOSX_BUNDLE_COPYRIGHT "${MACOSX_BUNDLE_COPYRIGHT}")
    smtg_target_set_bundle(MeloPrestoSynth
        BUNDLE_IDENTIFIER "org.melopresto.synth"
        COMPANY_NAME "MeloPresto")
endif()

# The SDK's validator and moduleinfotool are built alongside (explicit
# targets for tools/test_melo_synth_vst3.sh).
if(TARGET validator)
    add_custom_target(melo_synth_validator DEPENDS validator)
endif()

# Headless bundle host check: loads the built bundle through the SDK hosting
# classes and drives it with real VST3 events (see harness/melo_synth_vst3_host_check.cpp).
add_executable(melo_synth_vst3_host_check
    ../harness/melo_synth_vst3_host_check.cpp
    ../harness/melo_synth_vst3_host_check_cocoa.mm
    "${vst3sdk_SOURCE_DIR}/public.sdk/source/vst/hosting/plugprovider.cpp"
    "${vst3sdk_SOURCE_DIR}/public.sdk/source/common/memorystream.cpp"
    "${vst3sdk_SOURCE_DIR}/public.sdk/source/vst/hosting/module_mac.mm"
)
set_source_files_properties("${vst3sdk_SOURCE_DIR}/public.sdk/source/vst/hosting/module_mac.mm" ../harness/melo_synth_vst3_host_check_cocoa.mm PROPERTIES COMPILE_FLAGS "-fobjc-arc")
target_link_libraries(melo_synth_vst3_host_check PRIVATE sdk_hosting base pluginterfaces "-framework CoreFoundation" "-framework Foundation" "-framework Cocoa")
target_compile_options(melo_synth_vst3_host_check PRIVATE -Wall -Wextra)
