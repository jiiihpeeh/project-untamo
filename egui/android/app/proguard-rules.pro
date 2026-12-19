# Keep the GameActivity subclass and its native JNI entry points.
-keep class com.untamo.app.MainActivity { *; }
-keep class com.google.androidgamesdk.GameActivity { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}

-keep class com.untamo.app.AudioPlaybackService { *; }

-keep class com.untamo.app.Push* { *; }
-keep class com.untamo.app.PushNativeKt { *; }
