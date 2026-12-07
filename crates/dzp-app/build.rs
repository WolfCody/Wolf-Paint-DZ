use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=android/java/com/dzekiwolf/wolfpaintdz/MainActivity.java");
    println!("cargo:rerun-if-env-changed=CARGO_APK2_CLASSES_DIR");
    println!("cargo:rerun-if-env-changed=CARGO_APK2_ANDROID_JAR");
    println!("cargo:rerun-if-env-changed=DZP_GAME_ACTIVITY_AAR");

    // Host tests and cargo-check do not need Java bytecode. cargo-apk2 sets
    // CARGO_APK2_CLASSES_DIR when it is preparing an actual APK.
    let Some(classes_dir) = env::var_os("CARGO_APK2_CLASSES_DIR").map(PathBuf::from) else {
        return;
    };
    let Some(android_jar) = env::var_os("CARGO_APK2_ANDROID_JAR").map(PathBuf::from) else {
        println!("cargo:warning=GameActivity Java launcher is not compiled: Android SDK jar is unavailable");
        return;
    };
    let aar = env::var_os("DZP_GAME_ACTIVITY_AAR")
        .map(PathBuf::from)
        .expect("run scripts/prepare_game_activity.py before cargo apk2 build");

    let source = Path::new("android/java/com/dzekiwolf/wolfpaintdz/MainActivity.java");
    assert!(source.is_file(), "GameActivity launcher source is missing");

    let unpack_dir = classes_dir.join("_game_activity_aar");
    std::fs::create_dir_all(&unpack_dir).expect("failed to create GameActivity staging directory");
    let status = Command::new("unzip")
        .arg("-oq")
        .arg(&aar)
        .arg("classes.jar")
        .arg("-d")
        .arg(&unpack_dir)
        .status()
        .expect("failed to execute unzip for pinned GameActivity AAR");
    assert!(status.success(), "could not extract classes.jar from GameActivity AAR");

    let game_activity_jar = unpack_dir.join("classes.jar");
    assert!(game_activity_jar.is_file(), "GameActivity AAR does not contain classes.jar");

    let status = Command::new("jar")
        .arg("xf")
        .arg(&game_activity_jar)
        .current_dir(&classes_dir)
        .status()
        .expect("failed to execute jar for GameActivity classes");
    assert!(status.success(), "could not stage GameActivity bytecode into APK classes");

    let classpath = format!("{}:{}", android_jar.display(), game_activity_jar.display());
    let status = Command::new("javac")
        .arg("-source").arg("17")
        .arg("-target").arg("17")
        .arg("-classpath").arg(classpath)
        .arg("-d").arg(&classes_dir)
        .arg(source)
        .status()
        .expect("failed to execute javac for the minimal GameActivity launcher");
    assert!(
        status.success(),
        "javac could not compile MainActivity; verify the pinned GameActivity AAR classpath"
    );
}
