// swift-tools-version:5.3

import PackageDescription

let package = Package(
  name: "levain-device",
  platforms: [
    .macOS(.v10_13),
    .iOS(.v13),
  ],
  products: [
    .library(name: "levain-device", type: .static, targets: ["levain-device"])
  ],
  dependencies: [
    .package(name: "Tauri", path: "../.tauri/tauri-api")
  ],
  targets: [
    .target(
      name: "levain-device",
      dependencies: [.byName(name: "Tauri")],
      path: "Sources")
  ]
)
