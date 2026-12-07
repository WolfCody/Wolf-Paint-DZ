package com.dzekiwolf.wolfpaintdz;

import com.google.androidgamesdk.GameActivity;

/**
 * Thin launcher required by AndroidX GameActivity. All application UI,
 * editing, input routing and raster work lives in Rust.
 */
public final class MainActivity extends GameActivity {
    static {
        System.loadLibrary("dzp_app");
    }
}
