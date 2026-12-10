# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Jim Plamondon
cmake_minimum_required(VERSION 3.25)
project(MeloSinger VERSION 0.3.1 LANGUAGES C CXX)
set(CMAKE_CXX_STANDARD 17)
set(SMTG_ENABLE_VST3_PLUGIN_EXAMPLES OFF CACHE BOOL "" FORCE)
set(SMTG_ENABLE_VSTGUI_SUPPORT OFF CACHE BOOL "" FORCE)
set(SMTG_ENABLE_VST3_HOSTING_EXAMPLES ON CACHE BOOL "" FORCE)
set(SMTG_RUN_VST_VALIDATOR OFF CACHE BOOL "" FORCE)
set(SMTG_CREATE_PLUGIN_LINK OFF CACHE BOOL "" FORCE)
set(SMTG_CREATE_MODULE_INFO ON CACHE BOOL "" FORCE)
add_subdirectory("${VST3_SDK}" sdk EXCLUDE_FROM_ALL)
smtg_enable_vst3_sdk()
smtg_add_vst3plugin(MeloSinger PACKAGE_NAME "MeloSinger" SOURCES_LIST plugin/plugin.cpp)
target_link_libraries(MeloSinger PRIVATE sdk "${RUST_LIBRARY}" c m)
smtg_target_configure_version_file(MeloSinger)
smtg_target_add_plugin_resources(MeloSinger RESOURCES
 "${CMAKE_CURRENT_SOURCE_DIR}/ATTRIBUTION.md"
 "${CMAKE_CURRENT_SOURCE_DIR}/README.md"
 "${CMAKE_CURRENT_SOURCE_DIR}/licenses/CC-BY-4.0.txt"
 "${CMAKE_CURRENT_SOURCE_DIR}/licenses/VST3-SDK-MIT.txt"
 "${CMAKE_CURRENT_SOURCE_DIR}/../../../LICENSES/Apache-2.0.txt"
 "${CMAKE_CURRENT_SOURCE_DIR}/../../../LICENSES/MPL-2.0.txt")
if(APPLE)
 set_target_properties(MeloSinger PROPERTIES MACOSX_BUNDLE_INFO_PLIST "${CMAKE_CURRENT_SOURCE_DIR}/plugin/Info.plist.in" MACOSX_BUNDLE_GUI_IDENTIFIER "org.melopresto.melosinger" MACOSX_BUNDLE_BUNDLE_NAME "MeloSinger" MACOSX_BUNDLE_EXECUTABLE_NAME "MeloSinger" MACOSX_BUNDLE_SHORT_VERSION_STRING "0.3.1" MACOSX_BUNDLE_BUNDLE_VERSION "0.3.1")
 smtg_target_set_bundle(MeloSinger BUNDLE_IDENTIFIER "org.melopresto.melosinger" COMPANY_NAME "MeloPresto")
endif()
set(singer_host_loader "${VST3_SDK}/public.sdk/source/vst/hosting/module_linux.cpp")
if(APPLE)
 set(singer_host_loader "${VST3_SDK}/public.sdk/source/vst/hosting/module_mac.mm")
 set_source_files_properties("${singer_host_loader}" PROPERTIES COMPILE_FLAGS "-fobjc-arc")
elseif(WIN32)
 set(singer_host_loader "${VST3_SDK}/public.sdk/source/vst/hosting/module_win32.cpp")
endif()
add_executable(singer_host plugin/host.cpp
 "${VST3_SDK}/public.sdk/source/vst/hosting/plugprovider.cpp"
 "${VST3_SDK}/public.sdk/source/common/memorystream.cpp"
 "${singer_host_loader}")
target_link_libraries(singer_host PRIVATE sdk_hosting base pluginterfaces ${CMAKE_DL_LIBS})
if(APPLE)
 target_link_libraries(singer_host PRIVATE "-framework CoreFoundation" "-framework Foundation" "-framework Cocoa")
endif()
