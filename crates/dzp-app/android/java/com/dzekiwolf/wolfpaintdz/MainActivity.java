package com.dzekiwolf.wolfpaintdz;

import com.google.androidgamesdk.GameActivity;

/**
 * Minimal GameActivity bootstrap. All application UI and behavior live in Rust.
 * This class deliberately contains no Kotlin, app state, drawing logic or JNI bridge.
 */
public final class MainActivity extends GameActivity {
    static {
        System.loadLibrary("dzp_app");
    }
}
