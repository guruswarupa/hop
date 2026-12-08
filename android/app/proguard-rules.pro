# ---- Hop core (uniffi over JNA) ---------------------------------------------
# JNA binds native functions and Structure fields by reflection, and calls
# Callback implementations by looking up their single method by name.
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class * implements com.sun.jna.Callback { *; }
-keep class * extends com.sun.jna.Structure { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**

# uniffi-generated bindings: the native library looks up the FFI interface,
# its Structures (RustBuffer, RustCallStatus, VTables) and callback classes by name.
-keep class uniffi.hop.** { *; }
-keep interface uniffi.hop.** { *; }

# The real backend is selected through a generated BuildConfig flag only.
-keep class social.hop.data.rust.** { *; }

# Keep line numbers in crash reports, hide the source file names.
-keepattributes SourceFile,LineNumberTable,*Annotation*,Signature,InnerClasses,EnclosingMethod
-renamesourcefileattribute SourceFile

# ---- WorkManager / Room ------------------------------------------------------
# R8 full mode drops no-arg constructors that are only reached by reflection:
# Room instantiates WorkDatabase_Impl reflectively, and WorkManager's default
# WorkerFactory and InputMerger factory create our workers and mergers by name.
# Without these, the release build crashed right after onboarding when the
# periodic sync job was enqueued (NoSuchMethodException: WorkDatabase_Impl.<init>).
-keep class * extends androidx.room.RoomDatabase { <init>(); }
-keep class * extends androidx.work.ListenableWorker {
    public <init>(android.content.Context, androidx.work.WorkerParameters);
}
-keep class * extends androidx.work.InputMerger { public <init>(); }
