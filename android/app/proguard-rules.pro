# Keep sing-box gomobile JNI bindings & Go runtime entry points
-keep class io.nekohasekai.libbox.** { *; }
-keep class go.** { *; }
-dontwarn io.nekohasekai.libbox.**
-dontwarn go.**

# Keep only Android manifest entry points in vpn package (let R8 shrink/optimize helpers!)
-keep class com.loneshield.android.vpn.LoneShieldVpnService { *; }
-keep class com.loneshield.android.vpn.LoneShieldTileService { *; }
-keep class com.loneshield.android.vpn.BootReceiver { *; }

# Keep SnakeYAML & BouncyCastle classes used by Clash parser and .lsbackup crypto
-dontwarn org.yaml.snakeyaml.**
-dontwarn org.bouncycastle.**
-dontwarn javax.naming.**

# Strip verbose debug logs and kotlin assertions in release for smaller DEX & faster install
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
}
-assumenosideeffects class kotlin.jvm.internal.Intrinsics {
    public static void checkNotNullParameter(java.lang.Object, java.lang.String);
    public static void checkNotNullExpressionValue(java.lang.Object, java.lang.String);
    public static void checkExpressionValueIsNotNull(java.lang.Object, java.lang.String);
}
