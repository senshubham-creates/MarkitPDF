# Called by name from Rust, or from the C++ side of GameActivity.
-keep class com.markitpdf.app.** { *; }
-keep class com.google.androidgamesdk.** { *; }
-keep class androidx.core.graphics.Insets { *; }
-keepclasseswithmembernames class * { native <methods>; }
