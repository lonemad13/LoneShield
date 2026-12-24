# Keep sing-box gomobile JNI bindings & Go runtime entry points
-keep class io.nekohasekai.libbox.** { *; }
-keep class go.** { *; }
-dontwarn io.nekohasekai.libbox.**
-dontwarn go.**

# Keep Android IPC / Service / Receiver / Tile entry points
-keep class com.loneshield.android.vpn.** { *; }

# Keep SnakeYAML & BouncyCastle classes used by Clash parser and .lsbackup crypto
-dontwarn org.yaml.snakeyaml.**
-dontwarn org.bouncycastle.**
-dontwarn javax.naming.**

# Strip verbose debug logs in release for lower CPU & memory churn
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
}
