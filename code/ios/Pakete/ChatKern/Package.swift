// swift-tools-version:5.10
// Rust core (UniFFI bindings) + app logic of the iOS app (BA-22). Fill with `bash build/ios.sh`
// (from code/) first: it generates Sources/Klient/klient.swift, Sources/klientFFI/ and, on macOS,
// klientFFI.xcframework. On Linux the package links the host libklient from code/target/release,
// so `swift test` checks the view models against the real core (see build/ios_pruefen.sh).
import PackageDescription

#if os(Linux)
let ziel = Context.packageDirectory + "/../../../target/release"
let ffi: Target = .systemLibrary(name: "klientFFI", path: "Sources/klientFFI")
let klientLinker: [LinkerSetting] = [
    .unsafeFlags(["-L\(ziel)", "-Xlinker", "-rpath", "-Xlinker", ziel])
]
// Debian's swiftlang lacks swift::threading::fatal, which libswiftObservation needs.
let zusatz: [Target] = [.target(name: "LinuxShim", path: "Sources/LinuxShim")]
let logikAbh: [Target.Dependency] = ["Klient", "LinuxShim"]
#else
let ffi: Target = .binaryTarget(name: "klientFFI", path: "klientFFI.xcframework")
let klientLinker: [LinkerSetting] = [
    .linkedFramework("Security"),
    .linkedFramework("SystemConfiguration"),
    .linkedLibrary("resolv"),
]
let zusatz: [Target] = []
let logikAbh: [Target.Dependency] = ["Klient"]
#endif

let package = Package(
    name: "ChatKern",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "Klient", targets: ["Klient"]),
        .library(name: "ChatLogik", targets: ["ChatLogik"]),
    ],
    targets: [
        ffi,
        .target(name: "Klient", dependencies: ["klientFFI"], path: "Sources/Klient",
                linkerSettings: klientLinker),
        .target(name: "ChatLogik", dependencies: logikAbh, path: "Sources/ChatLogik"),
        .testTarget(name: "ChatLogikTests", dependencies: ["ChatLogik"], path: "Tests/ChatLogikTests"),
    ] + zusatz
)
