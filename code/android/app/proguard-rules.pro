# JNA + UniFFI bindings: classes are reached by reflection from native code.
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class uniffi.klient.** { *; }
-dontwarn java.awt.**
