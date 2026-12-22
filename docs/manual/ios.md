<!-- page: ios | iOS Simulator Runtime -->
# iOS Simulator Runtime

The iOS target is a simulator `.app` built on macOS with Xcode. The project
payload is bundled with the app. `mobile.isMobile()` is true and
`android.isAndroid()` is false.

This target is intended for simulator testing. It does not create a signed
device archive, provisioning profile, TestFlight upload, or App Store package.
iOS sandbox restrictions apply to filesystem paths, and platform features
which are implemented specifically through Android return unavailable values.
