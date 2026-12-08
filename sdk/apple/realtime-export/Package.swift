// swift-tools-version: 6.0
// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import PackageDescription

let package = Package(
    name: "MeloRealtimeOutput",
    platforms: [.macOS(.v13)],
    products: [
        .library(name: "MeloRealtimeOutput", targets: ["MeloRealtimeOutput"]),
        .executable(name: "MeloRealtimeOutputChecks", targets: ["MeloRealtimeOutputChecks"]),
    ],
    targets: [
        .target(name: "MeloRealtimeOutput"),
        .executableTarget(name: "MeloRealtimeOutputChecks", dependencies: ["MeloRealtimeOutput"]),
    ]
)
