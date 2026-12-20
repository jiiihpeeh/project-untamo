# Untamo Android app is small; keep all app classes so JNI callback names,
# activities, services, receivers, and WorkManager/Firebase components remain
# available to reflection and native symbol resolution.
-keep class com.untamo.app.** { *; }

# GameActivity and its native JNI entry points.
-keep class com.google.androidgamesdk.** { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}

# WorkManager instantiates workers/JobService by class name.
-keep class androidx.work.impl.background.systemjob.SystemJobService { *; }

# Room/WorkManager instantiate generated database implementations reflectively.
-keep class * extends androidx.room.RoomDatabase { *; }
-keep class androidx.work.impl.WorkDatabase_Impl { *; }
