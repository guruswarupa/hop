# uniffi bindings and JNA use reflection.
-keep class com.sun.jna.** { *; }
-keep class uniffi.hop.** { *; }
-dontwarn java.awt.**
