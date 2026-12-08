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
