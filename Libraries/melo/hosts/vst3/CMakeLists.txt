# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
#
# MeloPresto Synth — the VST3 instrument shell over the JiMS Rust engine, plus the
# C ABI reference harness. Thin by design (Code_Architecture_Rules ARCH-001,
# API-006): every musical fact comes through the typed C ABI in
# `crates/melo-synth-bridge/include/melo_synth_abi.h`; the C++ here only
# speaks VST3.
#
# Targets
#   melo_synth_abi_harness   — C++ conformance harness over the C ABI (always)
#   MeloPresto Synth                 — the VST3 bundle (when MELO_SYNTH_BUILD_PLUGIN=ON and
#                              the pinned VST3 SDK is available)
#
# Inputs
#   MELO_SYNTH_BRIDGE_LIB    — path to libmelo_synth_bridge.a (built by
#                              `cargo build --release -p melo-synth-bridge`);
#                              when unset, a cargo custom target builds it.
#   MELO_SOUND_LIBRARY_TEXT  — path to melo_sound_library.json, the MeloPresto
#                              Sound library text the bundle carries in
#                              Contents/Resources/ (written from Sounds/library/
#                              by `cargo run -p melo-synth-bridge --bin
#                              melo_synth_library`); when unset, a cargo custom
#                              target writes it into the build directory.
#   MELO_SYNTH_VST3_SDK_DIR    — the pinned Steinberg VST3 SDK checkout
#                              (v3.8.1_build_84, MIT — see LICENSE_ARCHITECTURE.md)
#
# Build products stay under the build directory (GEN-003); nothing here is
# tracked.

cmake_minimum_required(VERSION 3.25)
project(MeloSynthVST3 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

option(MELO_SYNTH_BUILD_PLUGIN "Build the MeloPresto Synth.vst3 bundle (needs the VST3 SDK)" OFF)

set(MELO_WORKSPACE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../..")
set(MELO_ABI_INCLUDE_DIR "${MELO_WORKSPACE_DIR}/crates/melo-synth-bridge/include")

# ---- the Rust engine (static library) ---------------------------------------

if(NOT MELO_SYNTH_BRIDGE_LIB)
    set(MELO_SYNTH_BRIDGE_LIB "${MELO_WORKSPACE_DIR}/target/release/libmelo_synth_bridge.a")
    add_custom_command(
        OUTPUT "${MELO_SYNTH_BRIDGE_LIB}"
        COMMAND cargo build --release -p melo-synth-bridge
        WORKING_DIRECTORY "${MELO_WORKSPACE_DIR}"
        COMMENT "cargo build --release -p melo-synth-bridge"
        VERBATIM)
    add_custom_target(jims_synth_bridge_cargo DEPENDS "${MELO_SYNTH_BRIDGE_LIB}")
endif()

add_library(melo_synth_bridge STATIC IMPORTED GLOBAL)
set_target_properties(melo_synth_bridge PROPERTIES
    IMPORTED_LOCATION "${MELO_SYNTH_BRIDGE_LIB}"
    INTERFACE_INCLUDE_DIRECTORIES "${MELO_ABI_INCLUDE_DIR}")
if(TARGET jims_synth_bridge_cargo)
    add_dependencies(melo_synth_bridge jims_synth_bridge_cargo)
endif()
# `cargo rustc -- --print native-static-libs`: -lSystem -lc -lm on macOS.
if(APPLE)
    set_property(TARGET melo_synth_bridge PROPERTY INTERFACE_LINK_LIBRARIES "c;m")
elseif(UNIX)
    set_property(TARGET melo_synth_bridge PROPERTY INTERFACE_LINK_LIBRARIES "pthread;dl;m")
endif()

# ---- the MeloPresto Sound library text (KERN-014: loaded, not compiled in) ----

set(MELO_SOUND_LIBRARY_DIR "${MELO_WORKSPACE_DIR}/../../Sounds/library")
if(NOT MELO_SOUND_LIBRARY_TEXT)
    set(MELO_SOUND_LIBRARY_TEXT "${CMAKE_BINARY_DIR}/melo_sound_library.json")
    file(GLOB MELO_SOUND_LIBRARY_FILES CONFIGURE_DEPENDS
        "${MELO_SOUND_LIBRARY_DIR}/temperaments/*.temperament.json"
        "${MELO_SOUND_LIBRARY_DIR}/bodies/*.body.json"
        "${MELO_SOUND_LIBRARY_DIR}/sounds/*.melosound")
    add_custom_command(
        OUTPUT "${MELO_SOUND_LIBRARY_TEXT}"
        COMMAND cargo run -q --release -p melo-synth-bridge --bin melo_synth_library --
                "${MELO_SOUND_LIBRARY_DIR}" "${MELO_SOUND_LIBRARY_TEXT}"
        DEPENDS ${MELO_SOUND_LIBRARY_FILES}
        WORKING_DIRECTORY "${MELO_WORKSPACE_DIR}"
        COMMENT "melo_synth_library: Sounds/library -> melo_sound_library.json"
        VERBATIM)
endif()
add_custom_target(melo_sound_library_text DEPENDS "${MELO_SOUND_LIBRARY_TEXT}")

# ---- C ABI reference harness ---------------------------------------------------

add_executable(melo_synth_abi_harness harness/melo_synth_abi_harness.cpp)
target_link_libraries(melo_synth_abi_harness PRIVATE melo_synth_bridge)
target_compile_options(melo_synth_abi_harness PRIVATE -Wall -Wextra -Werror)


# ---- the VST3 plug-in --------------------------------------------------------------

if(MELO_SYNTH_BUILD_PLUGIN)
    add_subdirectory(plugin)
endif()
