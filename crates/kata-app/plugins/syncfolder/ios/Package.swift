// swift-tools-version:5.3

import PackageDescription

let package = Package(
  name: "tauri-plugin-syncfolder",
  platforms: [
    .macOS(.v10_13),
    .iOS(.v14),
  ],
  products: [
    .library(
      name: "tauri-plugin-syncfolder",
      type: .static,
      targets: ["tauri-plugin-syncfolder"])
  ],
  dependencies: [
    .package(name: "Tauri", path: "../.tauri/tauri-api")
  ],
  targets: [
    .target(
      name: "tauri-plugin-syncfolder",
      dependencies: [
        .byName(name: "Tauri")
      ],
      path: "Sources")
  ]
)
