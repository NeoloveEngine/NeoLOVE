<!-- page: android | Android Runtime -->
# Android Runtime

The Android package embeds resources in `neolove_project.payload` and enters
through a native activity. It is arm64-only and uses minimum SDK 24.

## Runtime behavior

- `android.isAndroid()` and `fs.isAndroid()` are true.
- `mobile.isMobile()` is true.
- `android` metadata getters expose values gathered from the Java/Android
  environment when available.
- Input and TextInput may request the system soft keyboard.
- File and folder pickers return `nil`.
- The native app sandbox still limits otherwise absolute filesystem paths.
- The current safe-area model returns portrait top/bottom insets documented by
  `mobile.getSafeAreaInsets`.

If the first build must provision its toolchain, ensure there is enough disk
space and network access for the JDK, SDK, NDK, build tools, and Rust target.
